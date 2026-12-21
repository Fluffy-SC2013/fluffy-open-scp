#pragma once
// EA cPathRouteInfo and the road update path share a 16-byte queue node.
namespace city12 {
struct Node {float cost;int rank;float g,rhs;};
struct Heap {Node** begin;Node** end;Node** limit;};
static_assert(sizeof(Node)==16);
extern "C" void sdk_route_sift(Node**,unsigned,unsigned,Node*);
static Node* (__thiscall *popStock)(Heap*);
static void (__thiscall *removeStock)(Heap*,Node*);
static void (__thiscall *changeStock)(Heap*,Node*,float);
static void (__thiscall *insertStock)(Heap*,Node*,float);
static bool valid(Heap* h){
    unsigned a=unsigned(h->begin),b=unsigned(h->end),c=unsigned(h->limit);
    return a<=b && b<=c && !((a|b|c)&3) && (a || !c) && b-a<=0x4000000;
}
// A topology rebuild can retire the queue before clearing a node's rank.
// Resolve by identity on a stale rank; never remove a different road.
static int locate(Heap* h,Node* v){
    if(v->rank<0)return -1;
    if(h->begin!=h->end){
        if(unsigned(v->rank)<unsigned(h->end-h->begin) && h->begin[v->rank]==v)return v->rank;
        for(auto p=h->begin;p!=h->end;++p)if(*p==v)return v->rank=int(p-h->begin);
    }
    return v->rank=-1;
}
static void eraseAt(Heap* h,Node* v,unsigned i){
    Node* last=*--h->end;
    unsigned n=unsigned(h->end-h->begin);
    if(i<n)sdk_route_sift(h->begin,n,i,last);
    v->rank=-1;
}
static Node* __fastcall pop(Heap* h,void*){
    if(!inSdkCity() || !valid(h))return popStock(h);
    if(h->begin==h->end)return nullptr;
    Node* v=*h->begin;
    eraseAt(h,v,0);
    return v;
}
static void __fastcall remove(Heap* h,void*,Node* v){
    if(!inSdkCity() || !valid(h))return removeStock(h,v);
    int i=locate(h,v);
    if(i>=0)eraseAt(h,v,unsigned(i));
}
static void __fastcall change(Heap* h,void*,Node* v,float cost){
    if(!inSdkCity() || !valid(h) || v->rank<0)return changeStock(h,v,cost);
    int i=locate(h,v);
    if(i<0)return insertStock(h,v,cost);
    if(v->cost==cost)return;
    v->cost=cost;
    sdk_route_sift(h->begin,unsigned(h->end-h->begin),unsigned(i),v);
}

struct Road {unsigned ends[2],reserved[2],links[2],index;};
struct Links {unsigned next[2];};
struct Ring {unsigned edge[4];};
struct GraphSnapshot {
    unsigned epoch,roads;
    std::vector<Links> links;
    std::vector<Ring> rings;
    HMODULE module;
};
static SRWLOCK graphLock=SRWLOCK_INIT;
static GraphSnapshot* published;
static volatile LONG busy;
static unsigned epoch(){return unsigned(InterlockedCompareExchange(&meshEpoch,0,0));}
extern "C" void sdk_route_snapshot(const Links*,Ring*,unsigned);
static void CALLBACK buildGraph(PTP_CALLBACK_INSTANCE instance,void* arg){
    auto snap=static_cast<GraphSnapshot*>(arg);
    if(instance)FreeLibraryWhenCallbackReturns(instance,snap->module);
    if(snap->epoch==epoch()){
        // Allocate and touch output pages off the simulation thread.
        try{snap->rings.resize(2*snap->roads);}
        catch(const std::bad_alloc&){delete snap;InterlockedExchange(&busy,0);return;}
        sdk_route_snapshot(snap->links.data(),snap->rings.data(),snap->roads);
        std::vector<Links>().swap(snap->links);
        AcquireSRWLockExclusive(&graphLock);
        if(snap->epoch==epoch())std::swap(snap,published);
        ReleaseSRWLockExclusive(&graphLock);
    }
    delete snap;
    InterlockedExchange(&busy,0);
}
static void schedule(const Road* roads,unsigned count,unsigned version){
    if(count<512 || count>262144 || InterlockedCompareExchange(&busy,1,0))return;
    GraphSnapshot* snap=nullptr;
    try{
        snap=new GraphSnapshot{};
        snap->epoch=version;snap->roads=count;
        snap->links.resize(count);
        for(unsigned i=0;i<count;++i)memcpy(&snap->links[i],roads[i].links,8);
        if(GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
            reinterpret_cast<LPCWSTR>(&buildGraph),&snap->module)){
            if(TrySubmitThreadpoolCallback(buildGraph,snap,nullptr))return;
            FreeLibrary(snap->module);
        }
    }catch(const std::bad_alloc&){}
    delete snap;
    InterlockedExchange(&busy,0);
}
// A snapshot is a candidate only. Check every link against today's live
// topology, preserving direction and order, including edits in the same tick.
static unsigned adjacent(const Road* roads,unsigned n,unsigned first,unsigned* out,bool async){
    if((first>>1)>=n)return 0;
    unsigned version=epoch();
    // Numeric thread-local L1. Verify the full chain below even on a hit.
    // A single simulation worker never holds a shared lock across queries.
    struct Recent {unsigned version,count; Ring ring;};
    static thread_local Recent recent[256];
    auto& entry=recent[(first*2654435761u)>>24];
    bool ready=entry.count==n && entry.version==version && entry.ring.edge[0]==first;
    Ring ring={};
    if(ready)ring=entry.ring;
    else{
        AcquireSRWLockShared(&graphLock);
        ready=published && published->epoch==version && published->roads==n;
        if(ready)ring=published->rings[first];
        ReleaseSRWLockShared(&graphLock);
        if(ready)entry={version,n,ring};
    }
    if(ready){
        // Independent loads from the precomputed fan-out avoid the chain
        // of dependent reads. Reject a changed road before using the result.
        unsigned k=0;
        bool ok=true;
        for(;k<4 && ring.edge[k]!=UINT_MAX;++k){
            unsigned e=ring.edge[k];
            unsigned next=roads[e>>1].links[e&1];
            if(k<3){
                unsigned want=ring.edge[k+1];
                ok&=want==UINT_MAX?(next>>1)==(first>>1):next==want;
            }
        }
        if(ok && k){memcpy(out,ring.edge,k*4);return k;}
    }
    unsigned edge=first,count=0;
    while(count<4 && (edge>>1)<n){
        out[count++]=edge;
        unsigned next=roads[edge>>1].links[edge&1];
        if((next>>1)==(first>>1))break;
        edge=next;
    }
    if(ready){
        // A same-size road edit can leave the published snapshot stale.
        Ring fixed={{UINT_MAX,UINT_MAX,UINT_MAX,UINT_MAX}};
        memcpy(fixed.edge,out,count*4);
        entry={version,n,fixed};
    }
    if(async){
        // Coalesce topology edits; never spin up work for each road placed.
        static thread_local DWORD last;
        DWORD now=GetTickCount();
        if(!last || now-last>=500){last=now;schedule(roads,n,version);}
    }
    return count;
}
static unsigned (__thiscall *neighborsStock)(Byte*,unsigned,int,unsigned*);
static Byte *routeCaller,*routeAlternate;
static unsigned __fastcall neighbors(Byte* graph,void*,unsigned id,int capacity,unsigned* out){
    auto caller=_ReturnAddress();
    if((caller!=routeCaller && caller!=routeAlternate) || capacity!=4 || !out || !inSdkCity())
        return neighborsStock(graph,id,capacity,out);
    auto first=word(graph+0x7c),last=word(graph+0x80);
    auto heads=word(graph+0x130),end=word(graph+0x134);
    if(!first || last<first || (last-first)%28 || !heads || end<heads || (end-heads)%4)
        return (std::min)(4u,neighborsStock(graph,id,capacity,out));
    if(id>=(end-heads)/4)return 0;
    return adjacent(reinterpret_cast<Road*>(first),(last-first)/28,
                    reinterpret_cast<unsigned*>(heads)[id],out,true);
}
}
