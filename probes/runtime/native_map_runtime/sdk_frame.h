#pragma once



// Included inside retail. Borrow the app only during its normal frame pump.
// No game pointer is kept across frames. The caller has already acquired
// the main thread before entering App::PumpMainThreadJobs.
extern "C" unsigned sdk_load_round(unsigned,unsigned,unsigned,unsigned);
extern "C" unsigned sdk_load_budget(unsigned,unsigned);
static void (__thiscall *graphicsUpdate)(void*,float,float);
static Byte* (__cdecl *textureManager)();
static void (__thiscall *drainTextures)(Byte*);
static unsigned (__thiscall *enterTextures)(Byte*,const void*);
static unsigned (__thiscall *leaveTextures)(Byte*);
static const void* lockTimeout;
static const unsigned noWait=0;
static const void* burstTimeout;
static const void* frameReturn;
static unsigned textureVtable;
static thread_local bool publishing;
static thread_local bool updating;
static thread_local bool frameThread;

#pragma comment(lib,"user32.lib")
// Explicit burst settings are hard limits. With no override the EA
// loading screen can spend its native budget on a moving texture queue.
static constexpr unsigned sliceMs=8,burstMs=16;
static unsigned burstOverride=UINT_MAX;
static bool configuredBurst;
static unsigned effectiveBurstMs(unsigned phase){
    if(!eaLoading || (phase!=2 && phase!=6))return burstMs;
    if(burstOverride!=UINT_MAX)return burstOverride;
    static unsigned cached=UINT_MAX;
    if(cached!=UINT_MAX)return cached;
    char buf[16]={};
    DWORD n=GetEnvironmentVariableA("OPENSCP_LOAD_BURST_MS",buf,sizeof(buf));
    if(n>0 && n<sizeof(buf)){
        char* end=nullptr;
        unsigned long v=strtoul(buf,&end,10);
        if(end!=buf && *end=='\0'){
            configuredBurst=true;
            cached=v==0?16u:unsigned((std::min)(160ul,(std::max)(16ul,v)));
            return cached;
        }
    }
    cached=burstMs;
    return cached;
}
static bool inputWait(unsigned ms){
    return MsgWaitForMultipleObjectsEx(0,nullptr,ms,QS_INPUT|QS_POSTMESSAGE|QS_SENDMESSAGE,
                                       MWMO_INPUTAVAILABLE)!=WAIT_TIMEOUT;
}
static bool pendingInput(){return inputWait(0);}
static unsigned frameSlice(unsigned phase,unsigned budget,unsigned elapsed){
    const unsigned cap=effectiveBurstMs(phase);
    unsigned remaining=elapsed<cap?cap-elapsed:0;
    unsigned extra=(std::min)(sliceMs,remaining);
    return (std::max)(budget,(std::min)(extra,sdk_load_budget(phase,budget)));
}
static bool (*yieldToInput)()=pendingInput;
static unsigned loadPhase(){
    Byte* state=ui();
    return state?word(state+0x78):0;
}
#ifdef OPENSCP_SKYLINE_MEMORY
} // retail
namespace cityGc {static void menu(Byte* system);}
namespace retail {
#endif
static void __fastcall graphics(void* self,void*,float dt,float seconds){
#ifdef OPENSCP_SKYLINE_MEMORY
    if(frameThread && !updating && !publishing && !inSdkCity())
        cityGc::menu(static_cast<Byte*>(self));
#endif
    if(!frameThread || updating || publishing || !inSdkCity())return graphicsUpdate(self,dt,seconds);
    const unsigned phase=loadPhase();
#ifdef OPENSCP_SKYLINE_MEMORY
    if(phase==6)heapGc::phaseSix();
#endif
    if((eaLoading && phase!=2 && phase!=6) || !sdk_load_round(phase,0,0,0) || yieldToInput())
        return graphicsUpdate(self,dt,seconds);
    updating=true;
    graphicsUpdate(self,dt,(std::max)(seconds,0.008f));
    updating=false;
}

} // retail
#include "sdk_textures.h"
namespace retail {
struct Pending {
    unsigned head,tail,slots[4],extra,jobs[4];
    bool any() const {
        return extra || head!=tail || slots[0] || slots[1] || slots[2] || slots[3];
    }
};
static Pending pending(Byte* ring){
    return {word(ring+0x4c),word(ring+0x5c),
            {word(ring+4),word(ring+20),word(ring+36),word(ring+52)},textures::mask(ring),
            {word(ring+8),word(ring+24),word(ring+40),word(ring+56)}};
}

// EA cJob::GetStatus (0x6e930) only locks manager+8 and reads job+0x14.
// When the native ring has no work it can publish, take that lock once.
// Never replace submission, publication, forced loads, or the extra slots.
static bool batchStatus;
static bool statusMatches(const Byte* base){
    auto check=[&](unsigned rva,unsigned size,unsigned expected){
        unsigned hash=2166136261u;
        for(unsigned i=0;i<size;++i)hash=(hash^base[rva+i])*16777619u;
        return hash==expected;
    };
    return check(0x6e930,0x32,0xca702e05u) && check(0xfb0f0,0x99,0x72dabec5u) &&
           check(0x4ee110,0xc0,0x7fc43fceu) && check(0x4ee1d0,0x25,0x19f41a47u);
}
static bool stillWorking(const Pending& p){
    if(p.extra)return false;
    const bool queued=p.head!=p.tail;
    if(queued){
#ifdef OPENSCP_SKYLINE_MEMORY
        if(!authoredMapActive() || load42::canResolve())return false;
#else
        return false;
#endif
    }
    Byte* manager=nullptr;
    unsigned count=0;
    for(unsigned i=0;i<4;++i){
        if(!p.slots[i]){
            if(queued)return false;
            continue;
        }
        if(!p.jobs[i])return false;
        auto pool=reinterpret_cast<Byte*>(word(reinterpret_cast<Byte*>(p.jobs[i])+0x28));
        if(!pool || (manager && manager!=pool))return false;
        manager=pool;++count;
    }
    if(count<2 || int(enterTextures(manager+8,&noWait))<=0)return false;
    bool waiting=true;
    for(unsigned i=0;i<4;++i)if(p.slots[i]){
        unsigned status=word(reinterpret_cast<Byte*>(p.jobs[i])+0x14);
        if(status-7u<=1u){waiting=false;break;}
    }
    leaveTextures(manager+8);
    return waiting;
}

// Lock only while visiting the native queue. Neither a job callback nor
// a scheduler yield may be issued while this wrapper holds the manager lock.
static unsigned loadMillis(){
    using namespace std::chrono;
    return unsigned(duration_cast<milliseconds>(steady_clock::now().time_since_epoch()).count());
}
static unsigned (*loadTime)()=loadMillis;
static unsigned char (__thiscall *jobPump)(void*,unsigned);
// Consecutive idle checks can exhaust 512 rounds in a fraction of the
// window. Ramp up to one window / 512 per check, resetting on progress.
// Yield to other runnable threads at the periodic job pass, not after
// every lock visit. A context switch can outlast a short decode.
static load42::Tick decodeDelay(unsigned stalled,load42::Tick quantum){
    return quantum*(std::min)(stalled,16u)/16;
}
static void yieldDecode(bool rolling,unsigned stalled,load42::Tick start){
    if(!rolling){SwitchToThread();return;}
    if(stalled%16==0 && SwitchToThread())return;
    static const auto quantum=[](){
        LARGE_INTEGER hz={};QueryPerformanceFrequency(&hz);
        return load42::Tick(hz.QuadPart)*burstMs/(1000u*512);
    }();
    const auto delay=decodeDelay(stalled,quantum);
    while(load42::now()-start<delay){
        for(unsigned i=0;i<16;++i)_mm_pause();
    }
}
static void publishFrame(void* self,unsigned phase,unsigned budget){
    load42::Burst audit;
    const unsigned start=loadTime();
    auto elapsed=[&](){return loadTime()-start;};
    auto city=InterlockedCompareExchangePointer(&sdkTerrain,nullptr,nullptr);
    auto current=[&](){
        return city && city==InterlockedCompareExchangePointer(&sdkTerrain,nullptr,nullptr)
            && loadPhase()==phase;
    };
    publishing=true;
    struct Reset { ~Reset(){publishing=false;} } reset;
    if(yieldToInput()){++audit[load42::InputExit];return pump(self,budget);}
    const bool canPump=eaLoading && phase==6 && audit.id && jobPump;
    bool busy=false;
    {
        load42::Scope work(load42::Pump);
        unsigned slice=frameSlice(phase,budget,0);
        if(canPump){
            busy=jobPump(self,slice)==1;
            ++audit.jobs[load42::Primary];
            audit.jobs[load42::Busy]+=busy;
        }else pump(self,slice);
    }
    if(!current()){++audit[load42::PhaseExit];return;}
    Byte* mgr=textureManager();
    if(!mgr || word(mgr)!=textureVtable){++audit[load42::NoManager];return;}
    Byte* ring=mgr+0xdc;
    unsigned burstLimit=effectiveBurstMs(phase);
    const bool rolling=canPump && budget>burstMs && burstOverride==UINT_MAX && !configuredBurst;
    const unsigned ceiling=rolling?(std::min)(160u,budget):burstLimit;
    auto optionalSlice=[&](unsigned spent){
        unsigned n=(std::min)(budget,burstLimit-spent);
        return rolling?(std::min)(sliceMs,n):n;
    };
    audit[load42::BudgetMs]=burstLimit;
    unsigned stalled=0,remaining=0;
    bool approved=false;
    for(unsigned round=0;current();++round){
        if(canPump && audit.id!=ReadAcquire(&load42::sixGeneration)){++audit[load42::PhaseExit];break;}
        const unsigned action=sdk_load_round(phase,round,elapsed(),stalled);
        if(!action){++audit[load42::PolicyExit];break;}
        if(elapsed()>=burstLimit){++audit[load42::Deadline];break;}
        if(textureManager()!=mgr){++audit[load42::NoManager];break;}
        if(yieldToInput()){++audit[load42::InputExit];break;}
        // Optional bursts must not block input behind a busy texture worker.
        // Only EA's verified try-once path accepts a zero absolute deadline.
        // The mandatory synchronous texture handoff retains its own timeout.
        auto lockStart=audit.id?load42::now():0;
        int entered=int(enterTextures(mgr+0x38,burstTimeout));
        if(audit.id)audit[load42::LockTicks]+=load42::now()-lockStart;
        if(entered<=0){++audit[load42::LockMiss];break;}
        // The native lock may consume the rest of the burst. Do not start
        // another job after the deadline; leave the queue for the next frame.
        if(city!=ReadPointerAcquire(&sdkTerrain) || elapsed()>=burstLimit ||
           !sdk_load_round(phase,round,elapsed(),stalled)){
            leaveTextures(mgr+0x38);
            ++audit[load42::PolicyExit];break;
        }
        Pending before=pending(ring);
        if(before.any() && !(canPump && batchStatus && stillWorking(before))){
            load42::Scope work(load42::Drain);
            textures::drain(ring,nullptr);
        }
        Pending after=pending(ring);
        leaveTextures(mgr+0x38);
        const bool changed=memcmp(&before,&after,sizeof(before))!=0;
        if(audit.id){
            audit[load42::PendingBefore]+=before.any();
            audit[load42::PendingAfter]+=after.any();
            unsigned occupied=(before.head!=before.tail)+(before.extra!=0u);
            for(auto v:before.slots)occupied+=v!=0;
            audit[load42::PeakPending]=(std::max)(audit[load42::PeakPending],load42::Tick(occupied));
            if(before.any())++audit[changed?load42::Changed:load42::Unchanged];
        }
        if(!after.any()){
            // The last texture can unblock a completion, and that callback
            // can in turn enqueue a new texture. Alternate the two queues
            // under ONE worker grant for this frame, even after a long drain.
            // A later periodic pass can make progress even when the
            // primary was idle. Only a busy primary qualifies for a grant.
            if(!busy || !audit.jobs[load42::Busy]){++audit[load42::Empty];break;}
            if(!approved){
                ++audit.jobs[load42::Eligible];
                remaining=audit.allowance();
                if(!remaining){++audit[load42::Empty];break;}
                ++audit.jobs[load42::Approved];
                approved=true;
            }
            if(!remaining){++audit[load42::Empty];break;}
            auto began=load42::now();
            if(!before.any())SwitchToThread();
            auto stop=[&](load42::Metric why){++audit[why];++audit.jobs[load42::Stopped];};
            if(!current() || audit.id!=ReadAcquire(&load42::sixGeneration)){stop(load42::PhaseExit);break;}
            if(yieldToInput()){stop(load42::InputExit);break;}
            if(textureManager()!=mgr){stop(load42::NoManager);break;}
            const unsigned spent=elapsed();
            if(spent>=burstLimit || !budget){stop(load42::Deadline);break;}
            --remaining;
            ++audit.jobs[load42::Followups];
            {
                load42::Scope work(load42::Pump);
                busy=jobPump(self,optionalSlice(spent))==1;
            }
            audit.jobs[load42::FollowTicks]+=load42::now()-began;
            if(!busy){++audit[load42::Empty];break;}
            ++audit.jobs[load42::Useful];
            if(audit.jobs[load42::Followups]==1)++audit.jobs[load42::Advanced];
            stalled=0;
            continue;
        }
        if(!current()){++audit[load42::PhaseExit];break;}
        if(!changed){
            ++stalled;
            // A pending texture can itself depend on a main-thread job.
            // Service the periodic pass BEFORE yielding. Once the 1 ms
            // backoff starts, check at each wake instead of sleeping up
            // to 16 times between passes. Never use an empty-ring grant.
            if(canPump && budget && (busy || stalled>=160 ||
                                     sdk_load_round(phase,round+1,elapsed(),stalled)==2)){
                if(audit.id!=ReadAcquire(&load42::sixGeneration)){++audit[load42::PhaseExit];break;}
                if(yieldToInput()){++audit[load42::InputExit];break;}
                if(textureManager()!=mgr){++audit[load42::NoManager];break;}
                const unsigned spent=elapsed();
                if(spent>=burstLimit){++audit[load42::Deadline];break;}
                if(!sdk_load_round(phase,round+1,spent,stalled)){++audit[load42::PolicyExit];break;}
                load42::Scope work(load42::Pump);
                busy=jobPump(self,frameSlice(phase,optionalSlice(spent),spent))==1;
                if(busy){stalled=0;continue;}
                if(!current()){++audit[load42::PhaseExit];break;}
            }
            auto waitStart=audit.id?load42::now():0;
            bool stop=false;
            if(stalled>=160){
                if(elapsed()>=burstLimit){++audit[load42::Deadline];break;}
                stop=inputWait(1);
            }else yieldDecode(rolling,stalled,waitStart);
            ++audit[load42::WaitCount];
            if(audit.id)audit[load42::WaitTicks]+=load42::now()-waitStart;
            if(stop){++audit[load42::InputExit];break;}
            if(canPump && budget)continue;
        }else{
            stalled=0;
            // One more normal window only on observable slot/FIFO progress.
            // Never restart an expired frame, extend empty or stuck queues,
            // or reset the 512-round limit or the worker's single grant.
            if(rolling){
                const unsigned spent=elapsed();
                if(spent<burstLimit){
                    burstLimit=(std::min)(ceiling,spent+burstMs);
                    audit[load42::BudgetMs]=burstLimit;
                }
            }
        }
        unsigned next=sdk_load_round(phase,round+1,elapsed(),stalled);
        if(!next){++audit[load42::PolicyExit];break;}
        if(yieldToInput()){++audit[load42::InputExit];break;}
        if(next==2 && current() && textureManager()==mgr){
            unsigned spent=elapsed();
            if(spent>=burstLimit){++audit[load42::Deadline];break;}
            load42::Scope work(load42::Pump);
            const auto slice=frameSlice(phase,optionalSlice(spent),spent);
            if(canPump)busy=jobPump(self,slice)==1;
            else pump(self,slice);
        }
    }
}
