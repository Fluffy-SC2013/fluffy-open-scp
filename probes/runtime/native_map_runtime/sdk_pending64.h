// Included in routes18. Four numeric candidates per pool, with no
// cross-call node addresses. Rebuild the inputs after the native query.
static thread_local unsigned pendingIndex=UINT_MAX;
enum class Request { Immediate, Rotation, Full };
static thread_local Request request=Request::Immediate;
struct PoolIndex {
    unsigned prior=pendingIndex;
    Request previous=request;
    explicit PoolIndex(unsigned index,Request kind=Request::Full){
        pendingIndex=index;request=kind;
    }
    ~PoolIndex(){pendingIndex=prior;request=previous;}
};
// 83B690 is the normal rotation return. Immediate readers cannot wait for
// another pass. Give small queues a bounded local start, never a smaller
// propagation quota. Set OPENSCP_LOCAL_START=0 to route shallow queues to x64.
static int localStartOverride=-1; // test hook: -1=env/default, 0=off, 1=on
static bool localStartEnabled(){
    if(localStartOverride>=0)return localStartOverride!=0;
    static int cached=-1;
    if(cached<0){
        char buf[16]={};
        DWORD n=GetEnvironmentVariableA("OPENSCP_LOCAL_START",buf,sizeof(buf));
        cached=(n>0 && n<sizeof(buf) && buf[0]=='0')?0:1;
    }
    return cached!=0;
}
static unsigned localStart(Request kind,unsigned depth,int budget,unsigned roads=0){
    if(!depth || budget<=0 || !localStartEnabled())return 0;
    // Staging a turn reads every road, even if the heap drains in one pop.
    // Allow one more eight-pop stripe per 4096 roads, bounded to avoid
    // delaying a growing wave. Full and immediate requests keep their quota.
    if(trafficMode::assisted && roads){
        // At one directed link per allowed pop a full transfer already scans
        // more records than this turn can extract. Work on the live heap
        // instead. This also covers deep queues and rising costs.
        if(roads>traffic37::ownerRoads || 2*roads>=unsigned(budget))return unsigned(budget);
        const unsigned stripes=(std::min)(8u,1u+roads/4096u);
        const unsigned limit=(std::min)(unsigned(budget),8u*stripes);
        return depth<=limit?limit:0;
    }
    if(budget!=1000 || kind==Request::Full)return 0;
    const unsigned limit=kind==Request::Immediate?16u:8u;
    return depth<=limit?limit:0;
}
#ifdef OPENSCP_INDEPENDENT_OWNER
struct PendingScope;
static thread_local PendingScope* pendingScope;
struct PendingScope {
    PendingScope* prior=pendingScope;
    bool allow=true;
    PendingScope(){pendingScope=this;}
    ~PendingScope(){pendingScope=prior;}
};
static bool consumePending(unsigned j,const Approach* rows,unsigned used,bool reverse,Relaxed* out){
    if(!pendingScope || !pendingScope->allow || pendingIndex==UINT_MAX ||
       !ReadAcquire(&traffic37::enabled))return false;
    const unsigned mx=_mm_getcsr();
    if(!retail::supportedMxcsr(mx)){
        return false;
    }
    const unsigned ftz=retail::mxcsrFtzBit(mx);
    traffic37::Access access;
    auto s=access.s;
    if(!s)return false;
    for(unsigned k=0;k<4;++k){
        auto& q=s->memory->pending[(pendingIndex%32)+32*k];
        auto& h=q.h;
        if(s->status(h)!=2 || h.tag!=pendingIndex || h.epoch!=routeEpoch() ||
           h.key!=j || h.count!=used || h.reserved!=ftz ||
           memcmp(rows,q.values,used*sizeof(Approach)))continue;
        memcpy(out,q.result[reverse?1:0],used*sizeof(Relaxed));
        InterlockedExchange(&h.state,4); // accepted, distinct from discarded
        return true;
    }
    return false;
}
struct Candidate {unsigned junction,used; Approach rows[4];};
static void prepareCandidate(Network& net,Heap* heap,unsigned rank,Candidate& job){
    Node* v=heap->begin[rank];
    for(unsigned d=0;d<2;++d){
        auto range=net.side[d];
        unsigned offset=unsigned(v)-range.start;
        if(offset>=range.end-range.start || offset%16)continue;
        unsigned id=offset/16;
        auto live=road_edit::range(net.graph,0x6c);
        if(!net.segments.has(id,28) || !live.has(id,4) ||
           (reinterpret_cast<unsigned*>(live.start)[id]&1) || v->rank!=int(rank) ||
           (v->g>v->rhs?v->rhs:v->g)>v->cost)return;
        unsigned j=net.roads()[id].ends[d],edges[4];
        auto n=net.exits(j,edges);
        if(n<2 || n>4)return;
        auto rows=job.rows;
        Node* nodes[4]={};
        unsigned used=gatherRows(net,heap,edges,n,rows,nodes);
        if(used<2)return;
        for(unsigned i=0;i<used;++i)
            if(nodes[i]==net.node(id,d^1))rows[i].arc.downstream=v->g>v->rhs?v->rhs:FLT_MAX;
        job.junction=j;job.used=used;
        return;
    }
}
static void offerPending(Byte* r,Heap* heap){
    if(pendingIndex==UINT_MAX || !valid(heap) || heap->begin==heap->end)return;
    const unsigned mx=_mm_getcsr();
    if(!retail::supportedMxcsr(mx)){
        return;
    }
    const unsigned ftz=retail::mxcsrFtzBit(mx);
    Network net(r);
    if(!net.load(0,0) || !net.side[1].validFor(16))return;
    Candidate jobs[4]={};
    unsigned n=(std::min)(unsigned(heap->end-heap->begin),4u);
    for(unsigned i=0;i<n;++i)prepareCandidate(net,heap,i,jobs[i]);
    traffic37::Access access;
    auto s=access.s;
    if(!s)return;
    bool queued=false;
    for(unsigned i=0;i<n;++i){
        auto& job=jobs[i];
        if(!job.used)continue;
        auto& q=s->memory->pending[(pendingIndex%32)+32*i];
        if(s->status(q.h)==1)continue;
        memcpy(q.values,job.rows,job.used*sizeof(Approach));
        q.h.reserved=ftz;
        s->post(q.h,routeEpoch(),job.junction,job.used,pendingIndex,false);
        queued=true;
    }
    if(queued && !SetEvent(s->wake.value))s->failed=true;
}
#endif
