#pragma once
// Inside load42. All mutations of the phase ledger run under gate. The
// boundary clock follows the existing UI / completion / lot calls only.
// Gaps include arbitrary host work and are never classified as idle time.
enum Slice:unsigned {Ui,Completion,Lot,AfterUi,AfterCompletion,AfterLot,Initial};
enum Metric:unsigned {
    CpuInvalid=28,WrongThread,UiSkipped,FrameCalls,InputExit,NoManager,Deadline,
    LockMiss,Empty,Changed,Unchanged,WaitCount,WaitTicks,LockTicks,BudgetMs,
    BurstTicks,PhaseExit,PendingBefore,PendingAfter,PolicyExit,PeakPending,
    StreamOpen=52,Bound,Early,Missed,OpenFailure,OpenTicks,
    SnapshotSmall=60,SnapshotSize,SnapshotMemory,SnapshotFormat,SnapshotBusy,
    SnapshotInvalid,SnapshotIo,SnapshotLarge,SnapshotBytes,NativeBytes,
    NativeCalls,NativeTicks,NativeErrors,LargeAttempts,MaxDecodedSeen,
    FileSlots,SnapshotReused,StreamErrors,
    WorkSix=80  // count, inclusive ticks for each existing work group
};
static Tick* const extra=words+96;
static Tick cursor,cpuCursor;
static unsigned bucket;
static DWORD frameOwner;
static unsigned depth;
static volatile LONG sixGeneration;
static LONG sixSerial;
#include "sdk_load_gaps.h"
static Tick threadTime(){
    FILETIME created,exit,kernel,user;
    if(!GetThreadTimes(GetCurrentThread(),&created,&exit,&kernel,&user)){
        ++extra[CpuInvalid];return 0;
    }
    return (Tick(kernel.dwHighDateTime)<<32)+kernel.dwLowDateTime+
           (Tick(user.dwHighDateTime)<<32)+user.dwLowDateTime;
}
static void sliceStart(Tick t){
    firstGap=true;startGap();
    frameOwner=GetCurrentThreadId();
    cursor=t;cpuCursor=threadTime();bucket=Initial;depth=0;
    sixSerial=sixSerial==LONG_MAX?1:sixSerial+1;
    InterlockedExchange(&sixGeneration,sixSerial);
}
static void advance(Tick t,unsigned next){
    const Tick cpu=threadTime(),delta=t-cursor;
    extra[bucket]+=delta;
    ++extra[7+bucket];
    extra[14+bucket]=(std::max)(extra[14+bucket],delta);
    if(cpu>=cpuCursor)extra[21+bucket]+=cpu-cpuCursor;
    else ++extra[CpuInvalid];
    if(bucket==AfterLot)sealGap(delta,cpu>=cpuCursor?cpu-cpuCursor:0,next);
    if(next==AfterLot)startGap();
    bucket=next;cursor=t;cpuCursor=cpu;
}
static void sliceEnd(Tick t){
    if(GetCurrentThreadId()!=frameOwner)++extra[WrongThread];
    advance(t,Initial);
    InterlockedExchange(&sixGeneration,0);
}
struct Segment {
    unsigned prev=0,kind;
    LONG id;
    Tick entry=0;
    explicit Segment(Slice k,bool track=true):kind(k),id(track?ReadAcquire(&sixGeneration):0){
        if(!id)return;
        Lock hold;
        if(id!=sixGeneration || GetCurrentThreadId()!=frameOwner){
            if(id==sixGeneration)++extra[WrongThread];
            id=0;return;
        }
        prev=bucket;entry=now();++depth;
        advance(entry,kind);
    }
    ~Segment(){
        if(!id)return;
        Lock hold;
        if(id==sixGeneration && depth && entry<=cursor)
            advance(now(),--depth?prev:kind+3);
    }
};
static void add(Metric key,Tick amount=1){
    const LONG id=ReadAcquire(&generation);
    if(!id)return;
    Lock hold;
    if(id==generation){
        extra[key]+=amount;
        if(key==UiSkipped)skipBoundary();
    }
}
// Accumulate within one publication loop. Never take the clock ledger
// lock from a per-round counter or keep it across a native callback.
enum Dispatch:unsigned {Primary,Busy,Approved,Followups,Useful,FollowTicks,Advanced,Stopped,Eligible,Replies};
struct Burst {
    Tick jobs[10]={};
    unsigned allowance(){
        if(!id || !TryAcquireSRWLockShared(&gate))return 0;
        unsigned limit=0;
        if(published && id==sixGeneration){
            unsigned reply=unsigned(ReadAcquire(&published->plan));
            unsigned seq=unsigned(published->sequence);
            if(seq && (reply>>3)==(seq&0x1fffffffu) && (reply&7)<=6){
                ++jobs[Replies];
                limit=reply&7;
            }
        }
        ReleaseSRWLockShared(&gate);
        return limit;
    }
    LONG id=ReadAcquire(&sixGeneration);
    Tick counts[PeakPending-FrameCalls+1]={};
    Tick start=id?now():0;
    Tick& operator[](Metric field){return counts[field-FrameCalls];}
    ~Burst(){
        if(!id)return;
        Tick end=now();
        Lock hold;
        if(id!=sixGeneration)return;
        for(unsigned i=0;i<10;++i)lotData[38+i]+=jobs[i];
        ++(*this)[FrameCalls];
        (*this)[BurstTicks]+=end-start;
        for(unsigned i=FrameCalls;i<PeakPending;i++)extra[i]+=counts[i-FrameCalls];
        extra[PeakPending]=(std::max)(extra[PeakPending],(*this)[PeakPending]);
    }
};
