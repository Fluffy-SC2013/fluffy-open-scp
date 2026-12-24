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
// Check outstanding input without removing, translating or dispatching it.
// Only the extra load rounds yield. The owner's normal pump still runs.
// Limit only the extra work requested by the adapter. Never reduce a
// mandatory EA budget or change Present, vsync, simulation delta or focus.
static constexpr unsigned sliceMs=8,burstMs=16;
static bool inputWait(unsigned ms){
    return MsgWaitForMultipleObjectsEx(0,nullptr,ms,QS_INPUT|QS_POSTMESSAGE|QS_SENDMESSAGE,
                                       MWMO_INPUTAVAILABLE)!=WAIT_TIMEOUT;
}
static bool pendingInput(){return inputWait(0);}
static unsigned frameSlice(unsigned phase,unsigned budget,unsigned elapsed){
    unsigned remaining=elapsed<burstMs?burstMs-elapsed:0;
    unsigned extra=(std::min)(sliceMs,remaining);
    return (std::max)(budget,(std::min)(extra,sdk_load_budget(phase,budget)));
}
static bool (*yieldToInput)()=pendingInput;
static unsigned loadPhase(){
    Byte* state=ui();
    return state?word(state+0x78):0;
}
static void __fastcall graphics(void* self,void*,float dt,float seconds){
    if(!frameThread || updating || publishing || !inSdkCity() ||
       !sdk_load_round(loadPhase(),0,0,0) || yieldToInput())
        return graphicsUpdate(self,dt,seconds);
    updating=true;
    graphicsUpdate(self,dt,(std::max)(seconds,0.008f));
    updating=false;
}

} // retail
#include "sdk_textures.h"
namespace retail {
struct Pending {
    unsigned head,tail,slots[4],extra;
    bool any() const {
        return extra || head!=tail || slots[0] || slots[1] || slots[2] || slots[3];
    }
};
static Pending pending(Byte* ring){
    return {word(ring+0x4c),word(ring+0x5c),
            {word(ring+4),word(ring+20),word(ring+36),word(ring+52)},textures::mask(ring)};
}

// Lock only while visiting the native queue. Neither a job callback nor
// a scheduler yield may be issued while this wrapper holds the manager lock.
static unsigned loadMillis(){
    using namespace std::chrono;
    return unsigned(duration_cast<milliseconds>(steady_clock::now().time_since_epoch()).count());
}
static unsigned (*loadTime)()=loadMillis;
static void publishFrame(void* self,unsigned phase,unsigned budget){
    const unsigned start=loadTime();
    auto elapsed=[&](){return loadTime()-start;};
    auto city=InterlockedCompareExchangePointer(&sdkTerrain,nullptr,nullptr);
    auto current=[&](){
        return city && city==InterlockedCompareExchangePointer(&sdkTerrain,nullptr,nullptr)
            && loadPhase()==phase;
    };
    publishing=true;
    struct Reset { ~Reset(){publishing=false;} } reset;
    if(yieldToInput())return pump(self,budget);
    pump(self,frameSlice(phase,budget,0));
    if(!current())return;
    Byte* mgr=textureManager();
    if(!mgr || word(mgr)!=textureVtable)return;
    Byte* ring=mgr+0xdc;
    unsigned stalled=0;
    for(unsigned round=0;current();++round){
        const unsigned action=sdk_load_round(phase,round,elapsed(),stalled);
        if(!action || elapsed()>=burstMs || textureManager()!=mgr || yieldToInput())break;
        // Optional bursts must not block input behind a busy texture worker.
        // Only EA's verified try-once path accepts a zero absolute deadline.
        // The mandatory synchronous texture handoff retains its own timeout.
        if(int(enterTextures(mgr+0x38,burstTimeout))<=0)break;
        // The native lock may consume the rest of the burst. Do not start
        // another job after the deadline; leave the queue for the next frame.
        if(city!=ReadPointerAcquire(&sdkTerrain) || elapsed()>=burstMs ||
           !sdk_load_round(phase,round,elapsed(),stalled)){
            leaveTextures(mgr+0x38);
            break;
        }
        Pending before=pending(ring);
        if(before.any())textures::drain(ring,nullptr);
        Pending after=pending(ring);
        leaveTextures(mgr+0x38);
        if(!before.any() || !after.any() || !current())break;
        if(!memcmp(&before,&after,sizeof(before))){
            ++stalled;
            if(stalled>=160){
                if(elapsed()>=burstMs || inputWait(1))break;
            }else SwitchToThread();
        }else stalled=0;
        unsigned next=sdk_load_round(phase,round+1,elapsed(),stalled);
        if(!next || yieldToInput())break;
        if(next==2 && current() && textureManager()==mgr){
            unsigned spent=elapsed();
            if(spent>=burstMs || budget>burstMs-spent)break;
            pump(self,frameSlice(phase,budget,spent));
        }
    }
}
