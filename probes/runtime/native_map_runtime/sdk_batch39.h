#pragma once
// Included inside routes18. Never transfer EA pointers or leave a queue
// detached. Each pool turn can consume a prefix of the next 1000 pops.
namespace batch39 {
using traffic37::Road39;
using traffic37::Star39;
using traffic37::Batch39;

static bool eligible(Byte* r,Heap* heap,bool countReject=false){
    if(pendingIndex==UINT_MAX || !ReadAcquire(&traffic37::enabled) ||
       !inSdkCity() || !valid(heap) || heap->begin==heap->end)return false;
    if(unsigned(heap->end-heap->begin)>1024){
        if(countReject)perf::add(perf::counters.batchRejDepth);
        return false;
    }
    if(!retail::supportedMxcsr(_mm_getcsr())){
        if(countReject)perf::add(perf::counters.batchRejMxcsr);
        return false;
    }
    auto table=reinterpret_cast<Byte*>(word(r));
    if(!table)return false;
    const unsigned fn=word(table+12);
    return fn==unsigned(&junctionUpdate) || (image && fn==unsigned(image+0x49f5e0));
}

// Local, bounded scratch. Recollecting the same ordered inputs detects
// in-place cost edits even when the directory and epoch did not change.
struct Input {
    Road39 roads[1024];
    Star39 stars[512];
    unsigned short lookup[2048];
    Byte covered[2048];
    unsigned count,used,depth,epoch;
    unsigned find(unsigned id){
        unsigned pos=(id*2654435761u)>>21;
        while(lookup[pos] && roads[lookup[pos]-1].id!=id)pos=(pos+1)&2047;
        return pos;
    }
    bool add(Network& net,Heap* heap,unsigned id,unsigned& index,bool allowBoundary){
        auto pos=find(id);
        if(lookup[pos]){
            index=lookup[pos]-1;
            return allowBoundary || roads[index].side[0].policy!=0u;
        }
        if(count==1024 || !net.segments.has(id,28) || !net.flags.has(id,2))return false;
        auto live=range(net.graph,0x6c),penalties=range(net.graph,0x90);
        if(!live.has(id,4) || !penalties.has(id,4))return false;
        const bool barrier=net.oneWay(id) || !net.enabled(id) ||
                           (reinterpret_cast<unsigned*>(live.start)[id]&1u)!=0u;
        if(barrier && !allowBoundary)return false;
        auto& row=roads[count];
        row.id=id;row.penalty=reinterpret_cast<float*>(penalties.start)[id];
        if(!std::isfinite(row.penalty))return false;
        unsigned policy=barrier?0u:(!net.route[0x104] && reinterpret_cast<Byte*>(net.flags.start)[2*id]==1?3u:1u);
        for(unsigned d=0;d<2;d++){
            auto ptr=reinterpret_cast<Byte*>(word(net.route+8+4*d));
            if(!ptr || !net.side[d].has(id,16))return false;
            auto travel=range(ptr,0),list=range(net.route,0xac+d*16);
            if(!travel.has(id,4) || !list.has(id,20))return false;
            auto v=net.node(id,d);
            if(v->rank!=-1 && (unsigned(v->rank)>=depth || heap->begin[v->rank]!=v))return false;
            const float tv=reinterpret_cast<float*>(travel.start)[id];
            if(!std::isfinite(v->cost) || !std::isfinite(v->g) || !std::isfinite(v->rhs) ||
               !std::isfinite(tv))return false;
            row.side[d]={v->cost,v->rank,v->g,v->rhs,tv,
                         reinterpret_cast<unsigned*>(list.start)[5*id],policy};
        }
        index=count++;
        lookup[pos]=static_cast<unsigned short>(count);
        return true;
    }
    bool gather(Byte* r,Heap* heap){
        epoch=routeEpoch();count=used=0;depth=unsigned(heap->end-heap->begin);
        memset(lookup,0,sizeof(lookup));memset(covered,0,sizeof(covered));
        Network net(r);
        if(!net.load(0,0) || !net.side[1].validFor(16) ||
           (net.side[0].start<net.side[1].end && net.side[1].start<net.side[0].end))return false;
        for(unsigned k=0;k<depth;k++){
            auto ptr=heap->begin[k];
            unsigned d=0;
            for(;d<2;d++){
                auto side=net.side[d];
                unsigned off=unsigned(ptr)-side.start;
                if(off>=side.end-side.start || (off&15))continue;
                unsigned slot;
                if(!add(net,heap,off/16,slot,true) || ptr->rank!=int(k))return false;
                if(!k && roads[slot].side[0].policy==0u){
                    perf::add(perf::counters.batchRejBarrier);
                    return false;
                }
                break;
            }
            if(d==2)return false;
        }
        // Breadth first from the warm heap; holes and policy-0 barrier roads
        // (one-way highways, disabled or deleted edges) stay uncovered so x64
        // completes the covered prefix and stops before popping any barrier.
        for(unsigned i=0;i<count*2 && used<512 && count<=1020;i++){
            if(covered[i] || roads[i/2].side[0].policy==0u)continue;
            auto id=roads[i/2].id;
            unsigned j=net.roads()[id].ends[i&1],edges[4]={};
            if(!net.heads.has(j,4))continue;
            unsigned n=net.exits(j,edges);
            if(!n || n>4)continue;
            Star39 star={j,n,{}};
            bool complete=true,includes=false;
            for(unsigned k=0;k<n;k++){
                auto link=edges[k]/2,d=edges[k]&1;
                unsigned index;
                if(!add(net,heap,link,index,false) || net.roads()[link].ends[d]!=j ||
                   net.roads()[link].links[d]!=edges[(k+1)%n] || covered[2*index+d]){
                    complete=false;break;
                }
                star.edges[k]=2*index+d;
                includes|=star.edges[k]==i;
            }
            if(!complete || !includes)continue;
            if(n>1){
                auto mgr=manager();
                if(!mgr)return false;
                if(returnAllowed(mgr,j))star.mode|=8;
                if(epoch!=routeEpoch() || !inSdkCity() || word(r+4)!=unsigned(net.graph))return false;
            }
            for(unsigned k=0;k<n;k++)covered[star.edges[k]]=1;
            stars[used++]=star;
        }
        return used && epoch==routeEpoch() && inSdkCity();
    }
};
struct Scratch {
    Input data;
    Node* queue[2048];
    float keys[2048];
    bool busy=false;
};
static Scratch* scratch(){
    static thread_local std::unique_ptr<Scratch> local;
    if(!local)local.reset(new(std::nothrow) Scratch);
    return local && !local->busy?local.get():nullptr;
}
struct Guard {
    Scratch& s;
    explicit Guard(Scratch& value):s(value){s.busy=true;}
    ~Guard(){s.busy=false;}
};
// A busy pool must not erase a completed result for a different pool
// between its two turns. Reserve only idle, rejected or expired slots.
static Batch39* locateBatch(traffic37::Session* s,bool write){
    Batch39* available=nullptr;
    for(unsigned k=0;k<16;k++){
        auto& b=s->memory->batches[(pendingIndex+k)%16];
        auto status=s->status(b.h);
        if(s->failed)return nullptr;
        if(status && b.h.key==pendingIndex)return status==1?nullptr:&b;
        if(write && !available && status!=1 && (status!=2 ||
           b.h.epoch!=routeEpoch() || GetTickCount()-b.h.tick>2000))available=&b;
    }
    return available;
}
static void offer(Byte* r,Heap* heap){
    if(!eligible(r,heap,true))return;
    {
        traffic37::Access access;
        if(!access.s || !locateBatch(access.s,true)){
            perf::add(perf::counters.batchRejSlot);
            return;
        }
    }
    auto local=scratch();
    if(!local)return;
    Guard guard(*local);
    auto& input=local->data;
    if(!input.gather(r,heap)){
        perf::add(perf::counters.batchRejGather);
        return;
    }
    traffic37::Access access;
    auto s=access.s;
    if(!s || input.epoch!=routeEpoch())return;
    auto target=locateBatch(s,true);
    if(!target){perf::add(perf::counters.batchRejSlot);return;}
    auto& b=*target;
    memcpy(b.road,input.roads,input.count*sizeof(Road39));
    memcpy(b.star,input.stars,input.used*sizeof(Star39));
    b.h.aux=input.depth;b.h.reserved=1000u|retail::mxcsrFtzBit(_mm_getcsr());
    s->post(b.h,input.epoch,pendingIndex,input.count,input.used);
    perf::add(perf::counters.batchOffers);
}
static bool ready(traffic37::Session* s,Batch39& b,Heap* heap){
    return s->status(b.h)==2 && b.h.epoch==routeEpoch() && b.h.key==pendingIndex &&
           b.h.aux==unsigned(heap->end-heap->begin) &&
           b.h.reserved==(1000u|retail::mxcsrFtzBit(_mm_getcsr()));
}
static unsigned take(Byte* r,Heap* heap){
    if(!eligible(r,heap,false))return 0;
    {
        traffic37::Access access;
        auto b=access.s?locateBatch(access.s,false):nullptr;
        if(!b || !ready(access.s,*b,heap))return 0;
    }
    auto local=scratch();
    if(!local)return 0;
    Guard guard(*local);
    auto& input=local->data;
    if(!input.gather(r,heap)){perf::add(perf::counters.batchRejStale);return 0;}
    traffic37::Access access;
    auto s=access.s;
    if(!s || !eligible(r,heap,false))return 0;
    auto result=locateBatch(s,false);
    if(!result)return 0;
    auto& b=*result;
    if(!ready(s,b,heap) || input.epoch!=b.h.epoch || input.depth!=b.h.aux ||
       b.h.count!=input.count || b.h.tag!=input.used ||
       memcmp(b.road,input.roads,input.count*sizeof(Road39)) ||
       memcmp(b.star,input.stars,input.used*sizeof(Star39))){
        perf::add(perf::counters.batchRejStale);
        return 0;
    }
    // Validate the entire pointer permutation before touching either array.
    // Never require EA to grow its queue during an imported batch.
    Network net(r);
    if(!net.load(0,0) || !b.used || b.used>1000 || b.depth>input.count*2 ||
       b.depth>unsigned(heap->limit-heap->begin))return 0;
    auto queue=local->queue;
    memset(queue,0,b.depth*sizeof(Node*));
    for(unsigned i=0;i<input.count*2;i++){
        auto& out=b.out[i];
        unsigned id=input.roads[i/2].id;
        if(!net.side[i&1].has(id,16) || !std::isfinite(out.key) ||
           !std::isfinite(out.g) || !std::isfinite(out.rhs))return 0;
        if(out.rank==-1)continue;
        if(unsigned(out.rank)>=b.depth || queue[out.rank])return 0;
        queue[out.rank]=net.node(id,i&1);
        local->keys[out.rank]=out.key;
    }
    for(unsigned k=0;k<b.depth;k++)
        if(!queue[k] || (k && local->keys[(k-1)/2]>local->keys[k]))return 0;
    if(input.epoch!=routeEpoch() || !inSdkCity())return 0;
    for(unsigned i=0;i<input.count*2;i++){
        auto v=net.node(input.roads[i/2].id,i&1);
        if(memcmp(v,&b.out[i],sizeof(Node)))memcpy(v,&b.out[i],sizeof(Node));
    }
    memcpy(heap->begin,queue,b.depth*sizeof(Node*));
    heap->end=heap->begin+b.depth;
    InterlockedExchange(&b.h.state,4); // accepted, distinct from discarded
    perf::add(perf::counters.batchTakes);
    return b.used;
}
}
