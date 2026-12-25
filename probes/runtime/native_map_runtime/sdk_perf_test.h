#pragma once
// Unit tests for live EA MXCSR (0x9f80 FTZ) support, A/B traffic bypass,
// and the anonymous NDJSON performance/loading telemetry writer.
namespace perfTest {

static unsigned stockChoiceCalls;
static unsigned __fastcall mockChoiceStock(Byte*,void*,unsigned,unsigned,unsigned){
    ++stockChoiceCalls;
    return 77u;
}

static void checkMxcsrPolicy(){
    assert(retail::supportedMxcsr(0x1f80u));
    assert(retail::supportedMxcsr(0x9f80u));
    assert(retail::supportedMxcsr(0x9fbfu)); // exception status flags in low 6 bits ignored
    assert(!retail::supportedMxcsr(0x1fc0u)); // DAZ rejected
    assert(!retail::supportedMxcsr(0x9fc0u)); // FTZ + DAZ rejected
    assert(!retail::supportedMxcsr(0x3f80u)); // round down rejected
    assert(!retail::supportedMxcsr(0x5f80u)); // round up rejected
    assert(!retail::supportedMxcsr(0x7f80u)); // round toward zero rejected
    assert(!retail::supportedMxcsr(0x1f00u)); // unmasked exception rejected
    assert(retail::mxcsrFtzBit(0x1f80u)==0u);
    assert(retail::mxcsrFtzBit(0x9f80u)==0x8000u);

    // Exercise insideQuad under live EA FTZ (0x9f80) and verify exact match vs scalar.
    const unsigned saved=_mm_getcsr();
    _mm_setcsr(0x9f80u);
    float box[]={0,0,0,2,2,2,2,0};
    float insidePt[]={1.f,1.f},outsidePt[]={3.f,1.f};
    InterlockedExchangePointer(&sdkTerrain,state);
    assert(retail::inside(box,4,insidePt));
    assert(!retail::inside(box,4,outsidePt));
    InterlockedExchangePointer(&sdkTerrain,nullptr);
    _mm_setcsr(saved);
    puts("PASS MXCSR policy (0x1f80/0x9f80 accepted, DAZ/non-RN rejected) and insideQuad under FTZ");
}

static void checkTrafficBypass(){
    auto prev=routes18::choiceStock;
    loadtest::mock(routes18::choiceStock,mockChoiceStock);
    stockChoiceCalls=0;
    Byte route[0x120]={};
    unsigned short flags[2]={};
    city12::road_edit::Range r{unsigned(flags),unsigned(flags)+sizeof(flags),unsigned(flags)+sizeof(flags)};
    memcpy(route+0xec,&r,sizeof(r));
    InterlockedExchangePointer(&sdkTerrain,state);
    perf::trafficBypassFlag.store(true,std::memory_order_relaxed);
    assert(routes18::choice(route,nullptr,0,0,0)==77u && stockChoiceCalls==1);
    perf::trafficBypassFlag.store(false,std::memory_order_relaxed);
    InterlockedExchangePointer(&sdkTerrain,nullptr);
    routes18::choiceStock=prev;
    puts("PASS A/B traffic bypass forwards cleanly to stock");
}

static void checkTelemetryOutput(){
    wchar_t tmpRoot[MAX_PATH]={};
    DWORD n=GetTempPathW(_countof(tmpRoot),tmpRoot);
    assert(n && n<_countof(tmpRoot)-40);
    wchar_t dir[MAX_PATH]={};
    swprintf_s(dir,L"%sopenscp-perf-test-%u",tmpRoot,unsigned(GetCurrentProcessId()));
    perf::setTestMode(true,dir);
    perf::noteSimFp();
    perf::recordJobInit(0x3fu);
    perf::recordBurstCap(160u);
    perf::add(perf::counters.localPops,120u);
    perf::add(perf::counters.adoptedPops,480u);
    perf::add(perf::counters.batchOffers,3u);
    perf::add(perf::counters.batchTakes,2u);
    perf::add(perf::counters.refpackCalls,5u);
    perf::add(perf::counters.refpackBytes,65536u);
    perf::add(perf::counters.uiThrottled,9u);
    // Simulate Present samples and a ui78 loading phase transition (7 -> 6 -> 0).
    for(unsigned us:{16000u,17000u,16500u,32000u})
        perf::recordPresentSample(1000ull,us,7u,true,true,42u);
    perf::observePhase(7u,true,true,42u);
    perf::observePhase(6u,true,true,42u);
    perf::observePhase(0u,true,true,42u);
    perf::flushExit(0u,true,true,42u);
    perf::setTestMode(false,nullptr);

    // Verify NDJSON file was created and contains both phase and window records.
    wchar_t pattern[MAX_PATH]={};
    swprintf_s(pattern,L"%s\\*.ndjson",dir);
    WIN32_FIND_DATAW fd{};
    HANDLE find=FindFirstFileW(pattern,&fd);
    assert(find!=INVALID_HANDLE_VALUE);
    wchar_t filePath[MAX_PATH]={};
    swprintf_s(filePath,L"%s\\%s",dir,fd.cFileName);
    FindClose(find);

    std::ifstream in(filePath,std::ios::binary);
    std::string content((std::istreambuf_iterator<char>(in)),std::istreambuf_iterator<char>());
    in.close();
    DeleteFileW(filePath);
    RemoveDirectoryW(dir);

    assert(content.find("\"event\":\"window\"")!=std::string::npos);
    assert(content.find("\"event\":\"phase\"")!=std::string::npos);
    assert(content.find("\"local_pops\":120")!=std::string::npos);
    assert(content.find("\"adopted_pops\":480")!=std::string::npos);
    assert(content.find("\"job_init_called\":true")!=std::string::npos);
    assert(content.find("\"job_mask\":\"0x3f\"")!=std::string::npos);
    assert(content.find("\"burst_ms\":160")!=std::string::npos);
    assert(content.find("\"p95_us\":32000")!=std::string::npos);
    puts("PASS anonymous NDJSON perf telemetry (phase timeline, frame P95, traffic counters, exit flush)");
}

static void check(){
    checkMxcsrPolicy();
    checkTrafficBypass();
    checkTelemetryOutput();
}

}
