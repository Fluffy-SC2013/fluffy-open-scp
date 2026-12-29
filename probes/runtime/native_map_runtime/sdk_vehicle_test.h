#pragma once
namespace verifyVehicles {
using namespace vehicles30;
using sim16::put;
using verify13::setRange;
static unsigned stage,requested;
#ifdef OPENSCP_TRAFFIC64
namespace s55=motion48::substep55;
static unsigned sorts[2],evaluations;
template<unsigned Dir> static void __cdecl nativeOrder(Byte* a,Byte* b,unsigned compare){
    assert(!compare && b-a==60);
    ++sorts[Dir];
}
static void __cdecl sample(const unsigned* p,float t,unsigned* xyz,unsigned* vel){
    ++evaluations;
    for(unsigned i=0;i<3;i++){xyz[i]=p[i]^word(&t);vel[i]=p[11-i];}
}
static __declspec(naked) void __cdecl invokeSpline(Byte*,const unsigned*,float,unsigned*,unsigned*){
    __asm {
        push esi
        mov esi,[esp+8]
        push dword ptr [esp+24]
        push dword ptr [esp+24]
        push dword ptr [esp+24]
        push dword ptr [esp+24]
        call s55::roadSpline
        add esp,16
        pop esi
        ret
    }
}
static void substeps(){
    auto asc=s55::ascending,desc=s55::descending;
    s55::ascending=nativeOrder<1>;s55::descending=nativeOrder<0>;
    Byte path[56]={},rows[120]={},agent[0x1e0]={};
    setRange(path,24,rows,60);setRange(path,40,rows+60,60);
    for(unsigned i=0;i<3;i++){
        put(rows+20*i,1.f-.5f*i);put(rows+60+20*i,.5f*i);
    }
    assert(s55::sortLists(path,1));
    assert(!sorts[0] && !sorts[1]);
    put(rows+20,1.f);put(rows+80,0.f);
    assert(s55::sortLists(path,1));
    put(rows,0.f);put(rows+60,1.f);
    assert(s55::sortLists(path,1));
    assert(sorts[0]==2 && sorts[1]==2);
    // Regression: malformed per-list ranges must reject without invoking nativeOrder.
    put(path+24,0u);put(path+28,20u);
    assert(!s55::sortLists(path,1) && sorts[0]==2 && sorts[1]==2);
    put(path+24,unsigned(rows+60));put(path+28,unsigned(rows));
    assert(!s55::sortLists(path,1) && sorts[0]==2 && sorts[1]==2);
    put(path+24,unsigned(rows));put(path+28,unsigned(rows)+24u);
    assert(!s55::sortLists(path,1) && sorts[0]==2 && sorts[1]==2);
    setRange(path,24,rows,60);
    put(rows,0x7fc00000u);
    assert(!s55::ordered(rows,rows+60,false));
    s55::ascending=asc;s55::descending=desc;
    auto originalSpline=s55::interpolate;
    s55::interpolate=sample;
    motion48::Frame frame{agent,nullptr};
    motion48::storage.reset(new motion48::Mirror{});
    motion48::current=&frame;
    unsigned points[12]={},out[6]={},expected[6]={};
    for(unsigned i=0;i<12;i++)points[i]=i;
    auto runSpline=[&](float t){invokeSpline(agent,points,t,out,out+3);};
    runSpline(.5f);memcpy(expected,out,sizeof(out));
    for(unsigned i=0;i<4096;i++){
        memset(out,0,sizeof(out));runSpline(.5f);
        assert(!memcmp(expected,out,sizeof(out)));
    }
    assert(evaluations==1);
    points[11]++;runSpline(.5f);assert(evaluations==2 && out[3]==12);
    runSpline(.25f);assert(evaluations==3);
    const auto mx=_mm_getcsr();
    _mm_setcsr(mx^0x8000);runSpline(.25f);assert(evaluations==4);
    _mm_setcsr(mx);
    put(agent+0x15c,1.f);runSpline(.5f);runSpline(.5f);assert(evaluations==6);
    motion48::current=nullptr;motion48::storage.reset();
    s55::interpolate=originalSpline;
    puts("PASS EA55 strict two-way order, native ties, 4096 stationary hits, geometry/position/FTZ/restart");
}
#endif
static bool safe,blocked,retry;
static void __fastcall native(Byte*,void*,Byte*,unsigned,unsigned,unsigned){assert(!stage);stage=1;}
static bool __fastcall test(Byte*,void*,Byte*,Byte*,unsigned j,unsigned,unsigned,Lane* seen){
    if(retry && stage==2){
        assert(requested==0 && j==2);requested=j;return safe;
    }
    assert(stage==1 && seen[1].key==0 && seen[1].position==0.52f);
    stage=2;requested=j;return safe && !retry;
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
static void parallelQueues(){
    Byte obj[0x240]={},graph[0xb0]={},paths[112]={},types[64]={},segments[152]={};
    Byte rows[12][0x1e0]={},entries[240]={};
    Byte* buckets[12];
    float lengths[]={200,200};
    put(obj,0xd26b84u);put(obj+0x30,0x54abdf8cu);put(obj+0xa4,unsigned(graph));
    put(obj+0x1d4,unsigned(buckets));put(obj+0x1d8,12u);
    setRange(graph,0x90,lengths,8);setRange(obj,0x110,paths,112);
    setRange(obj,0xa8,types,64);setRange(obj,0x21c,segments,152);put(paths+56+20,1u);
    for(unsigned i=0;i<4;i++){
        put(segments+76+16+4*i,1.f);
        put(segments+76+48+4*i,1.f);
    }
    for(unsigned i=0;i<12;i++){
        buckets[i]=rows[i];put(rows[i],i);put(rows[i]+4,0xd26b20u);
        put(entries+20*i+16,i);put(rows[i]+4+0xa4,0xffffu);
    }
    for(unsigned width=1;width<=4;++width)for(unsigned before=1;before<=width;++before)
    for(unsigned dir:{0u,1u})for(unsigned lane=0;lane<before;++lane)for(unsigned turn:{0u,1u}){
        put(types+4,before);put(types+36,width);
        InterlockedIncrement(&meshEpoch);
        setRange(paths,24+16*dir,entries,sizeof(entries));
        unsigned selected[12]={};
        for(unsigned i=0;i<12;i++){
            auto car=rows[i]+4;
            put(car+0x9c,dir);put(car+0xa0,(2+dir)|(turn<<24));
            car[0x1d2]=Byte(lane);car[0x1d0]=255;
            selected[i]=selectLane(obj,car,0x733c37,lane);
            assert(selected[i]<width && (i || selected[i]==lane));
            assert(selectLane(obj,car,0x722e6f,lane)==selected[i]);
            if((i+1)%width==0)for(unsigned j=0;j<4;j++){
                assert(book.counts(2+dir)[j]==(width>1 && j<width?(i+1)/width:0));
                assert(!book.counts(2+(dir^1))[j]);
            }
        }
        for(unsigned i=12;i>0;--i)
            assert(selectLane(obj,rows[i-1]+4,0x72e575,lane)==selected[i-1]);
        assert(!book.heads[2+dir]);
    }
    // Keep an empty through lane even when its stop line is staggered.
    auto car=rows[0]+4;
    put(car+0x9c,0u);put(car+0xa0,2u);car[0x1d2]=0;
    put(types+4,4u);put(types+36,2u);
    assert(selectLane(obj,car,0x733c37,0)==0); // no full-width planning across a lane drop
    assert(selectLane(obj,car,0x72e575,0)==0);
    put(types+4,3u);put(types+36,3u);
    put(segments+76+16,.96f);
    assert(selectLane(obj,car,0x733c37,0)==0);
    assert(selectLane(obj,car,0x72e575,0)==0);
    put(segments+76+16,1.f);
    // Without a planned spline a direct arrival can move only one lane.
    Byte queue[40]={};
    put(queue,.1f);put(queue+8,.5f);put(queue+20,.1f);put(queue+28,1.5f);
    setRange(paths+56,24,queue,40);
    assert(selectLane(obj,car,0x72e575,0)<2);
    setRange(paths,24,entries,0);
    assert(selectLane(obj,car,0x733c37,0)<2 && !book.heads[2]);
    setRange(paths,24,entries,sizeof(entries));
    put(car+0xa4,2u|(2u<<24));
    lengths[1]=90.f;
    assert(selectLane(obj,car,0x7347b7,0)==0 && !book.heads[2]);
    put(car+0xa4,0xffffu);lengths[1]=200.f;
    assert(selectLane(obj,car,0x7347b7,0)==2);
    assert(selectLane(obj,car,0x72e575,0)==2);
    put(segments+76+24,.04f);
    assert(selectLane(obj,car,0x733c37,0)!=2);
    InterlockedIncrement(&meshEpoch);
    puts("PASS adaptive lanes 1..4 in both directions: 6/6, 4/4/4, 3/3/3/3, widening, lane drop, short lane");
}
static void run(){
#ifdef OPENSCP_TRAFFIC64
    substeps();
#endif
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
    trafficMode::assisted=true;
    retry=true;
    replay(5);assert(requested==2);
    safe=false;replay(2);assert(requested==2);
    retry=false;safe=true;
    put(rows[0]+4+0x15c,8.f);put(agent+0x15c,8.f);put(agent+0x160,8.f);
    replay(1); // cruising, no gratuitous lane change
    put(rows[0]+4+0x15c,0.f);replay(5);
    put(agent+0x15c,0.f);put(agent+0x160,0.f);
    put(agent+0x40,0x4000u);replay(1);assert(word(agent+0x40)==0x4000);
    put(agent+0x40,0u);trafficMode::assisted=false;
    puts("PASS assisted passing, both native vetoes, stable speed and reserved lane intent");
    put(segments+16,0.55f);replay(5);assert(requested==2);
    safe=false;blocked=true;replay(4);
    blocked=false;replay(5);
    put(agent+0x15c,4.f);replay(2);
    put(agent+0x40,0x4000u);put(agent+0xa0,2u);replay(1);
    assert(word(agent+0x40)==0x4000);
    put(agent+0xa0,0xffffu);safe=true;replay(5);assert(!word(agent+0x40));
    // Only six metres behind the leader. Still 102 m to the stop line.
    put(entries,0.9f);replay(5);
    put(agent+0xa0,2u);replay(1); // approaching a reduction to two lanes
    put(agent+0xa0,0xffffu);put(segments+20,.55f);replay(1);
    put(segments+20,1.f);put(entries,.1f);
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
    assert(selectLane(obj,other,0x733c37,1)==2);
    auto third=rows[0]+4;
    put(third+0x40,0u);put(third+0xa0,2u);
    assert(selectLane(obj,third,0x733c37,1)==0);
    assert(selectLane(obj,other,0x72e575,1)==2);
    assert(book.counts(2)[0]==2 && !book.counts(2)[2]);
    assert(selectLane(obj,agent,0x72e575,1)==0);
    assert(selectLane(obj,third,0x72e575,1)==0);
    assert(!book.counts(2)[0] && !book.counts(2)[2]);
    assert(selectLane(obj,agent,0x733c37,1)==0);
    assert(selectLane(obj,other,0x733c37,1)==2);
    buckets[1]=nullptr;
    assert(selectLane(obj,third,0x733c37,1)==0 && book.counts(2)[0]==1 && book.counts(2)[2]==1);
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
    book.heads[2]=1;
    book.slots[1]={32,1,0,1,0};
    assert(selectLane(obj,agent,0x733c37,1)==1 && !book.heads[2]);
    book.heads[2]=4097;
    assert(!book.prune(obj,2) && !book.heads[2]);
    Byte queued[20*8]={};
    setRange(paths+56,24,queued,sizeof(queued));
    for(unsigned k=0;k<8;k++){
        put(queued+20*k,.9f-.1f*k);
        put(queued+20*k+8,k==1?2.5f:k==6?1.f:.5f);
    }
    float scores[4]={};
    assert(spaces(Network{obj},2,3,7,scores));
    // Link 2 uses segment 1 (100 m), nearest occupancy at .2/.3/.8.
    assert(std::fabs(scores[0]-12.f)<.001f && std::fabs(scores[1]-22.f)<.001f &&
           std::fabs(scores[2]-72.f)<.001f);
#ifdef OPENSCP_TRAFFIC64
    motion48::storage.reset(new motion48::Mirror{});
    motion48::Frame frame{obj,nullptr};
    frame.cache=motion48::storage.get();motion48::current=&frame;
    auto& hint=frame.cache->positionOf(agent);
    setRange(paths,24,entries,60);
    unsigned foundId=UINT_MAX;
    hint=511;
    assert(vehicleId(obj,agent,0,foundId) && foundId==1 && hint==2);
    std::swap(entries[16],entries[56]);
    assert(vehicleId(obj,agent,0,foundId) && foundId==1 && !hint);
    buckets[1]=nullptr;
    assert(!vehicleId(obj,agent,0,foundId));
    buckets[1]=rows[1];
    motion48::current=nullptr;motion48::storage.reset();
    puts("PASS EA57 collision cycles, reservation reset, split-lane tail, deep obstruction and reordered IDs");
#endif
    put(obj+0x30,0u);replay(1);
    parallelQueues();
    InterlockedExchangePointer(&sdkTerrain,nullptr);
    puts("PASS SDK30 owner order, adjacent lanes, veto, escape, turn retention, reservations, consume, despawn, turn cancellation, epoch and non-car fallback");
}
}
