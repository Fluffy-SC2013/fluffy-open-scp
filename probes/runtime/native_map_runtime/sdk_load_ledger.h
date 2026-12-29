#pragma once
// Existing load operations only. One cumulative receipt per city, staged
// before the worker exists. No thread, allocation, file I/O or per-scalar clock.
namespace load42 {
using Tick=unsigned long long;
constexpr unsigned gapLimit=1024;
struct Gap { Tick elapsed,cpu,flags,skip; };
struct Mailbox { volatile LONG sequence; volatile LONG plan; Tick words[240]; Gap rows[gapLimit]; };
static_assert(sizeof(Mailbox)==(2+2*(240+4*gapLimit))*4);
enum Work:unsigned {File,Inflate,RefPack,Lots,Mesh,Pump,Drain,Terrain};
enum Field:unsigned {Start,Screen,Egb,World,Pending,Ready,End,Last,Mask,Transitions,Flags,
                     Views,Durations,MeshHits=21,Invalid=22,EgbEnd=23,WorkBase=24,Edges=48};
static bool enabled;
// Save entry is a UI policy even when the traffic ledger is disabled.
// A file open alone (e.g. browsing saves) cannot pause a running city.
enum SaveEntry:LONG {Idle,Reading,Loading};
static volatile LONG saveEntry;
static SRWLOCK gate=SRWLOCK_INIT;
struct Lock {
    Lock(){AcquireSRWLockExclusive(&gate);}
    ~Lock(){ReleaseSRWLockExclusive(&gate);}
};
static Tick words[240];
static Mailbox* published;
static HANDLE plannerWake;
static volatile LONG generation;
// Terrain selection runs on the frame thread. Publish once at a phase
// boundary so visiting a visible node never waits for the ledger lock.
static volatile LONG refinementGeneration;
static void publishRefinementPhase(){
    const auto mask=words[Mask];
    InterlockedExchange(&refinementGeneration,words[World] && (mask==7 || mask==6)?generation:0);
}
// Independent of the traffic mailbox. Terrain exists long before the first
// city frame. The render thread must never take the load lock to check it.
static volatile LONG frameReady;
inline bool canResolve(){return enabled && ReadAcquire(&frameReady)!=0;}
static LONG serial;
static Tick now(){
    LARGE_INTEGER t={};QueryPerformanceCounter(&t);return Tick(t.QuadPart);
}
#include "sdk_load_detail.h"
static void publish(){
    if(!published)return;
    InterlockedIncrement(&published->sequence);
    ++lotData[35];
    memcpy(published->words,words,sizeof(words));
    const unsigned n=unsigned(lotData[32]);
    if(n>copied)memcpy(published->rows+copied,gaps+copied,sizeof(Gap)*(n-copied));
    copied=n;
    InterlockedIncrement(&published->sequence);
    // Same 20 Hz snapshot and worker event. No per-job IPC or wait.
    if(plannerWake && sixGeneration)SetEvent(plannerWake);
}
static void attach(Mailbox* dest,HANDLE wake=nullptr){
    Lock guard;
    copied=0;published=dest;plannerWake=wake;
    publish();
}
static void detach(Mailbox* dest){
    Lock guard;
    if(published==dest){publish();published=nullptr;plannerWake=nullptr;}
}
static void reset(Tick t){
    InterlockedExchange(&refinementGeneration,0);
    InterlockedExchange(&frameReady,0);
    InterlockedExchange(&sixGeneration,0);
    memset(words,0,sizeof(words));
    copied=0;lastPublish=0;
    words[Start]=words[Last]=t;
    words[Mask]=8; // no phase observed yet
    serial=serial==LONG_MAX?1:serial+1;
    InterlockedExchange(&generation,serial);
}
static void world(){
    if(!enabled)return;
    Lock guard;
    const Tick t=now();
    if(!words[Start] || words[End] || words[World])reset(t);
    words[World]=t;
    publishRefinementPhase();
    publish();
}
static void retire(){
    InterlockedExchange(&saveEntry,Idle);
    if(!enabled)return;
    Lock guard;
    InterlockedExchange(&refinementGeneration,0);
    InterlockedExchange(&frameReady,0);
    if(!words[End])words[Flags]|=1;
    InterlockedExchange(&sixGeneration,0);InterlockedExchange(&generation,0);
    publish();
    // The session destructor can run later. Leave its final snapshot intact.
    published=nullptr;plannerWake=nullptr;
    memset(words,0,sizeof(words));
}
static void file(){
    if(!enabled)return;
    Lock guard;
    const Tick t=now();
    if(words[End])return;
    if(!words[Start])reset(t);
    if(!words[Egb])words[Egb]=t;
}
static void transition(Tick t,unsigned mask){
    if(words[Mask]==mask)return;
    if(words[Mask]==6)sliceEnd(t);
    if(mask==6)sliceStart(t);
    words[Durations+words[Mask]]+=t-words[Last];
    words[Mask]=mask;words[Last]=t;
    publishRefinementPhase();
    Tick i=words[Transitions]++;
    if(i<24){words[Edges+i*2]=t;words[Edges+i*2+1]=mask;}
    else words[Flags]|=2;
}
// Called from the existing UI update and completion paths on the frame
// thread. Loading screen is independent of the pending bitmask. A missing
// UI or an absent rising edge cannot be interpreted as a completed load.
// Only the call completing this load returns true. Its caller can reclaim
// idle buffers after the ledger lock has been released.
static bool phase(unsigned mask,bool visible,bool uiReturned){
    if(!enabled || (!visible && !mask && !ReadAcquire(&generation)))return false;
    Lock guard;
    if(words[End] || (!words[Start] && !visible && !mask))return false;
    const Tick t=now();
    if(!words[Start])reset(t);
    if(mask>7){words[Invalid]++;return false;}
    if(visible && !words[Screen])words[Screen]=t;
    if(mask && !words[Pending])words[Pending]=t;
    if(!visible && !mask && !words[World]){
        if(words[Screen] || words[Pending]){
            InterlockedExchange(&sixGeneration,0);InterlockedExchange(&generation,0);
            memset(words,0,sizeof(words));
        }
        return false;
    }
    if(!mask && !visible && !words[Pending] && !words[Screen])return false;
    const bool changed=words[Mask]!=mask;
    transition(t,mask);
    if(!mask && !visible && words[World]){
        if(!words[Ready])words[Ready]=t;
        if(uiReturned){
            words[Durations]+=t-words[Last];
            words[Last]=words[End]=t;
            InterlockedExchange(&frameReady,1);
            InterlockedExchange(&sixGeneration,0);InterlockedExchange(&generation,0);
        }
    }else words[Ready]=0;
    // Coalesce only intermediate updates. Edges, completion, attach and
    // retirement are always flushed, including same-mask screen closure.
    static const Tick period=[](){
        LARGE_INTEGER hz={};QueryPerformanceFrequency(&hz);return Tick(hz.QuadPart)/20;
    }();
    if(changed || words[End] || words[Ready]==t || words[Screen]==t || t-lastPublish>=period){
        lastPublish=t;publish();
    }else ++lotData[36];
    return words[End]!=0;
}
struct Scope {
    Work kind;
    LONG id;
    Tick started;
    unsigned units=0;
    bool hit=false;
    explicit Scope(Work k):kind(k),id(ReadAcquire(&generation)),started(id?now():0){}
    ~Scope(){
        if(!id)return;
        Tick t=now();
        Lock guard;
        if(id!=generation)return;
        auto p=words+WorkBase+3*kind;
        ++p[0];p[1]+=t-started;p[2]+=units;
        if(words[Mask]==6 && started>=words[Last]){
            auto q=extra+WorkSix+2*kind;
            ++q[0];q[1]+=t-started;
            if(kind==RefPack)batchDone(false,started,t,units);
        }
        if(kind==File && hit)++words[Views];
        if(kind==Mesh && hit)++words[MeshHits];
    }
};
}
