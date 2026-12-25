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
struct Debit {
    U ordinal,local=0;
    bool opaque=false;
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
        totals.local+=local;
        totals.opaque+=opaque?1u:0u;
        publish();
    }
};
}
