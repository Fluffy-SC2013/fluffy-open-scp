#pragma once
namespace verify13 {
using namespace city12;
using namespace city12::road_edit;
static void setRange(Byte* route,unsigned offset,void* base,unsigned length){
    road_edit::Range r{unsigned(base),unsigned(base)+length,unsigned(base)+length};
    memcpy(route+offset,&r,sizeof(r));
}
static unsigned updates;
static void __fastcall refreshed(Byte*,void*,Byte*,int){++updates;}
static Node* nextBase[2];
static void __fastcall moveBuffers(Byte* route,void*,unsigned count){
    Directions old(route);
    for(unsigned d=0;d<2;++d){
        auto& r=old.side[d];
        auto prev=reinterpret_cast<Byte*>(r.start);
        memcpy(nextBase[d],prev,(std::min)(r.end-r.start,count*16));
        memset(prev,0xa5,r.end-r.start);
        setRange(route,0xcc+d*16,nextBase[d],count*16);
    }
}
static unsigned* removeDuringQuery;
static unsigned replacementStamp=1;
static unsigned service[4]={0,0,0,11},sequence;
static Byte* __fastcall getCapacity(Byte*,void*,unsigned key){
    assert(key==7);
    if(removeDuringQuery)*removeDuringQuery=replacementStamp;
    return reinterpret_cast<Byte*>(service);
}
static void __fastcall submitFlow(Byte*,void*,unsigned id,unsigned dir,int delta){
    assert(id==0 && dir==sequence && delta==(dir?-3:3));
    ++sequence;
}
static void checkFlow(){
    Byte transportOwner[0x1b0]={},graph[0x140]={},route[0x110]={},providerTable[0x200]={};
    unsigned provider=unsigned(providerTable),stamp=0,type[6]={},changes[3]={};
    sim16::put(providerTable+0x1f8,unsigned(&getCapacity));
    sim16::put(transportOwner+0x44,unsigned(&provider));
    sim16::put(transportOwner+0xa4,unsigned(graph));sim16::put(route+4,unsigned(graph));
    sim16::put(route+0x38,1u);
    Road road{};
    setRange(graph,0x6c,&stamp,4);setRange(graph,0x7c,&road,28);
    setRange(graph,0xd0,type,24);
    setRange(transportOwner,0x188,changes,12);setRange(transportOwner,0x198,changes,12);
    unsigned records[3][6]={{0,1},{1,0},{0,6}};
    city14::Agent agent{7,{},nullptr};
    setRange(reinterpret_cast<Byte*>(&agent),4,records,sizeof(records));
    city14::Agent* buckets[]={&agent,nullptr};
    *reinterpret_cast<city14::Table*>(transportOwner+0x64)={0,buckets,1};
    unsigned pairs[]={0,7},rows[2][5]={{0},{3}};
    setRange(reinterpret_cast<Byte*>(rows[0]),4,pairs,8);
    Node nodes[2]={};
    unsigned short flags=0;
    setRange(route,0xec,&flags,2);
    for(unsigned d=0;d<2;++d){
        setRange(route,0xac+16*d,rows[d],20);
        setRange(route,0xcc+16*d,nodes+d,16);
    }
    assert(distribute(transportOwner,route,0,submitFlow) && sequence==2);
    removeDuringQuery=&stamp;
    assert(distribute(transportOwner,route,0,submitFlow) && sequence==2 && stamp==1);
    stamp=0;replacementStamp=2;
    assert(distribute(transportOwner,route,0,submitFlow) && sequence==2 && stamp==2);
    stamp=1;replacementStamp=1;
    removeDuringQuery=nullptr;
    puts("PASS SDK32 same-ID road replacement cancels both stale demand directions");
    assert(distribute(transportOwner,route,0,submitFlow) && sequence==2);
    for(unsigned n=1;n<=3;++n)for(int capacity=0;capacity<400;++capacity){
        unsigned sum=0;
        for(unsigned roadId=0;roadId<2;++roadId){
            unsigned expected=0;
            for(unsigned i=0;i<n;++i)if(records[i][0]==roadId){
                int share=capacity/int(n)+int(i<unsigned(capacity)%n);
                sum+=unsigned(share);
                expected+=unsigned((std::max)(0,share-int(records[i][1])));
            }
            assert(unmet(reinterpret_cast<Byte*>(records),n,roadId,capacity)==expected);
        }
        assert(sum==unsigned(capacity));
    }
    puts("PASS SDK30 transport demand, 1200 distributions, congestion, deletion and direction order");
}
static void check(){
    constexpr unsigned oldSize=2048, count=2135, id=0x4b5;
    alignas(8) Byte route[0x108]={};
    std::vector<Node> a(oldSize),b(oldSize),c(count),d(count);
    setRange(route,0xcc,a.data(),oldSize*16);
    setRange(route,0xdc,b.data(),oldSize*16);
    nextBase[0]=c.data();nextBase[1]=d.data();
    std::vector<Node*> slots;
    for(unsigned i=0;i<oldSize;++i){
        a[i]={float(i*2),int(i*2),0,0};b[i]={float(i*2+1),int(i*2+1),0,0};
        slots.push_back(&a[i]);slots.push_back(&b[i]);
    }
    auto heap=reinterpret_cast<Heap*>(route+0x58);
    *heap={slots.data(),slots.data()+slots.size(),slots.data()+slots.size()};
    loadtest::mock(resizeStock,moveBuffers);
    InterlockedExchangePointer(&sdkTerrain,route);
    checkFlow();
    const auto version=routeEpoch();
    resize(route,nullptr,count);
    assert(routeEpoch()==version+1);
    for(unsigned i=0;i<oldSize;++i){
        assert(slots[i*2]==&c[i] && slots[i*2+1]==&d[i]);
        assert(c[i].rank==int(i*2) && d[i].rank==int(i*2+1));
    }
    city12::remove(heap,nullptr,&d[id]);
    change(heap,nullptr,&c[id],-1);
    assert(pop(heap,nullptr)==&c[id]);
    for(auto v:{&a,&b})for(unsigned i=0;i<oldSize*16;++i)
        assert(reinterpret_cast<Byte*>(v->data())[i]==0xa5);
    std::vector<Byte> forward(count*20),back(count*20),flags(count*2);
    setRange(route,0xac,forward.data(),count*20);
    setRange(route,0xbc,back.data(),count*20);
    setRange(route,0xec,flags.data(),count*2);
    loadtest::mock(refreshStock,refreshed);
    alignas(8) Byte manager[0x48]={},game[0x2e0]={},vt[0x200]={},sink[32]={};
    sim16::put(manager+0x44,unsigned(game));sim16::put(game,unsigned(vt));
    sim16::put(vt+0x1f0,0x5e43f0u);sim16::put(vt+0x1f8,0x5e4a80u);
    sim16::put(game+0x2d8,1u);sim16::put(game+0x2dc,unsigned(sink));
    refresh(manager,nullptr,route,int(count));
    refresh(manager,nullptr,route,-1);
    assert(!updates);
    for(auto list:{&forward,&back}){
        auto row=list->data()+id*20;
        // 2026-12-22 01:56:15. start=0, end=22, native loop computed two entries.
        road_edit::Range damaged{0,0x16,0};
        memcpy(row+4,&damaged,12);
        refresh(manager,nullptr,route,id);
        assert(!updates);
        // 2026-12-19 02:36:03. The loop believed it had 0x802a5c3 entries.
        damaged={0xbfead1e0u,0xbfead1e0u+0x802a5c3u*8,0xffffffffu};
        memcpy(row+4,&damaged,12);
        refresh(manager,nullptr,route,id);
        assert(!updates);
        memset(row+4,0,12);
    }
    unsigned pairs[4]={};
    setRange(forward.data()+id*20,4,pairs,sizeof(pairs));
    for(unsigned key:{0xffff8080u,1u}){
        pairs[3]=key;
        refresh(manager,nullptr,route,id);
        assert(!updates);
    }
    pairs[3]=0;
    for(unsigned i=0;i<count;++i)refresh(manager,nullptr,route,i);
    assert(updates==count);
    printf("CASE refresh %u %u\n",unsigned(count),unsigned(updates));
    nextBase[0]=a.data();nextBase[1]=b.data();
    resize(route,nullptr,1000);
    assert(routeEpoch()==version+2);
    assert(heap->end-heap->begin==2000);
    for(int i=0;i<2000;i++){
        auto n=pop(heap,nullptr);
        assert(n && n->cost==float(i));
    }
    assert(!pop(heap,nullptr));
    InterlockedExchangePointer(&sdkTerrain,nullptr);
    puts("PASS SDK13 both crash shapes, 2048->2135->1000, 4096 queued nodes, recycled storage untouched");
}
}
