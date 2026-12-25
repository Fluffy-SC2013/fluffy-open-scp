#pragma once
// Built-in anonymous runtime & loading performance telemetry (opt-in via
// OPENSCP_PERF_LOG=1 or [runtime] perfLog=1 in OpenSCP-map-runtime.ini) plus
// A/B traffic hook bypass (OPENSCP_TRAFFIC_BYPASS=1 or [runtime] trafficBypass=1).
// Zero heap allocation, locks, clock reads or I/O when disabled.
#include <algorithm>
#include <atomic>
#include <cstdio>
#include <cstring>
#include <xmmintrin.h>

namespace perf {

static std::atomic<bool> activeFlag{false};
static std::atomic<bool> trafficBypassFlag{false};

inline bool isActive(){return activeFlag.load(std::memory_order_relaxed);}
inline bool bypassTraffic(){return trafficBypassFlag.load(std::memory_order_relaxed);}

static bool parseBoolToken(const wchar_t* s,bool& out){
    if(!s || !s[0])return false;
    if(!wcscmp(s,L"1") || !_wcsicmp(s,L"true") || !_wcsicmp(s,L"on") || !_wcsicmp(s,L"yes")){
        out=true;return true;
    }
    if(!wcscmp(s,L"0") || !_wcsicmp(s,L"false") || !_wcsicmp(s,L"off") || !_wcsicmp(s,L"no")){
        out=false;return true;
    }
    return false;
}

static unsigned long long qpcNow(){
    LARGE_INTEGER t{};
    QueryPerformanceCounter(&t);
    return static_cast<unsigned long long>(t.QuadPart);
}

static unsigned long long qpcFreq(){
    static unsigned long long freq=[](){
        LARGE_INTEGER f{};
        QueryPerformanceFrequency(&f);
        return f.QuadPart>0?static_cast<unsigned long long>(f.QuadPart):10000000ull;
    }();
    return freq;
}

inline unsigned long long ticksToUs(unsigned long long ticks){
    const unsigned long long f=qpcFreq();
    return (ticks/f)*1000000ull+((ticks%f)*1000000ull)/f;
}

struct Counters {
    // CPU QPC ticks per subsystem
    std::atomic<unsigned long long> tSimFrame{0},tSimUpdate{0},tPools{0},tFrontier{0};
    std::atomic<unsigned long long> tJunction{0},tDestinations{0},tRefresh{0},tLanes{0};
    std::atomic<unsigned long long> tGraphics{0},tUi{0},tWebComp{0},tLoadPump{0},tRefpack{0};
    std::atomic<unsigned long long> tPresent{0};

    // Traffic & routing counters
    std::atomic<unsigned long long> simTicks{0};
    std::atomic<unsigned long long> poolsReg{0},poolsAll{0},poolsCancel{0};
    std::atomic<unsigned long long> frontierCalls{0},frontierCancel{0};
    std::atomic<unsigned long long> localPops{0},adoptedPops{0};
    std::atomic<unsigned long long> batchOffers{0},batchTakes{0};
    std::atomic<unsigned long long> batchRejMxcsr{0},batchRejDepth{0},batchRejBarrier{0};
    std::atomic<unsigned long long> batchRejGather{0},batchRejSlot{0},batchRejStale{0};
    std::atomic<unsigned long long> pendingOffers{0},pendingHits{0},pendingRejMxcsr{0};
    std::atomic<unsigned long long> pageLocalHits{0},pageRemoteHits{0};
    std::atomic<unsigned long long> pageRemotePosts{0},pageWalkFallbacks{0};
    std::atomic<unsigned long long> destCalls{0},destNonEmpty{0},destEmpty{0},destGuardRej{0};
    std::atomic<unsigned long long> refreshCalls{0},refreshFast{0},refreshStock{0},refreshGuardSkip{0};
    std::atomic<unsigned long long> lanePrepass{0},laneChanges{0},laneNext{0},laneOverrides{0};
    std::atomic<unsigned long long> laneRemoteHits{0},laneRemotePosts{0},laneRejMxcsr{0};

