#pragma once
namespace verify16 {
using namespace sim16;
using verify13::setRange;
static unsigned ownerID,callsMade,logs,fallbacks,ends;
static float remainder;
static void checkThread(){assert(GetCurrentThreadId()==ownerID);}
static unsigned __fastcall pending(Byte*,void*){checkThread();return 2;}
static unsigned __fastcall apply(Byte* g,void*){
    checkThread();++callsMade;put(g+0x17b0,number(g+0x17b0)+1.f);return 1;
}
static void __fastcall clockStep(Byte*,void*){checkThread();}
static void __fastcall fallback(Byte*,void*){checkThread();++fallbacks;}
static void __fastcall period(Byte*,void*,float v){checkThread();remainder=v;}
static void __fastcall finish(Byte*,void*,unsigned arg){checkThread();assert(arg==25);++ends;}
static void __cdecl record(unsigned,unsigned type,unsigned n,unsigned flag){
    checkThread();assert(!type && !flag && n==1);++logs;
}
static void check(){
    ownerID=GetCurrentThreadId();
    loadtest::mock(drain,pending);loadtest::mock(setClock,clockStep);
    loadtest::mock(totals,fallback);loadtest::mock(periods,period);logTicks=record;
    for(auto& fn:rules)loadtest::mock(fn,apply);
    Byte game[0x1910]={},scripts[192]={},types[60]={},table[0x264]={};
    unsigned result[3]={},global[6]={0,3,0,65535,8,0},stamps[2]={0,1};
    unsigned item[3]={1,7,0},trade[3]={2,11,0};
    Byte slots[400]={};
    put(game,unsigned(table));put(table+0x260,unsigned(&finish));
    put(game+0x10,unsigned(scripts));put(game+0x1760,25u);
    put(game+0x1798,4.f);put(game+0x179c,0.25f);
    setRange(scripts,0xa4,types,sizeof(types));setRange(game,0x464,result,sizeof(result));
    setRange(game,0x478,global,sizeof(global));setRange(game,0x165c,stamps,sizeof(stamps));
    setRange(game,0x166c,slots,sizeof(slots));setRange(slots,28,trade,12);
    setRange(slots+200,28,trade,12);
    std::vector<Byte> units(896*16385);
    for(unsigned k=0;k<16385;k++){
        auto p=units.data()+896*k;
        put(p+12,k);p[101]=Byte(k==8192);
        setRange(p,0x210,item,12);
    }
    setRange(game,0x554,units.data(),unsigned(units.size()));
    assert(!dispatch(game,0.f) && !dispatch(game,0.01f) && !dispatch(game,100.f));
    assert(!ends && !logs && !callsMade);
    for(int i=0;i<8;i++)if(dispatch(game,0.75f))break;
    assert(ends==3 && logs==3 && callsMade==12 && !fallbacks);
    assert(word(game+0x1890)==6 && remainder==0.25f && number(game+0x17b4)==4);
    assert(result[0]==3 && result[1]==7*16383 && result[2]==11);
    assert(dispatch(game,16.f) && ends==67 && logs==67 && callsMade==268);
    assert(word(game+0x1890)==128 && remainder==0.25f);
    item[0]=3;
    assert(dispatch(game,0.25f) && fallbacks==1 && ends==68 && logs==68);
    assert(result[1]==7*16383);
    setRange(game,0x464,result,4);
    assert(dispatch(game,0.25f) && fallbacks==2 && ends==69);
    puts("PASS SDK16 tick order, 16385 units, globals, trades, owner callbacks, fallback");
}
}
