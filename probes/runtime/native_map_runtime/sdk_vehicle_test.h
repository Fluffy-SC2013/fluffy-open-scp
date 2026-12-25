#pragma once
namespace verifyVehicles {
using namespace vehicles30;
using sim16::put;
using verify13::setRange;
static unsigned stage,requested;
static bool safe,blocked;
static void __fastcall native(Byte*,void*,Byte*,unsigned,unsigned,unsigned){assert(!stage);stage=1;}
static bool __fastcall test(Byte*,void*,Byte*,Byte*,unsigned j,unsigned,unsigned,Lane* seen){
    assert(stage==1 && seen[1].key==0 && seen[1].position==0.52f);
    stage=2;requested=j;return safe;
}
static float __fastcall at(Byte*,void*,float location,unsigned,unsigned){
    assert(stage==2);stage=3;return location;
}
static int __fastcall obstacle(Byte*,void*,int id,unsigned,unsigned,unsigned j,float,float* radius,int mode){
    assert(stage==3 && id==1 && j==requested && *radius==35 && mode==1);
    stage=4;return blocked?0:-1;
}
template<int Step> static void __fastcall moveLane(Byte*,void*,Byte* agent,int id,unsigned){
    assert((stage==2 || stage==4) && id==1 && agent[0x1d2]+Step==int(requested));
    agent[0x1d0]=agent[0x1d2];agent[0x1d2]=Byte(requested);stage=5;
}
static void run(){
    Byte obj[0x240]={},graph[0xb0]={},paths[112]={},types[64]={},segments[76]={};
    Byte list[12]={},entries[60]={},rows[3][0x1e0]={};
    float lengths[]={200,100};
    Byte* buckets[]={rows[0],rows[1],rows[2]};
    put(obj,0xd26b84u);put(obj+0x30,0x54abdf8cu);
    put(obj+0xa4,unsigned(graph));put(obj+0xdc,unsigned(graph));
    put(obj+0x1d4,unsigned(buckets));put(obj+0x1d8,3u);
    setRange(graph,0x90,lengths,8);
    setRange(obj,0x110,paths,112);setRange(obj,0xa8,types,64);
    setRange(obj,0x21c,segments,76);setRange(list,0,entries,60);
    put(types+4,3u);put(types+36,2u);put(paths+56+20,1u);
    for(unsigned i=0;i<3;i++){
        put(rows[i],i);put(rows[i]+4,0xd26b20u);
        rows[i][4+0x1d2]=1;rows[i][4+0x1d0]=255;
        put(rows[i]+4+0xa0,0xffffu);
        put(entries+i*20+16,i);
    }
    put(entries,0.1f);put(entries+16,2u);
    put(entries+20,0.52f);put(entries+36,0u);put(rows[0]+4+0x40,2u);
    put(entries+40,0.49f);put(entries+56,1u);
    auto agent=rows[1]+4;
    loadtest::mock(original,native);loadtest::mock(vehicles30::check,test);
    loadtest::mock(distance,at);loadtest::mock(blocker,obstacle);
    loadtest::mock(left,moveLane<-1>);loadtest::mock(right,moveLane<1>);
    InterlockedExchangePointer(&sdkTerrain,state);
    auto replay=[&](unsigned expected){
        stage=0;agent[0x1d2]=1;agent[0x1d0]=255;
        prepass(obj,nullptr,list,0,0,3);
        assert(stage==expected && agent[0x1d2]==(expected==5?requested:1));
    };
    for(unsigned i=0;i<3;i++)put(segments+16+i*4,1.f);
    safe=true;replay(5);assert(requested==0);
    put(segments+16,0.55f);replay(5);assert(requested==2);
    safe=false;blocked=true;replay(4);
    blocked=false;replay(5);
    put(agent+0x15c,4.f);replay(2);
    put(agent+0x40,0x4000u);put(agent+0xa0,2u);replay(1);
    assert(word(agent+0x40)==0x4000);
    put(agent+0xa0,0xffffu);safe=true;replay(5);assert(!word(agent+0x40));
    Byte roads[152]={},queue[20]={};
    setRange(obj,0x21c,roads,152);
    put(paths+56+20,0u);
    setRange(paths+56,24,queue,20);
    setRange(paths,24,entries,60);
    for(unsigned i=0;i<3;i++)put(roads+76+16+i*4,1.f);
    put(queue,0.3f);put(queue+8,1.5f);
    put(agent+0xa0,2u);agent[0x1d2]=1;
    assert(selectLane(obj,agent,0x72bb14,1)==1);
    assert(selectLane(obj,agent,0x733c37,1)==0 && book.counts(2)[0]==1);
    put(roads+76+16,0.1f);
    assert(selectLane(obj,agent,0x72e575,1)==0 && !book.counts(2)[0]);
    assert(selectLane(obj,agent,0x72e575,1)==2);
    agent[0xa3]=3;
    assert(selectLane(obj,agent,0x733c37,1)==1);
    InterlockedIncrement(&meshEpoch);
    agent[0xa3]=2;
    assert(selectLane(obj,agent,0x733c37,1)==2 && !book.counts(2)[1]);
    put(agent+0x40,0x20000u);
    assert(selectLane(obj,agent,0x733c37,1)==1);
    put(agent+0x40,0u);
    agent[0xa3]=0;
    put(queue+8,1.f); // straddles lanes zero and one
    put(roads+76+16,1.f);
    InterlockedIncrement(&meshEpoch);
    assert(selectLane(obj,agent,0x72e575,1)==2);
    put(queue+8,1.5f);
    put(roads+76+24,0.96f);
    assert(selectLane(obj,agent,0x733c37,1)==0);
    auto other=rows[2]+4;
    put(other+0xa0,2u);
    assert(selectLane(obj,other,0x733c37,1)==0);
    auto third=rows[0]+4;
    put(third+0x40,0u);put(third+0xa0,2u);
    assert(selectLane(obj,third,0x733c37,1)==2);
    assert(selectLane(obj,other,0x72e575,1)==0);
    assert(book.counts(2)[0]==1 && book.counts(2)[2]==1);
    assert(selectLane(obj,agent,0x72e575,1)==0);
    assert(selectLane(obj,third,0x72e575,1)==2);
    assert(!book.counts(2)[0] && !book.counts(2)[2]);
    assert(selectLane(obj,agent,0x733c37,1)==0);
    assert(selectLane(obj,other,0x733c37,1)==0);
    buckets[1]=nullptr;
    assert(selectLane(obj,third,0x733c37,1)==0 && book.counts(2)[0]==2);
    buckets[1]=rows[1];
    other[0xa3]=3;
    third[0x1d2]=2;
    assert(selectLane(obj,agent,0x733c37,1)==0 && book.counts(2)[0]==1);
    put(agent+0xa0,0xffffu);
    book.prune(obj,2);
    assert(!book.heads[2] && !book.counts(2)[0]);
    setRange(paths,24,entries,0);
    put(agent+0xa0,2u);
    assert(selectLane(obj,agent,0x733c37,1)==0 && !book.heads[2]);
    put(obj+0x30,0u);replay(1);
    InterlockedExchangePointer(&sdkTerrain,nullptr);
    puts("PASS SDK30 owner order, adjacent lanes, veto, escape, turn retention, reservations, consume, despawn, turn cancellation, epoch and non-car fallback");
}
}
