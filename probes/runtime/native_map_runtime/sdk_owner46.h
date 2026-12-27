#pragma once
// Existing propagation entry. The simulation owner has finished capacity
// changes and will not touch these arrays again until this turn returns.
// Only the numeric staging copy is writable by Rust. No callback during IPC.
namespace owner46 {
using traffic37::Session;
using traffic37::U;
constexpr U slot=14,magic=0x46000000;
#ifdef OPENSCP_INDEPENDENT_OWNER
static thread_local bool legacyReplay;
#endif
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
    for(U i=0;i<n;i++){
        const auto& road=net.roads()[i];
        U* row=roads+4*i;
        if(row[0]!=road.ends[0] || row[1]!=road.ends[1] ||
           row[2]!=road.links[0] || row[3]!=road.links[1]){
            memcpy(row,road.ends,8);memcpy(row+2,road.links,8);changed=true;
        }
        bool removed=(reinterpret_cast<const U*>(live.start)[i]&1)!=0;
        // Deleted roots are discarded on pop. Until the ring is detached,
        // the type mask independently controls incoming relaxations.
        U accept=compact?U(road.index<typeCount && allowed[road.index]):U(net.enabled(i));
        U bits=(removed?4u:0u)|accept;
        if((flags[i]&255)==1 && !r[0x104])bits|=2;
        if(flags[i]>>8 && (bits&1)){
            if(dir>1)return false;
            bits|=8|(dir<<4);
        }
        policy[i]=bits;
        loads[i]=reinterpret_cast<const U*>(demand[0].start)[5*i];
        loads[n+i]=reinterpret_cast<const U*>(demand[1].start)[5*i];
    }
    if(changed){
        memcpy(heads,current,m*4);
        if(!++s.ownerGeneration)++s.ownerGeneration;
    }
    // EA 0x2c79b0 is a read-only set lookup keyed by (mgr, j) and is independent
    // of the active route pool. Refresh once per scoped PoolScope pass or whenever
    // topology, manager, head count or routeEpoch changes; direct calls outside a
    // PoolScope observe routes18::reversePass == 0 and always recompute.
    const bool refreshReverse=changed || !routes18::reversePass || s.ownerReverseMgr!=mgr ||
        s.ownerReverseCount!=m || s.ownerReverseEpoch!=version ||
        s.ownerReversePass!=routes18::reversePass;
    if(refreshReverse){
        for(U j=0;j<m;j++)reverse[j]=current[j]/2<n && returnAllowed(mgr,j);
        s.ownerReverseMgr=mgr;s.ownerReverseCount=m;
        s.ownerReverseEpoch=version;s.ownerReversePass=routes18::reversePass;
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
    for(U d=0;d<2;d++)memcpy(net.node(0,d),nodes+d*n,16*n);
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
    if(!ReadAcquire(&traffic37::enabled) || budget<=0 || budget>1000 || !valid(heap) || heap->begin==heap->end ||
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
    h.aux=depth;h.reserved=magic|retail::mxcsrFtzBit(_mm_getcsr());
    s.post(h,version,pendingIndex,n,m);
    // A timed-out transaction stays owned by the worker. Never reuse
    // its arena until its terminal state is published. A late event is
    // only a hint. Recheck the slot even when a previous turn timed out.
    const auto limit=waitLimitTicks();
    auto start=load42::now();
    // Most turns complete in ~80 us. Spin briefly in user space before paying
    // a kernel event wait, matching motion48::submit.
    for(U spins=0;spins<512 && ReadAcquire(&h.state)==1;++spins){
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
