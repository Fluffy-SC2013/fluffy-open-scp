#pragma once
// EA41: settle the existing frontier budget once per invocation. No file,
// clock, allocation, or shared counter update per heap pop. This lock protects
// only the numeric ledger and its mapping lifetime, never simulation or IPC.
namespace settlement {
struct Guard {
    static inline SRWLOCK gate=SRWLOCK_INIT;
    Guard(){AcquireSRWLockExclusive(&gate);}
    ~Guard(){ReleaseSRWLockExclusive(&gate);}
};
struct Totals {
    U ordinal=0,active=0;
    unsigned long long local=0,opaque=0,calls=0;
    unsigned long long turn[12]={};
};
static Totals totals;
static Shared* destination;
static void publish(bool failed=false){
    if(!destination)return;
    auto& h=destination->ledger;
    InterlockedIncrement(&h.sequence);
    h.active=totals.active;
    h.local=totals.local;
    h.opaque=totals.opaque;
    h.calls=totals.calls;
    memcpy(destination->turn,totals.turn,sizeof(totals.turn));
    h.state=failed?2u:1u;
    InterlockedIncrement(&h.sequence);
}
static U start(){
    Guard guard;
    totals=Totals{totals.ordinal+1};
    return totals.ordinal;
}
static void attach(Shared* m){
    Guard guard;
    destination=m;
    publish();
}
static void detach(Shared* m,bool failed){
    Guard guard;
    if(m==destination){
        publish(failed);
        destination=nullptr;
    }
}
// Aggregate the existing simulation update. Never read the game object
// after gameUpdate, which can unload the city. Only consecutive active
// entries in one session are comparable for simulation advance.
struct Update {
    U ordinal=0,tick=0;
    load42::Tick started=0;
    void begin(U current){
        Guard guard;
        ordinal=totals.ordinal;tick=current;started=load42::now();
    }
    ~Update(){
        struct Previous {U ordinal,tick;load42::Tick started;};
        static thread_local Previous prev={};
        if(!ordinal){prev={};return;}
        auto delta=load42::now()-started;
        static const auto budget=[](){LARGE_INTEGER hz={};QueryPerformanceFrequency(&hz);
            return load42::Tick(hz.QuadPart)/60;}();
        Guard guard;
        if(ordinal!=totals.ordinal){prev={};return;}
        auto p=totals.turn;
        ++p[6];p[7]+=delta;p[8]+=delta>budget;
        p[9]=(std::max)(p[9],delta);
        if(prev.ordinal==ordinal && tick>=prev.tick && started>prev.started){
            p[10]+=tick-prev.tick;p[11]+=started-prev.started;
        }
        prev={ordinal,tick,started};
        publish();
    }
};
struct Debit {
    U ordinal,local=0;
    bool opaque=false,whole=false,timedOut=false;
    load42::Tick started=load42::now(),capture=0,wait=0,commit=0;
    Debit(){
        Guard guard;
        ordinal=totals.ordinal;
        ++totals.active;
        publish();
    }
    ~Debit(){
        Guard guard;
        if(ordinal!=totals.ordinal)return;
        --totals.active;
        ++totals.calls;
        totals.turn[0]+=whole;
        totals.turn[1]+=load42::now()-started;
        totals.turn[2]+=capture;
        totals.turn[3]+=wait;
        totals.turn[4]+=commit;
        totals.turn[5]+=timedOut;
        totals.local+=local;
        totals.opaque+=opaque?1u:0u;
        publish();
    }
};
}
