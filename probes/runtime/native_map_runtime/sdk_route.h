#pragma once
#include <memory>
#include <emmintrin.h>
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
        // Recover identities four pointers at a time after a road edit.
        // No dereference of any candidate until its identity matches.
        auto p=h->begin;
        const auto needle=_mm_set1_epi32(int(v));
        for(;h->end-p>=4;p+=4){
            auto group=_mm_loadu_si128(reinterpret_cast<const __m128i*>(p));
            int bits=_mm_movemask_ps(_mm_castsi128_ps(_mm_cmpeq_epi32(group,needle)));
            if(bits){
                unsigned long bit;
                _BitScanForward(&bit,unsigned(bits));
                return v->rank=int(p-h->begin)+int(bit);
            }
        }
        for(;p!=h->end;++p)if(*p==v)return v->rank=int(p-h->begin);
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
    const float prior=v->cost;
    v->cost=cost;
    unsigned n=unsigned(h->end-h->begin),at=unsigned(i);
    // Decreases can only move toward the root, increases toward a child.
    // Avoid the FFI call and repeated rank stores for unchanged placement.
    if(cost<prior && (!at || h->begin[(at-1)/2]->cost<=cost))return;
    if(cost>prior){
        unsigned left=2*at+1;
        if(left>=n || (cost<=h->begin[left]->cost &&
            (left+1==n || cost<=h->begin[left+1]->cost)))return;
    }
    sdk_route_sift(h->begin,n,at,v);
}

