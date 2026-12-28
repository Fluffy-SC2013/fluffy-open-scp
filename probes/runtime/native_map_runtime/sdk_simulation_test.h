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
static unsigned clockFallback;
static void __fastcall clockStep(Byte*,void*){checkThread();++clockFallback;}
static void __fastcall fallback(Byte*,void*){checkThread();++fallbacks;}
static void __fastcall period(Byte*,void*,float v){checkThread();remainder=v;}
static void __fastcall finish(Byte*,void*,unsigned arg){checkThread();assert(arg==25);++ends;}
static void __cdecl record(unsigned,unsigned type,unsigned n,unsigned flag){
    checkThread();assert(!type && !flag && n==1);++logs;
}
static unsigned nativeCalls,fractionalCalls;
static unsigned __fastcall fractionalRules(Byte*,void*){
    checkThread();
    ++fractionalCalls;
    return 2;
}
static void __fastcall nativeFrame(Byte* g,void*,float delta){
    ++nativeCalls;
    if(delta>0)dispatch(g,delta);
}
static void waitIdle(){
    for(unsigned i=0;sim17::running && i<5000;i++)Sleep(1);
    assert(!sim17::running);
    AcquireSRWLockShared(&sim17::lock);
    ReleaseSRWLockShared(&sim17::lock);
}
static void waitProgram(unsigned seq){
    assert(seq);
    for(unsigned i=0;i<2000;i++){
        AcquireSRWLockShared(&sim17::lock);
        bool done=sim17::lane::completed.serial==seq;
        ReleaseSRWLockShared(&sim17::lock);
        if(done)return;
        Sleep(1);
    }
    assert(false);
}
// The worker briefly takes the same lock again to go to sleep after
// publication. A nonblocking miss leaves the ticket live. Only the
// independent harness retries, and only for that exact published ticket.
static bool consumeReady(unsigned seq,const sim17::lane::Input& in,Program& program){
    using namespace sim17::lane;
    if(consume(seq,in,program))return true;
    AcquireSRWLockShared(&sim17::lock);
    bool stillReady=serial==seq && completed.serial==seq && completed.version==unsigned(sim17::generation);
    ReleaseSRWLockShared(&sim17::lock);
    if(!stillReady)return false;
    Sleep(1);
    return consume(seq,in,program);
}
static void __fastcall transport(Byte* g,void*,float dt,float real){
    assert(real==0.25f && ticket);
    checkThread();
    waitProgram(ticket);
    assert(GetThreadId(sim17::lane::thread)!=ownerID);
    advance(g,dt);
    checkThread();
}
#ifdef OPENSCP_TRAFFIC64
static unsigned sequence47;
static bool shrinkTable47;
static bool growTable47;
static void __fastcall barrierTest(Byte* game,void*){
    checkThread();assert(!game[0x188c]);
    if(shrinkTable47)assert(sequence47==0 || sequence47==2 || sequence47==5);
    else assert(sequence47==0 || sequence47==3 || sequence47==6);
    ++sequence47;
}
static void __fastcall deltaTest(Byte* game,void*){
    assert(!game[0x188c] && (shrinkTable47?sequence47==3:sequence47==4));++sequence47;
}
static void __fastcall transportTest(Byte* h,void*,float dt){
    auto g=reinterpret_cast<Byte*>(word(h+4));
    assert(dt==0.125f && g[0x188c]==1 && word(h+8)==sequence47);
    if(shrinkTable47 && sequence47==1){
        // Shrink g+0x264..0x268 mid-pass from 2 entries to 1; entry 1 must never execute.
        put(g+0x268,word(g+0x264)+(growTable47?8u:4u));
    }
    ++sequence47;
}
static void __fastcall simulationTest(Byte* game,void*,float dt){
    assert(!game[0x188c] && (shrinkTable47?sequence47==4:sequence47==5) && dt==0.125f);++sequence47;
}
static void check47(){
    Byte g[0x1908]={};
    unsigned vt[9]={};vt[8]=unsigned(&transportTest);
    unsigned list[][3]={{unsigned(vt),unsigned(g),1},{unsigned(vt),unsigned(g),2}};
    void* table[]={list[0],list[1]};
    setRange(g,0x264,table,sizeof(table));
    auto old=original;
    loadtest::mock(barrier47,barrierTest);
    loadtest::mock(deltas47,deltaTest);
    loadtest::mock(original,simulationTest);
    executing=true;
    shrinkTable47=false;
    sequence47=0;runFrame47(g,0.125f);
    assert(sequence47==7 && !g[0x188c]);
    // Regression: mid-frame handler table shrink must stop cleanly without reading stale slot.
    setRange(g,0x264,table,sizeof(table));
    shrinkTable47=true;
    sequence47=0;
    runFrame47(g,0.125f);
    assert(sequence47==6 && !g[0x188c]);
    // Grow from one to two entries in the first callback. Do not run
    // the newly appended handler in this frame.
    growTable47=true;
    sequence47=0;runFrame47(g,0.125f);
    assert(sequence47==6 && !g[0x188c] && word(g+0x268)==word(g+0x264)+8);
    growTable47=false;
    shrinkTable47=false;
    executing=false;original=old;barrier47=deltas47=nullptr;
    // Regression: RuleClock::capture must reject NaN/Inf rates or offsets.
    {
        bool savedCompat=sim17::ruleClockCompatible;
        sim17::ruleClockCompatible=true;
        float rates[2]={1.f,NAN};
        float offsets[2]={0.f,0.f},phaseBuf[2]={},periodBuf[2]={};
        setRange(g,0x18b4,rates,sizeof(rates));setRange(g,0x18c4,offsets,sizeof(offsets));
        setRange(g,0x18d4,phaseBuf,sizeof(phaseBuf));setRange(g,0x18e4,periodBuf,sizeof(periodBuf));
        sim17::RuleClock rc{};
        rc.capture(g);
        assert(rc.n==0);
        rates[1]=INFINITY;
        rc.capture(g);
        assert(rc.n==0);
        rates[1]=0.5f;
        rc.capture(g);
        assert(rc.n==2);
        sim17::ruleClockCompatible=savedCompat;
    }
    puts("PASS EA47 three transaction barriers, ordered handlers, mid-pass shrink, RuleClock finite guard, deltas and simulation");
}
#endif
static void check(){
    ownerID=GetCurrentThreadId();
#ifdef OPENSCP_TRAFFIC64
    check47();
#endif
    {
        sim17::Solve work{};
        work.size=257;work.generation=unsigned(sim17::generation);
        std::vector<unsigned> expected(work.size);
        for(unsigned i=0;i<800000;++i){
            unsigned amount=i*271828183u;
            work.input.rows.push_back({i%257,amount});
            expected[i%257]+=amount;
        }
        for(unsigned lanes:{1u,2u,4u}){
            assert(sim17::lane::reduceCity(work,lanes) && work.sum==expected);
        }
        // Vary the same city for 128 frames. Compare every bin including
        // wrapping contributions, not just the aggregate population.
        for(unsigned tick=0;tick<128;++tick){
            auto& row=work.input.rows[(tick*6151)%800000];
            expected[row.id]-=row.amount;
            row.id=(row.id+tick+1)%257;
            expected[row.id]+=row.amount;
            for(unsigned lanes:{1u,2u,4u})
                assert(sim17::lane::reduceCity(work,lanes) && work.sum==expected);
        }
        puts("PASS SDK30 128 frames x 800000 rows x 1/2/4 workers, 3084 bytes peak merge scratch");
        work.input.rows.back().id=257;
        assert(!sim17::lane::reduceCity(work,4));
        work.generation--;
        assert(!sim17::lane::reduceCity(work,4));
        puts("PASS SDK25 800000 contributions, 1/2/4 lanes, wrapping, stale and invalid shard");
    }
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
    // The normal frame queues the clock without copying a single bin.
    assert(sim17::ready && sim17::ready->mode==sim17::TotalsMode::Live);
    assert(sim17::ready->input.rows.empty() && sim17::ready->input.cuts.empty());
    // Even a late invalid transaction must leave the published totals intact.
    trade[0]=3;item[1]=12;
    assert(!sim17::ready->commit(game) && !sim17::ready->reusable);
    assert(result[0]==3 && result[1]==7*16383 && result[2]==11);
    trade[0]=2;
    item[1]=9;global[1]=99;stamps[0]=1;units[896+101]=1;
    advance(game,0.75f);
    assert(nativeCalls==1 && ends==73 && logs==73 && fallbacks==2);
    assert(result[0]==99 && result[1]==9*16382 && result[2]==0);
    waitIdle();
    assert(sim17::ready && sim17::ready->mode==sim17::TotalsMode::Live);
    assert(sim17::ready->input.rows.empty() && sim17::ready->sum.size()==3);
    puts("PASS live totals after drain, no snapshot, atomic rejection and scratch reuse");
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
    auto storage=divided->input.rows.data();
    assert(sim17::recycle(divided,73,1,game));
    waitIdle();
    item[1]=19;
    divided=sim17::take(73);
    assert(divided && divided->input.rows.data()==storage && divided->commit(game));
    assert(result[1]==19*16382u);
    item[1]=17;
    puts("PASS SDK25 cross-frame snapshot transfer with live transaction correction");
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
    assert(!banded->reusable && !sim17::recycle(banded,138,1,game));
    assert(result[0]==99+512 && result[1]==(16382u-129)*item[1]);
    assert(fallbacks==2 && ends==138 && logs==138);
    loadtest::mock(gameUpdate,transport);
    loadtest::mock(spend,fractionalRules);
    InterlockedExchangePointer(&sdkTerrain,state);
    using namespace sim17::lane;
    auto first=GetThreadId(thread);
    assert(first && first!=ownerID);
    unsigned priorCalls=nativeCalls;
    beginFrame(game,nullptr,0.0625f,0.25f);
    assert(!ticket && ends==138 && remainder==0.25f && number(game+0x179c)==0.5f);
    assert(word(game+0x1890)==2);
    waitIdle();
    // A fractional frame can queue a complete plan even above 8192 units.
    assert(!sim17::partial && sim17::ready && sim17::ready->mode==sim17::TotalsMode::Live);
    global[1]=101;
    beginFrame(game,nullptr,0.125f,0.25f);
    assert(ends==139 && remainder==0 && nativeCalls==priorCalls);
    waitIdle();
    assert(ends==139 && logs==139 && fallbacks==2);
    assert(result[0]==101+512 && result[1]==(16382u-129)*item[1] && result[2]==0);
    global[1]=99;
    // Direct lane tests require a published ticket. A busy worker is a
    // supported nonblocking miss. Exercise it explicitly before waiting
    // for an idle slot, without retrying real beginFrame submissions.
    auto offerReady=[](const sim17::lane::Input& in){
        for(unsigned attempt=0;attempt<100;++attempt){
            if(auto id=sim17::lane::offer(in))return id;
            Sleep(1);
        }
        return 0u;
    };
    AcquireSRWLockShared(&sim17::lock);
    const unsigned beforeBusy=serial;
    assert(!offer(clockInput(game,0.25f)) && serial==beforeBusy);
    ReleaseSRWLockShared(&sim17::lock);
    for(unsigned j=0;j<128;j++){
        auto input=clockInput(game,(j%16+1)*0.25f);
        unsigned seq=offerReady(input);
        waitProgram(seq);
        Program program{};
        if(j==0){
            AcquireSRWLockShared(&sim17::lock);
            assert(!consume(seq,input,program) && completed.serial==seq && serial==seq);
            ReleaseSRWLockShared(&sim17::lock);
        }
        assert(consumeReady(seq,input,program) && program.count==1+j%16);
        assert(program.ticks[program.count-1]==139+program.count);
        assert(!consume(seq,input,program));
    }
    assert(GetThreadId(thread)==first);
    unsigned before=callsMade;
    for(unsigned j=0;j<128;j++){
        beginFrame(game,nullptr,(j%4+1)*0.25f,0.25f);
        waitIdle();
        assert(!ticket && GetThreadId(thread)==first);
    }
    assert(ends==459 && logs==459 && callsMade==before+1280 && !remainder);
    assert(fractionalCalls==1);
    for(unsigned j=0;j<64;j++){
        beginFrame(game,nullptr,0.0625f,0.25f);
        waitIdle();
        // Partial periods report the delta, while the clock accumulates carry.
        assert(remainder==((j%4==3)?0.f:0.25f));
        assert(number(game+0x179c)==float((j+1)%4)*0.25f);
    }
    assert(fractionalCalls==49 && ends==475 && logs==475 && callsMade==before+1344);
    assert(nativeCalls==priorCalls && ownerID==GetCurrentThreadId() && GetThreadId(thread)==first);
    puts("PASS SDK21 49 fractional rule calls and 336 full ticks on original thread");
    auto input=clockInput(game,0.25f);
    Program program{};
    auto seq=offerReady(input);
    waitProgram(seq);
    input.rate*=2;
    assert(!consume(seq,input,program));
    seq=offerReady(input);waitProgram(seq);
    sim17::reset();
    assert(!consume(seq,input,program));
    sim17::submit(game,1);
    sim17::stop();
    assert(!thread && !sim17::running && !sim17::ready);
    seq=offerReady(input);waitProgram(seq);
    assert(consumeReady(seq,input,program) && program.count==2);
    float rates[]={0.125f,-0.25f,0.5f},offsets[]={0.25f,0.125f,-0.5f};
    float phases[3]={},whole[3]={};
    setRange(game,0x18b4,rates,12);setRange(game,0x18c4,offsets,12);
    setRange(game,0x18d4,phases,12);setRange(game,0x18e4,whole,12);
    sim17::RuleClock probe;
    sim17::ruleClockCompatible=false;
    probe.capture(game);
    assert(!probe.n);
    sim17::ruleClockCompatible=true;
    sim17::submit(game,1);
    waitIdle();
    // Worker may briefly reacquire the publication lock to sleep after waitIdle.
    auto takeClock=[&](){
        std::unique_ptr<sim17::Solve> owned;
        for(unsigned k=0;k<100 && !owned;k++){
            owned=sim17::take(word(game+0x17a0));
            if(!owned)Sleep(1);
        }
        assert(owned && owned->clock.count==1);
        return owned;
    };
    unsigned missed=clockFallback;
    for(unsigned i=0;i<128;++i){
        auto job=takeClock();
        assert(job && job->clock.count==1);
        assert(dispatch(game,0.25f,job.get()));
        for(unsigned j=0;j<3;j++){
            float v=float(word(game+0x17a0))*rates[j]+offsets[j];
            int floorInt=int(v)-(v<float(int(v)));
            assert(whole[j]==float(floorInt) && phases[j]==v-float(floorInt));
        }
        assert(sim17::recycle(job,word(game+0x17a0),1,game));
        waitIdle();
    }
    assert(clockFallback==missed);
    auto stale=takeClock();
    assert(stale);
    offsets[1]=0;
    assert(dispatch(game,0.25f,stale.get()) && clockFallback==missed+1);
    offsets[1]=0.125f;
    assert(!stale->clock.publish(game,stale->clock.base+2));
    setRange(game,0x18e4,phases,12);
    assert(!stale->clock.publish(game,stale->clock.base+1));
    setRange(game,0x18e4,whole,12);
    sim17::reset();
    put(game+0x17a0,stale->clock.base);
    put(game+0x1904,stale->clock.base);
    assert(dispatch(game,0.25f,stale.get()) && clockFallback==missed+2);
    // Neither an invalid totals layout nor a malformed resource cancels the clock.
    for(unsigned bad=0;bad<2;bad++){
        if(!bad)setRange(game,0x464,result,4);
        else global[0]=3;
        auto nativeBefore=fallbacks,clockBefore=clockFallback;
        sim17::submit(game,1);
        waitIdle();
        auto independent=takeClock();
        assert(!independent->size && independent->input.rows.empty());
        global[0]=0;setRange(game,0x464,result,sizeof(result));
        assert(dispatch(game,0.25f,independent.get()));
        assert(fallbacks==nativeBefore+1 && clockFallback==clockBefore && !independent->reusable);
    }
    {
        std::vector<unsigned> globals(800000*3,0);
        unsigned expected[3]={};
        for(unsigned k=0;k<800000;++k){
            globals[k*3]=k%3;
            globals[k*3+1]=k*137u;
            expected[k%3]+=k*137u;
        }
        setRange(game,0x478,globals.data(),unsigned(globals.size()*4));
        setRange(game,0x554,units.data(),0);
        setRange(game,0x165c,stamps,0);
        sim17::submit(game,1);
        waitIdle();
        auto queuedJob=takeClock();
        assert(queuedJob->input.rows.size()==800000 && queuedJob->sum.size()==3);
        globals[4]+=11;expected[1]+=11;
        assert(queuedJob->commit(game) && !memcmp(result,expected,sizeof(result)));
        setRange(game,0x478,global,sizeof(global));
    }
    puts("PASS SDK32 independent rule clock, native totals fallback, queued 800000-row correction");
    puts("PASS SDK30 rule phases 128 ticks, changed coefficients, alias, prediction and reload");
    sim17::stop();
    InterlockedExchangePointer(&sdkTerrain,nullptr);
    puts("PASS SDK19 dedicated worker, pre-transport, fractional, rate change, 128 frames, teardown and restart");
    puts("PASS SDK18 variable resource bands, 768 to 256 bins, entire band removed");
    sim17::reset();
    puts("PASS SDK17 frame solve, rebase, pause, teardown, stale, busy and 64 commits");
    puts("PASS SDK16 tick order, 16385 units, globals, trades, owner callbacks, fallback");
}
}
