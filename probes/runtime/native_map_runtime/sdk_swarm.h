#pragma once
// M09. Only advance stable game-clock groups in batches. The EA world
// continues to run its LOD, transform, creation, lifetime and statistics
// passes every frame. Explicit real-time and manual effects stay native.
namespace swarm {
using Step=void(__thiscall*)(Byte*,float,float,Byte*);
static Step nativeWorld,nativeGroup;
struct World {
    Byte* address;
    unsigned manager,params,epoch,device,serial;
};
struct Group {
    Byte* address;
    unsigned serial,desc,lod,begin,end,rigid,source;
    double phase,pending;
};
struct Clocks {
    World worlds[256];
    Group groups[4096];
    unsigned serial;
    rainSky::Envelope sky;
};
struct Pass {
    Clocks* clocks;
    unsigned previous,current;
    bool gameClock;
    float real;
    Byte* stats;
    float peak;
};
static thread_local Pass* activePass;
static thread_local bool inside;
static Pass begin(Clocks& clocks,Byte* world,float real,Byte* stats,unsigned epoch,unsigned device){
    // An intervening world in the same bucket can only force a native step.
    if(clocks.serial==UINT_MAX)memset(&clocks,0,sizeof(clocks));
    unsigned id=++clocks.serial;
    World& last=clocks.worlds[((unsigned(world)>>4)*0x9e3779b9u)>>24];
    unsigned manager=word(world+0x14),params=word(world+0x18),state=word(world+0x20);
    unsigned prior=last.address==world && last.manager==manager && last.params==params &&
        last.epoch==epoch && last.device==device ? last.serial : 0;
    last={world,manager,params,epoch,device,id};
    if(!manager || !params || !stats || state>1 || (device&1) ||
       !(real>=0 && real<=.5f))prior=0;
    return {&clocks,prior,id,word(world+0x28)==1,real,stats,0};
}
static float elapsed(Pass& p,Byte* component,float dt){
    // component is the secondary base at effect+4. Changes of LOD, owning
    // description or component range invalidate time owed to the old group.
    unsigned desc=word(component+0x24),lod=word(component+0x44);
    unsigned lo=word(component+0x140),hi=word(component+0x144);
    if(!desc || !lod || !lo || hi<=lo || (hi-lo)%0x58 || (word(component+0x28)&0x1101) ||
       !(scene::scalar(component+0x160)<0) || !(dt>=0 && dt<=.5f))return dt;
    // A95110 clears the dirty bit before this call. A952C2 then copies
    // the effective source/rigid transforms to effect+10C/+D4. The first
    // DWORD holds flags and the 16-bit revision incremented at 4BBA35.
    const unsigned rigid=word(component+0xd0),source=word(component+0x108);
    auto& g=p.clocks->groups[((unsigned(component)>>4)*0x9e3779b9u)>>20];
    if(!p.previous || g.serial!=p.previous || g.address!=component ||
       g.desc!=desc || g.lod!=lod || g.begin!=lo || g.end!=hi){
        g={component,p.current,desc,lod,lo,hi,rigid,source,0,0};
        return dt;
    }
    g.serial=p.current;
    if(!dt)return dt;
    // A zero time step leaves the emitter at its last sampled location.
    // Consume pending time on movement, including the first unpaused step.
    const bool moved=g.rigid!=rigid || g.source!=source;
    g.rigid=rigid;g.source=source;
    // v5.6.1 23B1EE93 / 23B1EFF2 limit accumulated time to 66.7 ms.
    // A long native step passes through unchanged. Never spin to catch up.
    constexpr double limit=.0667;
    if(dt>=limit || p.real>=limit || !p.real){
        g.phase=0;
        return dt;
    }
    g.phase+=20.*p.real;
    g.pending+=dt;
    if(!moved && g.phase<1 && g.pending<limit)return 0;
    g.phase=moved || g.phase<1?0:g.phase-unsigned(g.phase);
    const double use=(std::min)(limit,g.pending);
    g.pending-=use;
    return float(use);
}
// A named visual has an export ID (692449). Internal children keep
// the constructor's -1 ID. Require the native LOD interval as well as
// the local descriptor number for those, since collections reuse indices.
static float rainfall(const Byte* c){
    const unsigned index=word(c+0x1c)&0xffffff;
    if(index!=111 && index!=109)return 0;
    const unsigned lod=word(c+0x44);
    const float blend=scene::scalar(c+0x48);
    if(!lod || lod>(index==111?6u:5u) || !(blend>=0 && blend<=1) ||
       !word(c+0x24) || (word(c+0x28)&2))return 0;
    const unsigned id=word(c+0x14),high=word(c+0x18);
    if(id==UINT_MAX && high==UINT_MAX){
        constexpr float sheets[]={1,200,800,1000,1200,2000,3000};
        constexpr float clouds[]={0,600,1000,2000,3000,10000};
        const auto keys=index==111?sheets:clouds;
        if(scene::scalar(c+0x4c)!=keys[lod-1] || scene::scalar(c+0x50)!=keys[lod])return 0;
    }else if(high || id!=(index==111?0xc13bfd38u:0xa10671b0u))return 0;
    // The cloud and rain sheets change bands at different distances.
    // Ignore remote cloud decks. A culled child list does not end a shower.
    if(index==111)return rainSky::intensity(lod,blend);
    constexpr float strength[]={.84f,.78f,.58f,.24f,0,0};
    return strength[lod-1]+blend*(strength[lod]-strength[lod-1]);
}
static float split(Pass* p,unsigned caller,Byte* component,float dt,Byte* stats){
    if(!p || !component || !stats || stats!=p->stats)return dt;
    // The third return site is shared by real time and manual pause.
    // Observe active groups without changing their clock selection.
    if(caller==0x693c55 || caller==0x693c8a ||
       (caller==0x693cae && dt>0 && !(word(component+0x28)&1))){
        float rain=rainfall(component);
        if(rain>p->peak)p->peak=rain;
    }
    if(caller==0x693c55 || (caller==0x693c8a && p->gameClock))
        return elapsed(*p,component,dt);
    return dt;
}
static void __fastcall group(Byte* component,void*,float dt,float blend,Byte* stats){
    dt=split(activePass,unsigned(_ReturnAddress())-unsigned(image),component,dt,stats);
    nativeGroup(component,dt,blend,stats);
}
static void __fastcall world(Byte* object,void*,float dt,float real,Byte* stats){
    struct Restore {
        Pass* prior;
        bool nested;
        ~Restore(){activePass=prior;inside=nested;}
    } restore{activePass,inside};
    inside=true;
    activePass=nullptr;
    Pass pass{};
    if(!restore.nested && _ReturnAddress()==image+0x68f547 && inSdkCity()){
        static thread_local std::unique_ptr<Clocks> clocks(new(std::nothrow) Clocks{});
        if(clocks){
            pass=begin(*clocks,object,real,stats,city12::epoch(),sceneDevice::current());
            activePass=&pass;
        }
    }
    nativeWorld(object,dt,real,stats);
    if(activePass && stats && inSdkCity()){
        // DoUpdate refreshes each world's local copy at 69346C, and
        // may temporarily add point forces. Read the common manager field
        // used by cGraphicsGame instead of the previous world's copy.
        const auto manager=reinterpret_cast<const Byte*>(word(object+0x14));
        if(manager && word(object+0x20)<=1){
            const auto global=manager+0xac;
            cityWind::publish(city12::epoch(),sceneDevice::current(),
                scene::scalar(global+0xbc),scene::scalar(global+0xc0),dt>0);
        }
        pass.clocks->sky.advance(city12::epoch(),sceneDevice::current(),
                                 pass.previous,pass.current,pass.peak,dt>0?real:0);
    }
}
static bool matches(const Byte* base){
    auto dig=[&](unsigned rva,unsigned n,unsigned expected){
        unsigned v=2166136261u;
        for(unsigned i=0;i<n;i++)v=(v^base[rva+i])*16777619u;
        return v==expected;
    };
    return word(base+0x968068)==0xa93430 && word(base+0x9680ac)==0xa94c40 &&
        word(base+0x8f7eec)==0 && dig(0x693430,0x979,0xc2131b25) &&
        dig(0x68f515,0x4c,0x0ee1e89d) && dig(0x694c40,0x107,0xbc4137b2) &&
        dig(0x6952c2,0x25,0xf604a9ff) && dig(0xbb9d0,0x72,0x5179bef5);
}
}
