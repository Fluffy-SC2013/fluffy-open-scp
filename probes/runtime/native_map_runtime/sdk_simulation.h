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
static Rules drain,rules[4];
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
struct Frame {
    unsigned ticks,scheduled;
    bool parallel,valid;
    HANDLE request,reply;
    volatile LONG cancelled;
    View view;
    std::vector<unsigned> owner,worker;
    bool prepare(Byte* game){
        if(!view.init(game))return false;
        try{
            owner.assign(view.size,0);
            return true;
        }catch(const std::bad_alloc&){return false;}
    }
    void commit(Byte* game,bool local){
        if(!parallel || !local || !valid)return totals(game);
        auto dst=reinterpret_cast<unsigned*>(view.output.start);
        for(unsigned i=0;i<view.size;i++)dst[i]=owner[i]+worker[i];
    }
};
static bool step(void* ctx,unsigned i,bool last){
    auto& f=*static_cast<Frame*>(ctx);
    // Issue the entire catch-up batch before handing off. One owner
    // rendezvous per frame, regardless of how many ticks are outstanding.
    f.scheduled=i+1;
    if(!last)return true;
    SetEvent(f.request);
    WaitForSingleObject(f.reply,INFINITE);
    if(f.cancelled)return false;
    if(f.parallel){
        try{f.worker.assign(f.view.size,0);}
        catch(const std::bad_alloc&){return false;}
        f.valid=f.view.reduce(f.worker.data(),true);
    }
    return true;
}
static void CALLBACK run(PTP_CALLBACK_INSTANCE,void* ctx,PTP_WORK){
    auto f=static_cast<Frame*>(ctx);
    sdk_sim_frame(f->ticks,ctx,step);
}
// Native callbacks never cross thread boundaries. A queued job can be
// cancelled before the first tick. Once started, drain before returning.
struct Scope {
    Frame& f;
    PTP_WORK work;
    ~Scope(){
        if(work){
            InterlockedExchange(&f.cancelled,1);
            SetEvent(f.reply);
            WaitForThreadpoolWorkCallbacks(work,TRUE);
            CloseThreadpoolWork(work);
        }
        if(f.request)CloseHandle(f.request);
        if(f.reply)CloseHandle(f.reply);
    }
};
static float number(Byte* p){float v;memcpy(&v,p,4);return v;}
template<class T> static void put(Byte* p,T v){static_assert(sizeof(v)==4);memcpy(p,&v,4);}
static void finishTick(Byte* g,bool last){
    put(g+0x17a0,word(g+0x17a0)+1);
    setClock(g);
    put(g+0x17b0,0u);
    unsigned work=0;
    for(auto fn:rules)work+=fn(g);
    if(last){
        float samples=number(g+0x17c4)-1.f-1.f;
        float frames=samples>=1.f && samples<8388608.f?float(int(samples)):1.f;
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
static bool dispatch(Byte* g,float delta){
    float pending=number(g+0x1798)*delta+number(g+0x179c);
    if(!(delta>0 && pending>=1.f && pending<65.f))return false;
    Frame f{};
    f.ticks=unsigned(pending);
    Scope guard{f,nullptr};
    f.request=CreateEventW(nullptr,FALSE,FALSE,nullptr);
    f.reply=CreateEventW(nullptr,FALSE,FALSE,nullptr);
    if(!f.request || !f.reply)return false;
    guard.work=CreateThreadpoolWork(run,&f,nullptr);
    if(!guard.work)return false;
    SubmitThreadpoolWork(guard.work);
    if(WaitForSingleObject(f.request,4)!=WAIT_OBJECT_0 || f.scheduled!=f.ticks)return false;
    put(g+0x179c,pending);put(g+0x1890,0u);
    put(g+0x17c4,number(g+0x17c4)+1.f);
    for(unsigned i=0;i<f.scheduled;++i){
        unsigned done=drain(g);
        put(g+0x1890,word(g+0x1890)+done);
        if(i+1==f.scheduled){
            f.parallel=f.prepare(g);
            SetEvent(f.reply);
            bool local=f.parallel && f.view.reduce(f.owner.data(),false);
            WaitForThreadpoolWorkCallbacks(guard.work,FALSE);
            f.commit(g,local);
            finishTick(g,true);
            break;
        }
        finishTick(g,false);
    }
    float remainder=number(g+0x179c)-float(f.ticks);
    put(g+0x179c,remainder);
    periods(g,remainder);
    return true;
}
static thread_local bool executing;
static void __fastcall update(Byte* g,void*,float dt){
    if(executing || !inSdkCity() || _ReturnAddress()!=image+0x1e9c81 || (_mm_getcsr()&0x6000))
        return original(g,dt);
    executing=true;
    struct Reset {~Reset(){executing=false;}} reset;
    if(!dispatch(g,dt))original(g,dt);
}
}