    // Loading & I/O counters
    std::atomic<unsigned long long> uiCalls{0},uiThrottled{0},loadRounds{0};
    std::atomic<unsigned long long> ioReads{0},ioBytes{0},zlibReads{0};
    std::atomic<unsigned long long> refpackCalls{0},refpackBytes{0};
    std::atomic<unsigned long long> streamR32Fast{0},streamRlFast{0};
};

static Counters counters;

// Environment & hardware state captured without locks
static std::atomic<unsigned> lastSimMxcsr{0};
static std::atomic<unsigned> lastMainMxcsr{0};
static std::atomic<unsigned> lastX87Cw{0};
static std::atomic<unsigned> lastBurstCap{16};
static std::atomic<unsigned> jobInitCalled{0};
static std::atomic<unsigned> jobInitMask{0};

inline void add(std::atomic<unsigned long long>& c,unsigned long long v=1){
    if(isActive())c.fetch_add(v,std::memory_order_relaxed);
}

inline unsigned short readX87Cw(){
    unsigned short cw=0;
    __asm { fnstcw cw }
    return cw;
}

inline void noteSimFp(){
    if(!isActive())return;
    lastSimMxcsr.store(_mm_getcsr(),std::memory_order_relaxed);
    lastX87Cw.store(readX87Cw(),std::memory_order_relaxed);
}

inline void noteMainFp(){
    if(!isActive())return;
    lastMainMxcsr.store(_mm_getcsr(),std::memory_order_relaxed);
    lastX87Cw.store(readX87Cw(),std::memory_order_relaxed);
}

inline void recordJobInit(unsigned mask){
    jobInitCalled.store(1u,std::memory_order_relaxed);
    jobInitMask.store(mask,std::memory_order_relaxed);
}

inline void recordBurstCap(unsigned ms){
    if(isActive())lastBurstCap.store(ms,std::memory_order_relaxed);
}

struct Timer {
    std::atomic<unsigned long long>* dst;
    unsigned long long start;
    bool on;
    explicit Timer(std::atomic<unsigned long long>& target):dst(&target),start(0),on(isActive()){
        if(on)start=qpcNow();
    }
    ~Timer(){
        if(on){
            const unsigned long long end=qpcNow();
            if(end>=start)dst->fetch_add(end-start,std::memory_order_relaxed);
        }
    }
};

// Frame pacing & NDJSON writer state (touched only on Present / 1 Hz flush / phase change)
static SRWLOCK frameLock=SRWLOCK_INIT;
static SRWLOCK ioLock=SRWLOCK_INIT;
static unsigned frameSamples[256];
static unsigned frameSampleCount=0;
static unsigned frameTotalCount=0;
static unsigned long long frameSumUs=0;
static unsigned frameMaxUs=0;

static unsigned long long sessionStartQpc=0;
static unsigned long long lastFlushQpc=0;
static unsigned long long windowSeq=0;
static unsigned segmentIndex=0;
static unsigned segmentBytes=0;
static HANDLE traceFile=INVALID_HANDLE_VALUE;
static wchar_t outputDirOverride[MAX_PATH]={};

// Phase transition tracker
struct PhaseState {
    bool initialized=false;
    unsigned phase=0;
    unsigned long long startQpc=0;
    unsigned frames=0;
    unsigned long long ioReads=0,ioBytes=0,refpackCalls=0,refpackBytes=0,refpackTicks=0;
    unsigned long long uiCalls=0,uiThrottled=0,loadRounds=0;
};
static PhaseState phaseState;

static void closeTraceLocked(){
    if(traceFile!=INVALID_HANDLE_VALUE){
        CloseHandle(traceFile);
        traceFile=INVALID_HANDLE_VALUE;
    }
    segmentBytes=0;
}

static bool ensureDirectory(const wchar_t* path){
    if(CreateDirectoryW(path,nullptr))return true;
    return GetLastError()==ERROR_ALREADY_EXISTS;
}

static bool writeLineLocked(const char* data,unsigned len){
    if(!len)return true;
    if(traceFile==INVALID_HANDLE_VALUE || segmentBytes>=8u*1024u*1024u){
        closeTraceLocked();
        wchar_t dir[MAX_PATH]={};
        if(outputDirOverride[0]){
            wcsncpy_s(dir,outputDirOverride,_TRUNCATE);
            ensureDirectory(dir);
        }else{
            DWORD n=GetEnvironmentVariableW(L"LOCALAPPDATA",dir,_countof(dir));
            if(!n || n+48>=_countof(dir))return false;
            wcscat_s(dir,L"\\OpenSCP");
            ensureDirectory(dir);
            wcscat_s(dir,L"\\PerfTrace");
            ensureDirectory(dir);
        }
        ++segmentIndex;
        wchar_t filePath[MAX_PATH]={};
        swprintf_s(filePath,L"%s\\%u-%llu-%05u.ndjson",dir,unsigned(GetCurrentProcessId()),
                   sessionStartQpc,segmentIndex);
        traceFile=CreateFileW(filePath,FILE_APPEND_DATA,FILE_SHARE_READ|FILE_SHARE_WRITE,
                              nullptr,OPEN_ALWAYS,FILE_ATTRIBUTE_NORMAL,nullptr);
        if(traceFile==INVALID_HANDLE_VALUE)return false;
        segmentBytes=0;
    }
    DWORD written=0;
    if(!WriteFile(traceFile,data,len,&written,nullptr) || written!=len){
        closeTraceLocked();
        return false;
    }
    segmentBytes+=written;
    return true;
}

static unsigned queryWorkingSetMb(){
    struct MemCounters {
        DWORD cb,PageFaultCount;
        SIZE_T PeakWorkingSetSize,WorkingSetSize,QuotaPeakPagedPoolUsage,QuotaPagedPoolUsage;
        SIZE_T QuotaPeakNonPagedPoolUsage,QuotaNonPagedPoolUsage,PagefileUsage,PeakPagefileUsage;
    };
    using Fn=BOOL(WINAPI*)(HANDLE,void*,DWORD);
    static Fn fn=[](){
        HMODULE k32=GetModuleHandleW(L"kernel32.dll");
        return k32?reinterpret_cast<Fn>(GetProcAddress(k32,"K32GetProcessMemoryInfo")):nullptr;
    }();
    if(!fn)return 0;
    MemCounters mc{};
    mc.cb=sizeof(mc);
    return fn(GetCurrentProcess(),&mc,sizeof(mc))?unsigned(mc.WorkingSetSize>>20):0u;
}

static unsigned queryAvailVaMb(){
    MEMORYSTATUSEX ms{};
    ms.dwLength=sizeof(ms);
    return GlobalMemoryStatusEx(&ms)?unsigned(ms.ullAvailVirtual>>20):0u;
}

static unsigned long long take(std::atomic<unsigned long long>& c){
    return c.exchange(0,std::memory_order_relaxed);
}

static void emitPhaseTransitionLocked(unsigned fromPhase,unsigned toPhase,unsigned long long now){
    const unsigned long long durMs=now>=phaseState.startQpc?ticksToUs(now-phaseState.startQpc)/1000ull:0ull;
    const unsigned long long elapsedMs=now>=sessionStartQpc?ticksToUs(now-sessionStartQpc)/1000ull:0ull;
    char buf[768];
    int n=sprintf_s(
        buf,
        "{\"v\":1,\"seq\":%llu,\"event\":\"phase\",\"elapsed_ms\":%llu,"
        "\"from\":%u,\"to\":%u,\"duration_ms\":%llu,\"frames\":%u,"
        "\"io_reads\":%llu,\"io_bytes\":%llu,\"refpack_calls\":%llu,"
        "\"refpack_bytes\":%llu,\"refpack_us\":%llu,\"ui_calls\":%llu,"
        "\"ui_throttled\":%llu,\"load_rounds\":%llu}\n",
        windowSeq++,elapsedMs,fromPhase,toPhase,durMs,phaseState.frames,
        phaseState.ioReads,phaseState.ioBytes,phaseState.refpackCalls,
        phaseState.refpackBytes,ticksToUs(phaseState.refpackTicks),
        phaseState.uiCalls,phaseState.uiThrottled,phaseState.loadRounds);
    if(n>0)writeLineLocked(buf,unsigned(n));
}

static void flushInternal(const char* reason,unsigned phase,bool inCity,bool traffic64On,
                          unsigned routeEpoch,bool immediate,bool closeFile){
    if(!isActive())return;
    const unsigned long long now=qpcNow();
    if(!sessionStartQpc)sessionStartQpc=now;
    if(!lastFlushQpc)lastFlushQpc=now;
    const unsigned long long freq=qpcFreq();
    if(!immediate && now-lastFlushQpc<freq)return;
    if(!TryAcquireSRWLockExclusive(&ioLock)){
        if(!immediate)return;
        AcquireSRWLockExclusive(&ioLock);
    }
    struct Unlock {~Unlock(){ReleaseSRWLockExclusive(&ioLock);}} unlock;
    if(!immediate && now-lastFlushQpc<freq)return;
    const unsigned long long winTicks=now>=lastFlushQpc?now-lastFlushQpc:0ull;
    lastFlushQpc=now;

    // Harvest frame samples
    unsigned localSamples[256];
    unsigned sampleN=0,totalFrames=0,maxFrameUs=0;
    unsigned long long sumFrameUs=0;
    AcquireSRWLockExclusive(&frameLock);
    sampleN=frameSampleCount;
    totalFrames=frameTotalCount;
    sumFrameUs=frameSumUs;
    maxFrameUs=frameMaxUs;
    if(sampleN)memcpy(localSamples,frameSamples,sampleN*sizeof(unsigned));
    frameSampleCount=0;frameTotalCount=0;frameSumUs=0;frameMaxUs=0;
    ReleaseSRWLockExclusive(&frameLock);

    unsigned p50Us=0,p95Us=0,avgFrameUs=totalFrames?unsigned(sumFrameUs/totalFrames):0u;
    if(sampleN){
        std::sort(localSamples,localSamples+sampleN);
        p50Us=localSamples[sampleN/2];
        p95Us=localSamples[(sampleN*95u)/100u>=sampleN?sampleN-1u:(sampleN*95u)/100u];
    }

    // Harvest counters atomically
    const auto tSimFrame=take(counters.tSimFrame),tSimUpdate=take(counters.tSimUpdate);
    const auto tPools=take(counters.tPools),tFrontier=take(counters.tFrontier);
    const auto tJunction=take(counters.tJunction),tDest=take(counters.tDestinations);
    const auto tRefresh=take(counters.tRefresh),tLanes=take(counters.tLanes);
    const auto tGraphics=take(counters.tGraphics),tUi=take(counters.tUi);
    const auto tWebComp=take(counters.tWebComp),tLoadPump=take(counters.tLoadPump);
    const auto tRefpack=take(counters.tRefpack),tPresent=take(counters.tPresent);

    const auto simTicks=take(counters.simTicks);
    const auto poolsReg=take(counters.poolsReg),poolsAll=take(counters.poolsAll),poolsCancel=take(counters.poolsCancel);
    const auto frontierCalls=take(counters.frontierCalls),frontierCancel=take(counters.frontierCancel);
    const auto localPops=take(counters.localPops),adoptedPops=take(counters.adoptedPops);
    const auto batchOffers=take(counters.batchOffers),batchTakes=take(counters.batchTakes);
    const auto batchRejMxcsr=take(counters.batchRejMxcsr),batchRejDepth=take(counters.batchRejDepth);
    const auto batchRejBarrier=take(counters.batchRejBarrier),batchRejGather=take(counters.batchRejGather);
    const auto batchRejSlot=take(counters.batchRejSlot),batchRejStale=take(counters.batchRejStale);
    const auto pendingOffers=take(counters.pendingOffers),pendingHits=take(counters.pendingHits);
    const auto pendingRejMxcsr=take(counters.pendingRejMxcsr);
    const auto pageLocalHits=take(counters.pageLocalHits),pageRemoteHits=take(counters.pageRemoteHits);
    const auto pageRemotePosts=take(counters.pageRemotePosts),pageWalkFallbacks=take(counters.pageWalkFallbacks);
    const auto destCalls=take(counters.destCalls),destNonEmpty=take(counters.destNonEmpty);
    const auto destEmpty=take(counters.destEmpty),destGuardRej=take(counters.destGuardRej);
    const auto refreshCalls=take(counters.refreshCalls),refreshFast=take(counters.refreshFast);
    const auto refreshStock=take(counters.refreshStock),refreshGuardSkip=take(counters.refreshGuardSkip);
    const auto lanePrepass=take(counters.lanePrepass),laneChanges=take(counters.laneChanges);
    const auto laneNext=take(counters.laneNext),laneOverrides=take(counters.laneOverrides);
    const auto laneRemoteHits=take(counters.laneRemoteHits),laneRemotePosts=take(counters.laneRemotePosts);
    const auto laneRejMxcsr=take(counters.laneRejMxcsr);

    const auto uiCalls=take(counters.uiCalls),uiThrottled=take(counters.uiThrottled);
    const auto loadRounds=take(counters.loadRounds);
    const auto ioReads=take(counters.ioReads),ioBytes=take(counters.ioBytes);
    const auto zlibReads=take(counters.zlibReads);
    const auto refpackCalls=take(counters.refpackCalls),refpackBytes=take(counters.refpackBytes);
    const auto streamR32Fast=take(counters.streamR32Fast),streamRlFast=take(counters.streamRlFast);

    // Update phase accumulator and emit transition if ui78 changed
    if(!phaseState.initialized){
        phaseState.initialized=true;
        phaseState.phase=phase;
        phaseState.startQpc=now;
    }
    phaseState.frames+=totalFrames;
    phaseState.ioReads+=ioReads;
    phaseState.ioBytes+=ioBytes;
    phaseState.refpackCalls+=refpackCalls;
    phaseState.refpackBytes+=refpackBytes;
    phaseState.refpackTicks+=tRefpack;
    phaseState.uiCalls+=uiCalls;
    phaseState.uiThrottled+=uiThrottled;
    phaseState.loadRounds+=loadRounds;
    if(phase!=phaseState.phase){
        emitPhaseTransitionLocked(phaseState.phase,phase,now);
        phaseState={true,phase,now,0,0,0,0,0,0,0,0,0};
    }

    const unsigned simMx=lastSimMxcsr.load(std::memory_order_relaxed);
    const unsigned mainMx=lastMainMxcsr.load(std::memory_order_relaxed);
    const unsigned cw=lastX87Cw.load(std::memory_order_relaxed);
    const unsigned long long elapsedMs=now>=sessionStartQpc?ticksToUs(now-sessionStartQpc)/1000ull:0ull;
    const unsigned long long windowMs=ticksToUs(winTicks)/1000ull;

    char buf[2400];
    int n=sprintf_s(
        buf,
        "{\"v\":1,\"seq\":%llu,\"event\":\"window\",\"reason\":\"%s\","
        "\"elapsed_ms\":%llu,\"window_ms\":%llu,"
        "\"env\":{\"sim_mxcsr\":\"0x%04x\",\"main_mxcsr\":\"0x%04x\",\"x87_cw\":\"0x%04x\","
        "\"ui78\":%u,\"in_city\":%s,\"traffic64\":%s,\"traffic_bypass\":%s,"
        "\"route_epoch\":%u,\"burst_ms\":%u,\"job_init_called\":%s,\"job_mask\":\"0x%x\","
        "\"va_avail_mb\":%u,\"ws_mb\":%u},"
        "\"frame\":{\"count\":%u,\"avg_us\":%u,\"p50_us\":%u,\"p95_us\":%u,\"max_us\":%u,\"present_us\":%llu},"
        "\"cpu_us\":{\"sim_frame\":%llu,\"sim_update\":%llu,\"pools\":%llu,\"frontier\":%llu,"
        "\"junction\":%llu,\"destinations\":%llu,\"refresh\":%llu,\"lanes\":%llu,"
        "\"graphics\":%llu,\"ui\":%llu,\"web_comp\":%llu,\"load_pump\":%llu,\"refpack\":%llu},"
        "\"traffic\":{\"sim_ticks\":%llu,\"pools_reg\":%llu,\"pools_all\":%llu,\"pools_cancel\":%llu,"
        "\"frontier_calls\":%llu,\"frontier_cancel\":%llu,\"local_pops\":%llu,\"adopted_pops\":%llu,"
        "\"batch_offers\":%llu,\"batch_takes\":%llu,\"batch_rej_mxcsr\":%llu,\"batch_rej_depth\":%llu,"
        "\"batch_rej_barrier\":%llu,\"batch_rej_gather\":%llu,\"batch_rej_slot\":%llu,\"batch_rej_stale\":%llu,"
        "\"pending_offers\":%llu,\"pending_hits\":%llu,\"pending_rej_mxcsr\":%llu,"
        "\"page_local_hits\":%llu,\"page_remote_hits\":%llu,\"page_remote_posts\":%llu,\"page_walk_fallbacks\":%llu,"
        "\"dest_calls\":%llu,\"dest_nonempty\":%llu,\"dest_empty\":%llu,\"dest_guard_rej\":%llu,"
        "\"refresh_calls\":%llu,\"refresh_fast\":%llu,\"refresh_stock\":%llu,\"refresh_guard_skip\":%llu,"
        "\"lane_prepass\":%llu,\"lane_changes\":%llu,\"lane_next\":%llu,\"lane_overrides\":%llu,"
        "\"lane_remote_hits\":%llu,\"lane_remote_posts\":%llu,\"lane_rej_mxcsr\":%llu},"
        "\"load\":{\"ui_calls\":%llu,\"ui_throttled\":%llu,\"load_rounds\":%llu,"
        "\"io_reads\":%llu,\"io_bytes\":%llu,\"zlib_reads\":%llu,"
        "\"refpack_calls\":%llu,\"refpack_bytes\":%llu,\"stream_r32_fast\":%llu,\"stream_rl_fast\":%llu}}\n",
        windowSeq++,reason,elapsedMs,windowMs,
        simMx&0xffffu,mainMx&0xffffu,cw&0xffffu,
        phase,inCity?"true":"false",traffic64On?"true":"false",bypassTraffic()?"true":"false",
        routeEpoch,lastBurstCap.load(std::memory_order_relaxed),
        jobInitCalled.load(std::memory_order_relaxed)?"true":"false",
        jobInitMask.load(std::memory_order_relaxed),
        queryAvailVaMb(),queryWorkingSetMb(),
        totalFrames,avgFrameUs,p50Us,p95Us,maxFrameUs,ticksToUs(tPresent),
        ticksToUs(tSimFrame),ticksToUs(tSimUpdate),ticksToUs(tPools),ticksToUs(tFrontier),
        ticksToUs(tJunction),ticksToUs(tDest),ticksToUs(tRefresh),ticksToUs(tLanes),
        ticksToUs(tGraphics),ticksToUs(tUi),ticksToUs(tWebComp),ticksToUs(tLoadPump),ticksToUs(tRefpack),
        simTicks,poolsReg,poolsAll,poolsCancel,
        frontierCalls,frontierCancel,localPops,adoptedPops,
        batchOffers,batchTakes,batchRejMxcsr,batchRejDepth,
        batchRejBarrier,batchRejGather,batchRejSlot,batchRejStale,
        pendingOffers,pendingHits,pendingRejMxcsr,
        pageLocalHits,pageRemoteHits,pageRemotePosts,pageWalkFallbacks,
        destCalls,destNonEmpty,destEmpty,destGuardRej,
        refreshCalls,refreshFast,refreshStock,refreshGuardSkip,
        lanePrepass,laneChanges,laneNext,laneOverrides,
        laneRemoteHits,laneRemotePosts,laneRejMxcsr,
        uiCalls,uiThrottled,loadRounds,
        ioReads,ioBytes,zlibReads,
        refpackCalls,refpackBytes,streamR32Fast,streamRlFast);
    if(n>0)writeLineLocked(buf,unsigned(n));
    if(closeFile)closeTraceLocked();
}

static void recordPresentSample(unsigned long long presentTicks,unsigned long long frameUs,
                                unsigned phase,bool inCity,bool traffic64On,unsigned routeEpoch){
    if(!isActive())return;
    noteMainFp();
    counters.tPresent.fetch_add(presentTicks,std::memory_order_relaxed);
    if(frameUs>0 && frameUs<10000000ull){
        AcquireSRWLockExclusive(&frameLock);
        const unsigned us=unsigned(frameUs);
        if(frameSampleCount<256u)frameSamples[frameSampleCount++]=us;
        ++frameTotalCount;
        frameSumUs+=us;
        if(us>frameMaxUs)frameMaxUs=us;
        ReleaseSRWLockExclusive(&frameLock);
    }
    flushInternal("interval",phase,inCity,traffic64On,routeEpoch,false,false);
}

static void observePhase(unsigned phase,bool inCity,bool traffic64On,unsigned routeEpoch){
    if(!isActive())return;
    noteMainFp();
    if(!phaseState.initialized){
        AcquireSRWLockExclusive(&ioLock);
        if(!phaseState.initialized){
            phaseState.initialized=true;
            phaseState.phase=phase;
            phaseState.startQpc=qpcNow();
        }
        ReleaseSRWLockExclusive(&ioLock);
    }
    if(phase!=phaseState.phase){
        flushInternal("phase",phase,inCity,traffic64On,routeEpoch,true,false);
    }else{
        flushInternal("interval",phase,inCity,traffic64On,routeEpoch,false,false);
    }
}

static void flushExit(unsigned phase,bool inCity,bool traffic64On,unsigned routeEpoch){
    flushInternal("exit",phase,inCity,traffic64On,routeEpoch,true,true);
}

static void configure(const wchar_t* iniPath){
    bool enablePerf=false,enableBypass=false;
    if(iniPath && iniPath[0]){
        enablePerf=GetPrivateProfileIntW(L"runtime",L"perfLog",0,iniPath)!=0;
        enableBypass=GetPrivateProfileIntW(L"runtime",L"trafficBypass",0,iniPath)!=0;
    }
    wchar_t buf[32]={};
    DWORD n=GetEnvironmentVariableW(L"OPENSCP_PERF_LOG",buf,_countof(buf));
    if(n>0 && n<_countof(buf))parseBoolToken(buf,enablePerf);
    n=GetEnvironmentVariableW(L"OPENSCP_TRAFFIC_BYPASS",buf,_countof(buf));
    if(n>0 && n<_countof(buf))parseBoolToken(buf,enableBypass);
    trafficBypassFlag.store(enableBypass,std::memory_order_relaxed);
    if(enablePerf){
        AcquireSRWLockExclusive(&ioLock);
        sessionStartQpc=qpcNow();
        lastFlushQpc=sessionStartQpc;
        windowSeq=0;
        phaseState={};
        ReleaseSRWLockExclusive(&ioLock);
    }
    activeFlag.store(enablePerf,std::memory_order_release);
}

#ifdef OPENSCP_INDEPENDENT_OWNER
static void setTestMode(bool enablePerf,const wchar_t* dir){
    AcquireSRWLockExclusive(&ioLock);
    closeTraceLocked();
    if(dir && dir[0])wcsncpy_s(outputDirOverride,dir,_TRUNCATE);
    else outputDirOverride[0]=0;
    sessionStartQpc=qpcNow();
    lastFlushQpc=sessionStartQpc;
    windowSeq=0;segmentIndex=0;segmentBytes=0;
    phaseState={};
    ReleaseSRWLockExclusive(&ioLock);
    activeFlag.store(enablePerf,std::memory_order_release);
}
#endif

}
