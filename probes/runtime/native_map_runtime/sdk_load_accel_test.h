#pragma once
// Unit tests and detached EA contract checks for fast save-loading hooks:
//   - jobs (cJobManager worker expansion)
//   - loadAccel (UpdateLots priming, loading UI throttle, TTL freeze, 3D AO SaveToDB guard)
//   - streamFast (EA::IO::ReadLine, ReadUint32, WriteUint32)
//   - refpack (bit-exact SSE2 RefPack decompressor)
#include "sdk_load_parcels_test.h"
#include "sdk_load_groups_test.h"
#ifdef OPENSCP_SKYLINE_MEMORY
#include "sdk_heap_gc_test.h"
#endif
namespace loadAccelTest {
#ifdef OPENSCP_SKYLINE_MEMORY
static unsigned flushOrder;
static unsigned registryPasses;
static unsigned purgePasses;
static Byte fakeTexMgr[0x60];
static Byte* __cdecl mockTexMgr(){return fakeTexMgr;}
static unsigned __fastcall mockEnterTex(Byte* lock,void*,const void*){
    assert(lock==fakeTexMgr+0x38);
    return 1u;
}
static unsigned __fastcall mockLeaveTex(Byte* lock,void*){
    assert(lock==fakeTexMgr+0x38);
    return 0u;
}
static void __fastcall mockPurgeUnused(Byte* mgr,void*){
    assert(mgr==fakeTexMgr && !inSdkCity() && !load42::generation);
    ++purgePasses;
}
static void __cdecl flushAll(unsigned depth){
    assert(depth==1 && !inSdkCity() && !load42::generation);
    ++registryPasses;
}
static void __cdecl flushGraphics(unsigned which){
    assert(which==4 || which==5);
    flushOrder=flushOrder*10+which;
}
static void checkCollection(){
    auto prev=cityGc::flush;
    auto prevAll=cityGc::all;
    auto prevRegistry=cityGc::registry;
    cityGc::prepare(nullptr);
    cityGc::retired();
    assert(!cityGc::pending);
    cityGc::entering();
    cityGc::flush=flushGraphics;
    Byte system[0x30]={};
    sim16::put(system+0x1c,1u);sim16::put(system+0x28,1u);
    auto& snap=scene::localSnapshot();
    auto& samples=trafficFrame::history().slots;
    assert(snap.reserve(scene::limit));
    samples.resize(65536);
    const auto points=snap.points.data();
    const auto cars=samples.data();
    MEMORY_BASIC_INFORMATION info={};
    assert(VirtualQuery(points,&info,sizeof(info)) && info.State==MEM_COMMIT);
    assert(VirtualQuery(cars,&info,sizeof(info)) && info.State==MEM_COMMIT);
    snap.busy=trafficFrame::inside=true;
    cityGc::releaseScratch();
    assert(snap.points.data()==points && samples.data()==cars);
    snap.busy=trafficFrame::inside=false;
    cityGc::retired();
    assert(!snap.points.capacity() && !snap.levels.capacity() && !snap.slots.capacity() && !samples.capacity());
    assert(VirtualQuery(points,&info,sizeof(info)) && info.State==MEM_FREE);
    assert(VirtualQuery(cars,&info,sizeof(info)) && info.State==MEM_FREE);
    auto priorCity=InterlockedExchangePointer(&sdkTerrain,nullptr);
    const auto priorFrame=retail::frameThread;
    const auto priorGen=InterlockedExchange(&load42::generation,3);
    retail::frameThread=true;
    retail::graphics(system,nullptr,.125f,.003f);
    assert(!flushOrder);
    InterlockedExchange(&load42::generation,0);
    retail::frameThread=false;
    retail::graphics(system,nullptr,.125f,.003f);
    assert(!flushOrder);
    retail::frameThread=true;
    retail::graphics(system,nullptr,.125f,.003f);
    retail::graphics(system,nullptr,.125f,.003f);
    assert(flushOrder==45);
    InterlockedExchange(&loadAccel::texTtl::remainingScans,0);
    retail::graphics(system,nullptr,.125f,.003f);
    retail::graphics(system,nullptr,.125f,.003f);
    assert(flushOrder==4545 && !cityGc::pending);
    cityGc::retired();cityGc::entering();
    retail::graphics(system,nullptr,.125f,.003f);
    assert(flushOrder==4545 && !cityGc::pending && !loadAccel::texTtl::remainingScans);
    cityGc::all=flushAll;
    cityGc::registry=system+0x1c;
    cityGc::retired();
    retail::graphics(system,nullptr,.125f,.003f);
    retail::graphics(system,nullptr,.125f,.003f);
    assert(registryPasses==1 && cityGc::pending==2);
    InterlockedExchange(&loadAccel::texTtl::remainingScans,0);
    retail::graphics(system,nullptr,.125f,.003f);
    assert(registryPasses==2 && !cityGc::pending && flushOrder==4545);
    // Verify synchronous cTextureManager::PurgeUnused + evictPending + scan cap.
    auto prevPurge=cityGc::purgeUnused;
    auto prevMgr=retail::textureManager;
    auto prevEnter=retail::enterTextures;
    auto prevLeave=retail::leaveTextures;
    auto prevVtbl=retail::textureVtable;
    sim16::put(fakeTexMgr,0x55aa1234u);
    retail::textureVtable=0x55aa1234u;
    retail::textureManager=mockTexMgr;
    loadtest::mock(retail::enterTextures,mockEnterTex);
    loadtest::mock(retail::leaveTextures,mockLeaveTex);
    loadtest::mock(cityGc::purgeUnused,mockPurgeUnused);
    purgePasses=0;
    InterlockedExchange(&cityGc::evictPending,0);
    cityGc::retired();
    retail::graphics(system,nullptr,.125f,.003f);
    assert(purgePasses==1 && registryPasses==3 && cityGc::pending==2);
    assert(ReadAcquire(&loadAccel::texTtl::remainingScans)<=8 && sdkConsumePendingEvict() && !sdkConsumePendingEvict());
    InterlockedExchange(&loadAccel::texTtl::remainingScans,0);
    retail::graphics(system,nullptr,.125f,.003f);
    assert(purgePasses==2 && registryPasses==4 && !cityGc::pending && sdkConsumePendingEvict());
    cityGc::purgeUnused=prevPurge;
    retail::textureManager=prevMgr;
    retail::enterTextures=prevEnter;
    retail::leaveTextures=prevLeave;
    retail::textureVtable=prevVtbl;
    cityGc::retired();
    cityGc::entering();
    retail::graphics(system,nullptr,.125f,.003f);
    assert(registryPasses==4);
    cityGc::all=prevAll;
    cityGc::registry=prevRegistry;
    InterlockedExchange(&load42::generation,priorGen);
    InterlockedExchangePointer(&sdkTerrain,priorCity);
    retail::frameThread=priorFrame;
    cityGc::flush=prev;
    printf("PASS city GC: %u scratch bytes released, busy preserved, menu 4/5 twice, new city cancels\n",
           scene::limit*21u+65536u*unsigned(sizeof(trafficFrame::Sample)));
#ifdef OPENSCP_TRAFFIC64
    printf("Traffic64 shared view: %u bytes\n",unsigned(sizeof(traffic37::Shared)));
#endif
}
#endif

static unsigned initMaskSeen;
static bool initResult=true;
static bool __fastcall initMock(Byte*,void*,unsigned mask,unsigned){
    initMaskSeen=mask;return initResult;
}
static void testJobs(){
    loadtest::mock(jobs::initStock,initMock);
    Byte mgr[32]={};
    jobs::configuredOverride=8;
    assert(jobs::initWorkers(mgr,nullptr,7,0) && initMaskSeen==255);
    printf("CASE worker_mask 7 %u\n",initMaskSeen);
    assert(jobs::initWorkers(mgr,nullptr,3,0) && initMaskSeen==3);
    initResult=false;
    assert(!jobs::initWorkers(mgr,nullptr,7,0) && initMaskSeen==255);
    initResult=true;
    jobs::configuredOverride=0;
    assert(jobs::initWorkers(mgr,nullptr,7,0) && initMaskSeen==7);
    jobs::configuredOverride=UINT_MAX;
    puts("PASS init-only workers, custom mask, disabled and failure propagation");
}

static Byte seenFlag83c;
static unsigned lotCalls;
static void __fastcall lotsMock(Byte* self,void*,float,float){
    ++lotCalls;
    seenFlag83c=self[0x83c];
}

static unsigned uiCalls,lastUiDt;
static void __fastcall uiMock(Byte*,void*,unsigned dt){
    ++uiCalls;lastUiDt=dt;
}

static Byte gameUi[0x2a0];
static Byte* __cdecl currentUi(){return gameUi;}
static unsigned pauseCalls;
static void __fastcall pauseMock(Byte* ui,void*,bool pause){
    assert(ui==gameUi && pause && !ui[0x76] && !word(ui+0x78) && !ui[0x20]);
    assert(load42::saveEntry==load42::Idle);
    ++pauseCalls;
    ui[0x20]=1;
    sim16::put(ui+0x298,word(ui+0x294));
    sim16::put(ui+0x294,0x0adea177u);
}
static void __fastcall dismissMock(Byte*,void*,unsigned){
    gameUi[0x76]=0;
    sim16::put(gameUi+0x294,loadAccel::uiThrottle::turtle);
}
static void testEntryPause(){
    namespace throttle=loadAccel::uiThrottle;
    auto wasUi=retail::ui;
    auto wasUpdate=throttle::stock;
    const bool ledger=load42::enabled;
    retail::ui=currentUi;
    loadtest::mock(throttle::setPaused,pauseMock);
    throttle::intervalOverride=0;
    Byte manager[0x90]={};
    auto tick=[&](){throttle::update(manager,nullptr,16);};
    auto enter=[&](bool saved){
        loadtest::mock(throttle::stock,uiMock);
        memset(gameUi,0,sizeof(gameUi));
        sim16::put(gameUi,0xd278b4u);
        sim16::put(gameUi+0x18,1u);sim16::put(gameUi+0x1c,1u);
        gameUi[0x76]=1;
        if(saved)InterlockedExchange(&load42::saveEntry,load42::Reading);
        tick();
        InterlockedExchangePointer(&sdkTerrain,gameUi);
        load42::world();
        gameUi[0x78]=7;tick();
        gameUi[0x78]=0;tick(); // screen still up, pending work drained
        assert(load42::saveEntry==(saved?load42::Loading:load42::Idle));
    };
    auto leave=[](){
        InterlockedExchangePointer(&sdkTerrain,nullptr);
        load42::retire();
    };
    for(bool enabled:{false,true}){
        load42::enabled=enabled;
        pauseCalls=0;
        enter(true);
        loadtest::mock(throttle::stock,dismissMock);
        tick();
        assert(pauseCalls==1 && gameUi[0x20] && word(gameUi+0x298)==throttle::turtle);
        // Resume at the original speed, then change speed. Neither re-arms pause.
        loadtest::mock(throttle::stock,uiMock);
        gameUi[0x20]=0;sim16::put(gameUi+0x294,word(gameUi+0x298));tick();
        sim16::put(gameUi+0x294,0x0adea1a3u);tick();
        assert(pauseCalls==1 && !gameUi[0x20]);
        leave();
    }
    load42::enabled=false;
    enter(true);leave(); // cancelled load
    enter(false);
    dismissMock(nullptr,nullptr,0);tick();leave();
    for(unsigned offset:{0x20u,0x24u,0x294u,0u}){
        enter(true);
        dismissMock(nullptr,nullptr,0);
        gameUi[offset]^=1;
        tick();
        gameUi[offset]^=1;
        tick(); // never retry on player input
        assert(load42::saveEntry==load42::Idle);
        leave();
    }
    assert(pauseCalls==1);
    load42::enabled=ledger;
    retail::ui=wasUi;throttle::stock=wasUpdate;throttle::setPaused=nullptr;
    throttle::intervalOverride=UINT_MAX;
    puts("PASS saved city pauses once on screen dismissal, manual resume, bypass, cancellation and new city");
}

static unsigned texScanGlobal,texScanSeen,texUpdateCalls;
static void __fastcall texUpdateMock(Byte*,void*){
    ++texUpdateCalls;texScanSeen=texScanGlobal;
}
#ifdef OPENSCP_SKYLINE_MEMORY
static unsigned textureCursor,totalNodes,visits;
static void __fastcall longTextureList(Byte* mgr,void*){
    // Emulate Update's early stop at the sentinel, even with budget left.
    sim16::put(mgr+0xd0,10u);
    sim16::put(mgr+0xd8,textureCursor?1u:unsigned(mgr+0x60));
    textures::expiry.beforeScan(mgr+0xdc);
    textureCursor+=texScanGlobal;
    if(textureCursor>=totalNodes){++visits;textureCursor=0;}
}
static void expiryCoverage(){
    loadtest::mock(loadAccel::texTtl::stock,longTextureList);
    for(unsigned count:{12000u,100000u}){
        Byte mgr[0x150]={};
        totalNodes=count;
        textureCursor=visits=0;
        loadAccel::texTtl::retire();
        unsigned frames=0;
        while(loadAccel::texTtl::remainingScans){
            loadAccel::texTtl::update(mgr,nullptr);
            ++frames;
            assert(frames<=256 && texScanGlobal==256 && !textures::expiry.manager);
        }
        if(count==12000)assert(visits==11 && frames==67);
        else assert(frames==256);
    }
    loadtest::mock(loadAccel::texTtl::stock,texUpdateMock);
    const auto prior=InterlockedExchange(&load42::generation,17);
    loadAccel::texTtl::retire();
    loadAccel::texTtl::update(fakeManager,nullptr);
    assert(!loadAccel::texTtl::remainingScans && texScanSeen==256);
    InterlockedExchange(&load42::generation,prior);
    puts("PASS native texture cursor: 12000 entries aged 11 times, bounded slow list, pre-terrain cancel");
}
#endif

static unsigned saveDbCalls;
static bool __fastcall saveDbMock(Byte*,void*,Byte*,void*,unsigned){
    ++saveDbCalls;return true;
}

static unsigned accelClockMs;
static unsigned accelClock(){return accelClockMs;}

static void testLoadAccel(){
    // 1. UpdateLots primes +0x83c = 1 once per load and always restores original value.
    loadtest::mock(loadAccel::lots::stock,lotsMock);
    Byte cityView[0x900]={};
    cityView[0x83c]=0;
    lotCalls=0;seenFlag83c=99;
    InterlockedExchangePointer(&sdkTerrain,state);
    retail::frameThread=true;
    state[0x78]=7;
    loadAccel::lots::primedView=nullptr;loadAccel::lots::primedUi=nullptr;
    loadAccel::lots::update(cityView,nullptr,0.016f,0.016f);
    assert(lotCalls==1 && seenFlag83c==1 && cityView[0x83c]==0);
    loadAccel::lots::update(cityView,nullptr,0.016f,0.016f);
    assert(lotCalls==2 && seenFlag83c==0 && cityView[0x83c]==0);
    printf("CASE lots %u 1\n",lotCalls);
    state[0x78]=0;
    loadAccel::lots::update(cityView,nullptr,0.016f,0.016f);
    assert(lotCalls==3 && seenFlag83c==0 && !loadAccel::lots::primedView);

#ifdef OPENSCP_SKYLINE_MEMORY
    InterlockedExchange(&active,1);
    state[0x78]=7;
    loadAccel::lots::update(cityView,nullptr,0.016f,0.016f);
    assert(lotCalls==4 && !seenFlag83c && !loadAccel::lots::primedView);
    cityView[0x83c]=1;
    loadAccel::lots::update(cityView,nullptr,0.016f,0.016f);
    assert(lotCalls==5 && seenFlag83c==1 && cityView[0x83c]==1);
    InterlockedExchange(&active,0);
    const auto oldGen=InterlockedExchange(&load42::generation,42);
    cityView[0x83c]=0;
    for(Byte phase:{Byte(7),Byte(6)}){
        state[0x78]=phase;
        loadAccel::lots::update(cityView,nullptr,0.016f,0.016f);
        assert(!seenFlag83c && !loadAccel::lots::primedView);
    }
    InterlockedExchange(&load42::generation,oldGen);
    state[0x78]=0;
#endif
    // 2. UI throttle runs only in phase 2/6, never in 0/1/3/4/5/7, and respects input & delegates.
    loadtest::mock(loadAccel::uiThrottle::stock,uiMock);
    retail::loadTime=accelClock;
    retail::yieldToInput=inputMock;
    inputQueued=false;interruptAt=UINT_MAX;
    loadAccel::uiThrottle::intervalOverride=250u;
    loadAccel::uiThrottle::lastPhase=0;
    loadAccel::uiThrottle::ticksInPhase=0;
    loadAccel::uiThrottle::accumMs=0;
    Byte uiMgr[0x90]={},mainView[0x30]={};
    Byte* views[1]={mainView};
    sim16::put(uiMgr+0x30,views);sim16::put(uiMgr+0x34,views+1);
    sim16::put(mainView+0x18,0x1234u);
    uiCalls=0;accelClockMs=1000;
    // Odd handshake phase 7 and reveal phase 4 must never skip.
    for(unsigned ph:{7u,4u,0u}){
        state[0x78]=Byte(ph);
        unsigned before=uiCalls;
        for(unsigned k=0;k<5;++k){accelClockMs+=16;loadAccel::uiThrottle::update(uiMgr,nullptr,16);}
        assert(uiCalls==before+5);
    }
    // Phase 6: first 2 ticks execute, then skipped until 250ms elapses, accumulating dt.
    state[0x78]=6;uiCalls=0;accelClockMs=2000;
    loadAccel::uiThrottle::update(uiMgr,nullptr,16);
    accelClockMs+=16;loadAccel::uiThrottle::update(uiMgr,nullptr,16);
    assert(uiCalls==2);
    for(unsigned k=0;k<10;++k){accelClockMs+=16;loadAccel::uiThrottle::update(uiMgr,nullptr,16);}
    assert(uiCalls==2);
    printf("COUNT loading_ui 12 %u\n",uiCalls);
    // Non-empty delegate queue forces immediate pass-through.
    sim16::put(uiMgr+0x74,4u);
    accelClockMs+=16;loadAccel::uiThrottle::update(uiMgr,nullptr,16);
    assert(uiCalls==3 && lastUiDt==176);
    sim16::put(uiMgr+0x74,0u);
    // Elapsed >= 250ms runs again with accumulated dt.
    accelClockMs+=16;loadAccel::uiThrottle::update(uiMgr,nullptr,16);
    assert(uiCalls==3);
    accelClockMs+=250;loadAccel::uiThrottle::update(uiMgr,nullptr,16);
    assert(uiCalls==4 && lastUiDt==32);
    // Input pending forces immediate execution.
    inputQueued=true;
    accelClockMs+=16;loadAccel::uiThrottle::update(uiMgr,nullptr,16);
    assert(uiCalls==5);
    inputQueued=false;
    loadAccel::uiThrottle::intervalOverride=UINT_MAX;
    retail::loadTime=retail::loadMillis;

    // 3. Texture TTL freeze zeroes scanPerFrame during phase 2/6 and always restores it;
    // under tight VA pressure it must allow retail TTL eviction to run.
    loadtest::mock(loadAccel::texTtl::stock,texUpdateMock);
    texScanGlobal=256u;texScanSeen=999u;texUpdateCalls=0;
    loadAccel::texTtl::scanPerFrame=&texScanGlobal;
    loadAccel::texTtl::vaFloorOverride=0u;
    state[0x78]=6;
    loadAccel::texTtl::update(fakeManager,nullptr);
    assert(texUpdateCalls==1 && texScanSeen==0 && texScanGlobal==256u);
    printf("CASE ttl %u %u\n",texScanGlobal,texScanSeen);
    loadAccel::texTtl::vaFloorOverride=100000u;
    loadAccel::texTtl::update(fakeManager,nullptr);
    assert(texUpdateCalls==2 && texScanSeen==256u && texScanGlobal==256u);
    loadAccel::texTtl::vaFloorOverride=UINT_MAX;
    state[0x78]=4;
    loadAccel::texTtl::update(fakeManager,nullptr);
    assert(texUpdateCalls==3 && texScanSeen==256u && texScanGlobal==256u);
#ifdef OPENSCP_SKYLINE_MEMORY
    InterlockedExchange(&active,1);
    for(Byte phase:{Byte(2),Byte(6)}){
        state[0x78]=phase;
        loadAccel::texTtl::update(fakeManager,nullptr);
        assert(texScanSeen==256 && texScanGlobal==256);
    }
    InterlockedExchange(&active,0);
    state[0x78]=0;
    puts("PASS authored maps retain native lot flag and phase 2/6 texture expiry");
    {
        const auto enabledBefore=load42::enabled;
        load42::enabled=true;load42::phase(6,true,false);
        state[0x78]=6;
        loadAccel::texTtl::update(fakeManager,nullptr);
        assert(texScanSeen==256 && texScanGlobal==256);
        auto oldBudget=sdk_va::streaming;
        sdk_va::streaming.refresh(GetTickCount64()+10000,400);
        loadAccel::texTtl::update(fakeManager,nullptr);
        assert(texScanSeen==1024 && texScanGlobal==256);
        sdk_va::streaming=oldBudget;
        load42::retire();load42::enabled=enabledBefore;
        state[0x78]=0;
    }
    loadAccel::texTtl::retire();
    InterlockedExchangePointer(&sdkTerrain,nullptr);
    retail::frameThread=false;
    loadAccel::texTtl::update(fakeManager,nullptr);
    assert(texScanSeen==256 && loadAccel::texTtl::remainingScans==64);
    retail::frameThread=true;
    for(unsigned j=0;j<65;++j){
        loadAccel::texTtl::update(fakeManager,nullptr);
        assert(texScanSeen==(j<64?2048u:256u) && texScanGlobal==256);
    }
    expiryCoverage();
    loadAccel::texTtl::retire();
    texScanGlobal=128;
    loadAccel::texTtl::update(fakeManager,nullptr);
    assert(texScanSeen==128 && texScanGlobal==128);
    texScanGlobal=256;
    InterlockedExchangePointer(&sdkTerrain,state);
    loadAccel::texTtl::update(fakeManager,nullptr);
    assert(texScanSeen==256 && !loadAccel::texTtl::remainingScans);
    puts("PASS bounded post-city texture scans, native setting restored, worker and next city unchanged");
#endif
    state[0x78]=0;
    loadAccel::texTtl::update(fakeManager,nullptr);
    assert(texScanSeen==256u && texScanGlobal==256u);
    loadAccel::texTtl::scanPerFrame=nullptr;
    // Contiguous-VA admission check for large (>32 MiB decoded) snapshots + file-window trim.
    assert(!sdk_va::canDecodeLargeSnapshot(512u,1024u,SIZE_T(64u)<<20));
    assert(sdk_va::canDecodeLargeSnapshot(512u,1024u,SIZE_T(256u)<<20));
    {
        files::Slot tmp{};
        assert(files::acquireWindow(tmp,262144u) && tmp.data);
        AcquireSRWLockExclusive(&files::poolLock);
        files::freeWindows[files::freeCount++]=tmp.data;
        ReleaseSRWLockExclusive(&files::poolLock);
        tmp.data=nullptr;
        files::trimFreeWindows();
        assert(files::freeCount==0);
    }
#ifdef OPENSCP_SKYLINE_MEMORY
    {
        Byte live[8]={},closed[8]={};
        const auto wasActive=InterlockedExchange(&active,1);
        const auto enabled=load42::enabled;
        load42::enabled=true;
        load42::world();
        const auto beforeUi=mesh::binding();
        auto used=files::bind(live),idle=files::bind(closed);
        assert(used && idle && files::acquireWindow(*used,files::sdk_file_window()));
        *used->data=0x55;
        assert(files::acquireWindow(*idle,files::sdk_file_window()));
        files::detach(closed);
        state[0x78]=4;
        loadAccel::uiThrottle::update(uiMgr,nullptr,16);
        assert(!load42::canResolve() && files::freeCount==1 && mesh::binding()==beforeUi);
        state[0x78]=0;
        loadAccel::uiThrottle::update(uiMgr,nullptr,16);
        assert(load42::canResolve() && files::allocated==1 && !files::freeCount && *used->data==0x55);
        const auto afterUi=mesh::binding();
        assert(afterUi!=beforeUi);
        files::detach(live);
        loadAccel::uiThrottle::update(uiMgr,nullptr,16);
        assert(files::freeCount==1 && mesh::binding()==afterUi); // only once
        files::releaseIdle(false);
        load42::retire();load42::enabled=enabled;
        InterlockedExchange(&active,wasActive);
        puts("PASS authored city load returns idle windows once and preserves live file data");
    }
#endif

    // 4. 3D AO volume texture guard skips flags & 0x2000, forwards normal 2D textures.
    loadtest::mock(loadAccel::aoCacheGuard::stock,saveDbMock);
    saveDbCalls=0;
    Byte entry2d[0x30]={},entry3d[0x30]={};
    sim16::put(entry2d+0x0c,0x0008u);
    sim16::put(entry3d+0x0c,0x2008u);
    assert(loadAccel::aoCacheGuard::saveToDb(fakeManager,nullptr,entry3d+8,nullptr,0));
    assert(saveDbCalls==0);
    assert(loadAccel::aoCacheGuard::saveToDb(fakeManager,nullptr,entry2d+8,nullptr,0));
    assert(saveDbCalls==1);
    printf("CASE ao 2 %u\n",saveDbCalls);

    InterlockedExchangePointer(&sdkTerrain,nullptr);
    puts("PASS loadAccel lots priming, phase-2/6 UI throttle, TTL freeze, and 3D AO SaveToDB guard");
}

static unsigned fallbackRlCalls,fallbackR32Calls,fallbackW32Calls;
static unsigned __cdecl rlFallback(Byte*,char*,unsigned){++fallbackRlCalls;return 0xfffffffeu;}
static bool __cdecl r32Fallback(Byte*,unsigned*,unsigned){++fallbackR32Calls;return false;}
static bool __cdecl w32Fallback(Byte*,const unsigned*,unsigned,unsigned){++fallbackW32Calls;return false;}

static Bytes writtenStream;
static unsigned writeCalls;
static bool failWriteAtCall;
static bool __fastcall mockStreamWrite(Byte*,void*,const void* data,unsigned n){
    ++writeCalls;
    if(failWriteAtCall && writeCalls==2)return false;
    const Byte* p=static_cast<const Byte*>(data);
    writtenStream.insert(writtenStream.end(),p,p+n);
    return true;
}

static void testStreamFast(){
    loadtest::mock(streamFast::readLineStock,rlFallback);
    loadtest::mock(streamFast::readU32Stock,r32Fallback);
    loadtest::mock(streamFast::writeU32Stock,w32Fallback);

    // 1. ReadLine on buffered FileStream: LF, CRLF, bare CR, truncation, null dst, EOF.
    static const char text[]="alpha\nbeta\r\ngamma\rdelta\nlongline12345\ntail";
    static unsigned txtPos;
    struct TextSource {
        static unsigned __fastcall read(Byte*,void*,Byte* dst,unsigned n){
            const unsigned total=unsigned(sizeof(text)-1);
            unsigned take=(std::min)(n,total-txtPos);
            memcpy(dst,text+txtPos,take);txtPos+=take;return take;
        }
        static unsigned __fastcall tell(Byte*,void*,unsigned mode){
            const unsigned total=unsigned(sizeof(text)-1);
            return mode==2?txtPos-total:mode?0:txtPos;
        }
        static bool __fastcall seek(Byte*,void*,int off,unsigned mode){
            const unsigned total=unsigned(sizeof(text)-1);
            long long next=(mode==2?total:mode?txtPos:0)+off;
            if(next<0 || next>int(total))return false;
            txtPos=unsigned(next);return true;
        }
    };
    txtPos=0;
    loadtest::mock(files::read,TextSource::read);
    loadtest::mock(files::tell,TextSource::tell);
    loadtest::mock(files::seek,TextSource::seek);
    Byte fileObj[0x22c]={};
    sim16::put(fileObj,streamFast::kVtblFile0);
    assert(files::bind(fileObj));
    // Prime buffer with one small read then seek back to 0 so window is populated.
    Byte prime=0;
    assert(files::consume(fileObj,nullptr,&prime,1)==1 && prime=='a');
    assert(files::reposition(fileObj,nullptr,0,0));
    char line[32]={};
    fallbackRlCalls=0;
    assert(streamFast::readLine(fileObj,line,sizeof(line))==5 && !strcmp(line,"alpha"));
    assert(streamFast::readLine(fileObj,line,sizeof(line))==4 && !strcmp(line,"beta"));
    assert(streamFast::readLine(fileObj,line,sizeof(line))==5 && !strcmp(line,"gamma"));
    assert(streamFast::readLine(fileObj,line,sizeof(line))==5 && !strcmp(line,"delta"));
    assert(streamFast::readLine(fileObj,line,5)==13 && !strcmp(line,"long"));
    assert(streamFast::readLine(fileObj,nullptr,0)==4);
    // EOF returns 0xfffffffe and NUL-terminates dst if non-null.
    line[0]='X';
    assert(streamFast::readLine(fileObj,line,sizeof(line))==0xfffffffeu && line[0]=='\0');
    assert(fallbackRlCalls==0);

    // 2. ReadUint32 on FileStream, MemoryStream, cBufferedStream (state 0 & 3), and ZlibStream.
    assert(files::reposition(fileObj,nullptr,0,0));
    unsigned val=0;
    fallbackR32Calls=0;
    assert(streamFast::readU32(fileObj,&val,1u) && val==0x68706c61u); // "alph" LE
    assert(files::reposition(fileObj,nullptr,0,0));
    assert(streamFast::readU32(fileObj,&val,0u) && val==0x616c7068u); // "alph" BE
    files::detach(fileObj);

    Byte memPayload[8]={0x11,0x22,0x33,0x44,0x55,0x66,0x77,0x88};
    Byte memBlk[16]={};sim16::put(memBlk+8,memPayload);
    Byte memStream[0x24]={};
    sim16::put(memStream,streamFast::kVtblMem0);
    sim16::put(memStream+4,memBlk);
    sim16::put(memStream+0x14,8u);
    sim16::put(memStream+0x1c,0u);
    assert(streamFast::readU32(memStream,&val,1u) && val==0x44332211u && word(memStream+0x1c)==4u);
    assert(streamFast::readU32(memStream,&val,0u) && val==0x55667788u && word(memStream+0x1c)==8u);

    for(unsigned at:{5u,8u,9u,UINT_MAX}){
        sim16::put(memStream+0x1c,at);
        assert(!streamFast::readMemoryU32(memStream,1,&val) && word(memStream+0x1c)==at);
    }
    // cBufferedStream state 0 (512B window) and state 3 (embedded MemoryStream at +0x0c).
    Byte bufOuter[0x80]={};
    Byte* bufStream=bufOuter+0x10;
    sim16::put(bufStream-4,1u);
    sim16::put(bufStream,streamFast::kVtblBuffered);
    sim16::put(bufStream+4,memPayload);
    sim16::put(bufStream+8,0u);
    sim16::put(bufStream+0x4c,0u);
    sim16::put(bufStream+0x50,8u);
    bufStream[0x54]=0;
    assert(streamFast::readU32(bufStream,&val,0u) && val==0x11223344u && word(bufStream+0x4c)==4u);
    bufStream[0x54]=3;
    sim16::put(bufStream+0x0c,streamFast::kVtblMem1);
    sim16::put(bufStream+0x0c+4,memBlk);
    sim16::put(bufStream+0x0c+0x14,8u);
    sim16::put(bufStream+0x0c+0x1c,4u);
    assert(streamFast::readU32(bufStream,&val,1u) && val==0x88776655u);

    // ZlibDecompressStream direct fast path.
    memcpy(&retail::openStream,&beginPtr,sizeof(retail::openStream));
    memcpy(&retail::closeStream,&endPtr,sizeof(retail::closeStream));
    memcpy(&retail::readStream,&inflatePtr,sizeof(retail::readStream));
    InterlockedExchangePointer(&sdkTerrain,state);
    Byte zobj[32]={};sim16::put(zobj,streamFast::kVtblZlibDec);
    assert(retail::begin(zobj,nullptr,state));
    Byte zfirst[4]={};
    assert(retail::read(zobj,nullptr,zfirst,4)==4);
    assert(streamFast::readU32(zobj,&val,1u) && val==0x07060504u);
    assert(streamFast::readU32(zobj,&val,0u) && val==0x08090a0bu);
    streamFast::readArrayStock=[](Byte*,unsigned*,unsigned,unsigned){return false;};
    std::vector<unsigned> values(17501,0xdeadbeef);
    assert(!streamFast::readArray(zobj,values.data(),16,0));
    const bool savedEnabled=load42::enabled;
    load42::enabled=true;
    load42::phase(0,true,false);
    assert(!streamFast::readArray(zobj,values.data(),16,1));
    assert(!streamFast::readArray(zobj,values.data(),UINT_MAX,0));
    assert(!streamFast::readArray(zobj,values.data(),15,0));
    unsigned cursor=12;
    for(unsigned count:{19u,1024u,16u,17u,18u,16403u}){
        assert(streamFast::readArray(zobj,values.data(),count,0));
        for(unsigned i=0;i<count;++i,cursor+=4)
            assert(values[i]==(unsigned(Byte(cursor))<<24 | unsigned(Byte(cursor+1))<<16 |
                               unsigned(Byte(cursor+2))<<8 | Byte(cursor+3)));
    }
    assert(cursor==70000 && zobj[0x15]);
    assert(retail::finish(zobj,nullptr) && retail::begin(zobj,nullptr,state));
    assert(retail::read(zobj,nullptr,zfirst,1)==1);
    values.back()=0xdeadbeef;
    assert(!streamFast::readArray(zobj,values.data(),17500,0));
    for(unsigned i=0;i<69999;++i)assert(reinterpret_cast<Byte*>(values.data())[i]==Byte(i+1));
    assert(zobj[0x15] && values.back()==0xdeadbeef);
    load42::retire();load42::enabled=savedEnabled;
    assert(retail::finish(zobj,nullptr));
    InterlockedExchangePointer(&sdkTerrain,nullptr);
    assert(fallbackR32Calls==0);

    // 3. WriteUint32 batched big-endian byte-swap (>256 dwords + mid-stream error propagation).
    unsigned vtblMem[16]={};
    auto wfn=&mockStreamWrite;
    memcpy(&vtblMem[0x38/4],&wfn,4);
    Byte writer[16]={};sim16::put(writer,vtblMem);
    std::vector<unsigned> words(600);
    for(unsigned i=0;i<words.size();++i)words[i]=0x10203000u+i;
    writtenStream.clear();writeCalls=0;failWriteAtCall=false;
    assert(streamFast::writeU32(writer,words.data(),unsigned(words.size()),0u));
    assert(writeCalls==3 && writtenStream.size()==words.size()*4u);
    printf("COUNT write_u32 %u %u\n",unsigned(words.size()),writeCalls);
    for(unsigned i=0;i<words.size();++i)
        assert(word(writtenStream.data()+i*4)==_byteswap_ulong(words[i]));
    writtenStream.clear();writeCalls=0;failWriteAtCall=true;
    assert(!streamFast::writeU32(writer,words.data(),unsigned(words.size()),0u) && writeCalls==2);
    failWriteAtCall=false;
    puts("PASS streamFast ReadLine, ReadUint32, array window/direct/short reads and WriteUint32 batching");
}

// Reference byte-by-byte RefPack decoder mirroring 0x94bef0 for differential verification.
static unsigned refpackReference(Byte* dst,const Byte* src){
    if(!src)return 0;
    const Byte* s=src;
    unsigned hdr=(unsigned(s[0])<<8)|unsigned(s[1]);s+=2;
    unsigned out=0;
    if(hdr&0x8000u){
        if(hdr&0x0100u)s+=4;
        out=(unsigned(s[0])<<24)|(unsigned(s[1])<<16)|(unsigned(s[2])<<8)|unsigned(s[3]);s+=4;
    }else{
        if(hdr&0x0100u)s+=3;
        out=(unsigned(s[0])<<16)|(unsigned(s[1])<<8)|unsigned(s[2]);s+=3;
    }
    Byte* d=dst;
    for(;;){
        Byte b0=*s++;
        if(!(b0&0x80u)){
            Byte b1=*s++;
            for(unsigned i=0;i<(b0&3u);++i)*d++=*s++;
            unsigned dist=((unsigned(b0&0x60u))<<3)+b1+1u;
            unsigned len=((b0>>2)&7u)+3u;
            const Byte* p=d-dist;
            while(len--)*d++=*p++;
        }else if(!(b0&0x40u)){
            Byte b1=*s++,b2=*s++;
            for(unsigned i=0;i<unsigned(b1>>6);++i)*d++=*s++;
            unsigned dist=((unsigned(b1&0x3fu))<<8)+b2+1u;
            unsigned len=(b0&0x3fu)+4u;
            const Byte* p=d-dist;
            while(len--)*d++=*p++;
        }else if(!(b0&0x20u)){
            Byte b1=*s++,b2=*s++,b3=*s++;
            for(unsigned i=0;i<(b0&3u);++i)*d++=*s++;
            unsigned dist=((unsigned(b0&0x10u))<<12)+(unsigned(b1)<<8)+b2+1u;
            unsigned len=((unsigned(b0&0x0cu))<<6)+b3+5u;
            const Byte* p=d-dist;
            while(len--)*d++=*p++;
        }else{
            unsigned lit=(unsigned(b0&0x1fu)+1u)<<2;
            if(lit<=0x70u){while(lit--)*d++=*s++;}
            else{unsigned tail=b0&3u;while(tail--)*d++=*s++;return out;}
        }
    }
}

static void testRefpack(){
    auto decode=[](const Bytes& input,Byte* dst,unsigned cap){
        return refpack::decompress(input.data(),unsigned(input.size()),dst,cap,0);
    };
    // Construct a synthetic RefPack stream exercising every opcode and overlap distance (1, 2, 4, 16, 32)
    // plus long literal run (0xE7 = 32B) and trailing stop marker (0xFF = 3B).
    Bytes packed={0x10,0xfb,0x00,0x00,0x00}; // placeholder 3B out size
    // 1) Long literal run: 0xE7 => (7+1)*4 = 32 bytes
    packed.push_back(0xe7);
    for(unsigned i=0;i<32;++i)packed.push_back(Byte(0x20+i));
    // 2) 2-byte match: lit=2, dist=1 (RLE), len=10 -> b0 = ((7<<2)|2) = 0x1e, b1 = 0
    packed.push_back(0x1e);packed.push_back(0x00);packed.push_back('A');packed.push_back('B');
    // 3) 3-byte match: lit=3, dist=2 (overlapping 2B repeat), len=40 -> b0 = 0x80|(36)=0xa4, b1 = (3<<6)|0 = 0xc0, b2 = 1
    packed.push_back(0xa4);packed.push_back(0xc0);packed.push_back(0x01);
    packed.push_back('C');packed.push_back('D');packed.push_back('E');
    // 4) 3-byte match: lit=1, dist=4 (overlapping 4B), len=35 -> b0 = 0x80|31=0x9f, b1 = (1<<6)|0 = 0x40, b2 = 3
    packed.push_back(0x9f);packed.push_back(0x40);packed.push_back(0x03);packed.push_back('F');
    // 5) 4-byte match: lit=1, dist=32 (>=16 SSE2 path), len=70 -> mlen-5=65 => hi=0, b3=65; dist-1=31
    packed.push_back(0xc1);packed.push_back(0x00);packed.push_back(0x1f);packed.push_back(65);packed.push_back('G');
    // 6) Stop marker 0xFF (3 trailing literals)
    packed.push_back(0xff);packed.push_back('X');packed.push_back('Y');packed.push_back('Z');
    const unsigned expectedLen=32+(2+10)+(3+40)+(1+35)+(1+70)+3;
    packed[2]=Byte(expectedLen>>16);packed[3]=Byte(expectedLen>>8);packed[4]=Byte(expectedLen);

    Bytes refOut(expectedLen+16,0xaa),fastOut(expectedLen+16,0xaa);
    assert(refpackReference(refOut.data(),packed.data())==expectedLen);
    assert(decode(packed,fastOut.data(),expectedLen)==expectedLen);
    assert(refOut==fastOut);
    Bytes large={0x90,0xfb,0,0,Byte(expectedLen>>8),Byte(expectedLen)};
    large.insert(large.end(),packed.begin()+5,packed.end());
    std::fill(fastOut.begin(),fastOut.end(),Byte(0xaa));
    assert(decode(large,fastOut.data(),expectedLen)==expectedLen && refOut==fastOut);
    assert(decode(large,nullptr,0)==expectedLen);
    assert(decode(packed,fastOut.data(),expectedLen-1)==UINT_MAX);
    for(unsigned n=0;n<packed.size();++n)
        assert(refpack::decompress(packed.data(),n,fastOut.data(),expectedLen,0)==UINT_MAX);
    for(Bytes bad:{Bytes{0,0},Bytes{0xfc},Bytes{0xff,1,2,3},Bytes{0xe0,1,2,3,4},Bytes{1,0,7,0xfc}}){
        Bytes input={0x10,0xfb,0,0,2};
        input.insert(input.end(),bad.begin(),bad.end());
        Byte guard[4]={1,2,3,4};
        assert(decode(input,guard,2)==UINT_MAX && guard[2]==3 && guard[3]==4);
    }
    assert(decode({0x10,0xfb,0,0,3,0,0,0xfc},fastOut.data(),3)==UINT_MAX);
    // Final 3-byte repeat with one to four source bytes remaining.
    // The fast literal copy must stay inside the output too.
    for(unsigned tail:{0u,1u,2u,3u}){
        Bytes input={0x10,0xfb,0,0,Byte(7+tail),0xe0,1,2,3,4,0,3,Byte(0xfc+tail)};
        for(unsigned i=0;i<tail;++i)input.push_back(Byte(i+5));
        Bytes expected(14,0xaa),actual(14,0xaa);
        assert(refpackReference(expected.data(),input.data())==7+tail);
        assert(decode(input,actual.data(),7+tail)==7+tail && actual==expected);
    }
    puts("PASS bounded RefPack SSE2, overlap, truncation, distance and capacity");
}

// Only run the scalar oracle after the bounded decoder accepts the entire record.
static void replayRefpack(const wchar_t* path){
    std::ifstream file(path,std::ios::binary);
    auto readAt=[&](unsigned offset,Byte* data,unsigned count){
        file.seekg(offset);
        file.read(reinterpret_cast<char*>(data),count);
        assert(file.good());
    };
    Byte header[96]={};
    readAt(0,header,sizeof(header));
    const unsigned count=word(header+0x24),index=word(header+0x40);
    assert(8ull+28ull*count==word(header+0x2c));
    Bytes entries(8+28*count);
    readAt(index,entries.data(),unsigned(entries.size()));
    assert(word(entries.data())==4);
    unsigned checked=0;
    using Timer=std::chrono::steady_clock;
    Timer::duration bounded{},scalar{};
    unsigned long long decodedBytes=0;
    for(unsigned i=0;i<count;++i){
        const Byte* entry=entries.data()+8+28*i;
        if((word(entry+24)&0xffffu)!=0xffffu)continue;
        const unsigned n=word(entry+16)&0x7fffffffu,size=word(entry+20);
        assert(n && n<INT_MAX && size<INT_MAX);
        Bytes packed(n),out(size+16,0xaa),expected(size+16,0xaa);
        readAt(word(entry+12),packed.data(),n);
        const auto beginDecode=Timer::now();
        unsigned got=refpack::decompress(packed.data(),n,out.data(),size,0);
        const auto decodedAt=Timer::now();
        if(got!=size)throw std::runtime_error("invalid RefPack record");
        unsigned reference=refpackReference(expected.data(),packed.data());
        const auto referenceAt=Timer::now();
        if(reference!=size || out!=expected)throw std::runtime_error("RefPack mismatch");
        bounded+=decodedAt-beginDecode;
        scalar+=referenceAt-decodedAt;
        decodedBytes+=size;
        ++checked;
    }
    assert(checked);
    printf("REFPACK %u %llu %lld %lld\n",checked,decodedBytes,
           std::chrono::duration_cast<std::chrono::nanoseconds>(scalar).count(),
           std::chrono::duration_cast<std::chrono::nanoseconds>(bounded).count());
    printf("PASS %u real RefPack records, scalar equality and output guards\n",checked);
}

namespace migrationTest {
using namespace loadAccel::migration;
static bool expectPlain;
static Byte codec;
static BOOL WINAPI ample(MEMORYSTATUSEX* info){
    info->ullAvailVirtual=info->ullAvailPhys=1ull<<30;
    return TRUE;
}
static unsigned span[2],resident,builds,flushes;
static bool pinned;
static void __cdecl mockFlush(int space){
    assert(space==0 || space==1);
    ++flushes;
    // Two distinct complete keys, bit 0 legacy without add-ons, bit 1 current.
    if(space && resident)resident&=pinned?2u:0u;
    if(!space && resident==3)resident=2;
}
static void useScripts(unsigned key){
    if(resident&key)return;
    span[0]=0x1000;span[1]=span[0]+4*((resident&1)+(resident>>1));
    reserveScripts(1);
    resident|=key;++builds;
}
static bool __fastcall mockRead(Byte*,void*,Byte*,unsigned version,int count,const unsigned* ids,unsigned* versions){
    assert(version==0x1123389e && count==17 && ids && versions);
    useScripts(2);
    return false;
}
static unsigned replay(Byte* game,Byte* streamObj,bool paired,bool referenced){
    pinned=referenced;resident=builds=0;
    unsigned ids[17]={},versions[17]={};
    for(unsigned i=0;i<17;++i){
        if(i==0 || i==5 || i==6 || i==11){useScripts(2);continue;}
        useScripts(1);
        if(paired){
            assert(!migrateRead(game,nullptr,streamObj,0x1123389e,17,ids,versions));
            assert(!rereading);
        }else useScripts(2);
    }
    return builds;
}
static Byte* __cdecl mockCompress(Byte* output,Byte** wrapper,bool enabled){
    if(!enabled)return output;
    *wrapper=&codec;return &codec;
}
static bool __fastcall mockWrite(Byte*,void*,Byte* output){
    Byte other={},*wrapper=nullptr;
    assert(selectStream(&other,&wrapper,true)==&codec);
    wrapper=nullptr;
    assert((selectStream(output,&wrapper,true)==output)==expectPlain);
    assert(bool(wrapper)!=expectPlain);
    wrapper=nullptr;
    assert(selectStream(output,&wrapper,true)==&codec);
    return false; // Preserve a failed writer's result and clear permission.
}
static void check(){
    loadtest::mock(writeInternal,mockWrite);
    compress=mockCompress;
    memoryStatus=ample;
    assert(room(512,1024,32u<<20) && !room(511,1024,1) && !room(512,1023,1));
    assert(!room(512,1024,0) && !room(512,1024,(32u<<20)+1));
    Byte game[0x410]={},streamObj[48]={};
    sim16::put(streamObj,streamFast::kVtblMem0);
    game[0x404]=game[0x406]=game[0x408]=1;
    load42::enabled=true;load42::phase(0,true,false);
    load42::extra[load42::MaxDecodedSeen]=12595020;
    loaded=reinterpret_cast<const Byte*>(span);
    flush=mockFlush;loadtest::mock(readGame,mockRead);
    assert(replay(game,streamObj,false,false)==27 && replay(game,streamObj,true,false)==3);
#ifdef OPENSCP_SKYLINE_MEMORY
    assert(borrowedSlot==load42::generation && resident==3);
    span[1]=span[0]+8;
    auto before=flushes;
    cityGc::entering();
    assert(!borrowedSlot && resident==2 && flushes==before+1);
    borrowedSlot=load42::generation+1;finishScripts();
    assert(!borrowedSlot && flushes==before+1);
    borrowedSlot=load42::generation;span[1]=span[0]+4;finishScripts();
    assert(!borrowedSlot && flushes==before+1);
    puts("PASS migration slot restored once before terrain, stale load and single key skipped");
#endif
    assert(replay(game,streamObj,false,true)==2 && replay(game,streamObj,true,true)==2);
    load42::extra[load42::MaxDecodedSeen]=0;
    assert(replay(game,streamObj,true,false)==27);
    load42::extra[load42::MaxDecodedSeen]=12595020;
    resident=3;span[1]=span[0]+8;rereading=load42::generation;
    reserveScripts(1);assert(!resident);rereading=0;
    expectPlain=true;
    assert(!migrateWrite(game,nullptr,streamObj) && !scratch && game[0x404]==1);
    expectPlain=false;
    for(unsigned offset:{0x404u,0x406u,0x408u}){
        game[offset]=0;
        assert(!migrateWrite(game,nullptr,streamObj) && !scratch);
        game[offset]=1;
    }
    sim16::put(streamObj,streamFast::kVtblFile0);
    assert(replay(game,streamObj,true,false)==27);
    assert(!migrateWrite(game,nullptr,streamObj));
    sim16::put(streamObj,streamFast::kVtblMem0);
    load42::world();
    assert(replay(game,streamObj,true,false)==27);
    puts("PASS migration script model 17 cities: unpinned 27 -> 3 builds, pinned 2 -> 2, third key, memory, disk and world");
    assert(!migrateWrite(game,nullptr,streamObj));
    load42::retire();load42::enabled=false;
    assert(!migrateWrite(game,nullptr,streamObj));
    puts("PASS migration-only plain scratch, nested writer, disk, failure, low memory, world and menu");
    memoryStatus=&GlobalMemoryStatusEx;
}
}
static void check(){
    testJobs();
    testLoadAccel();
    testEntryPause();
    testStreamFast();
    testRefpack();
    parcelTest::check();
    groupTest::check();
    migrationTest::check();
#ifdef OPENSCP_SKYLINE_MEMORY
    checkCollection();
    heapGcTest::check();
#endif
}

static void verify(Byte* data,bool enabled){
#ifdef OPENSCP_SKYLINE_MEMORY
    assert(cityGc::matches(data));
    heapGcTest::verify(data);
    for(unsigned at:{0xfb4dcu,0xfb539u,0xfb594u,0xfb5f5u}){
        data[at]^=1;assert(!loadAccel::texTtl::matches(data));data[at]^=1;
    }
    assert(target(data+0x5bf88)==data+0x306f0 && target(data+0x5bf8f)==data+0x306f0);
    for(unsigned at:{0x5bf83u,0x5bf8du,0x306f0u,0x30302u,0x2ffa0u,0xfb594u,0x30756u,0xfacf8u,0xfac18u,0x9058e4u}){
        data[at]^=1;assert(!cityGc::matches(data));data[at]^=1;
    }
#endif
    assert(jobs::matches(data));
    assert(loadAccel::lots::matches(data));
    assert(loadAccel::uiThrottle::matches(data));
    assert(loadAccel::uiThrottle::pauseMatches(data));
    if(enabled)assert(reinterpret_cast<Byte*>(loadAccel::uiThrottle::setPaused)==data+0x36b420);
    for(unsigned at:{0x9278fcu,0x927a08u,0x36b474u,0x37608du,0x36ec94u}){
        data[at]^=1;assert(!loadAccel::uiThrottle::pauseMatches(data));data[at]^=1;
    }
    assert(loadAccel::texTtl::matches(data));
    assert(loadAccel::aoCacheGuard::matches(data));
    assert(streamFast::matches(data));
    assert(streamFast::arrayMatches(data));
    assert(loadAccel::parcels::matches(data));
    assert(refpack::matches(data));
    assert(loadAccel::migration::matches(data));
    assert(loadAccel::groups::matches(data));
    assert(retail::statusMatches(data));
    for(unsigned at:{0x6e941u,0x6e953u,0xfb10cu,0xfb117u}){
        data[at]^=1;assert(!retail::statusMatches(data));data[at]^=1;
    }
    unsigned replacements=0;
    for(auto& p:patches)if(p.site==data+0x92f798 || p.site==data+0x92f740){
        assert(p.after.size()==4 && word(p.after.data())==(p.site==data+0x92f740?
            unsigned(loadAccel::groups::keys):unsigned(loadAccel::groups::drop)));
        ++replacements;
    }
    assert(replacements==(enabled?2u:0u));
    for(unsigned at:{0x92f798u,0x92f740u,0x4ee7d0u,0x4ef56bu,0x54b821u,0x63294u,0x15bcdu,0x9428d4u}){
        data[at]^=1;assert(!loadAccel::groups::matches(data));data[at]^=1;
    }
    auto has=[&](unsigned rva,auto handler,unsigned opcode=0xe9){
        unsigned hits=0;
        for(const auto& p:patches)if(p.site==data+rva){
            assert(p.after.size()>=5 && p.after[0]==opcode);
            assert(unsigned(p.site)+5+word(p.after.data()+1)==unsigned(handler));
            ++hits;
        }
        assert(hits==unsigned(enabled));
    };
    has(0x06f1c0,jobs::initWorkers);
    has(0x281ac0,loadAccel::lots::update);
    has(0x4628c0,loadAccel::parcels::poly);
    has(0x1ee4ed,loadAccel::migration::migrateWrite,0xe8);
    assert(loadAccel::migration::scriptMatches(data));
    has(0x1ee527,loadAccel::migration::migrateRead,0xe8);
    has(0x1c9698,loadAccel::migration::reserveScripts,0xe8);
    for(unsigned at:{0x9f751cu,0x1c8720u,0x1c896bu,0x1c8ab4u,0x1c8af0u,0x1c9698u}){
        data[at]^=1;assert(!loadAccel::migration::scriptMatches(data));data[at]^=1;
    }
    has(0x1e2716,loadAccel::migration::selectStream,0xe8);
    has(0x45d2d0,loadAccel::parcels::set);
    has(0x63ee00,loadAccel::uiThrottle::update);
    has(0x0fb4a0,loadAccel::texTtl::update);
    has(0x0f90b0,loadAccel::aoCacheGuard::saveToDb);
    has(0x4f1640,streamFast::readLine);
    has(0x4f14c0,streamFast::readArray);
    has(0x4f15a0,streamFast::readU32);
    has(0x4f18e0,streamFast::writeU32);
    has(0x54c610,refpack::decompress);
    // Tamper checks: single-byte mutation must reject each contract cleanly.
    for(unsigned at:{0x6f204u,0x70275u}){
        data[at]^=1;assert(!jobs::matches(data));data[at]^=1;
    }
    data[0x281e06]^=1;assert(!loadAccel::lots::matches(data));data[0x281e06]^=1;
    data[0x63ee1e]^=1;assert(!loadAccel::uiThrottle::matches(data));data[0x63ee1e]^=1;
    data[0x0fb579]^=1;assert(!loadAccel::texTtl::matches(data));data[0x0fb579]^=1;
    data[0x0f90c3]^=1;assert(!loadAccel::aoCacheGuard::matches(data));data[0x0f90c3]^=1;
    data[0x4f1640]^=1;assert(!streamFast::matches(data));data[0x4f1640]^=1;
    data[0x54c610]^=1;assert(!refpack::matches(data));data[0x54c610]^=1;
    data[0x4f14dd]^=1;assert(!streamFast::arrayMatches(data));data[0x4f14dd]^=1;
    for(unsigned at:{0x4629f1u,0x45d336u,0x2dbfc5u,0x2382e1u,0x11e550u,0x11f31bu,0x11f3c5u,0x92a14cu}){
        data[at]^=1;assert(!loadAccel::parcels::matches(data));data[at]^=1;
    }
    for(unsigned at:{0x1ee527u,0x1bd64u,0x520b79u,0x1e2716u,0x1ed880u,0x5dd3bu,0x5dfa0u,0x5df31u}){
        data[at]^=1;assert(!loadAccel::migration::matches(data));data[at]^=1;
    }
    puts("PASS load-accel 16 EA entries, handlers, and single-byte tamper rejection");
}

}
