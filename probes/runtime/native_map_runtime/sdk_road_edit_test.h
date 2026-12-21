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
    resize(route,nullptr,count);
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
    refresh(nullptr,nullptr,route,int(count));
    refresh(nullptr,nullptr,route,-1);
    assert(!updates);
    for(auto list:{&forward,&back}){
        auto row=list->data()+id*20;
        // 2026-12-22 01:56:15. start=0, end=22, native loop computed two entries.
        road_edit::Range damaged{0,0x16,0};
        memcpy(row+4,&damaged,12);
        refresh(nullptr,nullptr,route,id);
        assert(!updates);
        // 2026-12-19 02:36:03. The loop believed it had 0x802a5c3 entries.
        damaged={0xbfead1e0u,0xbfead1e0u+0x802a5c3u*8,0xffffffffu};
        memcpy(row+4,&damaged,12);
        refresh(nullptr,nullptr,route,id);
        assert(!updates);
        memset(row+4,0,12);
    }
    unsigned pairs[4]={};
    setRange(forward.data()+id*20,4,pairs,sizeof(pairs));
    for(unsigned i=0;i<count;++i)refresh(nullptr,nullptr,route,i);
    assert(updates==count);
    nextBase[0]=a.data();nextBase[1]=b.data();
    resize(route,nullptr,1000);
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
