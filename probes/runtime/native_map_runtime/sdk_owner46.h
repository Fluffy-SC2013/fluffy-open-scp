#pragma once
// Existing propagation entry. The simulation owner has finished capacity
// changes and will not touch these arrays again until this turn returns.
// Only the numeric staging copy is writable by Rust. No callback during IPC.
namespace owner46 {
using traffic37::Session;
using traffic37::U;
constexpr U slot=14,magic=0x46000000;
// 638300 returns the manager. 6C79B0 uses the signed lower_bound at
// 9072C0 on mgr+24h. Only these exact read-only implementations allow
// a bulk read. No set node or permission survives the call.
static bool retailSet;
static bool setLayout(const Byte* base){
    auto digest=[&](U begin,U end){
        U h=2166136261u;
        for(U i=begin;i<end;++i)h=(h^base[i])*16777619u;
        return h;
    };
    return digest(0x238300,0x238306)==0x957f621fu &&
           digest(0x2c79b0,0x2c79d5)==0xd10f3d30u &&
           digest(0x5072c0,0x507306)==0xc44ba6c5u;
}
static bool permissions(const Byte* mgr,const U* heads,U n,U m,U* out){
    // The root is [this+0Ch], smaller keys at +4, larger at +0.
    // Visit only subtrees intersecting [0,m). Bound depth and reject
    // cycles / misplaced nodes before publishing any of this turn.
    struct Branch {U ptr;int lo,hi;};
    Branch stack[64];
    U depth=0,visited=0;
    Branch branch{word(mgr+0x30),INT_MIN,INT_MAX};
    memset(out,0,m*sizeof(U));
    for(;;){
        if(!branch.ptr){
            if(!depth)return true;
            branch=stack[--depth];
        }
        if((branch.ptr&3) || branch.ptr<65536 || branch.ptr>UINT_MAX-19 ||
           branch.ptr==U(mgr+0x28) || ++visited>m+128)return false;
        auto p=reinterpret_cast<const Byte*>(branch.ptr);
        int key=int(word(p+16));
        if(key<branch.lo || key>branch.hi)return false;
        if(U(key)<m)out[key]=U(heads[key]/2<n);
        U larger=key<int(m)-1?word(p):0;
        U smaller=key>0?word(p+4):0;
        if(larger){
            if(depth==_countof(stack))return false;
            stack[depth++]={larger,key+1,branch.hi};
        }
        branch.ptr=smaller;
        if(smaller)branch.hi=key-1;
    }
}
#ifdef OPENSCP_INDEPENDENT_OWNER
static thread_local bool legacyReplay;
#endif
// Root removal never needs an upward pass. Keep the binary layout and
// strict comparisons of city::sift, including left priority on a tie.
static __forceinline void popRoot(Heap* heap,Node* root){
    // Indexed child selection wins for a hot pointer array, but serializes
    // cache misses on a large heap. Dispatch on the current working set,
    // not the city size. See --traffic-heap for the crossover sweep.
    constexpr U pointerBudget=32*1024;
    if(U(heap->end-heap->begin)>pointerBudget/sizeof(Node*)){
        eraseAt(heap,root,0);
        return;
    }
    auto rows=heap->begin;
    Node* tail=*--heap->end;
    const U n=U(heap->end-rows);
    if(n){
        U pos=0;
        const float key=tail->cost;
        while(pos<n/2){
            U child=2*pos+1;
            if(child+1<n)child+=U(rows[child]->cost>rows[child+1]->cost);
            Node* next=rows[child];
            if(!(key>next->cost))break;
            rows[pos]=next;
            next->rank=int(pos);
            pos=child;
        }
        rows[pos]=tail;
        tail->rank=int(pos);
    }
    root->rank=-1;
}
// Check column extents once per run. Stop BEFORE the first unsupported pop so
// the normal path sees it unchanged, including rank and equal-key order.
static U lowerRun(Byte* r,Heap* heap,U limit){
#ifdef OPENSCP_INDEPENDENT_OWNER
    if(legacyReplay)return 0;
#endif
    if(!retailSet || !word(r) || !valid(heap) || heap->begin==heap->end)return 0;
    U fn=word(reinterpret_cast<Byte*>(word(r))+12);
    if(fn!=U(&junctionUpdate) && (!image || fn!=U(image+0x49f5e0)))return 0;
    Network net(r);
    if(!net.load(0,0))return 0;
    const U n=net.count(),m=(net.heads.end-net.heads.start)/4;
    auto stamps=range(net.graph,0x6c),penalties=range(net.graph,0x90);
    // The shared arena size bounds transfers only. A local pass uses the
    // owner's validated extents and four stack rows, even on a larger map.
    if((!trafficMode::assisted && n>traffic37::ownerRoads) || !stamps.has(n-1,4) || !penalties.has(n-1,4) ||
       !net.flags.has(n-1,2) || !net.side[0].has(n-1,16) || !net.side[1].has(n-1,16) ||
       (net.side[0].start<net.side[1].end && net.side[1].start<net.side[0].end))return 0;
    const float* times[2];
    const U* loads[2];
    for(U d=0;d<2;++d){
        auto p=reinterpret_cast<Byte*>(word(r+8+4*d));
        if(!p)return 0;
        auto travel=range(p,0),demand=range(r,0xac+16*d);
        if(!travel.has(n-1,4) || !demand.has(n-1,20))return 0;
        times[d]=reinterpret_cast<const float*>(travel.start);
        loads[d]=reinterpret_cast<const U*>(demand.start);
    }
    auto mgr=manager();
    if(!mgr)return 0;
    const U version=routeEpoch();
    const bool incremental=trafficMode::assisted;
    U used=0;
    while(used<limit && heap->begin!=heap->end && inSdkCity() && routeEpoch()==version){
        auto v=*heap->begin;
        U d=U(U(v)-net.side[0].start>=16*n),off=U(v)-net.side[d].start;
        if(off>=16*n || (off&15) || v->rank!=0)break;
        const U id=off/16;
        if(reinterpret_cast<const U*>(stamps.start)[id]&1){
            if(incremental)popRoot(heap,v);else eraseAt(heap,v,0);
            ++used;continue;
        }
        const bool lower=v->g>v->rhs;
        if(!lower && !incremental)break;
        const float key=lower?v->rhs:v->g;
        if(key>v->cost){
            if(!incremental)break;
            popRoot(heap,v);city14::enqueue(heap,nullptr,v,key);++used;continue;
        }
        const int spare=lower?3:4;
        if(heap->limit-heap->end<spare || heap->end-heap->begin>0x1000000-spare)break;
        const float updated=lower?v->rhs:FLT_MAX;
        U j=net.roads()[id].ends[d];
        if(j>=m)break;
        // A cost increase invalidates the old route before relaxing the
        // junction. Its own replacement uses the far end's g values. None
        // of those change during commitCost, which writes only rhs and heap
        // ranks. Validate both ends before committing either of them.
        Relaxed replacement{};
        if(!lower){
            const U opposite=net.roads()[id].ends[d^1];
            if(opposite>=m || opposite==j || net.oneWay(id))break;
            U links[4];
            const U size=net.exits(opposite,links);
            if(!size)break;
            const bool allow=size==1 || returnAllowed(mgr,opposite);
            Arc arcs[4];
            U len=0;
            for(U k=0;k<size;k++){
                const U i=links[k]/2,dir=links[k]&1;
                if((i==id && !allow) || !net.enabled(i))continue;
                auto src=net.node(i,dir);
                arcs[len++]={times[dir][i],reinterpret_cast<const float*>(penalties.start)[i],
                             src==v?updated:src->g};
            }
            int demand=int(loads[d][5*id]);
            if(!demand && !r[0x104] && reinterpret_cast<Byte*>(net.flags.start)[2*id]==1)
                demand=int(loads[d^1][5*id]);
            sdk_route_relax(arcs,len,times[d][id],updated,demand,&replacement);
        }
        U edge=reinterpret_cast<const U*>(net.heads.start)[j];
        const U first=edge/2;
        Approach rows[4];
        Node* targets[4];
        U count=0;
        for(U k=0;k<4 && edge/2<n;++k){
            U i=edge/2,dir=edge&1,in=dir^1;
            if(net.enabled(i)){
                auto target=net.node(i,in);
                auto source=net.node(i,dir);
                if(net.oneWay(i) || target==v || (target->rank>=0 &&
                   (U(target->rank)>=U(heap->end-heap->begin) || heap->begin[target->rank]!=target)))return used;
                for(U a=0;a<count;++a)if(targets[a]==target || targets[a]==source)return used;
                int demand=int(loads[in][5*i]);
                if(!demand && !r[0x104] && reinterpret_cast<Byte*>(net.flags.start)[2*i]==1)
                    demand=int(loads[dir][5*i]);
                targets[count]=target;
                rows[count++]={{times[dir][i],reinterpret_cast<const float*>(penalties.start)[i],
                                source==v?updated:source->g},times[in][i],target->g,demand};
            }
            edge=net.roads()[i].links[dir];
            if(edge/2==first)break;
        }
        Relaxed out[4];
        if(count<2 || !sdk_junction(rows,count,returnAllowed(mgr,j),out))break;
        if(incremental)popRoot(heap,v);else eraseAt(heap,v,0);
        v->g=updated;
        for(U k=0;k<count;++k)commitCost(heap,targets[k],out[k]);
        if(!lower)commitCost(heap,v,replacement);
        ++used;
    }
    return used;
}
static load42::Tick waitLimitTicks(){
    static const load42::Tick limit=[](){
        LARGE_INTEGER f={};
        QueryPerformanceFrequency(&f);
        const unsigned ms=sdk_va::envRange("OPENSCP_OWNER46_TIMEOUT_MS",8u,2u,50u);
        return (load42::Tick(f.QuadPart)*ms)/1000u;
    }();
    return limit;
}
static bool stage(Session& s,Network& net,Heap* heap,U n,U m,U depth,U version,U quota){
    auto r=net.route;
    auto live=range(net.graph,0x6c),penalty=range(net.graph,0x90);
    if(!live.has(n-1,4) || !penalty.has(n-1,4) || !net.flags.has(n-1,2) ||
       !net.side[0].has(n-1,16) || !net.side[1].has(n-1,16) ||
       (net.side[0].start<net.side[1].end && net.side[1].start<net.side[0].end))return false;
    Range travel[2],demand[2];
    for(U d=0;d<2;d++){
        auto ptr=reinterpret_cast<Byte*>(word(r+8+d*4));
        if(!ptr)return false;
        travel[d]=range(ptr,0);demand[d]=range(r,0xac+16*d);
        if(!travel[d].has(n-1,4) || !demand[d].has(n-1,20))return false;
    }
    auto mgr=manager();
    if(!mgr)return false;
    auto data=s.memory->arena;
    U *roads=data+4,*heads=roads+4*n,*reverse=heads+m,*policy=reverse+m;
    U *cost=policy+n,*times=cost+n,*loads=times+2*n,*nodes=loads+2*n,*order=nodes+8*n;
    const auto current=reinterpret_cast<const U*>(net.heads.start);
    const auto flags=reinterpret_cast<const unsigned short*>(net.flags.start);
    const U dir=word(r+0x100);
    // Many segments share the same type. Evaluate their route-specific
    // eligibility once per type for this turn, including stamp invalidation.
    const U typeCount=(std::min)((net.types.end-net.types.start)/24,(net.stamps.end-net.stamps.start)/4);
    Byte allowed[1024];
    const bool compact=typeCount<=_countof(allowed);
    if(compact){
        for(U t=0;t<typeCount;t++){
            U kind=reinterpret_cast<const U*>(net.types.start)[6*t];
            allowed[t]=Byte(!(reinterpret_cast<const U*>(net.stamps.start)[t]&1) &&
                kind<256 && (word(r+0x38+4*(kind>>5))&(1u<<(kind&31))));
        }
    }
    // Never trust an epoch alone. Capture topology changes even for a
    // same-sized road replacement. No EA reserved fields cross the ABI.
    bool changed=s.ownerN!=n || s.ownerM!=m || s.ownerEpoch!=version ||
        memcmp(heads,current,m*4)!=0;
    s.ownerN=0; // An interrupted capture invalidates the next cache hit.
    const auto* roadArr=net.roads();
    const auto* liveArr=reinterpret_cast<const U*>(live.start);
    const auto* d0=reinterpret_cast<const U*>(demand[0].start);
    const auto* d1=reinterpret_cast<const U*>(demand[1].start);
    const bool shareAllowed=!r[0x104];
    const U oneWayBits=8u|(dir<<4);
    for(U i=0;i<n;i++){
        const auto& road=roadArr[i];
        U* row=roads+4*i;
        if(((row[0]^road.ends[0])|(row[1]^road.ends[1])|
            (row[2]^road.links[0])|(row[3]^road.links[1]))!=0){
            row[0]=road.ends[0];row[1]=road.ends[1];
            row[2]=road.links[0];row[3]=road.links[1];
            changed=true;
        }
        bool removed=(liveArr[i]&1)!=0;
        // Deleted roots are discarded on pop. Until the ring is detached,
        // the type mask independently controls incoming relaxations.
        U accept=compact?U(road.index<typeCount && allowed[road.index]):U(net.enabled(i));
        U bits=(removed?4u:0u)|accept;
        const unsigned short fl=flags[i];
        if((fl&255)==1 && shareAllowed)bits|=2;
        if((fl>>8) && (bits&1)){
            if(dir>1)return false;
            bits|=oneWayBits;
        }
        policy[i]=bits;
        loads[i]=d0[5*i];
        loads[n+i]=d1[5*i];
    }
    if(changed){
        memcpy(heads,current,m*4);
        if(!++s.ownerGeneration)++s.ownerGeneration;
    }
    // The permission set can change independently of the road epoch, even
    // between two pools or between a rotation and an immediate request.
    if(retailSet){
        if(!permissions(static_cast<const Byte*>(mgr),current,n,m,reverse))return false;
    }else{
        for(U j=0;j<m;j++)reverse[j]=current[j]/2<n && returnAllowed(mgr,j);
    }
    if(version!=routeEpoch() || !inSdkCity() || word(r+4)!=U(net.graph))return false;
    s.ownerN=n;s.ownerM=m;s.ownerEpoch=version;
    memcpy(cost,reinterpret_cast<void*>(penalty.start),4*n);
    for(U d=0;d<2;d++){
        memcpy(times+d*n,reinterpret_cast<void*>(travel[d].start),4*n);
        memcpy(nodes+d*4*n,net.node(0,d),16*n);
    }
    for(U k=0;k<depth;k++){
        auto v=heap->begin[k];
        U d=U(U(v)-net.side[0].start>=16*n),off=U(v)-net.side[d].start;
        if(off>=16*n || (off&15) || v->rank!=int(k))return false;
        order[k]=2*(off/16)+d;
    }
    data[0]=s.ownerGeneration;data[1]=quota;data[2]=data[3]=0;
    return true;
}
static bool commit(Session& s,Network& net,Heap* heap,U n,U m,U depth,U version,U budget){
    auto data=s.memory->arena;
    U used=data[2],left=data[3];
    if(!used || used>budget || (used<budget && left) || left>2*n ||
       !inSdkCity() || version!=routeEpoch() || word(net.route+4)!=U(net.graph) ||
       !valid(heap) || U(heap->end-heap->begin)!=depth || left>U(heap->limit-heap->begin))return false;
    auto nodes=reinterpret_cast<const Node*>(data+4+10*n+2*m);
    auto order=data+4+18*n+2*m;
    for(U i=0;i<2;i++){
        auto side=range(net.route,0xcc+i*16);
        if(side.start!=net.side[i].start || !side.has(n-1,16))return false;
    }
    auto at=[&](U id)->const Node&{return nodes[id/2+n*(id&1)];};
    // Validate the permutation and heap before making any game write.
    for(U k=0;k<left;k++){
        U id=order[k];
        if(id>=2*n || at(id).rank!=int(k) || !std::isfinite(at(id).cost) ||
           (k && at(order[(k-1)/2]).cost>at(id).cost))return false;
    }
    const auto* payload=reinterpret_cast<const U*>(&s.memory->batches[slot])+8;
    const U dirtyCap=sizeof(traffic37::Batch39)/sizeof(U)-9u;
    const U dirtyCount=payload[0];
    // Every successful pop changes at least its rank. A zero count is
    // never permission to publish the new heap without its node state.
    if(dirtyCount && dirtyCount<=dirtyCap){
        for(U k=0;k<dirtyCount;++k)if(payload[1+k]>=2*n)return false;
        Node* dst0=net.node(0,0);
        Node* dst1=net.node(0,1);
        for(U k=0;k<dirtyCount;++k){
            const U idx=payload[1+k];
            if(idx<n)dst0[idx]=nodes[idx];
            else dst1[idx-n]=nodes[idx];
        }
    }else{
        for(U d=0;d<2;d++)memcpy(net.node(0,d),nodes+d*n,16*n);
    }
    for(U k=0;k<left;k++)heap->begin[k]=net.node(order[k]/2,order[k]&1);
    heap->end=heap->begin+left;
    return true;
}
// Cooldown applies only to timed-out turns; a completed turn that succeeds
// must clear ownerRetry rather than blacking out subsequent x64 handoffs.
static DWORD retryAfter(load42::Tick elapsed,load42::Tick limit,DWORD now){
    return elapsed>=limit?now+32u:0u;
}
static bool turn(Byte* r,Heap* heap,int budget,traffic37::settlement::Debit& debit,U* usedOut=nullptr){
    const int maxBudget=retailSet?4000:1000;
    if(!ReadAcquire(&traffic37::enabled) || budget<=0 || budget>maxBudget || !valid(heap) || heap->begin==heap->end ||
       !retail::supportedMxcsr(_mm_getcsr()) || !word(r))return false;
    U fn=word(reinterpret_cast<Byte*>(word(r))+12);
    if(fn!=U(&junctionUpdate) && (!image || fn!=U(image+0x49f5e0)))return false;
    Network net(r);
    if(!net.load(0,0))return false;
    const U n=net.count(),m=(net.heads.end-net.heads.start)/4;
    const U depth=U(heap->end-heap->begin),version=routeEpoch();
    if(!n || n>traffic37::ownerRoads || !m || m>traffic37::ownerHeads || depth>2*n)return false;
    traffic37::Access access;
    if(!access.s)return false;
    auto& s=*access.s;
    auto& h=s.memory->batches[slot].h;
    if(s.status(h)==1 || (s.ownerRetry && int(GetTickCount()-s.ownerRetry)<0))return false;
    auto begin=load42::now();
    bool ok=stage(s,net,heap,n,m,depth,version,U(budget));
    debit.capture+=load42::now()-begin;
    if(!ok)return false;
    // Legacy workers only update the arena. Invalidate the optional
    // sparse list before every handoff, including a reused mailbox.
    s.memory->batches[slot].road[0].id=UINT_MAX;
    h.aux=depth;h.reserved=magic|retail::mxcsrFtzBit(_mm_getcsr());
    s.post(h,version,pendingIndex,n,m);
    // A timed-out transaction stays owned by the worker. Never reuse
    // its arena until its terminal state is published. A late event is
    // only a hint. Recheck the slot even when a previous turn timed out.
    const auto limit=waitLimitTicks();
    auto start=load42::now();
    // Most turns complete in ~80-250 us. Spin briefly in user space before paying
    // a kernel event wait, matching motion48::submit and avoiding 1 ms timer lag.
    for(U spins=0;spins<2048 && ReadAcquire(&h.state)==1;++spins){
        if((spins&63)==63 && load42::now()-start>=limit){
            debit.timedOut=true;
            debit.wait+=load42::now()-start;
            s.ownerRetry=retryAfter(limit,limit,GetTickCount());return false;
        }
        YieldProcessor();
    }
    while(ReadAcquire(&h.state)==1){
        WaitForSingleObject(s.done.value,1);
        if(ReadAcquire(&h.state)!=1)break;
        if(load42::now()-start>=limit){
            debit.timedOut=true;
            debit.wait+=load42::now()-start;
            s.ownerRetry=retryAfter(limit,limit,GetTickCount());return false;
        }
    }
    auto ready=load42::now();
    const auto waited=ready-start;
    debit.wait+=waited;
    if(ReadAcquire(&h.state)!=2){
        s.ownerRetry=retryAfter(waited,limit,GetTickCount());
        return false;
    }
    const U used=s.memory->arena[2];
    ok=commit(s,net,heap,n,m,depth,version,U(budget));
    debit.commit+=load42::now()-ready;
    if(!ok){
        s.ownerRetry=retryAfter(waited,limit,GetTickCount());
        return false;
    }
    s.ownerRetry=0;
    if(usedOut)*usedOut=used;
    InterlockedExchange(&h.state,4);
    return true;
}
}
