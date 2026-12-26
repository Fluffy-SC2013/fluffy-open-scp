#pragma once
// Standalone 32-bit owner and the packaged 64-bit worker, no game access.
static void __fastcall unchangedCapacity(Byte*,void*,Byte*){}
#include "sdk_route_study_test.h"
template<unsigned width,bool study=false> static void grid39(Session& session,unsigned seeds=0,unsigned shift=0){
    using namespace replay64;
    namespace remote=routes18::batch39;
    constexpr unsigned N=width*width,M=2*width*(width-1);
    Byte route[0x120]={},graph[0x140]={},lists[2][20*M]={},types[24]={};
    unsigned table[4]={0,0,0,unsigned(&routes18::junctionUpdate)},stamp=0,live[M]={};
    unsigned short flags[M]={};
    float penalties[M]={},travel[2][M]={};
    Node nodes[2][M]={};
    Node* queue[2*M+16]={};
    Road roads[M]={};
    unsigned heads[N],count=0;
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
    for(unsigned turn=0;turn<8;turn++){
        const unsigned savedMx=_mm_getcsr();
        // Exercise live EA FTZ (0x9f80) on odd turns and default (0x1f80) on even turns.
        const unsigned turnMx=(turn&1u)?0x9f80u:0x1f80u;
        _mm_setcsr(turnMx);
        unsigned id=turn/2*79;
        put(lists[0]+20*id,turn%2?0u:13u);
        assert(routes18::solve(route,roads[id].ends[1],id,0));
        assert(heap->end!=heap->begin);
        Node saved[2][M],expected[2][M];
        Node* initial[2*M+16],*ordered[2*M+16];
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
static void check39(Session& session){
    grid39<21>(session);
    grid39<32>(session);
}
