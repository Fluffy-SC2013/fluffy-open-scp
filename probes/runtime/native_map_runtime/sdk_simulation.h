#pragma once
// EA cEcoGame::UpdateSimulator 5E54D0. Transfer exclusive access through the native call boundary.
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
static GameFn totals,setClock,commitStock,tradeStock;
static thread_local Byte* activeFrame;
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
    bool add(unsigned* dst,Range v,bool global=false)const{
        return v.validFor(12) && (v.end==v.start ||
            sdk_sim_bins(dst,size,reinterpret_cast<const Byte*>(v.start),(v.end-v.start)/12,global));
    }
    bool reduce(unsigned* dst,bool worker)const{
        unsigned count=(units.end-units.start)/896;
        unsigned first=worker?0:count/2,last=worker?count/2:count;
        for(unsigned i=first;i<last;++i){
            auto p=reinterpret_cast<Byte*>(units.start+i*896);
            if(word(p+12) && !p[101] && !add(dst,range(p,0x210)))return false;
        }
        if(worker)return true;
        if(!add(dst,globals,true))return false;
        for(unsigned i=0;i<(stamps.end-stamps.start)/4;i++)
            if(!(word(reinterpret_cast<Byte*>(stamps.start+4*i))&1) &&
                !add(dst,range(reinterpret_cast<Byte*>(slots.start+200*i),28)))return false;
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
static void __fastcall beginFrame(Byte* g,void*,float elapsed,float real){
    unsigned saved=ticket;
    ticket=0;
    if(inSdkCity() && !g[0x406] && word(g+0x10) && elapsed>0 && !(_mm_getcsr()&0x6000))
        ticket=sim17::lane::offer(clockInput(g,elapsed));
    struct Restore {unsigned previous;~Restore(){ticket=previous;}} restore{saved};
    struct Scope {Byte* old;~Scope(){activeFrame=old;}} scope{activeFrame};
    activeFrame=ticket?g:nullptr;
    gameUpdate(g,elapsed,real);
}
static void finishTick(Byte* g,bool last,const Program* frame){
    unsigned next=word(g+0x17a0)+1;
    put(g+0x17a0,next);
    setClock(g);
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
// schedule. All writes and callbacks stay on the same thread for the batch.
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
        unsigned used=spend(g);
        put(g+0x1890,word(g+0x1890)+used);
        periods(g,frame->period);
        return true;
    }
    for(unsigned i=0;i<n;++i){
        unsigned targetTick=frame?frame->ticks[i]:plan.tick[i];
        unsigned done=drain(g);
        put(g+0x1890,word(g+0x1890)+done);
        bool last=i+1==n;
        if(last){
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
                    ok=v.reduce(sum.data(),true) && v.reduce(sum.data(),false);
                    if(ok)memcpy(reinterpret_cast<void*>(v.output.start),sum.data(),v.size*4);
                }catch(const std::bad_alloc&){}
                if(!ok)totals(g);
            }
        }
        finishTick(g,last,frame);
    }
    float remainder=frame && number(g+0x179c)==pending?frame->period:number(g+0x179c)-float(n);
    put(g+0x179c,remainder);
    periods(g,remainder);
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
        return original(g,dt);
    }
    auto result=pending>=1.f?sim17::take(word(g+0x17a0)):nullptr;
    if((!prepared && !result) || !dispatch(g,dt,result.get(),prepared?&program:nullptr))
        original(g,dt);
    result.reset();
    if(version!=unsigned(sim17::generation))return;
    float upcoming=number(g+0x1798)*dt+number(g+0x179c);
    if(upcoming>=0.f && upcoming<65.f){
        // Spread input capture over fractional frames. Accelerated time
        // gets a complete snapshot when the next frame is due to tick.
        sim17::submit(g,(std::max)(1u,unsigned(upcoming)),upcoming<1.f?8192u:1048576u);
    }
}
static void nativeStep(Byte* g,float dt){
    unsigned seq=ticket;
    if(g!=activeFrame || !seq || !(dt>0))return advance(g,dt);
    sim17::lane::transfer([g,dt,seq](){
        auto prior=ticket;
        bool nested=executing;
        executing=true;ticket=seq;
        advance(g,dt);
        ticket=prior;executing=nested;
    });
}
static void barrier(Byte* g,GameFn fn){
    if(g!=activeFrame || !inSdkCity())return fn(g);
    sim17::lane::transfer([g,fn](){fn(g);});
}
static void __fastcall commitTransactions(Byte* g,void*){
    auto caller=_ReturnAddress();
    if((caller!=image+0x1e9c6b && caller!=image+0x1e9c88) ||
       word(g+0x187c)==word(g+0x1880))return commitStock(g);
    barrier(g,commitStock);
}
static void __fastcall tradeTransactions(Byte* g,void*){
    if(_ReturnAddress()!=image+0x1e9c72)return tradeStock(g);
    barrier(g,tradeStock);
}
static void __fastcall update(Byte* g,void*,float dt){
    if(executing || !inSdkCity() || _ReturnAddress()!=image+0x1e9c81)
        return original(g,dt);
    executing=true;
    struct Reset {~Reset(){executing=false;}} reset;
    nativeStep(g,dt);
}
}
