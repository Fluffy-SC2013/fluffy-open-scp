#pragma once
// EA cEcoGame::UpdateSimulator 5E54D0. Never run rule handlers, logging,
// transaction callbacks or engine allocators on the numerical worker.
namespace sim16 {
using city12::road_edit::Range;
using city12::road_edit::range;
using GameFn=void(__thiscall*)(Byte*);
using Rules=unsigned(__thiscall*)(Byte*);
using Timed=void(__thiscall*)(Byte*,float);
static Timed original,periods;
static Rules drain,rules[4],spend;
static void (__thiscall *gameUpdate)(Byte*,float,float);
static thread_local unsigned ticket;
static GameFn totals,setClock;
static void (__cdecl *logTicks)(unsigned,unsigned,unsigned,unsigned);
extern "C" bool sdk_sim_frame(unsigned,void*,bool(*)(void*,unsigned,bool));
extern "C" bool sdk_sim_bins(unsigned*,unsigned,const Byte*,unsigned,bool);

struct View {
    Range units,globals,stamps,slots,output;
    unsigned size;
    bool init(Byte* game){
        Byte* scripts=reinterpret_cast<Byte*>(word(game+0x10));
        if(!scripts)return false;
        auto types=range(scripts,0xa4);
        if(!types.validFor(20))return false;
        size=(types.end-types.start)/20;
        units=range(game,0x554);globals=range(game,0x478);
        stamps=range(game,0x165c);slots=range(game,0x166c);output=range(game,0x464);
        return size && size<=32768 && output.validFor(4) && output.end-output.start==4*size &&
            units.validFor(896) && units.end-units.start<=896u*1048576 &&
            globals.validFor(12) && stamps.validFor(4) && slots.validFor(200) &&
            (stamps.end-stamps.start)/4 <= (slots.end-slots.start)/200;
    }
    // Keep the snapshot path's row limit. Publish only after every live
    // span has passed validation, including the final transaction.
    bool publishLive(std::vector<unsigned>& scratch)const{
        if(scratch.size()!=size)return false;
        std::fill(scratch.begin(),scratch.end(),0u);
        unsigned remaining=1048576;
        auto consume=[&](Range span,bool global=false){
            if(!span.validFor(12))return false;
            unsigned n=(span.end-span.start)/12;
            if(n>remaining || (n && !sdk_sim_bins(scratch.data(),size,
                    reinterpret_cast<const Byte*>(span.start),n,global)))return false;
            remaining-=n;
            return true;
        };
        if(!consume(globals,true))return false;
        for(unsigned p=units.start;p<units.end;p+=896){
            auto unit=reinterpret_cast<const Byte*>(p);
            if(word(unit+12) && !unit[101] && !consume(range(unit,0x210)))return false;
        }
        for(unsigned i=0;i<(stamps.end-stamps.start)/4;i++){
            if(!(word(reinterpret_cast<const Byte*>(stamps.start+4*i))&1) &&
               !consume(range(reinterpret_cast<const Byte*>(slots.start+200*i),28)))return false;
        }
        memcpy(reinterpret_cast<void*>(output.start),scratch.data(),size*4);
        return true;
    }
};
}
#include "sdk_async_city.h"
namespace sim16 {
static float number(Byte* p){float v;memcpy(&v,p,4);return v;}
template<class T> static void put(Byte* p,T v){static_assert(sizeof(v)==4);memcpy(p,&v,4);}
using sim17::lane::Program;
static sim17::lane::Input clockInput(Byte* g,float delta){
    return {word(g+0x17a0),number(g+0x1798),number(g+0x179c),delta,number(g+0x17c4)};
}
// EA 5E9B90 enters before transport and pending transactions. The matching
// 5E54D0 call checks every input again, including rate and accumulated time.
#ifdef OPENSCP_TRAFFIC64
namespace timing=traffic37::settlement;
#define SDK47_PHASE(field) timing::Phase measure47(timing::field)
static GameFn barrier47,deltas47;
static bool split47;
static bool dispatchMatches47(const Byte* base){
    unsigned digest=2166136261u;
    for(unsigned i=0x1e9b90;i<0x1e9c8e;i++)digest=(digest^base[i])*16777619u;
    return digest==0x382daf6d && word(base+0x926dd4)==0x83e5a0 &&
           word(base+0x926ba4)==0x83e5a0 && word(base+0x926e6c)==0x73d7e0;
}
static void runSimulation47(Byte*,float);
// EA 5E9C15..5E9C88 inside the existing frame adapter. The optional
// bootstrap pass (+17A4), nested dispatch and unknown builds stay native.
// Capture the count once but re-read the table after every callback.
static void runFrame47(Byte* g,float elapsed){
    {SDK47_PHASE(Before);barrier47(g);}
    g[0x188c]=1;
    // New handlers first run next frame. A callback may also shrink or
    // replace the vector, so validate the current range before each read.
    const unsigned first=word(g+0x264),last=word(g+0x268);
    const unsigned initial=first && last>=first ? (last-first)/4 : 0;
    for(unsigned i=0;i<initial;++i){
        const unsigned begin=word(g+0x264),end=word(g+0x268);
        if(!begin || end<begin || ((begin|end)&3u))break;
        const unsigned count=(end-begin)>>2;
        if(i>=count)break;
        auto handler=reinterpret_cast<Byte**>(begin)[i];
        if(!handler)break;
        auto vt=word(handler);
        if(!vt)break;
        auto fn=reinterpret_cast<Timed>(word(reinterpret_cast<Byte*>(vt)+0x20));
        if(!fn)break;
        unsigned kind=timing::OtherTransport;
        if(vt==0xd26db4)kind=timing::Walking;
        if(vt==0xd26b84)kind=timing::Driving;
        if(auto frame=timing::activeUpdate){
            frame->row[timing::PedHandlers]+=kind==timing::Walking;
            frame->row[timing::VehicleHandlers]+=kind==timing::Driving;
        }
        timing::Phase handlerTime(kind);
        fn(handler,elapsed);
    }
    g[0x188c]=0;
    {SDK47_PHASE(Barrier);barrier47(g);}
    {SDK47_PHASE(Deltas);deltas47(g);}
    runSimulation47(g,elapsed);
    {SDK47_PHASE(After);barrier47(g);}
}
#else
#define SDK47_PHASE(field) ((void)0)
#endif
static void __fastcall beginFrame(Byte* g,void*,float elapsed,float real){
    unsigned saved=ticket;
    ticket=0;
#ifdef OPENSCP_TRAFFIC64
    traffic37::settlement::Update update;
#endif
    if(inSdkCity() && !g[0x406] && word(g+0x10) && elapsed>0 && !(_mm_getcsr()&0x6000)){
#ifdef OPENSCP_TRAFFIC64
        if(ReadAcquire(&traffic37::enabled))update.begin(word(g+0x17a0),elapsed,real);
#endif
        ticket=sim17::lane::offer(clockInput(g,elapsed));
    }
    struct Restore {unsigned previous;~Restore(){ticket=previous;}} restore{saved};
#ifdef OPENSCP_TRAFFIC64
    if(split47 && timing::activeUpdate && !update.outer && !g[0x17a4])
        return runFrame47(g,elapsed);
    SDK47_PHASE(Native);
#endif
    gameUpdate(g,elapsed,real);
}
static void finishTick(Byte* g,bool last,const Program* frame,const sim17::Solve* solved){
    unsigned next=word(g+0x17a0)+1;
    put(g+0x17a0,next);
    if(!solved || solved->generation!=unsigned(sim17::generation) ||
       !solved->clock.publish(g,next))setClock(g);
    put(g+0x17b0,0u);
    unsigned work=0;
    for(auto fn:rules)work+=fn(g);
    if(last){
        float samples=number(g+0x17c4)-1.f-1.f;
        float frames=frame && frame->samples==number(g+0x17c4)?frame->divisor:
            (samples>=1.f && samples<8388608.f?float(int(samples)):1.f);
        put(g+0x17b4,number(g+0x17b0)/frames);
        put(g+0x17b8,0u);put(g+0x17c4,0u);
    }
    unsigned tick=word(g+0x17a0),logged=word(g+0x1904);
    if(int(work)>0 && tick>logged){
        logTicks(word(g+0x18f8),0,tick-logged,0);
        put(g+0x1904,word(g+0x17a0));
    }
    auto table=reinterpret_cast<Byte*>(word(g));
    reinterpret_cast<void(__thiscall*)(Byte*,unsigned)>(word(table+0x260))(g,word(g+0x1760));
}
// The worker issues the next batch. A speed change rebuilds only its
// schedule. Every native callback and delta write remains on the owner.
static bool dispatch(Byte* g,float delta,sim17::Solve* solved=nullptr,const Program* frame=nullptr){
    float pending=frame?frame->pending:number(g+0x1798)*delta+number(g+0x179c);
    if(!(delta>0 && pending>=0 && pending<65.f))return false;
    unsigned n=frame?frame->count:unsigned(pending),base=word(g+0x17a0);
    if(!frame && !n)return false;
    sim17::Plan local{};
    auto& plan=solved?solved->plan:local;
    if(!frame && (plan.count!=n || plan.base!=base) && !plan.build(base,n))return false;
    put(g+0x179c,pending);put(g+0x1890,0u);
    put(g+0x17c4,frame?frame->samples:number(g+0x17c4)+1.f);
    if(!n){
        // EA 005E1D30 can reach EAWebKit even without a complete tick.
        // Never queue this call or its period notification to the worker.
        unsigned used;
        {SDK47_PHASE(Drain);used=spend(g);}
        put(g+0x1890,word(g+0x1890)+used);
        {SDK47_PHASE(Periods);periods(g,frame->period);}
        return true;
    }
    for(unsigned i=0;i<n;++i){
        unsigned targetTick=frame?frame->ticks[i]:plan.tick[i];
        unsigned done;
        {SDK47_PHASE(Drain);done=drain(g);}
        put(g+0x1890,word(g+0x1890)+done);
        bool last=i+1==n;
        if(last){
            SDK47_PHASE(TotalsWork);
            if(solved){
                if(solved->generation!=unsigned(sim17::generation) ||
                   targetTick!=word(g+0x17a0)+1 || !solved->commit(g))totals(g);
            }else if(frame){
                totals(g);
            }else{
                View v;
                bool ok=false;
                if(v.init(g))try{
                    std::vector<unsigned> sum(v.size);
                    ok=v.publishLive(sum);
                }catch(const std::bad_alloc&){}
                if(!ok)totals(g);
            }
        }
        {SDK47_PHASE(Rules);finishTick(g,last,frame,solved);}
    }
    float remainder=frame && number(g+0x179c)==pending?frame->period:number(g+0x179c)-float(n);
    put(g+0x179c,remainder);
    {SDK47_PHASE(Periods);periods(g,remainder);}
    return true;
}
static thread_local bool executing;
static void advance(Byte* g,float dt){
    const unsigned version=unsigned(sim17::generation);
    Program program{};
    const auto input=clockInput(g,dt);
    bool prepared=sim17::lane::consume(ticket,input,program);
    float rate=input.rate;
    float pending=prepared?program.pending:rate*dt+input.carry;
    if(!(dt>0 && rate>0 && pending>=0 && pending<65.f) || (_mm_getcsr()&0x6000)){
        sim17::reset();
        SDK47_PHASE(Native);
        return original(g,dt);
    }
    auto result=pending>=1.f?sim17::take(word(g+0x17a0)):nullptr;
    if((!prepared && !result) || !dispatch(g,dt,result.get(),prepared?&program:nullptr)){
        SDK47_PHASE(Native);
        original(g,dt);
    }
    if(version!=unsigned(sim17::generation))return;
    SDK47_PHASE(Prepare);
    float upcoming=number(g+0x1798)*dt+number(g+0x179c);
    if(upcoming>=0.f && upcoming<65.f){
        // Prepare the clock only. Resource values are sampled after drain,
        // once, at the existing final-tick publication point.
        unsigned predicted=(std::max)(1u,unsigned(upcoming));
        if(sim17::recycle(result,word(g+0x17a0),predicted,g))return;
        result.reset();
        sim17::submit(g,predicted,sim17::TotalsMode::Live);
    }
}
static void runSimulation47(Byte* g,float dt){
    if(executing || !inSdkCity()){
        SDK47_PHASE(Native);
        return original(g,dt);
    }
    executing=true;
    struct Reset {~Reset(){executing=false;}} reset;
    advance(g,dt);
}
static void __fastcall update(Byte* g,void*,float dt){
    if(_ReturnAddress()!=image+0x1e9c81)return original(g,dt);
    runSimulation47(g,dt);
}
#undef SDK47_PHASE
}
