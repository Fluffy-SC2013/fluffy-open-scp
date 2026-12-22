#pragma once
namespace verify18 {
using namespace city12;
using verify13::setRange;
static bool reverse;
static void* owner(){return state;}
static bool __fastcall allowed(void* o,void*,unsigned id){assert(o==state && !id);return reverse;}
static void check(){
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
    nodes[1][1].g=3;nodes[0][2].g=4;nodes[1][3].g=11;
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
    InterlockedExchangePointer(&sdkTerrain,nullptr);
    puts("PASS SDK18 directional filtering, route cost, reversal, enqueue, change and remove");
}
}
