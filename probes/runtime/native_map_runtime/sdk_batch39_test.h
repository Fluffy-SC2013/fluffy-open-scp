#pragma once
// Standalone 32-bit owner and the packaged 64-bit worker, no game access.
static void __fastcall unchangedCapacity(Byte*,void*,Byte*){}
#include "sdk_route_study_test.h"
static unsigned turnManager[16],turnNode[5];
static void* permissionOwner(){return turnManager;}
static bool __fastcall permissionAt(void* obj,void*,unsigned j){
    assert(obj==turnManager);
    return j==turnNode[4];
}
static void checkPermissions(){
    using routes18::owner46::permissions;
    unsigned mgr[16]={},heads[]={0,2,4,UINT_MAX,6,8},out[6]={};
    auto readSet=[&](){return permissions(reinterpret_cast<const Byte*>(mgr),heads,5,6,out);};
    unsigned empty[6]={};
    assert(readSet() && !memcmp(out,empty,sizeof(out)));
    // [larger,smaller,parent,colour,key]. Include an inactive head,
    // a negative ID and an ID past the end of the graph.
    unsigned nodes[5][5]={};
    mgr[12]=unsigned(nodes[0]);
    nodes[0][4]=3;nodes[0][0]=unsigned(nodes[1]);nodes[0][1]=unsigned(nodes[2]);
    nodes[1][4]=9;nodes[1][1]=unsigned(nodes[3]);nodes[3][4]=5;
    nodes[2][4]=UINT_MAX;nodes[2][0]=unsigned(nodes[4]);nodes[4][4]=1;
    unsigned expected[]={0,1,0,0,0,1};
    assert(readSet() && !memcmp(out,expected,sizeof(out)));
    nodes[4][4]=2;expected[1]=0;expected[2]=1;
    assert(readSet() && !memcmp(out,expected,sizeof(out)));
    nodes[4][1]=unsigned(nodes[0]);
    assert(!readSet());
    nodes[4][1]=unsigned(reinterpret_cast<Byte*>(mgr)+0x28);
    assert(!readSet());
}
template<unsigned width,bool study=false> static void grid39(Session& session,unsigned seeds=0,unsigned shift=0,bool classified=false){
    using namespace replay64;
    namespace remote=routes18::batch39;
    constexpr unsigned N=width*width,M=2*width*(width-1);
    struct Grid {
        Byte route[0x120]={},graph[0x140]={},lists[2][20*M]={},types[24]={};
        unsigned table[4]={0,0,0,unsigned(&routes18::junctionUpdate)},stamp=0,live[M]={};
        unsigned short flags[M]={};
        float penalties[M]={},travel[2][M]={};
        Node nodes[2][M]={};
        Node* queue[2*M+16]={};
        Road roads[M]={};
        unsigned heads[N];
    };
    auto storage46=std::make_unique<Grid>();
    auto& route=storage46->route;
    auto& graph=storage46->graph;
    auto& lists=storage46->lists;
    auto& types=storage46->types;
    auto& table=storage46->table;
    auto& stamp=storage46->stamp;
    auto& live=storage46->live;
    auto& flags=storage46->flags;
    auto& penalties=storage46->penalties;
    auto& travel=storage46->travel;
    auto& nodes=storage46->nodes;
    auto& queue=storage46->queue;
    auto& roads=storage46->roads;
    auto& heads=storage46->heads;
    unsigned count=0;
    std::vector<Words> fan(N);
    auto connect=[&](unsigned a,unsigned b){
        auto& road=roads[count];
        road.ends[0]=a;road.ends[1]=b;
        fan[a].push_back(count*2);fan[b].push_back(count*2+1);
        ++count;
    };
    for(unsigned i=0;i<N;i++){
        if(i%width+1<width)connect(i,i+1);
        if(i+width<N)connect(i,i+width);
    }
    for(unsigned i=0;i<N;i++){
        auto& f=fan[i];heads[i]=f[0];
        for(unsigned j=0;j<f.size();j++)roads[f[j]/2].links[f[j]&1]=f[(j+1)%f.size()];
    }
    assert(count==M);
    auto heap=reinterpret_cast<Heap*>(route+0x58);
    *heap={queue,queue,queue+_countof(queue)};
    put(route,unsigned(table));put(route+4,unsigned(graph));put(route+0x38,1u);
    setRange(graph,0x7c,roads,sizeof(roads));setRange(graph,0x90,penalties,sizeof(penalties));
    setRange(graph,0x6c,live,sizeof(live));setRange(graph,0xc0,&stamp,4);
    setRange(graph,0xd0,types,24);setRange(graph,0x130,heads,sizeof(heads));
    setRange(route,0xec,flags,sizeof(flags));
    road_edit::Range cost[2];
    for(unsigned d=0;d<2;d++){
        setRange(route,0xac+d*16,lists[d],20*M);
        setRange(route,0xcc+d*16,nodes[d],16*M);
        setRange(reinterpret_cast<Byte*>(&cost[d]),0,travel[d],4*M);
        put(route+8+4*d,unsigned(&cost[d]));
        for(auto& v:nodes[d])v={0,-1,FLT_MAX,FLT_MAX};
    }
    InterlockedExchangePointer(&sdkTerrain,state);
    InterlockedIncrement(&meshEpoch);
    routes18::manager=verify18::owner;loadtest::mock(routes18::returnAllowed,allowed);
    for(unsigned i=0;i<M;i++){
        penalties[i]=float(i%3)*0.25f;
        for(unsigned d=0;d<2;d++)travel[d][i]=float(1+(i*13+d*7)%21);
    }
    if constexpr(study){
        study41::trial(session,width,seeds,shift,route,heap,roads,lists[0],nodes,travel[0]);
        return;
    }
    routes18::PoolIndex pool(19);
    auto& b=session.memory->batches[3];
    auto offer=[&](){
        remote::offer(route,heap);
        assert(ReadAcquire(&b.h.state)!=0);
        until([&]{return ReadAcquire(&b.h.state)!=1;});
        assert(ReadAcquire(&b.h.state)==2 && b.used && b.used<=1000);
    };
    // Exercise four-way junctions, nonempty queues, lower and raise waves.
    unsigned total=0;
    Byte traffic[0x220]={};
    Byte* page=route;
    unsigned vt[48]={};
    vt[0xa4/4]=unsigned(&unchangedCapacity);
    table[2]=unsigned(&routes18::frontier);
    put(traffic,unsigned(vt));
    put(traffic+0x1f8,route);put(traffic+0x1fc,route);
    put(traffic+0x200,unsigned(route)+4*0x108);
    put(traffic+0x204,&page);put(traffic+0x208,route+0x108);
    put(traffic+0x20c,route);put(traffic+0x214,&page);
    if(!routes18::owner46::legacyReplay){
        // First-turn parity, including wide heaps, policy changes and a
        // graph edit without a generation bump. Time the entire RPC.
        using namespace routes18;
        assert(!owner46::retryAfter(199,200,10) && owner46::retryAfter(200,200,10)==42);
        auto priorPools=activePools;
        {
            PoolScope outer;
            assert(activePools==&outer);
            {PoolScope inner;assert(activePools==&inner);}
            assert(activePools==&outer);
        }
        assert(activePools==priorPools);
        // Verify OPENSCP_LOCAL_START=0 override routes shallow queues directly to x64.
        localStartOverride=0;
        assert(localStart(Request::Rotation,4,1000)==0 && localStart(Request::Immediate,8,1000)==0);
        localStartOverride=-1;
        LARGE_INTEGER hz={};QueryPerformanceFrequency(&hz);
        std::vector<LONGLONG> native,direct,localTimes;
        auto& ledger=session.memory->ledger;
        auto& state46=session.memory->batches[owner46::slot].h.state;
        auto previousManager=routes18::manager;
        auto previousAllowed=routes18::returnAllowed;
        bool previousLayout=owner46::retailSet;
        turnManager[12]=unsigned(turnNode);
        routes18::manager=permissionOwner;
        loadtest::mock(routes18::returnAllowed,permissionAt);
        owner46::retailSet=true;
        for(unsigned t=0;t<32;t++){
            // Same manager, dimensions, topology and revision, different
            // membership between immediate and scheduled turns.
            turnNode[4]=t&1;
            // Each case is a separate city state. Respect the busy-worker
            // cooldown between fixtures without charging it to the next turn.
            while(session.ownerRetry && int(GetTickCount()-session.ownerRetry)<0)Sleep(1);
            const unsigned savedMx=_mm_getcsr();
            _mm_setcsr(t&1?0x9f80u:0x1f80u);
            if(t==15)heads[1]=roads[heads[1]/2].links[heads[1]&1];
            if(t==16){flags[7]=256;put(route+0x100,1u);}
            if(t==18)flags[13]=1;
            if(t==20)live[5]=1;
            if(t==22)live[5]=0;
            if(t==24)InterlockedIncrement(&meshEpoch);
            if(t==26){travel[0][7]+=4;penalties[4]=3.25f;}
            if(t==28)put(route+0x100,0u);
            if(t==30)put(route+0x100,1u);
            heap->end=heap->begin;
            for(auto& side:nodes)for(auto& v:side)v={0,-1,FLT_MAX,FLT_MAX};
            memset(lists,0,sizeof(lists));
            unsigned seedCount=t==14?(std::min)(M,1300u):1u+t%5;
            for(unsigned k=0;k<seedCount;k++){
                unsigned id=t==14?k:(k*47+t*13)%M;
                put(lists[0]+20*id,13u+k%5);
                assert(solve(route,roads[id].ends[1],id,0));
            }
            if(t==27){nodes[0][4].g=-1000.f;city14::enqueue(heap,nullptr,&nodes[0][4],-1000.f);}
            unsigned quota=t==11?37u:1000u;
            const auto depth=heap->end-queue;
            struct Copy {Node prior[2][M],results[2][M];Node* a[2*M+16],*b[2*M+16];};
            auto copy=std::make_unique<Copy>();
            auto& [saved,expected,initial,ordered]=*copy;
            memcpy(saved,nodes,sizeof(nodes));memcpy(initial,queue,depth*4);
            auto before=ledger.local;
            {
                PoolIndex local(UINT_MAX);
                owner46::legacyReplay=true;
                auto start=study41::clockTicks();
                frontier(route,nullptr,int(quota));
                native.push_back(study41::clockTicks()-start);
                owner46::legacyReplay=false;
            }
            auto used=ledger.local-before;
            auto end=heap->end;
            memcpy(expected,nodes,sizeof(nodes));memcpy(ordered,queue,(end-queue)*4);
            if(classified){
                // The worker becomes unavailable before the handoff. Local
                // continuation must not start again from the original quota.
                memcpy(nodes,saved,sizeof(nodes));memcpy(queue,initial,depth*4);heap->end=queue+depth;
                PoolIndex scheduled(UINT_MAX,t&1?Request::Rotation:Request::Immediate);
                session.ownerRetry=GetTickCount()+10000;
                auto beginLocal=study41::clockTicks();
                frontier(route,nullptr,int(quota));
                localTimes.push_back(study41::clockTicks()-beginLocal);
                session.ownerRetry=0;
                assert(ledger.local==before+2*used && heap->end==end);
                assert(!memcmp(expected,nodes,sizeof(nodes)) && !memcmp(ordered,queue,(end-queue)*4));
                before+=used;
            }
            memcpy(nodes,saved,sizeof(nodes));memcpy(queue,initial,depth*4);heap->end=queue+depth;
            auto start=study41::clockTicks();
            unsigned prefix=0;
            if(classified && quota==1000){
                assert(request==Request::Full);
                auto kind=t&1?Request::Rotation:Request::Immediate;
                PoolIndex scheduled(kind==Request::Rotation?19:UINT_MAX,kind);
                prefix=localStart(kind,unsigned(depth),int(quota));
                assert(prefix==(t==14?0u:(t&1?8u:16u)));
                frontier(route,nullptr,int(quota));
            }else if(quota==1000)pools32::all(traffic,nullptr);
            else frontier(route,nullptr,int(quota));
            direct.push_back(study41::clockTicks()-start);
            if(ledger.local!=before+used+prefix || ReadAcquire(&state46)!=4)
                printf("EA46 unexpected fallback turn=%u state=%ld used=%llu\n",t,ReadAcquire(&state46),used);
            assert(ledger.local==before+used+prefix && ReadAcquire(&state46)==4);
            assert(session.memory->arena[2]+prefix==used);
            auto reverseBits=session.memory->arena+4+4*M+N;
            assert(reverseBits[t&1]==1 && !reverseBits[(t&1)^1]);
            if(!t){
                Network net(route);
                assert(net.load(0,0));
                auto reject=[&](unsigned version){
                    assert(!owner46::commit(session,net,heap,M,N,unsigned(end-queue),version,quota-prefix));
                    assert(heap->end==end && !memcmp(ordered,queue,(end-queue)*4));
                    assert(!memcmp(expected,nodes,sizeof(nodes)));
                };
                reject(routeEpoch()+1);
                assert(end>queue);
                auto& firstId=session.memory->arena[4+18*M+2*N];
                auto savedId=firstId;firstId=2*M;
                reject(routeEpoch());firstId=savedId;
                auto oldLimit=heap->limit;
                heap->limit=heap->end-1;
                reject(routeEpoch());heap->limit=oldLimit;
                // Legacy replies have no sparse count. The heap must
                // never advance independently of its authoritative ranks.
                auto& dirty=session.memory->batches[owner46::slot].road[0].id;
                for(unsigned marker:{0u,UINT_MAX}){
                    dirty=marker;
                    queue[0]->rank=-1;
                    assert(owner46::commit(session,net,heap,M,N,unsigned(end-queue),routeEpoch(),quota-prefix));
                    assert(queue[0]->rank==0 && !memcmp(expected,nodes,sizeof(nodes)));
                }
            }
            if(memcmp(nodes,expected,sizeof(nodes))){
                printf("DIFF turn=%u width=%u depth=%d/%d\n",t,width,end-queue,heap->end-queue);
                for(U i=0,k=0;i<2*M && k<5;i++){
                    auto& a=nodes[i/M][i%M];auto& e=expected[i/M][i%M];
                    if(!memcmp(&a,&e,sizeof(a)))continue;
                    printf("  %u/%u got %g %d %g %g expected %g %d %g %g\n",i%M,i/M,
                        a.cost,a.rank,a.g,a.rhs,e.cost,e.rank,e.g,e.rhs);
                    ++k;
                }
            }
            assert(heap->end==end && !memcmp(ordered,queue,(end-queue)*4));
            assert(!memcmp(expected,nodes,sizeof(nodes)));
            _mm_setcsr(savedMx);
        }
        if(classified){
            // No IPC for a tiny queue that drains during the local stripe.
            // Deleted roots consume exactly one unit even in the short path.
            for(auto kind:{Request::Rotation,Request::Immediate}){
                PoolIndex scheduled(UINT_MAX,kind);
                const auto localBefore=ledger.local;
                auto previousUsed=session.memory->arena[2];
                assert(previousUsed>1);
                heap->end=queue+1;
                queue[0]=&nodes[0][0];nodes[0][0]={1.f,0,2.f,1.f};live[0]=1;
                frontier(route,nullptr,1000);
                assert(heap->end==queue && nodes[0][0].rank==-1 && ledger.local==localBefore+1);
                assert(previousUsed==session.memory->arena[2]);
            }
        }
        routes18::manager=previousManager;
        routes18::returnAllowed=previousAllowed;
        owner46::retailSet=previousLayout;
        std::sort(native.begin(),native.end());std::sort(direct.begin(),direct.end());
        if(classified){
            std::sort(localTimes.begin(),localTimes.end());
            printf("PASS local fallback %u roads 32 turns exact, old/new median %lld/%lld us, p95 %lld/%lld us\n",
                M,native[16]*1000000/hz.QuadPart,localTimes[16]*1000000/hz.QuadPart,
                native[30]*1000000/hz.QuadPart,localTimes[30]*1000000/hz.QuadPart);
        }
        printf("PASS %s %u roads 32 turns exact, local vs RPC median %lld/%lld us, p95 %lld/%lld us\n",
            classified?"EA54 classified":"EA46",
            M,native[16]*1000000/hz.QuadPart,direct[16]*1000000/hz.QuadPart,
            native[30]*1000000/hz.QuadPart,direct[30]*1000000/hz.QuadPart);
        return;
    }
    for(unsigned turn=0;turn<8;turn++){
        const unsigned savedMx=_mm_getcsr();
        // Exercise live EA FTZ (0x9f80) on odd turns and default (0x1f80) on even turns.
        const unsigned turnMx=(turn&1u)?0x9f80u:0x1f80u;
        _mm_setcsr(turnMx);
        unsigned id=turn/2*79;
        put(lists[0]+20*id,turn%2?0u:13u);
        assert(routes18::solve(route,roads[id].ends[1],id,0));
        assert(heap->end!=heap->begin);
        struct Snapshot {Node prior[2][M],results[2][M];Node* a[2*M+16],*b[2*M+16];};
        auto old=std::make_unique<Snapshot>();
        auto& [saved,expected,initial,ordered]=*old;
        auto depth=heap->end-queue;
        memcpy(saved,nodes,sizeof(nodes));memcpy(initial,queue,depth*4);
        if(!turn){
            // Reject DAZ (0x1fc0), FTZ+DAZ (0x9fc0) and non-RN rounding (0x3f80) before posting.
            for(unsigned badMx:{0x1fc0u,0x9fc0u,0x3f80u}){
                _mm_setcsr(badMx);
                assert(!remote::eligible(route,heap));
            }
            _mm_setcsr(turnMx);
        }
        offer();
        if(!turn){
            auto root=unsigned(queue[0]-nodes[0]);
            assert(root==id);
            // Switching FTZ between offer (0x1f80) and take (0x9f80) must reject stale batch.
            _mm_setcsr(0x9f80u);
            assert(!remote::take(route,heap));
            _mm_setcsr(turnMx);
            travel[0][id]+=1;
            assert(!remote::take(route,heap));
            travel[0][id]-=1;
            flags[id]=256;
            assert(!remote::take(route,heap));
            flags[id]=0;
            // A one-way barrier road sitting deeper in the heap (non-root) must still gather!
            if(depth==1 && M>2){
                unsigned other=(id+1)%M;
                flags[other]=256;
                nodes[0][other].cost=9999.f;nodes[0][other].rhs=9999.f;nodes[0][other].rank=1;
                queue[1]=&nodes[0][other];heap->end=queue+2;
                auto probe=std::make_unique<remote::Input>();
                assert(probe->gather(route,heap));
                assert(probe->roads[1].side[0].policy==0u);
                heap->end=queue+1;nodes[0][other]={0,-1,FLT_MAX,FLT_MAX};flags[other]=0;
            }
            auto rank=b.out[0].rank;b.out[0].rank=INT_MAX;
            assert(!remote::take(route,heap));b.out[0].rank=rank;
            {
                routes18::PoolIndex alias(35);
                assert(!remote::take(route,heap));
                remote::offer(route,heap);
                auto& other=session.memory->batches[4];
                until([&]{return ReadAcquire(&other.h.state)!=1;});
                assert(other.h.key==35 && b.h.key==19 && ReadAcquire(&b.h.state)==2);
                InterlockedExchange(&other.h.state,0);
            }
            InterlockedIncrement(&meshEpoch);
            assert(!remote::take(route,heap));
            assert(!memcmp(saved,nodes,sizeof(nodes)) && !memcmp(initial,queue,depth*4));
            offer();
        }
        const unsigned used=b.used;
        const auto beforeLocal=session.memory->ledger.local;
        {
            routes18::PoolIndex local(UINT_MAX);
            routes18::frontier(route,nullptr,1000);
        }
        const auto afterLocal=session.memory->ledger.local;
        auto end=heap->end;
        memcpy(expected,nodes,sizeof(nodes));memcpy(ordered,queue,(end-queue)*4);
        memcpy(nodes,saved,sizeof(nodes));memcpy(queue,initial,depth*4);heap->end=queue+depth;
        if(turn==7){
            // Exercise the actual all-pools virtual dispatch as owner, including
            // its quota and the automatic offer for the next turn.
            routes18::PoolIndex first(0);
            auto& next=session.memory->batches[0];
            remote::offer(route,heap);
            until([&]{return ReadAcquire(&next.h.state)!=1;});
            assert(ReadAcquire(&next.h.state)==2 && next.used==used);
            pools32::all(traffic,nullptr);
            until([&]{return ReadAcquire(&next.h.state)!=1;});
            if(heap->begin!=heap->end)assert(next.h.aux==unsigned(heap->end-heap->begin));
            if(ReadAcquire(&next.h.state)==2)InterlockedExchange(&next.h.state,0);
        }else{
            auto got=remote::take(route,heap);
            assert(got==used && !remote::take(route,heap));
            routes18::frontier(route,nullptr,1000-int(got));
        }
        // Repeat the same inputs. The accepted prefix plus actual local
        // removals must equal the all-local reference, even on early return.
        assert(afterLocal-beforeLocal==used+session.memory->ledger.local-afterLocal);
        total+=used;
        assert(heap->end==end && !memcmp(queue,ordered,(end-queue)*4));
        assert(!memcmp(nodes,expected,sizeof(nodes)));
        _mm_setcsr(savedMx);
    }
    assert(width==21?total==8000:total>0 && total<8000);
    printf("PASS EA39 %u roads, %u x64 + %u local pops budget, exact ranks/costs/order, stale inputs rejected\n",M,total,8000-total);
}
static void studyRoutes41(Session& s){
    routes18::owner46::legacyReplay=true;
    study41::slots();
    LARGE_INTEGER hz={};
    QueryPerformanceFrequency(&hz);
    printf("QPC %lld width seeds shift first depth state roads stars used gather local take\n",hz.QuadPart);
    for(unsigned k=0;k<8;k++){
        grid39<12,true>(s,1,k*37);
        grid39<21,true>(s,1,k*37);
        for(unsigned n:{1u,4u,16u,64u,128u,256u,512u}){
            grid39<32,true>(s,n,k*37);
            grid39<48,true>(s,n,k*37);
        }
    }
}
static bool allowToggle61;
static unsigned allowCalls61;
static bool __fastcall allowMock61(Byte*,void*,unsigned){++allowCalls61;return allowToggle61;}
static void check61Budget2000(Session& session){
    using namespace replay64;
    using namespace routes18;
    constexpr unsigned width=32,N=width*width,M=2*width*(width-1);
    struct Grid {
        Byte route[0x120]={},graph[0x140]={},lists[2][20*M]={},types[24]={};
        unsigned table[4]={0,0,0,unsigned(&routes18::junctionUpdate)},stamp=0,live[M]={};
        unsigned short flags[M]={};
        float penalties[M]={},travel[2][M]={};
        Node nodes[2][M]={};
        Node* queue[2*M+16]={};
        Road roads[M]={};
        unsigned heads[N];
    };
    auto g=std::make_unique<Grid>();
    unsigned count=0;
    std::vector<Words> fan(N);
    auto connect=[&](unsigned a,unsigned b){
        auto& road=g->roads[count];
        road.ends[0]=a;road.ends[1]=b;
        fan[a].push_back(count*2);fan[b].push_back(count*2+1);
        ++count;
    };
    for(unsigned i=0;i<N;i++){
        if(i%width+1<width)connect(i,i+1);
        if(i+width<N)connect(i,i+width);
    }
    for(unsigned i=0;i<N;i++){
        auto& f=fan[i];g->heads[i]=f[0];
        for(unsigned j=0;j<f.size();j++)g->roads[f[j]/2].links[f[j]&1]=f[(j+1)%f.size()];
    }
    auto heap=reinterpret_cast<Heap*>(g->route+0x58);
    *heap={g->queue,g->queue,g->queue+_countof(g->queue)};
    put(g->route,unsigned(g->table));put(g->route+4,unsigned(g->graph));put(g->route+0x38,1u);
    setRange(g->graph,0x7c,g->roads,sizeof(g->roads));setRange(g->graph,0x90,g->penalties,sizeof(g->penalties));
    setRange(g->graph,0x6c,g->live,sizeof(g->live));setRange(g->graph,0xc0,&g->stamp,4);
    setRange(g->graph,0xd0,g->types,24);setRange(g->graph,0x130,g->heads,sizeof(g->heads));
    setRange(g->route,0xec,g->flags,sizeof(g->flags));
    road_edit::Range cost[2];
    for(unsigned d=0;d<2;d++){
        setRange(g->route,0xac+d*16,g->lists[d],20*M);
        setRange(g->route,0xcc+d*16,g->nodes[d],16*M);
        setRange(reinterpret_cast<Byte*>(&cost[d]),0,g->travel[d],4*M);
        put(g->route+8+4*d,unsigned(&cost[d]));
        for(auto& v:g->nodes[d])v={0,-1,FLT_MAX,FLT_MAX};
    }
    for(unsigned i=0;i<M;i++){
        g->penalties[i]=float(i%3)*0.25f;
        for(unsigned d=0;d<2;d++)g->travel[d][i]=float(1+(i*13+d*7)%21);
    }
    InterlockedExchangePointer(&sdkTerrain,state);
    InterlockedIncrement(&meshEpoch);
    allowToggle61=false;
    allowCalls61=0;
    routes18::manager=verify18::owner;
    loadtest::mock(routes18::returnAllowed,allowMock61);
    for(unsigned k=0;k<8;k++){
        unsigned id=(k*73)%M;
        put(g->lists[0]+20*id,15u+k);
        assert(solve(g->route,g->roads[id].ends[1],id,0));
    }
    const auto d2=heap->end-g->queue;
    struct Copy2 {Node prior[2][M],results[2][M];Node* a[2*M+16],*b[2*M+16];};
    auto snap2=std::make_unique<Copy2>();
    memcpy(snap2->prior,g->nodes,sizeof(g->nodes));memcpy(snap2->a,g->queue,d2*4);
    auto& ledger=session.memory->ledger;
    auto bLoc=ledger.local;
    {
        PoolIndex loc2(UINT_MAX);
        owner46::legacyReplay=true;
        frontier(g->route,nullptr,2000);
        owner46::legacyReplay=false;
    }
    auto u2=ledger.local-bLoc;
    auto e2=heap->end;
    memcpy(snap2->results,g->nodes,sizeof(g->nodes));memcpy(snap2->b,g->queue,(e2-g->queue)*4);
    memcpy(g->nodes,snap2->prior,sizeof(g->nodes));memcpy(g->queue,snap2->a,d2*4);heap->end=g->queue+d2;
    // Re-evaluate live turn permissions for each 1000-pop slice, even in one pool pass.
    allowToggle61=false;allowCalls61=0;
    auto bRpc=ledger.local;
    {
        PoolScope scope;
        frontier(g->route,nullptr,2000);
    }
    assert(!routes18::activePools);
    assert(u2>1000 && ledger.local==bRpc && !session.ownerRetry && heap->end==e2);
    assert(!memcmp(snap2->results,g->nodes,sizeof(g->nodes)) && !memcmp(snap2->b,g->queue,(e2-g->queue)*4));
    assert(allowCalls61==2*N);
    // 2. Direct call AFTER PoolScope ends with flipped returnAllowed must recompute immediately!
    allowToggle61=true;allowCalls61=0;
    memcpy(g->nodes,snap2->prior,sizeof(g->nodes));memcpy(g->queue,snap2->a,d2*4);heap->end=g->queue+d2;
    bLoc=ledger.local;
    {
        PoolIndex loc3(UINT_MAX);
        owner46::legacyReplay=true;
        frontier(g->route,nullptr,2000);
        owner46::legacyReplay=false;
    }
    auto e3=heap->end;
    memcpy(snap2->results,g->nodes,sizeof(g->nodes));memcpy(snap2->b,g->queue,(e3-g->queue)*4);
    memcpy(g->nodes,snap2->prior,sizeof(g->nodes));memcpy(g->queue,snap2->a,d2*4);heap->end=g->queue+d2;
    allowCalls61=0;
    bRpc=ledger.local;
    frontier(g->route,nullptr,2000);
    assert(allowCalls61>=N && ledger.local==bRpc && heap->end==e3);
    assert(!memcmp(snap2->results,g->nodes,sizeof(g->nodes)) && !memcmp(snap2->b,g->queue,(e3-g->queue)*4));
    // 3. Single-IPC budget=2000 when retailSet bulk permissions are active (real EA path).
    {
        auto prevMgr=routes18::manager;
        auto prevAllow=routes18::returnAllowed;
        const bool prevRetail=owner46::retailSet;
        turnManager[12]=unsigned(turnNode);
        turnNode[4]=0;
        routes18::manager=permissionOwner;
        loadtest::mock(routes18::returnAllowed,permissionAt);
        owner46::retailSet=true;
        memcpy(g->nodes,snap2->prior,sizeof(g->nodes));memcpy(g->queue,snap2->a,d2*4);heap->end=g->queue+d2;
        bLoc=ledger.local;
        {
            PoolIndex loc4(UINT_MAX);
            owner46::legacyReplay=true;
            frontier(g->route,nullptr,2000);
            owner46::legacyReplay=false;
        }
        auto u4=ledger.local-bLoc;
        auto e4=heap->end;
        memcpy(snap2->results,g->nodes,sizeof(g->nodes));memcpy(snap2->b,g->queue,(e4-g->queue)*4);
        memcpy(g->nodes,snap2->prior,sizeof(g->nodes));memcpy(g->queue,snap2->a,d2*4);heap->end=g->queue+d2;
        bRpc=ledger.local;
        const auto callsBefore=ledger.calls;
        frontier(g->route,nullptr,2000);
        assert(u4>1000 && ledger.local==bRpc && ledger.calls==callsBefore+1 && session.memory->arena[2]==u4);
        assert(heap->end==e4 && !memcmp(snap2->results,g->nodes,sizeof(g->nodes)) && !memcmp(snap2->b,g->queue,(e4-g->queue)*4));
        // A 2000-pop slice now fits the local path. Compare ranks and
        // order of equal-cost nodes as well as costs.
        trafficMode::assisted=true;
        memcpy(g->nodes,snap2->prior,sizeof(g->nodes));memcpy(g->queue,snap2->a,d2*4);heap->end=g->queue+d2;
        bRpc=ledger.local;
        frontier(g->route,nullptr,2000);
        assert(ledger.local-bRpc==u4);
        assert(heap->end==e4 && !memcmp(snap2->results,g->nodes,sizeof(g->nodes)) && !memcmp(snap2->b,g->queue,(e4-g->queue)*4));
        // A quota larger than both direction arrays keeps the mixed path.
        memcpy(g->nodes,snap2->prior,sizeof(g->nodes));memcpy(g->queue,snap2->a,d2*4);heap->end=g->queue+d2;
        trafficMode::assisted=false;
        frontier(g->route,nullptr,4000);
        auto all=heap->end;
        const auto used=session.memory->arena[2];
        memcpy(snap2->results,g->nodes,sizeof(g->nodes));memcpy(snap2->b,g->queue,(all-g->queue)*4);
        memcpy(g->nodes,snap2->prior,sizeof(g->nodes));memcpy(g->queue,snap2->a,d2*4);heap->end=g->queue+d2;
        trafficMode::assisted=true;
        bRpc=ledger.local;
        frontier(g->route,nullptr,4000);
        assert(ledger.local-bRpc==8 && session.memory->arena[2]==used-8);
        assert(heap->end==all && !memcmp(snap2->results,g->nodes,sizeof(g->nodes)) && !memcmp(snap2->b,g->queue,(all-g->queue)*4));
        // Isolated short waves. The surrounding roads are already at their
        // sink cost. Eight changed rows should drain without a graph upload.
        for(unsigned d=0;d<2;d++)for(unsigned i=0;i<M;++i){
            put(g->lists[d]+20*i,16u);
            g->nodes[d][i]={-16.f,-1,-16.f,-16.f};
        }
        heap->end=heap->begin;
        memcpy(snap2->results,g->nodes,sizeof(g->nodes));
        constexpr unsigned rounds=64;
        unsigned long long ticks[2][rounds]={};
        for(unsigned i=0;i<rounds;i++)for(unsigned trial=0;trial<2;trial++){
            const unsigned mode=trial^(i&1);
            trafficMode::assisted=mode!=0;
            for(unsigned k=0;k<8;k++){
                auto v=&g->nodes[k&1][(i*17+k*73)%M];
                v->g=-15.f;
                city14::enqueue(heap,nullptr,v,-16.f);
            }
            const auto local=ledger.local;
            auto begin=load42::now();
            frontier(g->route,nullptr,2000);
            ticks[mode][i]=load42::now()-begin;
            assert(ledger.local-local==8u*mode && heap->end==heap->begin);
            assert(!memcmp(snap2->results,g->nodes,sizeof(g->nodes)));
        }
        LARGE_INTEGER freq;QueryPerformanceFrequency(&freq);
        for(auto& series:ticks)std::sort(series,series+rounds);
        printf("PASS %u roads, eight updates, %u pairs, median %.3f -> %.3f us, local 2000 and mixed 4000 heap identical\n",
               M,rounds,ticks[0][rounds/2]*1.e6/freq.QuadPart,ticks[1][rounds/2]*1.e6/freq.QuadPart);
        trafficMode::assisted=false;
        routes18::manager=prevMgr;
        routes18::returnAllowed=prevAllow;
        owner46::retailSet=prevRetail;
    }
    puts("PASS EA61 budget=2000 chunked & single-IPC (retailSet) x64 propagation (0 local pops, bit-exact) + live permission refresh");
}
static void check39(Session& session,bool classified){
    checkPermissions();
    routes18::owner46::legacyReplay=true;
    grid39<21>(session);
    grid39<32>(session);
    routes18::owner46::legacyReplay=false;
    grid39<21>(session,0,0,classified);
    grid39<32>(session,0,0,classified);
    grid39<64>(session,0,0,classified);
    grid39<96>(session,0,0,classified);
}
