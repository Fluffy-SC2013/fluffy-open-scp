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
    unsigned long long turn[12]={},speed[4][32]={},vehicle[4][40]={},walking[4][16]={},velocity[4][12]={};
};
static Totals totals;
static Shared* destination;
static void publish(bool failed=false,bool detail=false){
    if(!destination)return;
    auto& h=destination->ledger;
    InterlockedIncrement(&h.sequence);
    h.active=totals.active;
    h.local=totals.local;
    h.opaque=totals.opaque;
    h.calls=totals.calls;
    memcpy(destination->turn,totals.turn,sizeof(totals.turn));
    if(detail)memcpy(destination->speed,totals.speed,sizeof(totals.speed));
    if(detail)memcpy(destination->vehicle,totals.vehicle,sizeof(totals.vehicle));
    if(detail)memcpy(destination->walking,totals.walking,sizeof(totals.walking));
    if(detail)memcpy(destination->velocity,totals.velocity,sizeof(totals.velocity));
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
    publish(false,true);
}
static void detach(Shared* m,bool failed){
    Guard guard;
    if(m==destination){
        publish(failed,true);
        destination=nullptr;
    }
}
// Aggregate the existing simulation update. Never read the game object
// after gameUpdate, which can unload the city. Only consecutive active
// entries in one session are comparable for simulation advance.
// Timings 6..19 are exclusive. 20..31 are nested counters, never added
// to the phase sum. Only publish the large block once per update.
enum Field : U {
    Updates,Elapsed,Over,Peak,Steps,Wall,Before,Walking,Driving,OtherTransport,
    Barrier,Deltas,Drain,TotalsWork,Rules,Periods,Native,Prepare,After,Other,
    PedPasses,VehiclePasses,Frontier,Capture,Waiting,Commit,PedPool,VehiclePool,
    LocalPops,Whole,PedHandlers,VehicleHandlers
};
static_assert(VehicleHandlers==31);
static U speedIndex(float game,float real){
    if(!(real>0 && real<=FLT_MAX && game>0 && game<=FLT_MAX))return 3;
    const float scale=game/real;
    // Exact power-of-two time scales. Never round stalls or warp to a gear.
    return scale==0.25f?0u:scale==1.f?1u:scale==2.f?2u:3u;
}
// Compare the prior update against its own interval. This remains an
// owner-side pressure estimate, never a count of accepted deliveries.
static bool walkingPressure(load42::Tick net,load42::Tick interval,load42::Tick hz){
    return net>hz/200 && net>interval/20;
}
struct Update;
static thread_local Update* activeUpdate;
struct Update {
    U ordinal=0,tick=0,bucket=3,phase=Other;
    load42::Tick started=0,last=0;
    unsigned long long row[32]={},vehicles[40]={},walking[16]={},velocity[12]={};
    Update* outer=activeUpdate;
    Update(){activeUpdate=nullptr;}
    void begin(U current,float game=0,float real=0){
        Guard guard;
        ordinal=totals.ordinal;tick=current;bucket=speedIndex(game,real);
        started=last=load42::now();
        if(ordinal)activeUpdate=this;
    }
    void change(U next,load42::Tick now){
        row[phase]+=now-last;last=now;phase=next;
    }
    ~Update(){
        activeUpdate=outer;
        struct Previous {U ordinal,tick,bucket;load42::Tick started,net;bool measured;};
        static thread_local Previous prev={};
        if(outer)return;
        if(!ordinal){prev={};return;}
        change(Other,load42::now());
        auto delta=last-started;
        static const auto frequency=[](){LARGE_INTEGER hz={};QueryPerformanceFrequency(&hz);
            return load42::Tick(hz.QuadPart);}();
        const auto budget=frequency/60;
        Guard guard;
        if(ordinal!=totals.ordinal){prev={};return;}
        auto p=totals.turn;
        ++p[6];p[7]+=delta;p[8]+=delta>budget;
        p[9]=(std::max)(p[9],delta);
        auto dst=totals.speed[bucket];
        ++dst[Updates];dst[Elapsed]+=delta;dst[Over]+=delta>budget;
        dst[Peak]=(std::max)(dst[Peak],delta);
        for(U i=Before;i<32;i++)dst[i]+=row[i];
        for(U i=0;i<40;i++)totals.vehicle[bucket][i]+=vehicles[i];
        const bool measured=row[PedHandlers]==1 && row[Walking]>=row[PedPool];
        for(U i=0;i<16;i++)totals.walking[bucket][i]+=walking[i];
        for(U i=0;i<12;i++)totals.velocity[bucket][i]+=velocity[i];
        if(prev.ordinal==ordinal && tick>=prev.tick && started>prev.started){
            p[10]+=tick-prev.tick;p[11]+=started-prev.started;
            // The completed interval was driven by the previous input.
            if(prev.measured && measured){
                auto pressure=totals.walking[prev.bucket];
                ++pressure[10];
                pressure[11]+=walkingPressure(prev.net,started-prev.started,frequency);
            }
            auto prior=totals.speed[prev.bucket];
            prior[Steps]+=tick-prev.tick;prior[Wall]+=started-prev.started;
        }
        prev={ordinal,tick,bucket,started,measured?row[Walking]-row[PedPool]:0,measured};
        publish(false,true);
    }
};
struct Phase {
    Update* frame=activeUpdate;
    U prior=0;
    explicit Phase(U next){
        if(frame){prior=frame->phase;frame->change(next,load42::now());}
    }
    ~Phase(){if(frame)frame->change(prior,load42::now());}
};
struct PoolPass {
    Update* frame=activeUpdate;
    U kind;
    load42::Tick start=0;
    explicit PoolPass(U handler):kind(handler){
        if(frame && (kind==Walking || kind==Driving))start=load42::now();
    }
    ~PoolPass(){
        if(!start)return;
        ++frame->row[kind==Walking?PedPasses:VehiclePasses];
        frame->row[kind==Walking?PedPool:VehiclePool]+=load42::now()-start;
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
        auto elapsed=load42::now()-started;
        totals.turn[1]+=elapsed;
        if(activeUpdate && activeUpdate->ordinal==ordinal){
            auto row=activeUpdate->row;
            row[Frontier]+=elapsed;row[Capture]+=capture;row[Waiting]+=wait;
            row[Commit]+=commit;row[LocalPops]+=local;row[Whole]+=whole;
        }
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
