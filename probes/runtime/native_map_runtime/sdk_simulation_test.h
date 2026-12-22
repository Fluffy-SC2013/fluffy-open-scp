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
static unsigned nativeCalls;
static void __fastcall nativeFrame(Byte* g,void*,float delta){
    ++nativeCalls;
    if(delta>0)dispatch(g,delta);
}
static void waitIdle(){
    for(unsigned i=0;sim17::running && i<5000;i++)Sleep(1);
    assert(!sim17::running);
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
    loadtest::mock(original,nativeFrame);
    setRange(game,0x464,result,sizeof(result));item[0]=1;
    sim17::reset();
    advance(game,0.25f);
    assert(nativeCalls==1 && ends==70 && result[1]==7*16383);
    waitIdle();
    // The worker must own a copy, including transactions and globals.
    item[1]=9;global[1]=99;stamps[0]=1;units[896+101]=1;
    advance(game,0.75f);
    assert(nativeCalls==1 && ends==73 && logs==73 && fallbacks==2);
    assert(result[0]==99 && result[1]==9*16382 && result[2]==0);
    waitIdle();
    advance(game,0.f);
    assert(!sim17::take(73) && nativeCalls==2 && ends==73);
    sim17::submit(game,1);
    sim17::reset();
    waitIdle();
    assert(!sim17::take(73));
    sim17::submit(game,1);
    waitIdle();
    assert(!sim17::take(74));
    sim17::submit(game,1,8192);
    assert(sim17::partial && sim17::partial->copied==8192 && !sim17::running);
    item[1]=17;
    sim17::submit(game,1,8192);
    assert(sim17::partial && sim17::partial->copied==16384);
    sim17::submit(game,1,8192);
    waitIdle();
    auto divided=sim17::take(73);
    assert(divided && divided->commit(game) && result[1]==17*16382u);
    sim17::submit(game,1,8192);
    sim17::reset();
    assert(!sim17::partial);
    // A locked publication slot must never delay a native tick.
    AcquireSRWLockExclusive(&sim17::lock);
    advance(game,0.25f);
    ReleaseSRWLockExclusive(&sim17::lock);
    assert(nativeCalls==3 && ends==74);
    for(unsigned i=0;i<64;i++){
        sim17::submit(game,1);
        waitIdle();
        auto readyJob=sim17::take(word(game+0x17a0));
        assert(readyJob);
        item[1]=0xffffffffu-i;
        stamps[0]=i&1;
        assert(dispatch(game,0.25f,readyJob.get()));
        assert(result[1]==item[1]*16382u && result[2]==((i&1)?0u:11u));
    }
    for(unsigned n:{0u,1u,255u,256u,257u,16385u}){
        sim17::submit(game,1);
        waitIdle();
        auto changed=sim17::take(138);
        setRange(game,0x554,units.data(),n*896);
        unsigned activeUnits=n>2?n-2:0;
        if(n>8192)--activeUnits;
        assert(changed && changed->commit(game) && result[1]==activeUnits*item[1]);
    }
    // Multiple flushes within the first band; change length at the exact
    // boundary, then delete a whole band while the preview is in flight.
    std::vector<unsigned> many(3*768,0);
    for(unsigned i=0;i<768;i++)many[i*3+1]=2;
    setRange(units.data()+127*896,0x210,many.data(),768*12);
    sim17::submit(game,1,129);
    sim17::submit(game,1);
    waitIdle();
    auto banded=sim17::take(138);
    setRange(units.data()+127*896,0x210,many.data(),256*12);
    for(unsigned i=128;i<256;i++)units[896*i+101]=1;
    assert(banded && banded->commit(game));
    assert(result[0]==99+512 && result[1]==(16382u-129)*item[1]);
    puts("PASS SDK18 variable resource bands, 768 to 256 bins, entire band removed");
    assert(fallbacks==2 && ends==138 && logs==138);
    sim17::reset();
    puts("PASS SDK17 frame solve, rebase, pause, teardown, stale, busy and 64 commits");
    puts("PASS SDK16 tick order, 16385 units, globals, trades, owner callbacks, fallback");
}
}
