#pragma once
// Included inside sim17. One city worker, one replaceable clock request,
// one bounded resource job. No engine addresses are handed to the worker.
namespace lane {
struct Input {unsigned tick;float rate,carry,elapsed,samples;};
struct Program {float pending,samples,period,divisor;unsigned count,ticks[64];};
struct Ticket {unsigned serial,version,mxcsr;Input input;};
static_assert(sizeof(Input)==20 && sizeof(Program)==276);
extern "C" bool sdk_clock_frame(const Input*,Program*);
static CONDITION_VARIABLE wake=CONDITION_VARIABLE_INIT;
static HANDLE thread;
static bool exiting,waiting;
static unsigned serial;
static Ticket request,completed;
static Program result;
static std::unique_ptr<Solve> queued;
static void serviceClock(){
    Ticket t{};
    AcquireSRWLockExclusive(&lock);
    if(waiting && !exiting){t=request;waiting=false;}
    ReleaseSRWLockExclusive(&lock);
    if(!t.serial)return;
    Program output{};
    unsigned prior=_mm_getcsr();
    _mm_setcsr(0x1f80u|(t.mxcsr&0x8040u));
    bool valid=sdk_clock_frame(&t.input,&output);
    _mm_setcsr(prior);
    AcquireSRWLockExclusive(&lock);
    if(!exiting && valid && t.version==unsigned(generation) && t.serial==serial){
        completed=t;result=output;
    }
    ReleaseSRWLockExclusive(&lock);
}
#include "sdk_reduction.h"
static void loop(){
    SYSTEM_INFO info{};
    GetSystemInfo(&info);
    const unsigned limit=workerLimit();
    for(;;){
        std::unique_ptr<Solve> job;
        AcquireSRWLockExclusive(&lock);
        while(!exiting && !waiting && !queued)
            SleepConditionVariableSRW(&wake,&lock,INFINITE,0);
        if(exiting){ReleaseSRWLockExclusive(&lock);return;}
        job.swap(queued);
        ReleaseSRWLockExclusive(&lock);
        serviceClock();
        if(!job)continue;
        bool valid=job->generation==unsigned(generation);
        try{
            valid=valid && job->plan.build(job->plan.base,job->predicted);
            if(valid)job->clock.prepare(job->plan.base,job->predicted);
            if(valid && job->mode==TotalsMode::Live){
                // Only the owner sees live inventory. Recycled scratch has
                // no relationship to the next tick's resource values.
                valid=job->size && job->sum.size()==job->size;
            }else if(valid && job->size){
                unsigned lanes=sdk_city_workers(unsigned(job->input.rows.size()),job->size,
                                                info.dwNumberOfProcessors,limit);
                valid=reduceCity(*job,lanes);
            }else if(!job->clock.count)valid=false;
        }catch(const std::bad_alloc&){valid=false;}
        AcquireSRWLockExclusive(&lock);
        if(!exiting && valid && job->generation==unsigned(generation))ready.swap(job);
        InterlockedExchange(&running,0);
        ReleaseSRWLockExclusive(&lock);
    }
}
static DWORD WINAPI entry(void* module){
    loop();
    FreeLibraryAndExitThread(static_cast<HMODULE>(module),0);
}
// Called only while holding the publication lock, never from DllMain.
static bool start(){
    if(exiting)return false;
    if(thread)return true;
    HMODULE module=nullptr;
    if(!GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
        reinterpret_cast<LPCWSTR>(&entry),&module))return false;
    thread=CreateThread(nullptr,0,entry,module,0,nullptr);
    if(!thread)FreeLibrary(module);
    return thread!=nullptr;
}
static unsigned offer(Input input){
    if(!TryAcquireSRWLockExclusive(&lock))return 0;
    unsigned id=0;
    if(start()){
        if(!++serial)++serial;
        id=serial;
        request={id,unsigned(generation),_mm_getcsr(),input};
        waiting=true;
        WakeConditionVariable(&wake);
    }
    ReleaseSRWLockExclusive(&lock);
    return id;
}
static bool consume(unsigned id,const Input& input,Program& output){
    if(!id || !TryAcquireSRWLockExclusive(&lock))return false;
    bool valid=completed.serial==id && serial==id &&
        completed.version==unsigned(generation) &&
        !((completed.mxcsr^_mm_getcsr())&0xe040u) &&
        !memcmp(&input,&completed.input,sizeof(input));
    if(valid)output=result;
    if(serial==id){waiting=false;completed.serial=0;++serial;}
    ReleaseSRWLockExclusive(&lock);
    return valid;
}
static bool enqueue(std::unique_ptr<Solve>& job){
    AcquireSRWLockExclusive(&lock);
    bool ok=job->generation==unsigned(generation) && !queued && start();
    if(ok){queued.swap(job);WakeConditionVariable(&wake);}
    ReleaseSRWLockExclusive(&lock);
    return ok;
}
}
static void stop(){
    reset();
    AcquireSRWLockExclusive(&lock);
    if(lane::exiting || !lane::thread){ReleaseSRWLockExclusive(&lock);return;}
    lane::exiting=true;
    lane::waiting=false;
    HANDLE h=lane::thread;
    WakeConditionVariable(&lane::wake);
    ReleaseSRWLockExclusive(&lock);
    // Only the terrain lifecycle joins. Bound the wait so a wedged worker
    // never triggers an indefinite main-thread AppHangB1; on timeout leave
    // exiting=true and retain worker state rather than freeing under it.
    if(WaitForSingleObject(h,5000)!=WAIT_OBJECT_0)return;
    CloseHandle(h);
    AcquireSRWLockExclusive(&lock);
    lane::thread=nullptr;
    if(lane::queued){lane::queued.reset();InterlockedExchange(&running,0);}
    lane::exiting=false;
    ReleaseSRWLockExclusive(&lock);
}
