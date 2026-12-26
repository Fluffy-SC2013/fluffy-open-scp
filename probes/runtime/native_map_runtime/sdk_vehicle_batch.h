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
struct Link {
    U curve[10],seq,start,n,cursor;
    float bounds[3],length;
    bool complete;
};
struct VelocityRow { U key,edge,params[4],speed; };
struct Mirror {
    VelocityRow velocity[cars48];
    U fast[8192],corrections[cars48],count;
    U ordinal,epoch,seq;
    Tick retry;
    bool rebase;
    Link link[65536];
    Input data[2][cars48];
    U out[cars48][8];
};
static SRWLOCK gate=SRWLOCK_INIT;
static std::unique_ptr<Mirror> storage;
static void (__thiscall *step)(Byte*);
static void (__thiscall *inverse)(Byte*,float,U,U,float*,float*);
struct Frame {
    Byte* obj;
    Tick* stats;
    Mirror* cache=nullptr;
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
    const bool reset=m.rebase || !m.seq || m.seq==UINT_MAX || m.ordinal!=ordinal || m.epoch!=f.epoch;
    if(reset){memset(m.link,0,sizeof(m.link));m.seq=0;}
    const U next=m.seq+1;
    auto previous=m.data[m.seq&1],rows=m.data[next&1];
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
            auto& link=m.link[id];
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
                m.velocity[cars].key=key;
                m.velocity[cars].edge=id;
                rows[cars++]={{word(entry),word(a+0x15c),lanePair(a,lanes)}};
            }
            U size=cars-start;
            if(!size)continue;
            U* header=msg.input+words;
            words+=8;
            header[0]=id;header[1]=size;header[2]=lanes;header[4]=word(&length);
            auto ends=reinterpret_cast<Byte*>(segments.start+76*seg+16*(dir^1));
            link.length=length;
            for(U j=0;j<3;j++){
                float v=real(ends+4*j);
                link.bounds[j]=std::isfinite(v)?v:float(!dir);
                header[5+j]=word(link.bounds+j);
            }
            const bool changed=!link.seq || memcmp(link.curve,curve,40);
            if(changed){
                memcpy(link.curve,curve,40);memcpy(msg.input+words,curve,40);
                words+=10;++geometry;
            }
            U updated=0;
            for(U i=0;i<size;i++){
                auto row=rows[start+i].value;
                U mask=7;
                if(link.seq && link.seq==m.seq && i<link.n){
                    auto old=previous[link.start+i].value;
                    mask=U(old[0]!=row[0])|U(old[1]!=row[1])*2u|U(old[2]!=row[2])*4u;
                }
                if(!mask)continue;
                ++updated;msg.input[words++]=(mask<<16)|i;
                for(U j=0;j<3;j++)if(mask&(1u<<j))msg.input[words++]=row[j];
            }
            header[3]=updated|(changed?0x80000000u:0);
            edits+=updated;++links;
            link.seq=next;link.start=start;link.n=size;link.cursor=0;link.complete=size==count;
        }
    }
    if(!links)return false;
    m.count=cars;f.dt=word(&dt);
    msg.seq=next;msg.epoch=f.epoch;msg.ftz=f.ftz;msg.dt=word(&dt);
    msg.reset=reset;msg.words=words;msg.links=links;msg.cars=cars;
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
    if(start<m.retry && m.ordinal==ordinal){++f.stats[Busy];return;}
    m.retry=0;
    if(ReadAcquire(&msg.state)==3)m.rebase=true;
    bool ready=build(f,m,msg,ordinal);
    auto sent=now();
    f.stats[Capture]+=sent-start;
    if(!ready)return;
    ++f.stats[Posts];
    InterlockedExchange(&msg.state,1);
    SetEvent(s->wake.value);
    static const auto limit=[](){LARGE_INTEGER hz={};QueryPerformanceFrequency(&hz);return Tick(hz.QuadPart)/500;}();
    for(U spins=0;ReadAcquire(&msg.state)==1;spins++){
        if((spins&63)==0){
            if(now()-sent>=limit){
                ++f.stats[Timeout];m.seq=0;m.ordinal=ordinal;m.retry=now()+125*limit;
                f.stats[Wait]+=now()-sent;return;
            }
            if(spins>=256)SwitchToThread();
        }
        YieldProcessor();
    }
    auto received=now();
    f.stats[Wait]+=received-sent;
    if(received-sent>=limit){
        ++f.stats[Timeout];m.seq=0;m.ordinal=ordinal;m.retry=received+125*limit;return;
    }
    if(ReadAcquire(&msg.state)!=2 || msg.seq!=m.seq+1 || msg.epoch!=city12::routeEpoch() ||
       msg.cars>cars48 || msg.started<sent || msg.synced<msg.started ||
       msg.finished<msg.synced || msg.finished>received){
        m.seq=0;++f.stats[Reject];return;
    }
    f.stats[Queue]+=msg.started-sent;f.stats[Sync]+=msg.synced-msg.started;
    f.stats[Solve]+=msg.finished-msg.synced;f.stats[Parallel]+=msg.parallel;
    for(U i=0;i<4;i++)f.stats[Movement+i]+=msg.stages[i];
    memcpy(m.out,msg.output,msg.cars*sizeof(m.out[0]));
    m.seq=msg.seq;m.ordinal=ordinal;m.epoch=msg.epoch;
    m.rebase=false;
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
    if(f.pending)++update->velocity[Late];
    f.stats[StepTime]+=now()-start;
}
// A result is a pure function of the table, direction and position. Equal
// positions on different agents are interchangeable; speed is rechecked at
// the inverse call using the actual distance after native acceleration.
static float __fastcall forward(Byte* road,void*,float t,U seg,U dir){
    auto f=current;
    if(f){
        ++f->stats[Forward];f->candidate=nullptr;
        if(seg<32768 && dir<2 && f->valid() && road==reinterpret_cast<Byte*>(word(f->obj+0xdc))){
            auto& m=*f->cache;auto& link=m.link[2*seg+dir];
            if(link.seq==m.seq && seg<word(road+0x158) &&
               !memcmp(link.curve,reinterpret_cast<Byte*>(word(road+0xa0))+80*seg,40)){
                auto rows=m.data[m.seq&1]+link.start;
                for(U i=link.cursor;i<link.n && i<link.cursor+8;i++){
                    if(rows[i].value[0]!=word(&t))continue;
                    link.cursor=i+1;f->edge=2*seg+dir;
                    f->candidate=m.out[link.start+i];f->corrected=f->ready && m.corrections[link.start+i]!=0;++f->stats[ForwardHit];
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
        if(hit && f->edge==2*seg+dir && hit[1]==word(&d)){
            memcpy(t,hit+2,4);memcpy(over,hit+3,4);
            ++f->stats[InverseHit];
            if(f->corrected && traffic37::settlement::activeUpdate)
                ++traffic37::settlement::activeUpdate->velocity[RevisedMotion];
            return;
        }
    }
    inverse(road,d,seg,dir,t,over);
}
}
