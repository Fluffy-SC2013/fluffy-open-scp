#pragma once
// Inside vehicles30. Only the simulation thread sees object addresses.
// Immutable numeric input and reply share the existing EA worker lifetime.
namespace motion48 {
using U=unsigned;
using Tick=load42::Tick;
using load42::now;
using traffic37::Vehicles48;
using traffic37::cars48;
using traffic37::links48;
enum Metric:U {
    Steps,Lists,SentLists,Listed,SentCars,Edited,Geometry,Posts,Completed,Reject,Busy,Timeout,
    Forward,ForwardHit,Inverse,InverseHit,LaneTrials,LaneHits,Blocked,Changes,
    Capture,Wait,Queue,Sync,Solve,Copy,Prepass,Balance,StepTime,BytesSent,Parallel,Resets,
    Movement,Neighbours,Conflicts,Choices,Checks,OwnerVeto,LocalChecks,LocalChanges
};
struct Input {U value[3];};
constexpr U vehicleHandlers=4;
struct Curve {
    U curve[10];
    float bounds[3],length;
    bool loaded;
    Byte lanes;
};
struct LinkSpan {
    U seq;
    unsigned short start,n,cursor;
    unsigned char complete;
};
static_assert(cars48<=65535,"vehicle offsets must fit in a link");
// Keep the full directed-road ID space, but allocate only pages touched by
// valid cars. Lookups (including the native fallback paths) never allocate.
template<class T> struct RoadPages {
    std::unique_ptr<T[]> pages[256];
    T* find(U id) const {
        auto p=pages[id>>8].get();
        return p?p+(id&255):nullptr;
    }
    T* ensure(U id){
        auto& p=pages[id>>8];
        if(!p)p.reset(new(std::nothrow) T[256]{});
        return p?p.get()+(id&255):nullptr;
    }
    void clear(){
        for(auto& p:pages)if(p)memset(p.get(),0,256*sizeof(T));
    }
};
// Each delta slot owns its high-water mark. Grow only the slot being
// written, preserving already captured rows and the other slot's baseline.
template<class T> struct CarRows {
    std::unique_ptr<T[]> data;
    U capacity=0;
#ifdef OPENSCP_INDEPENDENT_OWNER
    inline static bool failGrowth=false;
#endif
    bool reserve(U need,U keep){
        if(need<=capacity)return true;
        if(need>cars48 || keep>capacity)return false;
#ifdef OPENSCP_INDEPENDENT_OWNER
        if(failGrowth)return false;
#endif
        U n=512;
        while(n<need)n*=2;
        std::unique_ptr<T[]> next(new(std::nothrow) T[n]);
        if(!next)return false;
        if(keep)memcpy(next.get(),data.get(),keep*sizeof(T));
        data=std::move(next);capacity=n;
        return true;
    }
};
struct HandlerBase {
    Byte* owner=nullptr;
    U ordinal=0,epoch=0,seq=0;
    bool rebase=false;
    RoadPages<LinkSpan> link;
    CarRows<Input> data[2];
};
struct VelocityRow { U key,edge,params[4],speed; };
struct StoppedSpline {
    U t,mode,points[12],position[3],velocity[3];
};
struct Mirror {
    StoppedSpline stopped[4096];
    // A hint is just a list position. Hash collisions, reorders, recycled
    // addresses and other handlers cannot bypass the live key lookup.
    unsigned short positions[8192];
    unsigned short& positionOf(const Byte* agent){
        return positions[((U(agent)>>2)*2654435761u)>>19];
    }
    CarRows<VelocityRow> velocity;
    U fast[8192],count;
    Byte corrections[cars48];
    U handler=0,curveOrdinal=0,curveEpoch=0;
    Tick retry=0;
    RoadPages<Curve> curve;
    std::unique_ptr<HandlerBase> bases[vehicleHandlers];
    using Reply=U[8];
    CarRows<Reply> out;
    HandlerBase* select(Byte* obj){
        for(U i=0;i<vehicleHandlers;i++){
            if(bases[i] && bases[i]->owner==obj){handler=i;return bases[i].get();}
        }
        for(U i=0;i<vehicleHandlers;i++){
            if(!bases[i]){
                bases[i].reset(new(std::nothrow) HandlerBase{});
                if(!bases[i])return nullptr;
                bases[i]->owner=obj;
                handler=i;
                return bases[i].get();
            }
        }
        handler=(handler+1)%vehicleHandlers;
        auto& b=*bases[handler];
        b.owner=obj;b.seq=0;b.rebase=true;
        return &b;
    }
    void invalidateHandler(U idx){
        if(idx<vehicleHandlers && bases[idx]){
            bases[idx]->seq=0;
            bases[idx]->rebase=true;
        }
    }
    void invalidateAll(){
        curveOrdinal=0;curveEpoch=0;
        curve.clear();
        for(auto& b:bases)if(b){b->seq=0;b->rebase=true;}
    }
    HandlerBase& active(){return *bases[handler];}
    const HandlerBase& active() const {return *bases[handler];}
};
static SRWLOCK gate=SRWLOCK_INIT;
static std::unique_ptr<Mirror> storage;
static void clear() noexcept {
    AcquireSRWLockExclusive(&gate);
    storage.reset();
    ReleaseSRWLockExclusive(&gate);
}
static void (__thiscall *step)(Byte*);
static void (__thiscall *inverse)(Byte*,float,U,U,float*,float*);
struct Frame {
    Byte* obj;
    Tick* stats;
    Mirror* cache=nullptr;
    U handler=0;
    U ftz=0,epoch=0;
    bool tried=false;
    const U* candidate=nullptr;
    U edge=0;
    bool refreshed=false,ready=false,corrected=false;
    U dt=0;
    Tick posted=0;
    U pending=0,poll=0;
    bool valid() const {
        const U mx=_mm_getcsr();
        return cache && retail::supportedMxcsr(mx) && retail::mxcsrFtzBit(mx)==ftz && city12::routeEpoch()==epoch;
    }
};
static thread_local Frame* current;
#include "sdk_vehicle_substep.h"
static U lanePair(Byte* agent,U count){
    U lane=agent[0x1d2],other=agent[0x1d0];
    return lane|((other<count?other:lane)<<8);
}
static bool build(Frame& f,Mirror& m,Vehicles48& msg,U ordinal){
    auto obj=f.obj;
    auto road=reinterpret_cast<Byte*>(word(obj+0xdc));
    auto paths=range(obj,0x110),segments=range(obj,0x21c);
    float dt=real(obj+0x29c);
    const U mx=_mm_getcsr();
    if(!road || !paths.validFor(56) || paths.end-paths.start>32768*56 ||
       !(dt>0 && dt<=0.1f) || !retail::supportedMxcsr(mx))return false;
    auto curves=reinterpret_cast<Byte*>(word(road+0xa0));
    if(!curves)return false;
    f.ftz=retail::mxcsrFtzBit(mx);f.epoch=city12::routeEpoch();
    if(m.curveOrdinal!=ordinal || m.curveEpoch!=f.epoch){
        m.invalidateAll();
    }
    auto base=m.select(obj);
    if(!base)return false;
    f.handler=m.handler;
    auto& b=*base;
    const bool reset=b.rebase || !b.seq || b.seq==UINT_MAX || b.ordinal!=ordinal || b.epoch!=f.epoch;
    if(reset){b.link.clear();b.seq=0;}
    const U next=b.seq+1;
    const auto previous=b.data[b.seq&1].data.get();
    auto& target=b.data[next&1];
    // A partial capture may already have changed geometry shared by all
    // handlers. Never publish it, or use it as a delta base on the retry.
    auto abandon=[&](){m.invalidateAll();return false;};
    U links=0,cars=0,words=0,edits=0,geometry=0;
    Network net{obj};
    const U n=(paths.end-paths.start)/56;
    for(U seg=0;seg<n;seg++){
        auto path=reinterpret_cast<Byte*>(paths.start+56*seg);
        if(word(path+24)==word(path+28) && word(path+40)==word(path+44))continue;
        U lanes=0;
        if(!net.lanes(seg,lanes) || seg>=word(road+0x158) || !segments.has(seg,76))continue;
        auto curve=curves+80*seg;
        float length=net.length(seg);
        if(!(length>0.1f))continue;
        bool good=true;
        float prior=0;
        for(U j=0;j<10;j++){
            float x=real(curve+4*j);
            if(!(x>=prior && x<=50000.f)){good=false;break;}
            prior=x;
        }
        if(!good || prior<=0.1f)continue;
        for(U dir=0;dir<2;dir++){
            auto list=range(path,24+16*dir);
            if(!list.validFor(20) || list.start==list.end)continue;
            U count=(list.end-list.start)/20;
            ++f.stats[Lists];f.stats[Listed]+=count;
            if(count>512 || links>=links48 || cars+count>cars48)continue;
            const U id=2*seg+dir;
            if(!target.reserve(cars+count,cars) || !m.velocity.reserve(cars+count,cars))return abandon();
            auto rows=target.data.get();
            U start=cars;
            for(U i=0;i<count;i++){
                auto entry=reinterpret_cast<Byte*>(list.start+i*20);
                U key=word(entry+16);
                if(int(key)<0)continue;
                auto a=lookup(obj,key);
                float t=real(entry);
                if(!a || !(t>=0 && t<=1) || a[0x1d2]>=lanes)continue;
                float speed=real(a+0x15c);
                if(!(speed>=0 && speed<=500))continue;
                m.velocity.data[cars].key=key;
                m.velocity.data[cars].edge=id;
                if(count>1)m.positionOf(a)=static_cast<unsigned short>(i);
                rows[cars++]={{word(entry),word(a+0x15c),lanePair(a,lanes)}};
            }
            U size=cars-start;
            if(!size)continue;
            auto span=b.link.ensure(id);
            auto shape=m.curve.ensure(id);
            if(!span || !shape)return abandon();
            auto& link=*span;
            auto& geom=*shape;
            U* header=msg.input+words;
            words+=8;
            header[0]=id;header[1]=size;header[2]=lanes;header[4]=word(&length);
            auto ends=reinterpret_cast<Byte*>(segments.start+76*seg+16*(dir^1));
            geom.length=length;geom.lanes=Byte(lanes);
            for(U j=0;j<3;j++){
                float v=real(ends+4*j);
                geom.bounds[j]=std::isfinite(v)?v:float(!dir);
                header[5+j]=word(geom.bounds+j);
            }
            const bool changed=!geom.loaded || memcmp(geom.curve,curve,40);
            if(changed){
                memcpy(geom.curve,curve,40);memcpy(msg.input+words,curve,40);
                geom.loaded=true;
                words+=10;++geometry;
            }
            U updated=0;
            for(U i=0;i<size;i++){
                auto row=rows[start+i].value;
                U mask=7;
                if(link.seq && link.seq==b.seq && i<link.n){
                    auto old=previous[link.start+i].value;
                    mask=U(old[0]!=row[0])|U(old[1]!=row[1])*2u|U(old[2]!=row[2])*4u;
                }
                if(!mask)continue;
                ++updated;msg.input[words++]=(mask<<16)|i;
                for(U j=0;j<3;j++)if(mask&(1u<<j))msg.input[words++]=row[j];
            }
            header[3]=updated|(changed?0x80000000u:0);
            edits+=updated;++links;
            link.seq=next;link.start=static_cast<unsigned short>(start);link.n=static_cast<unsigned short>(size);
            link.cursor=0;link.complete=static_cast<unsigned char>(size==count);
        }
    }
    if(!links)return false;
    if(!m.out.reserve(cars,0))return abandon();
    m.count=cars;f.dt=word(&dt);
    msg.seq=next;msg.epoch=f.epoch;msg.ftz=f.ftz;msg.dt=word(&dt);
    msg.reset=U(reset)|(m.handler<<8);msg.words=words;msg.links=links;msg.cars=cars;
    f.stats[BytesSent]+=4*words;f.stats[Resets]+=reset;
    f.stats[Edited]+=edits;f.stats[Geometry]+=geometry;
    f.stats[SentCars]+=cars;f.stats[SentLists]+=links;
    return true;
}
static void submit(Frame& f){
    f.tried=true;
    traffic37::Access access;
    auto s=access.s;
    if(!s || ReadAcquire(&s->memory->motion.state)==1){++f.stats[Busy];return;}
    auto& msg=s->memory->motion;
    auto& m=*storage;
    auto start=now();
    auto ordinal=s->memory->ledger.ordinal;
    if(start<m.retry && m.curveOrdinal==ordinal){++f.stats[Busy];return;}
    m.retry=0;
    if(ReadAcquire(&msg.state)==3)m.invalidateAll();
    bool ready=build(f,m,msg,ordinal);
    auto sent=now();
    f.stats[Capture]+=sent-start;
    if(!ready)return;
    ++f.stats[Posts];
    InterlockedExchange(&msg.state,1);
    SetEvent(s->wake.value);
    static const auto limit=[](){
        LARGE_INTEGER hz={};QueryPerformanceFrequency(&hz);
        const unsigned ms=sdk_va::envRange("OPENSCP_VEHICLE_TIMEOUT_MS",6u,2u,50u);
        return (Tick(hz.QuadPart)*ms)/1000u;
    }();
    static const auto backoff=[](){
        LARGE_INTEGER hz={};QueryPerformanceFrequency(&hz);
        return (Tick(hz.QuadPart)*32u)/1000u;
    }();
    for(U spins=0;ReadAcquire(&msg.state)==1;spins++){
        if((spins&63)==0){
            if(now()-sent>=limit){
                ++f.stats[Timeout];m.invalidateHandler(f.handler);m.curveOrdinal=ordinal;m.retry=now()+backoff;
                f.stats[Wait]+=now()-sent;return;
            }
            if(spins>=256)SwitchToThread();
        }
        YieldProcessor();
    }
    auto received=now();
    f.stats[Wait]+=received-sent;
    if(received-sent>=limit){
        ++f.stats[Timeout];m.invalidateHandler(f.handler);m.curveOrdinal=ordinal;m.retry=received+backoff;return;
    }
    auto& b=m.active();
    if(ReadAcquire(&msg.state)!=2 || msg.seq!=b.seq+1 || msg.epoch!=city12::routeEpoch() ||
       msg.cars!=m.count || msg.started<sent || msg.synced<msg.started ||
       msg.finished<msg.synced || msg.finished>received){
        m.invalidateHandler(f.handler);++f.stats[Reject];return;
    }
    f.stats[Queue]+=msg.started-sent;f.stats[Sync]+=msg.synced-msg.started;
    f.stats[Solve]+=msg.finished-msg.synced;f.stats[Parallel]+=msg.parallel;
    for(U i=0;i<4;i++)f.stats[Movement+i]+=msg.stages[i];
    memcpy(m.out.data.get(),msg.output,m.count*sizeof(Mirror::Reply));
    b.seq=msg.seq;b.ordinal=ordinal;b.epoch=msg.epoch;b.rebase=false;
    m.curveOrdinal=ordinal;m.curveEpoch=msg.epoch;
    f.cache=&m;
    ++f.stats[Completed];f.stats[Copy]+=now()-received;
}
#include "sdk_vehicle_speed.h"
static void __fastcall simulate(Byte* obj,void*){
    auto update=traffic37::settlement::activeUpdate;
    Frame* saved=current;
    current=nullptr;
    if(saved || !update || word(obj)!=0xd26b84 || !TryAcquireSRWLockExclusive(&gate)){
        step(obj);current=saved;return;
    }
    Frame f{obj,update->vehicles};
    struct Scope {
        ~Scope(){current=nullptr;ReleaseSRWLockExclusive(&gate);}
    } scope;
    ++f.stats[Steps];auto start=now();
    if(!storage)storage.reset(new(std::nothrow) Mirror{});
    if(storage)current=&f;
    step(obj);
    if(f.pending)collect(f,update->velocity);
    if(f.pending)++update->velocity[Late];
    f.stats[StepTime]+=now()-start;
}
// Instruction-exact SSE inversion matching retail 0x006C5060 for monotonic
// 10-point arc-length tables and non-negative finite distance d.
static bool inlineAdvanceCurve(const U* curveWords,U dir,float d,float* tOut,float* overOut){
    if(!(d>=0.f && std::isfinite(d)))return false;
    float c[10];
    memcpy(c,curveWords,40);
    const float end=c[9];
    if(!(end>0.f && std::isfinite(end)))return false;
    if(d>=end){
        *tOut=dir?0.f:1.f;
        *overOut=d>end?(d-end):0.f;
        return true;
    }
    *overOut=0.f;
    if(!dir){
        for(int i=0;i<10;++i){
            if(c[i]>d){
                if(i==0){
                    if(!(c[0]>0.f))return false;
                    *tOut=(d/c[0])*0.1f;
                }else{
                    const float span=c[i]-c[i-1];
                    if(!(span>0.f))return false;
                    *tOut=((d-c[i-1])/span)*0.1f+float(i)*0.1f;
                }
                return true;
            }
        }
        *tOut=1.f;
        return true;
    }
    float start=0.f;
    for(int i=8;i>=-1;--i){
        const float stop=i<0?end:(end-c[i]);
        if(stop>d){
            if(i<0){
                if(!(c[0]>0.f))return false;
                *tOut=0.1f-((d-start)/c[0])*0.1f;
            }else{
                const float span=c[i+1]-c[i];
                if(!(span>0.f))return false;
                *tOut=float(i+2)*0.1f-((d-start)/span)*0.1f;
            }
            return true;
        }
        start=stop;
    }
    *tOut=0.f;
    return true;
}
// A result is a pure function of the table, direction and position. Equal
// positions on different agents are interchangeable; speed is rechecked at
// the inverse call using the actual distance after native acceleration.
static float __fastcall forward(Byte* road,void*,float t,U seg,U dir){
    auto f=current;
    if(f){
        ++f->stats[Forward];f->candidate=nullptr;
        if(seg<32768 && dir<2 && f->valid() && road==reinterpret_cast<Byte*>(word(f->obj+0xdc))){
            auto& m=*f->cache;auto& b=m.active();
            auto span=b.link.find(2*seg+dir);auto geom=m.curve.find(2*seg+dir);
            if(span && span->seq==b.seq && geom && geom->loaded && seg<word(road+0x158) && word(road+0xa0) &&
               !memcmp(geom->curve,reinterpret_cast<Byte*>(word(road+0xa0))+80*seg,40)){
                auto& link=*span;
                auto rows=b.data[b.seq&1].data.get()+link.start;
                const U key=word(&t);
                U found=UINT_MAX;
                const U winEnd=(std::min)(U(link.n),U(link.cursor)+8u);
                for(U i=link.cursor;i<winEnd;++i){
                    if(rows[i].value[0]==key){found=i;break;}
                }
                // Do not rescan the entire queue for every changed vehicle.
                // A miss uses the retail distance table below.
                if(found==UINT_MAX && !trafficMode::assisted){
                    for(U i=0;i<link.n;++i){
                        if(rows[i].value[0]==key){found=i;break;}
                    }
                }
                if(found!=UINT_MAX){
                    link.cursor=static_cast<unsigned short>(found+1);f->edge=2*seg+dir;
                    f->candidate=m.out.data[link.start+found];f->corrected=f->ready && m.corrections[link.start+found]!=0;++f->stats[ForwardHit];
                    float value;memcpy(&value,f->candidate,4);return value;
                }
            }
        }
    }
    return distance(road,t,seg,dir);
}
static void __fastcall advance(Byte* road,void*,float d,U seg,U dir,float* t,float* over){
    auto f=current;
    if(f){
        ++f->stats[Inverse];
        auto hit=f->candidate;f->candidate=nullptr;
        if(seg<32768 && dir<2 && f->valid() && road==reinterpret_cast<Byte*>(word(f->obj+0xdc))){
            auto& m=*f->cache;
            auto geom=m.curve.find(2*seg+dir);
            const bool curveFresh=geom && geom->loaded && seg<word(road+0x158) && word(road+0xa0) &&
                !memcmp(geom->curve,reinterpret_cast<Byte*>(word(road+0xa0))+80*seg,40);
            if(curveFresh){
                if(hit && f->edge==2*seg+dir && hit[1]==word(&d)){
                    memcpy(t,hit+2,4);memcpy(over,hit+3,4);
                    ++f->stats[InverseHit];
                    if(f->corrected && traffic37::settlement::activeUpdate)
                        ++traffic37::settlement::activeUpdate->velocity[RevisedMotion];
                    return;
                }
                // When native braking/following altered speed after batch capture,
                // evaluate the exact 0x006C5060 table inversion inline on L1-cached
                // curve geometry instead of falling back to native x87 double-dispatch.
                if(inlineAdvanceCurve(geom->curve,dir,d,t,over))return;
            }
        }
    }
    inverse(road,d,seg,dir,t,over);
}
}
