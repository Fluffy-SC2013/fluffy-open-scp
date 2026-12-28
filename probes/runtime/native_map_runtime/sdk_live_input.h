#pragma once
// Scene73 ABI shared with examples/support/live_scene.rs. One producer
// owns payload at 1, the renderer at 2, the presentation thread at 3.
namespace live73 {
struct Frame {
    DWORD magic,width,height;
    volatile LONG state,stop;
    unsigned count;
    float clip[16],poses[4096][13];
};
static_assert(sizeof(Frame)==88+4096*52);
inline SRWLOCK inputLock=SRWLOCK_INIT;
inline Frame* input=nullptr;
inline HANDLE ready=nullptr;
inline volatile LONG enabled=0;
inline ULONGLONG submitted=0;
inline void publish(const void* matrix,const unsigned char* rows,unsigned count){
    if(!rows || count<32 || !TryAcquireSRWLockExclusive(&inputLock))return;
    auto f=input;
    if(f && ReadAcquire(&f->state)==1){
        f->count=(std::min)(4096u,count);
        memcpy(f->clip,matrix,64);
        for(unsigned i=0;i<f->count;++i)memcpy(f->poses[i],rows+56*i+4,52);
        submitted=GetTickCount64();
        InterlockedExchange(&f->state,2);
        SetEvent(ready);
    }
    ReleaseSRWLockExclusive(&inputLock);
}
}
