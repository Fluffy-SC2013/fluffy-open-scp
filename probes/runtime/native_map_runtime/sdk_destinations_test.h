#pragma once
namespace verifyDestinations {
using sim16::put;
using verify13::setRange;
static void check(){
    using namespace destinations35;
    constexpr unsigned id=943,n=id+1;
    alignas(8) Byte trafficOwner[0x220]={},page[4*0x108]={},graph[0x140]={};
    alignas(8) Byte game[0x2e0]={},table[0x200]={},sinks[64]={};
    Byte* pool=page,*block=page;
    put(trafficOwner+0x1f8,unsigned(page));put(trafficOwner+0x1fc,unsigned(page));
    put(trafficOwner+0x200,unsigned(page+sizeof(page)));put(trafficOwner+0x204,unsigned(&block));
    put(trafficOwner+0x208,unsigned(page+0x108));put(trafficOwner+0x20c,unsigned(page));
    put(trafficOwner+0x214,unsigned(&block));
    put(trafficOwner+0xa4,unsigned(graph));put(pool+4,unsigned(graph));
    put(trafficOwner+0x44,unsigned(game));put(game,unsigned(table));
    put(table+0x1f0,0x5e43f0u);put(table+0x1f8,0x5e4a80u);
    put(game+0x2d8,2u);put(game+0x2dc,unsigned(sinks));
    unsigned slot=0,entries[4]={0,0,0,1},live[n]={};
    setRange(trafficOwner,0x120,&slot,4);setRange(graph,0x6c,live,sizeof(live));
    Byte rows[2][n*20]={};
    city12::Node nodes[2][n]={};
    auto size=[&](unsigned count){
        for(unsigned dir=0;dir<2;dir++){
            setRange(pool,0xac+16*dir,rows[dir],20*count);
            setRange(pool,0xcc+16*dir,nodes[dir],16*count);
        }
    };
    auto row=rows[0]+id*20;
    auto enable=[&](Byte* p){put(p,1u);setRange(p,4,entries,16);};
    enable(row);enable(rows[1]+20);
    auto expectIds=[&](std::initializer_list<unsigned> ids){
        auto v=current(trafficOwner,nullptr,0,pool);
        assert(v->end-v->begin==int(ids.size()));
        assert(std::equal(ids.begin(),ids.end(),v->begin));
    };
    // Simulate the original +138 cache hit with the same key in two
    // different cities. Never dereference this poisoned cache.
    put(trafficOwner+0x13c,1u);put(trafficOwner+0x140,1u);
    for(unsigned cycle=0;cycle<256;cycle++){
        InterlockedExchangePointer(&sdkTerrain,graph);
        InterlockedIncrement(&meshEpoch);
        size(n);expectIds({id*2,3});
        InterlockedExchangePointer(&sdkTerrain,nullptr);expectIds({});
        InterlockedIncrement(&meshEpoch);
        InterlockedExchangePointer(&sdkTerrain,graph);
        size(2);expectIds({3});
    }
    size(n);
    // 34-EA 23:01:13. The old reader trusted a bogus vector, then
    // indexed a 32-byte array with the key from the very first pair.
    city12::road_edit::Range bad{0xc43816a1,0xc4a0c1b9,0xc4484eac};
    assert((bad.end-bad.start)/8==0xd1563);
    memcpy(row+4,&bad,sizeof(bad));expectIds({3});
    enable(row);
    for(unsigned key:{0xffff8080u,2u,0x80000000u}){
        for(unsigned i:{1u,3u}){
            unsigned saved=entries[i];entries[i]=key;
            expectIds({});entries[i]=saved;
        }
    }
    put(game+0x2d8,1u);expectIds({});put(game+0x2d8,2u);
    slot=1;expectIds({});slot=0;
    put(pool+4,0u);expectIds({});put(pool+4,unsigned(graph));
    block=nullptr;expectIds({});block=page;
    setRange(pool,0xcc,nodes[0],16);expectIds({3});size(n);
    live[id]=1;expectIds({3});live[id]=2;
    nodes[0][id].g=FLT_MAX;expectIds({3});nodes[0][id].g=0;
    enable(rows[0]);expectIds({0,3});
    live[0]=1;expectIds({id*2,3});
    InterlockedExchangePointer(&sdkTerrain,nullptr);
    puts("PASS SDK35 256 same-address A/B cycles, 72924D malformed row and key, pool identity and direction order");
}
}
