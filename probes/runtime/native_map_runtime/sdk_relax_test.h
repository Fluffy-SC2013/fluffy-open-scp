#pragma once
namespace verify18 {
using namespace city12;
using verify13::setRange;
static bool reverse;
static unsigned visits;
static void __fastcall visitJunction(Byte*,void*,unsigned j){assert(!j);++visits;}
static void __fastcall replaceRoad(Byte* r,void*,unsigned){
    auto graph=reinterpret_cast<Byte*>(word(r+4));
    reinterpret_cast<unsigned*>(road_edit::range(graph,0x6c).start)[0]+=2;
}
static void* owner(){return state;}
static bool __fastcall allowed(void* o,void*,unsigned id){assert(o==state && !id);return reverse;}
static void check(){
    visits=0;reverse=false;
    InterlockedExchangePointer(&sdkTerrain,state);
    Byte route[0x120]={},graph[0x140]={},lists[2][80]={},types[24]={};
    unsigned heads[1]={0},stamps[1]={0},ids[4]={};
    float scores[4]={},penalty[4]={0,2,0,0},weights[2][4]={{1,9,7,9},{1,4,9,2}};
    unsigned short flags[4]={};
    Road roads[4]={};
    Node nodes[2][4]={};
    Node* queue[8]={};
    auto heap=reinterpret_cast<Heap*>(route+0x58);
    *heap={queue,queue,queue+8};
    sim16::put(route+4,unsigned(graph));sim16::put(route+0x38,1u);
    setRange(graph,0x7c,roads,sizeof(roads));setRange(graph,0x90,penalty,sizeof(penalty));
    setRange(graph,0xc0,stamps,4);setRange(graph,0xd0,types,24);setRange(graph,0x130,heads,4);
    setRange(route,0xec,flags,sizeof(flags));
    road_edit::Range cost[2];
    for(unsigned d=0;d<2;d++){
        setRange(route,0xac+d*16,lists[d],80);
        setRange(route,0xcc+d*16,nodes[d],64);
        setRange(reinterpret_cast<Byte*>(&cost[d]),0,weights[d],16);
        sim16::put(route+8+4*d,unsigned(&cost[d]));
        for(auto& node:nodes[d])node={0,-1,20,20};
    }
    routes18::manager=owner;loadtest::mock(routes18::returnAllowed,allowed);
    roads[0].links[0]=3;roads[1].links[1]=4;roads[2].links[0]=7;roads[3].links[1]=0;
    {
        unsigned live[4]={},first[2]={0,2},entry[2]={};
        setRange(graph,0x6c,live,sizeof(live));setRange(graph,0x130,first,sizeof(first));
        roads[1].ends[0]=1;roads[1].links[0]=2;
        routes18::Network net(route);
        assert(net.load(0,0));
        auto exits=[&](unsigned n,float cost){
            unsigned links[]={0,3,4,7};float costs[]={10,20,cost,40};
            unsigned result=routes18::throughExits(net,0,0,links,costs,n);
            assert(links[0]==0 && costs[0]==10);
            if(result<n)assert(links[1]==4 && costs[1]==cost && links[2]==7 && costs[2]==40);
            return result;
        };
        assert(exits(4,30)==3 && exits(3,FLT_MAX)==3 && exits(2,30)==2);
        live[2]=1;assert(exits(3,30)==3);live[2]=0;
        for(auto& side:lists){
            sim16::put(side+20,1u);assert(exits(4,30)==4);
            sim16::put(side+20,0u);setRange(side+20,4,entry,8);assert(exits(4,30)==4);
            memset(side+20,0,20);
        }
        first[1]=0;assert(exits(4,30)==4);
        roads[1].ends[0]=roads[1].links[0]=0;
        setRange(graph,0x130,heads,4);memset(graph+0x6c,0,12);
        puts("PASS empty terminal avoidance, sole return, live edits and reserved destinations");
    }
    nodes[1][1].g=3;nodes[0][2].g=4;nodes[1][3].g=11;
#ifdef OPENSCP_TRAFFIC64
    if(traffic37::activeSession){
        unsigned live[4]={},table[4]={0,0,0,unsigned(&routes18::junctionUpdate)};
        sim16::put(route,unsigned(table));setRange(graph,0x6c,live,16);
        routes18::PoolIndex pool(9);
        auto& h=traffic37::activeSession->memory->pending[9].h;
        Node saved[2][4],ref[2][4];
        memcpy(saved,nodes,sizeof(nodes));
        for(bool back:{false,true})for(bool changed:{false,true}){
            const unsigned savedMx=_mm_getcsr();
            // Exercise both default (0x1f80) and live EA FTZ (0x9f80) on pending64 continuations.
            _mm_setcsr(back?0x9f80u:0x1f80u);
            reverse=back;
            for(bool offload:{false,true}){
                memcpy(nodes,saved,sizeof(nodes));heap->end=queue;
                auto& root=nodes[0][0];
                root.rhs=2;city14::enqueue(heap,nullptr,&root,2.f);
                if(offload){
                    routes18::offerPending(route,heap);
                    DWORD start=GetTickCount();
                    while(ReadAcquire(&h.state)==1 && GetTickCount()-start<3000)Sleep(1);
                    assert(ReadAcquire(&h.state)==2);
                }else if(ReadAcquire(&h.state)!=4)InterlockedExchange(&h.state,0);
                if(changed)weights[0][0]+=3;
                routes18::frontier(route,nullptr,1);
                if(changed)weights[0][0]-=3;
                if(!offload)memcpy(ref,nodes,sizeof(nodes));
                else{
                    assert(!memcmp(ref,nodes,sizeof(nodes)));
                    // A hit consumes the packet. A stale weight leaves it unused.
                    assert(ReadAcquire(&h.state)==(changed?2:4));
                }
                // Discard any continuation issued by this synthetic dispatch.
                DWORD start=GetTickCount();
                while(ReadAcquire(&h.state)==1 && GetTickCount()-start<3000)Sleep(1);
                assert(ReadAcquire(&h.state)!=1);
                if(ReadAcquire(&h.state)!=4)InterlockedExchange(&h.state,0);
            }
            _mm_setcsr(savedMx);
        }
        memcpy(nodes,saved,sizeof(nodes));heap->end=queue;
        puts("PASS EA37 continuation, both U-turn policies, stale travel and rank order");
    }
#endif
    // Compare queue order and every node with sequential relaxation.
    for(bool back:{false,true}){
        reverse=back;
        unsigned edges[]={0,3,4,7};
        Node initial[2][4],expected[2][4];
        memcpy(initial,nodes,sizeof(nodes));
        for(auto e:edges)assert(routes18::solve(route,0,e>>1,(e&1)^1));
        memcpy(expected,nodes,sizeof(nodes));
        Node* order[4];
        // Without U-turns road 1 remains consistent (9+11 == 20).
        unsigned queuedCount=back?4u:3u;
        assert(heap->end==queue+queuedCount);
        memcpy(order,queue,sizeof(order));
        heap->end=queue;
        memcpy(nodes,initial,sizeof(nodes));
        routes18::Network network(route);
        assert(network.load(0,0));
        flags[2]=256;
        assert(!routes18::batchJunction(network,0,edges,4) && heap->end==queue);
        flags[2]=0;
        assert(routes18::batchJunction(network,0,edges,4));
        assert(heap->end==queue+queuedCount && !memcmp(order,queue,queuedCount*sizeof(Node*)));
        assert(!memcmp(nodes,expected,sizeof(nodes)));
        heap->end=queue;
        memcpy(nodes,initial,sizeof(nodes));
    }
    reverse=false;
    puts("PASS SDK25 junction batch, reverse policy, one-way fallback and ordered heap");
    auto& v=nodes[0][0];
    assert(routes18::filter(route,nullptr,0,0,ids,scores)==4 && ids[1]==3 && scores[1]==3.f);
    flags[1]=256;
    assert(routes18::filter(route,nullptr,0,0,ids,scores)==3 && ids[1]==4);
    flags[1]=0;stamps[0]=1;
    assert(!routes18::filter(route,nullptr,0,0,ids,scores));
    stamps[0]=0;
    assert(routes18::solve(route,0,0,0) && v.rhs==10 && v.rank==0 && v.cost==10);
    v.g=10;
    assert(routes18::solve(route,0,0,0) && v.rank==-1 && heap->begin==heap->end);
    sim16::put(lists[0],5u);
    assert(routes18::solve(route,0,0,0) && v.rhs==-5 && v.rank==0);
    sim16::put(lists[0],0u);v.g=1;reverse=true;
    assert(routes18::solve(route,0,0,0) && v.rhs==3 && v.cost==1);
    flags[0]=256;
    auto& blocked=nodes[1][0];
    city14::enqueue(heap,nullptr,&blocked,0.5f);
    roads[0].ends[1]=1;
    assert(!routes18::solve(route,0,0,1));
    assert(blocked.rank==0 && blocked.g==20 && blocked.rhs==20);
    roads[0].ends[1]=0;
    v.rhs=99;
    assert(routes18::solve(route,0,0,1));
    assert(blocked.rank==-1 && blocked.g==FLT_MAX && blocked.rhs==FLT_MAX);
    assert(v.rhs==3 && v.rank==0 && heap->end==heap->begin+1);
    sim16::put(route+0x100,1u);
    assert(routes18::solve(route,0,0,0));
    assert(v.rank==-1 && v.g==FLT_MAX && blocked.rank==0 && blocked.rhs==10);
    puts("PASS SDK19 one-way reversal, heap repair and rollback");
    assert(!routes18::solve(route,1,0,0));
    assert(!routes18::solve(route,0,4,0));
    using namespace routes18;
    Flag marks[36]={},mark=257;
    construct(marks+1,34,&mark);
    mark=1;fill(marks+2,marks+34,&mark);
    assert(!marks[0] && marks[1]==257 && marks[33]==1 && marks[34]==257 && !marks[35]);
    assert(choice(route,nullptr,0,0,0)==1);
    flags[0]=0;
    assert(choice(route,nullptr,0,0,0)==2);
    pairUpdate(route,nullptr,0);
    demandUpdate(route,nullptr,0,0,7);
    assert(v.rhs==-7 && word(route+0x30)==7);
    demandUpdate(route,nullptr,0,0,-9);
    assert(!word(route+0x30));
    unsigned live[4]={},table[4]={0,0,0,unsigned(&visitJunction)};
    sim16::put(route,unsigned(table));setRange(graph,0x6c,live,16);
    {
        std::vector<Road> large(512);
        unsigned starts[2]={0,4};
        large[0].links[0]=2;large[1].links[0]=0;
        large[2].links[0]=6;large[3].links[0]=4;
        large[2].ends[0]=1;
        setRange(graph,0x7c,large.data(),512*28);
        setRange(graph,0x130,starts,8);
        GraphSnapshot snapshot{};
        snapshot.roads=512;snapshot.epoch=routeEpoch();snapshot.rings.resize(1024);
        snapshot.rings[0]={{0,2,UINT_MAX,UINT_MAX}};
        snapshot.rings[4]={{4,6,UINT_MAX,UINT_MAX}};
        assert(!published);published=&snapshot;
        Node* pool[]={nodes[0],nodes[0]+2};
        Heap pending{pool,pool+2,pool+2};
        FrontierBatch batch;
        batch.gather(route,pending,1);
        assert(!batch.used);
        batch.gather(route,pending,2);
        assert(batch.used==2);
        assert(batch.read(large.data(),512,0,ids)==2 && ids[1]==2);
        assert(batch.read(large.data(),512,4,ids)==2 && ids[1]==6);
        large[0].links[0]=0;
        assert(!batch.read(large.data(),512,0,ids));
        assert(batch.read(large.data(),512,4,ids)==2);
        InterlockedIncrement(&meshEpoch);
        assert(!batch.read(large.data(),512,4,ids));
        published=nullptr;
        setRange(graph,0x7c,roads,sizeof(roads));
        setRange(graph,0x130,heads,4);
        batch.gather(route,pending,2);
        assert(batch.used==2 && batch.read(roads,4,0,ids)==4 && ids[3]==7);
        roads[0].links[0]=0;
        assert(!batch.read(roads,4,0,ids));
        roads[0].links[0]=3;
        puts("PASS SDK32 small and cold frontier before snapshot publication");
        puts("PASS SDK30 multi-junction frontier budget, local edit and epoch cancellation");
    }
    frontier(route,nullptr,1);
    assert(visits==1 && choice(route,nullptr,0,0,0)!=2);
    frontier(route,nullptr,10);
    assert(visits==2 && heap->begin==heap->end);
    printf("CASE propagation %u %u\n",unsigned(visits),unsigned(heap->end-heap->begin));
    junctionUpdate(route,nullptr,0);
    assert(nodes[0][1].rank>=0);
    for(auto& side:nodes)for(auto& node:side)node.rank=-1;
    heap->end=queue;
    table[3]=unsigned(&replaceRoad);
    v.g=1;v.rhs=99;
    city14::enqueue(heap,nullptr,&v,1);
    frontier(route,nullptr,1);
    assert(live[0]==2 && heap->begin==heap->end && v.rhs==99 && v.rank==-1);
    puts("PASS SDK32 frontier skips stale relaxation after same-ID replacement");
    puts("PASS SDK20 directional choice, paired demand, budget, junction and flag vectors");
    InterlockedExchangePointer(&sdkTerrain,nullptr);
    puts("PASS SDK18 directional filtering, route cost, reversal, enqueue, change and remove");
}
}
