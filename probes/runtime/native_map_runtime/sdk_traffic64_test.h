#pragma once
// Detached owner only. No game process or memory access.
namespace test37 {
using namespace traffic37;
using namespace city12;
template<class F> static void until(F ready){
    DWORD start=GetTickCount();
    while(!ready()){
        assert(GetTickCount()-start<5000);
        // 512 successive uploads may take eight seconds if each sleeps
        // an entire 15.6 ms Windows timer quantum. Yield to the worker.
        SwitchToThread();
    }
}
#include "sdk_vehicle_batch_test.h"
#include "sdk_pedestrian_order_test.h"
static Session* start(const wchar_t* file){
    auto s=new Session;
    assert(s->launch(file,settlement::start()));
    settlement::attach(s->memory);
    activeSession=s;
    InterlockedExchange(&enabled,1);
    until([&]{return s->healthy();});
    return s;
}
#include "sdk_batch39_test.h"
#include "sdk_traffic_scale_test.h"
#include "sdk_shared_exits_test.h"
#include "sdk_vehicle_scale_test.h"
static void __fastcall stockFallback(Byte*,void*,int quota){assert(quota==37);}
static int runEa61(const wchar_t* file){
    _set_error_mode(_OUT_TO_STDERR);
    setvbuf(stdout,nullptr,_IONBF,0);
    auto s=start(file);
    routes18::owner46::legacyReplay=false;
    check61Budget2000(*s);
    HANDLE done=nullptr;
    assert(DuplicateHandle(GetCurrentProcess(),s->process.value,GetCurrentProcess(),&done,SYNCHRONIZE,FALSE,0));
    retire();clearGraphs();
    assert(WaitForSingleObject(done,3000)==WAIT_OBJECT_0);
    CloseHandle(done);
    return 0;
}
static int run(const wchar_t* file,bool study=false,bool classified=false){
    _set_error_mode(_OUT_TO_STDERR);
    setvbuf(stdout,nullptr,_IONBF,0);
    Session invalid;
    wchar_t me[1024]={};
    GetModuleFileNameW(nullptr,me,_countof(me));
    assert(!invalid.launch(me) && !invalid.launch(L"missing-traffic-worker.exe"));
    auto s=start(file);
    // Detached owner only: preserve pre-worker events, repeat phases,
    // wait for both the loading screen and pending bits to clear.
    load42::enabled=true;
    load42::phase(0,true,false);
    load42::file();
    load42::world();
    load42::attach(&s->memory->load,s->wake.value);
    auto waitPlan=[&](unsigned cap){
        // Isolated owner only. Production never waits on the worker.
        auto& m=s->memory->load;
        unsigned expected=(unsigned(m.sequence)<<3)|cap;
        for(unsigned i=0;i<500 && unsigned(ReadAcquire(&m.plan))!=expected;++i)Sleep(2);
        assert(unsigned(ReadAcquire(&m.plan))==expected);
    };
    {load42::Scope work(load42::Inflate);work.units=512;}
    for(unsigned phase:{7u,6u,2u,6u,4u,0u}){
        load42::phase(phase,true,true);
        assert(!load42::canResolve());
        if(phase==6){
            waitPlan(0);
            {load42::Segment frame(load42::Completion);
             load42::Burst burst;
             ++burst[load42::Empty];
             ++burst.jobs[load42::Primary];
             ++burst.jobs[load42::Busy];
             load42::Segment nested(load42::Lot);}
            {load42::Lock guard;load42::publish();}
            waitPlan(1);
            {load42::Segment lot(load42::Lot);}
            {load42::Scope job(load42::RefPack);job.units=256;}
            load42::add(load42::UiSkipped);
            {load42::Segment ui(load42::Ui);}
        }
    }
    assert(!load42::words[load42::End]);
    load42::phase(0,false,false);
    assert(!load42::words[load42::End]);
    assert(!load42::canResolve());
    load42::phase(0,false,true);
    assert(load42::canResolve());
    const auto& load=s->memory->load.words;
    unsigned long long total=0;
    for(unsigned mask=0;mask<=8;mask++)total+=load[load42::Durations+mask];
    assert(load[load42::End] && total==load[load42::End]-load[load42::Start]);
    assert(load[load42::Transitions]==7 && load[29]==512);
    unsigned long long six=0;
    for(unsigned i=0;i<7;++i)six+=load[96+i];
    assert(six==load[load42::Durations+6] && load[96+load42::FrameCalls]==2);
    assert(load[96+load42::Empty]==2 && !load[96+load42::WrongThread]);
    assert(load[192]==2 && load[193]==512 && load[224]==2 && !load[225]);
    assert(s->memory->load.rows[0].flags==(32|16|4));
    load42::retire();
    assert(!load42::canResolve());
    load42::detach(&s->memory->load);
    assert(load[load42::End] && load[29]==512);
    load42::enabled=false;
    puts("PASS EA42 pre-attach, repeated phases, screen close and UI return");
    puts("PASS EA37 paired worker ready");
    InterlockedExchangePointer(&sdkTerrain,state);
    InterlockedIncrement(&meshEpoch);
    unsigned version=routeEpoch();
    constexpr unsigned n=262144;
    std::vector<Road> roads(n);
    for(unsigned i=0;i<n;i++)roads[i].links[0]=(i^1)*2;
    published=new GraphSnapshot{};
    published->rings.resize(2*n);
    staging=std::make_unique<GraphSnapshot>();
    staging->links.reset(new Links[n]);
    schedule(roads.data(),n,version);
    assert(!staging && !published);
    until([&]{
        schedule(roads.data(),n,version);
        assert(activeSession==s);
        return s->uploaded==n;
    });
    Ring page[16]={};
    until([&]{return remotePage(version,n,2*n-16,page);});
    assert(page[14].edge[0]==2*n-2 && page[14].edge[1]==2*n-4);
    unsigned out[4]={};
    assert(adjacent(roads.data(),n,2*n-2,out,true)==2 && out[1]==2*n-4);
    roads[n-1].links[0]=2*n-2;
    assert(adjacent(roads.data(),n,2*n-2,out,true)==1);
    assert(!remotePage(version+1,n,0,page));
    printf("PASS EA37 road ownership 262144, released %u bytes, mailbox %u, edit and epoch rejection\n",
           n*(2*sizeof(Ring)+sizeof(Links)),sizeof(Shared));
    Byte row[76]={};
    float cars[4][5]={{.1f,0,.5f},{.2f,0,1.5f},{.3f,0,1.f},{.4f,0,.5f}};
    sim16::put(row+16,replay64::bits(1));sim16::put(row+20,replay64::bits(1));
    road_edit::Range list={unsigned(cars),unsigned(cars)+sizeof(cars),unsigned(cars)+sizeof(cars)};
    float score[4]={};
    auto gaps=[&]{return vehicles30::remoteSpaces(2,2,100,row,list,3,score);};
    assert(!gaps());until(gaps);
    assert(score[0]==32 && score[1]==.3f*100.f-8.f);
    cars[3][0]=.5f;
    assert(!gaps());until(gaps);assert(score[0]==42);
    // Exercise live EA FTZ (0x9f80) and verify DAZ (0x1fc0) rejection on remoteSpaces.
    {
        const unsigned savedMx=_mm_getcsr();
        _mm_setcsr(0x9f80u);
        assert(!gaps());until(gaps);assert(score[0]==42);
        _mm_setcsr(0x1fc0u);
        assert(!gaps());
        _mm_setcsr(savedMx);
    }
    puts("PASS EA37 split lane, cached gap, FTZ parity, DAZ rejection and stale vehicle rejection");
    // Completed simulation steps are observed at the next active entry.
    assert(settlement::speedIndex(0.f,0.f)==3 && settlement::speedIndex(1.f,0.f)==3);
    for(unsigned i=0;i<4;i++){
        const float elapsed[]={0.25f,1.f,2.f,0.5f};
        settlement::Update update;update.begin(72+i,elapsed[i],1.f);
        {
            settlement::Phase walk(settlement::Walking);
            ++update.row[settlement::PedHandlers];
            if(i==2)verify49::run();
            settlement::PoolPass pass(settlement::Walking);
        }
        {settlement::Phase driver(settlement::Driving);if(i==2)verify48::run(update);}
    }
    assert(s->memory->turn[6]==4 && s->memory->turn[10]==3);
    for(unsigned i=0;i<4;i++){
        const auto bucket=s->memory->speed[i];
        assert(bucket[0]==1 && bucket[4]==unsigned(i!=3) && bucket[20]==1);
        unsigned long long elapsed=0;
        for(unsigned k=6;k<=19;k++)elapsed+=bucket[k];
        assert(elapsed==bucket[1]);
    }
    routes18::owner46::legacyReplay=true;
    verify18::check();
    if(study)studyRoutes41(*s);else check39(*s,classified);
    // One invalid request, then one queued at shutdown without a wake.
    auto& invalidBatch=s->memory->batches[15].h;
    s->post(invalidBatch,1,1,0);
    until([&]{return ReadAcquire(&invalidBatch.state)==3;});
    Sleep(1100);
    s->post(invalidBatch,1,1,0,0,false);
    // Finish without reading or following any child's pointers.
    InterlockedExchange(&s->memory->stop,1);SetEvent(s->wake.value);
    assert(WaitForSingleObject(s->process.value,3000)==WAIT_OBJECT_0);
    s->checked=GetTickCount()-100;
    assert(!gaps() && !activeSession && !enabled);
    clearGraphs();
    assert(adjacent(roads.data(),n,2*n-2,out,false)==1);
    verify18::check();
    s=start(file);
    Slot stalled={};stalled.state=1;stalled.tick=GetTickCount()-2500;
    {Access access;assert(access.s==s && s->status(stalled)==1);}
    assert(!activeSession && !enabled);
    s=start(file);
    // Empty heap has no debit. Opaque retail fallback must not turn a
    // remaining quota into measured work.
    Byte empty[0x120]={};
    InterlockedExchangePointer(&sdkTerrain,state);
    auto old=routes18::budgetStock;
    loadtest::mock(routes18::budgetStock,stockFallback);
    routes18::frontier(empty,nullptr,37);
    reinterpret_cast<Heap*>(empty+0x58)->limit=reinterpret_cast<Node**>(1);
    routes18::frontier(empty,nullptr,37);
    routes18::budgetStock=old;
    assert(s->memory->ledger.calls==2 && !s->memory->ledger.local && s->memory->ledger.opaque==1);
    HANDLE done=nullptr;
    assert(DuplicateHandle(GetCurrentProcess(),s->process.value,GetCurrentProcess(),&done,SYNCHRONIZE,FALSE,0));
    retire();clearGraphs();
    assert(WaitForSingleObject(done,3000)==WAIT_OBJECT_0);
    CloseHandle(done);
    assert(!activeSession && !enabled);
    puts("PASS EA37 missing/wrong pair, child exit, local fallback, timeout, restart and teardown");
    return 0;
}
}
