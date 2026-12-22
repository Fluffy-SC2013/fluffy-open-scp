#pragma once
// Included inside sim17. One city worker, one replaceable clock request,
// one bounded resource job. Engine access requires a synchronous handoff.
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
// A borrowed command lives on the caller stack until completion. Never
// time out and replay a partially executed transaction on another thread.
struct Command {
    void (*invoke)(void*);
    void* context;
    unsigned mxcsr;
    bool done;
};
static Command* pendingCommand;
static thread_local bool onLane;
static CONDITION_VARIABLE returned=CONDITION_VARIABLE_INIT;
static void serviceCommand(){
    AcquireSRWLockExclusive(&lock);
    auto job=pendingCommand;
    ReleaseSRWLockExclusive(&lock);
    if(!job)return;
    unsigned saved=_mm_getcsr();
    _mm_setcsr(job->mxcsr);
    job->invoke(job->context);
    _mm_setcsr(saved);
    AcquireSRWLockExclusive(&lock);
    pendingCommand=nullptr;
    job->done=true;
    WakeAllConditionVariable(&returned);
    ReleaseSRWLockExclusive(&lock);
}
static void loop(){
    onLane=true;
    for(;;){
        std::unique_ptr<Solve> job;
        AcquireSRWLockExclusive(&lock);
        while(!exiting && !waiting && !queued && !pendingCommand)
            SleepConditionVariableSRW(&wake,&lock,INFINITE,0);
        if(exiting && !pendingCommand){ReleaseSRWLockExclusive(&lock);return;}
        job.swap(queued);
        ReleaseSRWLockExclusive(&lock);
        serviceClock();
        serviceCommand();
        if(!job)continue;
        bool valid=job->generation==unsigned(generation);
        try{
            valid=valid && job->plan.build(job->plan.base,job->predicted);
            if(valid)job->sum.assign(job->size,0);
            unsigned n=unsigned(job->input.rows.size());
            for(unsigned i=0;valid && i<n;i+=16384){
                serviceClock();
                serviceCommand();
                valid=job->generation==unsigned(generation) &&
                    sdk_frame_reconcile(job->sum.data(),job->size,nullptr,0,
                                        job->input.rows.data()+i,(std::min)(16384u,n-i));
            }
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
template<class F> static void transfer(F fn){
    if(onLane){fn();return;}
    Command command{[](void* p){(*static_cast<F*>(p))();},&fn,_mm_getcsr(),false};
    AcquireSRWLockExclusive(&lock);
    if(pendingCommand || !start()){
        ReleaseSRWLockExclusive(&lock);
        fn();return;
    }
    pendingCommand=&command;
    WakeConditionVariable(&wake);
    while(!command.done)SleepConditionVariableSRW(&returned,&lock,INFINITE,0);
    ReleaseSRWLockExclusive(&lock);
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
    if(lane::onLane)return;
    AcquireSRWLockExclusive(&lock);
    if(lane::exiting || !lane::thread){ReleaseSRWLockExclusive(&lock);return;}
    lane::exiting=true;
    lane::waiting=false;
    HANDLE h=lane::thread;
    WakeConditionVariable(&lane::wake);
    ReleaseSRWLockExclusive(&lock);
    // Only the terrain lifecycle joins. The worker never calls the owner.
    WaitForSingleObject(h,INFINITE);
    CloseHandle(h);
    AcquireSRWLockExclusive(&lock);
    lane::thread=nullptr;
    if(lane::queued){lane::queued.reset();InterlockedExchange(&running,0);}
    lane::exiting=false;
    ReleaseSRWLockExclusive(&lock);
}
