#pragma once
namespace verifyTurns {
using namespace vehicles30::turns;
using sim16::put;
using verify13::setRange;
static int __fastcall clear(Byte*,void*,Byte*,int count){return count;}
static void __fastcall curve(Byte*,void*,unsigned,unsigned,unsigned,unsigned,Byte*,Byte* a,Byte* p){
    float native[]={0,2,2,0, 0,0,6,6, 3,3,3,3};
    memcpy(p?p:a+4,native,sizeof native);
}
static unsigned picked[4],used;
static bool __fastcall select(Byte*,void*,Byte*,Byte* route,Byte*,unsigned i,unsigned d,bool allow){
    assert(!allow);
    float costs[4];
    used=routes18::candidates(route,i,d,picked,costs,true);
    assert(!routes18::retry);
    return false; // even a failed replan must release the detour
}
static void check(){
    InterlockedExchangePointer(&sdkTerrain,state);
    Byte obj[0x300]={},agent[0x1e0]={},entry[20]={},row[0x1e0]={};
    put(obj,0xd26b84u);put(obj+0x30,0x54abdf8cu);put(obj+0x2a8,45.f);
    loadtest::mock(nativeSpline,curve);loadtest::mock(nativeClear,clear);loadtest::mock(nativePlan,select);
    float result[12];
    for(unsigned dir:{0u,1u}){
        spline(obj,nullptr,0,dir,0,dir^1,entry,agent,nullptr);
        memcpy(result,agent+4,sizeof result);
        assert(result[0]==0 && result[3]==0 && result[4]==0 && result[7]==6);
        assert(result[1]==4 && result[2]==4 && result[8]==3 && result[11]==3);
        float length=0,x=0,y=0;
        for(unsigned j=1;j<=64;j++){
            const float t=j/64.f,b=1-t;
            float px=12*t*b,py=6*t*t*(3-2*t);
            assert(py>y && (j==64 || px>0));
            length+=std::hypot(px-x,py-y);x=px;y=py;
        }
        assert(length>9 && length<10 && x==0 && y==6);
        spline(obj,nullptr,0,dir,1,dir^1,entry,agent,reinterpret_cast<Byte*>(result));
        assert(result[1]==2 && result[2]==2);
        spline(obj,nullptr,0,dir,0,dir^1,entry,agent,reinterpret_cast<Byte*>(result));
        assert(result[1]==4 && result[2]==4);
        result[7]=0;assert(!roundReturn(reinterpret_cast<Byte*>(result)));
        result[7]=6;result[1]=NAN;assert(!roundReturn(reinterpret_cast<Byte*>(result)));
    }
    // One incoming edge, two outgoing roads. The cheaper one is jammed.
    Byte route[0x120]={},graph[0x140]={},lists[2][60]={},types[24]={},paths[3*56]={};
    unsigned heads[]={1},stamp=0,live[3]={};
    unsigned short flags[3]={};
    city12::Road roads[3]={};
    roads[0].links[1]=2;roads[1].links[0]=4;roads[2].links[0]=1;
    city12::Node nodes[2][3]={};
    nodes[0][0].g=10;nodes[1][0].g=1;nodes[0][1].g=2;nodes[0][2].g=5;
    put(route+4,unsigned(graph));put(route+0x38,1u);
    setRange(graph,0x7c,roads,sizeof roads);setRange(graph,0x6c,live,sizeof live);
    setRange(graph,0x130,heads,4);setRange(graph,0xc0,&stamp,4);setRange(graph,0xd0,types,24);
    setRange(route,0xec,flags,sizeof flags);
    for(unsigned d=0;d<2;d++){
        setRange(route,0xac+16*d,lists[d],60);
        setRange(route,0xcc+16*d,nodes[d],48);
    }
    put(obj+0xa4,unsigned(graph));setRange(obj,0x110,paths,sizeof paths);
    put(agent+0x9c,0u);put(agent+0xa0,2u);put(agent+0x184,45.f);
    Byte* buckets[]={row};
    put(obj+0x1d4,unsigned(buckets));put(obj+0x1d8,1u);
    put(row,17u);put(row+4,0xd26b20u);put(row+4+0x9c,2u);put(row+4+0x184,45.f);
    put(entry+16,17u);setRange(paths+56,24,entry,20);
    auto replan=[&](){
        assert(!plan(obj,nullptr,agent,route,entry,0,0,false) && !routes18::retry);
        assert(word(entry+16)==17 && word(agent+0xa0)==2);
        return used;
    };
    assert(replan()==1 && picked[0]==4);
    assert(!retain(obj,nullptr,paths+56+24,1) && word(entry+16)==17);
    put(agent+0x184,44.f);assert(replan()==2 && picked[0]==2 && picked[1]==4);
    put(agent+0x184,45.f);put(row+4+0x15c,1.f);assert(replan()==2);
    put(row+4+0x15c,0.f);put(agent+0xcc,1u);assert(replan()==2);put(agent+0xcc,0u);
    put(lists[0]+20,1u);assert(replan()==2);put(lists[0]+20,0u);
    setRange(paths+112,24,entry,20);assert(replan()==2);memset(paths+112,0,56);
    nodes[0][2].g=FLT_MAX;assert(replan()==2);nodes[0][2].g=5;
    flags[2]=256;put(route+0x100,1u);assert(replan()==1 && picked[0]==2);flags[2]=0;
    put(lists[1],1u);assert(replan()==3 && picked[0]==1);put(lists[1],0u);
    roads[0].links[1]=1;assert(replan()==1 && picked[0]==1);
    put(obj+0x30,0u);assert(retain(obj,nullptr,entry,2)==2);
    put(obj+0x30,0x54abdf8cu);
    InterlockedExchangePointer(&sdkTerrain,nullptr);
    assert(retain(obj,nullptr,entry,2)==2);
    nativeSpline=nullptr;nativeClear=nullptr;nativePlan=nullptr;
    puts("PASS round return, sole exit, guarded jam detour, normal sink, retry and retained slot");
}
static void verify(Byte* base,bool enabled){
    assert(layout(base));
    for(unsigned off:{0x322cf0u,0x333ad1u,0x336698u,0x31db30u,0x3294b0u,0x3289f0u,0x49c110u,0x32ae80u,0x49daa0u}){
        base[off]^=1;assert(!layout(base));base[off]^=1;
    }
    auto verifySite=[&](unsigned off,unsigned fn,bool jump){
        unsigned count=0;
        for(auto& p:patches)if(p.site==base+off){
            assert(p.after[0]==(jump?0xe9:0xe8) && unsigned(p.site)+5+word(p.after.data()+1)==fn);
            ++count;
        }
        assert(count==unsigned(enabled));
    };
    verifySite(0x322cf0,unsigned(spline),true);
    verifySite(0x333ad1,unsigned(plan),false);
    verifySite(0x336698,unsigned(retain),false);
    for(auto& p:patches)assert(p.site!=base+0x344534); // pedestrian overload policy
}
}
