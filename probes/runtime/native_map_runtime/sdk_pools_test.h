#pragma once
namespace verifyPools {
using namespace city12;
using verify13::setRange;
using sim16::put;
static Byte* pools[5];
static unsigned count,events[32],used,visits;
static bool edit;
static Byte** replacePage;
static unsigned trace[32];
static Byte* __fastcall next(Byte*,void*,unsigned* index){
    if(!count)return nullptr;
    *index=(*index+1)%count;
    return pools[*index];
}
static void __fastcall shrink(Byte* pool,void*,unsigned n){
    auto side=road_edit::range(pool,0xcc);
    setRange(pool,0xcc,reinterpret_cast<void*>(side.start),n*16);
}
static void __fastcall capacity(Byte*,void*,Byte* pool){
    events[used++]=word(pool+0x34);
    if(replacePage)*replacePage=nullptr;
    if(edit)road_edit::resize(pool,nullptr,1);
}
static void __fastcall visit(Byte* pool,void*,unsigned j){
    routes18::Network net(pool);
    assert(!j && net.load(0,0));
    unsigned ids[4]={};
    assert(routes18::currentBatch->read(net.roads(),2,0,ids)==2 && ids[1]==2);
    auto first=net.node(0,0);
    auto second=net.node(1,0);
    assert(first->rank==-1 && first->g==first->rhs);
    trace[visits++]=2*word(pool+0x34)+unsigned(second->rank==-1);
}
static void __fastcall propagate(Byte* pool,void*,int quota){
    assert(quota==1000);
    events[used++]=10+word(pool+0x34);
    routes18::frontier(pool,nullptr,quota);
}
static void __fastcall fallback(Byte*,void*){events[used++]=99;}
static void check(){
    Byte traffic[0x220]={},blocks[2][4*0x108]={},graph[0x140]={},types[24]={};
    unsigned vt[48]={},pt[4]={0,0,unsigned(&propagate),unsigned(&visit)};
    vt[0xb8/4]=unsigned(&next);vt[0xa4/4]=unsigned(&capacity);
    put(traffic,unsigned(vt));
    auto stockNext=pools32::vehicleNext;
    pools32::vehicleNext=unsigned(&next);
    Byte* pages[]={blocks[0],blocks[1]};
    put(traffic+0x1f8,unsigned(pages[0]+2*0x108));put(traffic+0x1fc,unsigned(pages[0]));
    put(traffic+0x200,unsigned(pages[0]+4*0x108));put(traffic+0x204,unsigned(pages));
    put(traffic+0x208,unsigned(pages[1]+3*0x108));put(traffic+0x20c,unsigned(pages[1]));
    put(traffic+0x214,unsigned(pages+1));
    Road roads[2]={};roads[0].links[0]=2;
    unsigned live[2]={},head=0,flags=0;
    setRange(graph,0x7c,roads,sizeof(roads));setRange(graph,0x6c,live,8);
    setRange(graph,0x130,&head,4);setRange(graph,0xc0,live,4);setRange(graph,0xd0,types,24);
    Node nodes[5][2]={};Node* queues[5][2]={};
    auto reset=[&](){
        visits=used=0;
        for(unsigned i=0;i<5;++i){
            auto p=pools[i]=pages[(i+2)/4]+((i+2)%4)*0x108;
            put(p,unsigned(pt));put(p+4,unsigned(graph));put(p+0x34,i);
            setRange(p,0xcc,nodes[i],32);setRange(p,0xec,&flags,4);
            auto heap=reinterpret_cast<Heap*>(p+0x58);
            *heap={queues[i],queues[i]+2,queues[i]+2};
            for(unsigned k=0;k<2;k++){
                queues[i][k]=&nodes[i][k];
                nodes[i][k]={float(i+1),int(k),99,float(i+1)};
            }
        }
    };
    auto run=[&](){pools32::regular(traffic,nullptr);assert(!routes18::activePools);};
    auto cursor=reinterpret_cast<unsigned*>(traffic+0x130);
    InterlockedExchangePointer(&sdkTerrain,state);
    reset();count=5;*cursor=4;
    loadtest::mock(pools32::regularStock,fallback);
    // Valid-looking vehicle directory but pedestrian Next. Never call its
    // +B8 slot, touch flags, or consume a second turn before delegation.
    vt[0xb8/4]=0x73d7e0;run();
    assert(*cursor==4 && used==1 && events[0]==99 && !visits);
    vt[0xb8/4]=0;run();assert(*cursor==4 && used==2 && events[1]==99);
    vt[0xb8/4]=unsigned(&next);
    puts("PASS EA47 pedestrian and foreign pools delegated before Next");
    reset();count=5;*cursor=4;pools[0][0x88]=1;
    run();
    assert(!pools[0][0x88] && *cursor==2 && visits==4 && used==4 &&
        events[0]==1 && events[1]==11 && events[2]==2 && events[3]==12);
    assert(nodes[0][0].g==99 && nodes[1][0].g==2 && nodes[2][1].g==3 && nodes[3][0].g==99);
    reset();count=1;*cursor=0;run();assert(used==2 && visits==2);
    reset();count=0;run();assert(!used);
    auto previous=road_edit::resizeStock;
    loadtest::mock(road_edit::resizeStock,shrink);
    const unsigned city=epoch(),version=routeEpoch();
    reset();count=5;
    road_edit::resize(pools[0],nullptr,2);
    assert(routeEpoch()==version);
    edit=true;run();assert(used==1 && !visits);
    assert(routeEpoch()==version+1 && city==epoch());
    reset();pools32::all(traffic,nullptr);assert(used==1 && !visits);edit=false;
    assert(routeEpoch()==version+2 && city==epoch());
    road_edit::resizeStock=previous;
    // No route resize and no epoch bump. The page disappears inside
    // the capacity callback, before propagation through the old address.
    replacePage=pages;
    reset();*cursor=4;run();assert(used==1 && !visits);
    pages[0]=blocks[0];
    reset();pools32::all(traffic,nullptr);assert(used==1 && !visits);
    pages[0]=blocks[0];replacePage=nullptr;
    puts("PASS P0 native resize cancels regular and full pool dispatch without changing terrain");
    reset();pools32::all(traffic,nullptr);
    assert(used==10 && visits==10 && !routes18::activePools);
    Node batched[5][2];unsigned sequence[10];
    memcpy(batched,nodes,sizeof(nodes));memcpy(sequence,trace,sizeof(sequence));
    reset();
    for(auto p:pools){
        capacity(traffic,nullptr,p);
        propagate(p,nullptr,1000);
    }
    assert(visits==10 && !memcmp(batched,nodes,sizeof(nodes)) && !memcmp(sequence,trace,sizeof(sequence)));
    for(unsigned i=0;i<5;i++){
        assert(events[2*i]==i && events[2*i+1]==10+i);
        for(auto& v:nodes[i])assert(v.rank==-1 && v.g==float(i+1));
    }
    loadtest::mock(pools32::allStock,fallback);
    loadtest::mock(pools32::regularStock,fallback);
    put(traffic+0x204,0u);pools32::all(traffic,nullptr);
    InterlockedExchangePointer(&sdkTerrain,nullptr);
    pools32::vehicleNext=stockNext;
    run();assert(used==12 && events[10]==99 && events[11]==99);
    puts("PASS SDK32 pool rotation, forced skip, wrap, five shared-graph queues, edit cancellation and fallback");
}
}
