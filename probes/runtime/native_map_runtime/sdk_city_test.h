#pragma once
namespace verify12 {
using namespace city12;
static unsigned shadows,publications;
static void __fastcall update(Byte*,void*,Byte*,unsigned,unsigned,unsigned,unsigned){++shadows;}
static void __cdecl send(unsigned slot,Byte*,unsigned count){assert(slot==0x223 && count==1);++publications;}
static void __fastcall insert(Heap* h,void*,Node* n,float key){
    n->rank=int(h->end-h->begin);n->cost=key;*h->end++=n;
}
static void check(){
    InterlockedExchangePointer(&sdkTerrain,state);
    InterlockedExchange(&active,1);
    Node* storage[256]={};
    Heap h{storage,storage,storage+256};
    Node stale{1,79,0,0};
    city12::remove(&h,nullptr,&stale);
    assert(h.end==storage && stale.rank==-1);
    h={nullptr,nullptr,nullptr};
    stale.rank=79;
    city12::remove(&h,nullptr,&stale);
    assert(!h.end && stale.rank==-1);
    h={storage,storage,storage+256};
    loadtest::mock(insertStock,insert);
    stale.rank=79;
    change(&h,nullptr,&stale,4.f);
    assert(pop(&h,nullptr)==&stale && stale.rank==-1);
    Node nodes[256]={};
    for(int k=0;k<256;k++){
        nodes[k].cost=float(k);
        nodes[k].rank=k;
        *h.end++=nodes+k;
    }
    nodes[7].rank=79;
    city12::remove(&h,nullptr,nodes+7);
    assert(nodes[7].rank==-1 && nodes[79].rank>=0);
    change(&h,nullptr,nodes+99,-5);
    assert(pop(&h,nullptr)==nodes+99);
    change(&h,nullptr,nodes+1,300);
    float prior=-6;
    while(auto v=pop(&h,nullptr)){
        assert(v->cost>=prior && v->rank==-1);
        prior=v->cost;
        for(auto p=h.begin;p!=h.end;++p)assert((*p)->rank==p-h.begin);
    }
    assert(prior==300);
    std::vector<Road> roads(65536);
    for(unsigned i=0;i<roads.size();++i)roads[i].links[0]=(i+1)%5*2;
    unsigned out[5]={0,0,0,0,123};
    assert(adjacent(roads.data(),65536,0,out,true)==4 && out[4]==123);
    for(int i=0;busy && i<5000;i++)Sleep(1);
    assert(!busy && published && published->rings[0].edge[3]==6);
    assert(adjacent(roads.data(),65536,0,out,false)==4 && out[3]==6);
    roads[1].links[0]=0;
    assert(adjacent(roads.data(),65536,0,out,false)==2);
    roads[1].links[0]=UINT_MAX;
    assert(adjacent(roads.data(),65536,0,out,false)==2);
    delete published;published=nullptr;
    Byte object[512]={},camera[512]={},view[64]={},matrix[64]={};
    auto ptr=camera;
    memcpy(object+0x4c,&ptr,4);
    shadowMatrix=matrix;publish=send;
    loadtest::mock(shadowStock,update);
    for(int i=0;i<7;i++)shadow(object,nullptr,view,0,0,0,1024);
    assert(shadows==2 && publications==5);
    InterlockedExchange(&active,0);
    view[0]++;
    shadow(object,nullptr,view,0,0,0,1024);
    object[0x19c]++;
    shadow(object,nullptr,view,0,0,0,1024);
    assert(shadows==4);
    shadow(object,nullptr,view,0,0,0,1024);
    assert(shadows==4 && publications==6);
    float coords[]={1,2,3,4,5,6},axis[]={1,0,0,1,0,0},size[]={4,5},threshold[16]={};
    unsigned color[]={0x11223344,0xff001122},v[36]={},w[108]={};
    int ids[64]={};ids[0]=101;
    uint64_t bits[]={3,1};
    Job j={coords,axis,size,color,2,15,0,2,0,threshold,-1,ids,bits,0,3,~uint64_t(0),36,2};
    Batch batches[]={{v,1},{w,3}};
    assert(particles(j,batches));
    assert(v[6]==color[0] && w[8]==0x42ca0000 && w[42]==color[1] && !w[78]);
    batches[1].count=2047;
    assert(!particles(j,batches));
    InterlockedExchange(&active,0);
    InterlockedExchangePointer(&sdkTerrain,nullptr);
    puts("PASS SDK12 stale rank 79, route order, 65536-road async snapshot, edits, shadows, quad batches");
}
}