struct Road {unsigned ends[2],reserved[2],links[2],index;};
struct Links {unsigned next[2];};
struct Ring {unsigned edge[4];};
struct GraphSnapshot {
    unsigned epoch,roads;
    std::unique_ptr<Links[]> links;
    unsigned copied;
    std::vector<Ring> rings;
    HMODULE module;
};
static SRWLOCK graphLock=SRWLOCK_INIT;
static GraphSnapshot* published;
static volatile LONG busy;
static unsigned epoch(){return unsigned(InterlockedCompareExchange(&meshEpoch,0,0));}
// A route array can move while the terrain and render caches stay live.
static volatile LONG routeRevision;
static unsigned routeEpoch(){return epoch()+unsigned(ReadAcquire(&routeRevision));}
extern "C" void sdk_route_snapshot(const Links*,Ring*,unsigned);
static void CALLBACK buildGraph(PTP_CALLBACK_INSTANCE instance,void* arg){
    auto snap=static_cast<GraphSnapshot*>(arg);
    if(instance)FreeLibraryWhenCallbackReturns(instance,snap->module);
    if(snap->epoch==routeEpoch()){
        // Allocate and touch output pages off the simulation thread.
        try{snap->rings.resize(2*snap->roads);}
        catch(const std::bad_alloc&){delete snap;InterlockedExchange(&busy,0);return;}
        sdk_route_snapshot(snap->links.get(),snap->rings.data(),snap->roads);
        snap->links.reset();
        AcquireSRWLockExclusive(&graphLock);
        if(snap->epoch==routeEpoch())std::swap(snap,published);
        ReleaseSRWLockExclusive(&graphLock);
    }
    delete snap;
    InterlockedExchange(&busy,0);
}
extern "C" unsigned sdk_capture_links(const Road*,Links*,unsigned,unsigned);
static std::unique_ptr<GraphSnapshot> staging;
static SRWLOCK copyLock=SRWLOCK_INIT;
#ifdef OPENSCP_TRAFFIC64
static bool handedOff; // guarded by copyLock
static void clearGraphs(){
    InterlockedIncrement(&routeRevision);
    AcquireSRWLockExclusive(&copyLock);
    handedOff=false;staging.reset();
    AcquireSRWLockExclusive(&graphLock);
    auto was=published;published=nullptr;
    ReleaseSRWLockExclusive(&graphLock);
    ReleaseSRWLockExclusive(&copyLock);
    delete was;
}
// A single ordered upload is sufficient. Never read an old game's pointer
// from the worker or wait for the next stripe on the simulation thread.
static bool remoteGraph(const Road* roads,unsigned count,unsigned version){
    traffic37::Access access;
    auto s=access.s;
    if(!s)return ReadAcquire(&traffic37::enabled)!=0;
    auto& part=s->memory->uploads[0];
    auto& h=part.h;
    LONG state=s->status(h);
    if(state==1)return true;
    if(state==3){s->failed=true;return false;}
    if(s->version!=version || s->total!=count){
        s->version=version;s->total=count;s->uploaded=0;
    }
    if(state==2){
        if(h.epoch==version && h.key==count && h.count==s->uploaded)
            s->uploaded=(std::min)(count,s->uploaded+512);
        InterlockedExchange(&h.state,0);
    }
    if(s->uploaded<count){
        const unsigned base=s->uploaded;
        const unsigned n=(std::min)(512u,count-base);
        for(unsigned i=0;i<n;i++)memcpy(part.links[i],roads[base+i].links,8);
        s->post(h,version,count,base);
    }
    return true;
}
static bool remotePage(unsigned version,unsigned count,unsigned start,Ring* out){
    if(!ReadAcquire(&traffic37::enabled) || start>=count*2)return false;
    traffic37::Access access;
    auto s=access.s;
    if(!s || s->total!=count || s->version!=version || s->uploaded!=count)return false;
    auto& page=s->memory->pages[(start>>4)&31];
    auto& h=page.h;
    LONG state=s->status(h);
    if(state==1)return false;
    if(state==2 && h.epoch==version && h.key==count && h.count==start){
        memcpy(out,page.edges,((std::min)(16u,count*2-start))*sizeof(Ring));
        perf::add(perf::counters.pageRemoteHits);
        return true;
    }
    if(traffic37::Session::permit(s->pageTick,s->pagesLeft)){
        s->post(h,version,count,start);
        perf::add(perf::counters.pageRemotePosts);
    }
    return false;
}
#endif
static void schedule(const Road* roads,unsigned count,unsigned version){
    if(count<512 || count>262144 || busy || !TryAcquireSRWLockExclusive(&copyLock))return;
    struct Unlock {~Unlock(){ReleaseSRWLockExclusive(&copyLock);}} unlock;
    if(busy || version!=routeEpoch())return;
#ifdef OPENSCP_TRAFFIC64
    if(ReadAcquire(&traffic37::enabled) && remoteGraph(roads,count,version)){
        if(handedOff)return;
        staging.reset();
        if(TryAcquireSRWLockExclusive(&graphLock)){
            handedOff=true;
            auto was=published;published=nullptr;
            ReleaseSRWLockExclusive(&graphLock);
            delete was;
        }
        return;
    }
    handedOff=false;
#endif
    if(staging && (staging->epoch!=version || staging->roads!=count))staging.reset();
    if(!staging){
        // Coalesce changes between builds, never between stripes of one build.
        static DWORD last;
        DWORD now=GetTickCount();
        if(last && now-last<500)return;
        last=now;
        try{
            auto next=std::make_unique<GraphSnapshot>();
            next->epoch=version;next->roads=count;
            // Deliberately avoid zeroing every page during the first query.
            next->links.reset(new Links[count]);
            staging=std::move(next);
        }catch(const std::bad_alloc&){return;}
    }
    auto& s=*staging;
    s.copied=sdk_capture_links(roads,s.links.get(),s.copied,count);
    if(s.copied!=count)return;
    auto snap=staging.release();
    if(GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
        reinterpret_cast<LPCWSTR>(&buildGraph),&snap->module)){
        InterlockedExchange(&busy,1);
        if(TrySubmitThreadpoolCallback(buildGraph,snap,nullptr))return;
        InterlockedExchange(&busy,0);
        FreeLibrary(snap->module);
    }
    delete snap;
}
// Thread-local ring page cache (256 x 16 = 4,096 directed edges = 64 KiB).
// Keeps scattered 8K queries out of the 32-slot cross-process page mailbox.
struct LocalPage {unsigned version,roads,start,end;Ring rings[16];};
static LocalPage* localPages(){
    static thread_local std::unique_ptr<LocalPage[]> cache;
    if(!cache)cache.reset(new(std::nothrow) LocalPage[256]{});
    return cache.get();
}
static bool lookupLocalPage(unsigned version,unsigned n,unsigned first,Ring& out){
    auto cache=localPages();
    if(!cache)return false;
    const unsigned start=first&~15u;
    const auto& page=cache[(start>>4)&255u];
    if(page.version!=version || page.roads!=n || page.start!=start || first>=page.end)return false;
    out=page.rings[first-start];
    perf::add(perf::counters.pageLocalHits);
    return true;
}
// A snapshot is a candidate only. Check every link against today's live
// topology, preserving direction and order, including edits in the same tick.
static unsigned adjacent(const Road* roads,unsigned n,unsigned first,unsigned* out,bool async){
    if((first>>1)>=n)return 0;
    unsigned version=routeEpoch();
    // Numeric thread-local L1 (1,024 entries = 24 KiB). Verify the full chain
    // below even on a hit. Never hold a shared lock across queries.
    struct Recent {unsigned version,count; Ring ring;};
    static thread_local Recent recent[1024];
    auto& entry=recent[(first*2654435761u)>>22];
    bool ready=entry.count==n && entry.version==version && entry.ring.edge[0]==first;
    Ring ring={};
    if(ready){
        ring=entry.ring;
        perf::add(perf::counters.pageLocalHits);
    }else if(n>=512 && n<=262144){
        // Copy one neighbourhood of consecutive directional IDs under
        // a single shared acquisition. No game or snapshot pointers escape.
        auto cache=localPages();
        unsigned start=first&~15u;
        if(cache){
            auto& page=cache[(start>>4)&255u];
            if(page.version!=version || page.roads!=n || page.start!=start || first>=page.end){
#ifdef OPENSCP_TRAFFIC64
                if(remotePage(version,n,start,page.rings)){
                    page.version=version;page.roads=n;page.start=start;page.end=(std::min)(start+16,2*n);
                }else if(traffic37::localGraph())
#endif
                if(TryAcquireSRWLockShared(&graphLock)){
                    if(published && published->epoch==version && published->roads==n){
                        unsigned end=(std::min)(start+16,2*n);
                        memcpy(page.rings,published->rings.data()+start,(end-start)*sizeof(Ring));
                        page.version=version;page.roads=n;page.start=start;page.end=end;
                    }
                    ReleaseSRWLockShared(&graphLock);
                }
            }
            ready=page.version==version && page.roads==n && page.start==start && first<page.end;
            if(ready){
                ring=page.rings[first-start];
                entry={version,n,ring};
                perf::add(perf::counters.pageLocalHits);
            }
        }
    }
    if(ready){
        // Independent loads from the precomputed fan-out avoid the chain
        // of dependent reads. Reject a changed road before using the result.
        unsigned k=0;
        bool ok=true;
        for(;k<4 && ring.edge[k]!=UINT_MAX;++k){
            unsigned e=ring.edge[k];
            if(e/2>=n || (!k && e!=first)){ok=false;break;}
            if(k<3){
                unsigned next=roads[e>>1].links[e&1];
                unsigned want=ring.edge[k+1];
                ok&=want==UINT_MAX?(next>>1)==(first>>1):next==want;
            }
        }
        if(ok && k){memcpy(out,ring.edge,k*4);return k;}
    }
    unsigned edge=first,count=0;
    perf::add(perf::counters.pageWalkFallbacks);
    while(count<4 && (edge>>1)<n){
        out[count++]=edge;
        unsigned next=roads[edge>>1].links[edge&1];
        if((next>>1)==(first>>1))break;
        edge=next;
    }
    // Small cities also benefit from local reuse. For larger graphs,
    // keep missing queries driving capture until the worker publishes.
    if(ready || n<512 || n>262144
#ifdef OPENSCP_TRAFFIC64
        || !traffic37::localGraph()
#endif
    ){
        Ring fixed={{UINT_MAX,UINT_MAX,UINT_MAX,UINT_MAX}};
        memcpy(fixed.edge,out,count*4);
        entry={version,n,fixed};
    }
    if(async && !ready)schedule(roads,n,version);
    return count;
}
static unsigned (__thiscall *neighborsStock)(Byte*,unsigned,int,unsigned*);
static Byte *routeCaller,*routeAlternate;
static unsigned __fastcall neighbors(Byte* graph,void*,unsigned id,int capacity,unsigned* out){
    auto caller=_ReturnAddress();
    if((caller!=routeCaller && caller!=routeAlternate) || capacity!=4 || !out || !inSdkCity() ||
       perf::bypassTraffic())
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
