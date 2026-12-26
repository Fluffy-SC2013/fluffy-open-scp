#pragma once
// Optional standalone paired replay only. No simulation process or game data.
namespace study41 {
namespace remote=routes18::batch39;
static void slots(){
    auto shared=std::make_unique<Shared>();
    Session fixtureSession;
    fixtureSession.memory=shared.get();
    for(unsigned i=0;i<16;i++){
        auto& h=shared->batches[i].h;
        h.key=i;h.epoch=routeEpoch();h.tick=GetTickCount();h.state=2;
    }
    routes18::PoolIndex other(16);
    assert(!remote::locateBatch(&fixtureSession,true));
    auto& first=shared->batches[0];
    {
        routes18::PoolIndex same(0);
        assert(remote::locateBatch(&fixtureSession,true)==&first);
    }
    first.h.tick=GetTickCount()-2001;
    assert(remote::locateBatch(&fixtureSession,true)==&first);
    first.h.tick=GetTickCount();first.h.state=4;
    assert(remote::locateBatch(&fixtureSession,true)==&first);
    fixtureSession.memory=nullptr;
    puts("PASS 16 fresh results block another pool, same key / expiry / ACK allow reuse");
}

static LONGLONG clockTicks(){
    LARGE_INTEGER t={};
    QueryPerformanceCounter(&t);
    return t.QuadPart;
}

// Use normal frontier dispatch for the first turn. Wait ONLY in this detached
// test, giving x64 the best possible next turn, then compare with local replay.
template<unsigned M> static void trial(Session& session,unsigned width,unsigned seeds,
        unsigned shift,Byte* route,Heap* heap,Road (&roads)[M],Byte* demand,
        Node (&nodes)[2][M],float* travel){
    routes18::PoolIndex pool(19);
    auto& b=session.memory->batches[3];
    until([&]{return ReadAcquire(&b.h.state)!=1;});
    InterlockedExchange(&b.h.state,0);
    for(unsigned i=0;i<seeds;i++){
        unsigned id=(shift+i*797u)%M;
        replay64::put(demand+20*id,13u);
        assert(routes18::solve(route,roads[id].ends[1],id,0));
    }
    auto& ledger=session.memory->ledger;
    auto before=ledger.local;
    routes18::frontier(route,nullptr,1000);
    unsigned first=unsigned(ledger.local-before);
    until([&]{return ReadAcquire(&b.h.state)!=1;});
    unsigned depth=unsigned(heap->end-heap->begin),status=ReadAcquire(&b.h.state);
    unsigned used=status==2?b.used:0;
    LONGLONG gatherTicks=0,localTicks=0,takeTicks=0;
    if(used){
        auto input=std::make_unique<remote::Input>();
        auto start=clockTicks();
        assert(input->gather(route,heap));
        gatherTicks=clockTicks()-start;
        auto saved=std::make_unique<Node[]>(2*M);
        auto expected=std::make_unique<Node[]>(2*M);
        auto queue=heap->begin;
        std::vector<Node*> initial(queue,heap->end);
        memcpy(saved.get(),nodes,sizeof(nodes));
        {
            routes18::PoolIndex local(UINT_MAX);
            before=ledger.local;
            start=clockTicks();
            routes18::frontier(route,nullptr,int(used));
            localTicks=clockTicks()-start;
            assert(ledger.local-before==used);
        }
        std::vector<Node*> ordered(queue,heap->end);
        memcpy(expected.get(),nodes,sizeof(nodes));
        memcpy(nodes,saved.get(),sizeof(nodes));
        memcpy(queue,initial.data(),depth*sizeof(Node*));
        heap->end=queue+depth;
        unsigned edge=b.road[b.h.count-1].id;
        travel[edge]+=1;
        assert(!remote::take(route,heap));
        travel[edge]-=1;
        start=clockTicks();
        unsigned got=remote::take(route,heap);
        takeTicks=clockTicks()-start;
        assert(got==used && heap->end==queue+ordered.size());
        assert(ordered.empty() || !memcmp(queue,ordered.data(),ordered.size()*sizeof(Node*)));
        assert(!memcmp(nodes,expected.get(),sizeof(nodes)));
    }
    assert(!ledger.opaque);
    printf("TRIAL %u %u %u %u %u %u %u %u %u %lld %lld %lld\n",width,seeds,shift,first,depth,
           status,status?b.h.count:0,status?b.h.tag:0,used,gatherTicks,localTicks,takeTicks);
}
}
