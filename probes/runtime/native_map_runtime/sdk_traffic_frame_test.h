#pragma once
namespace trafficTest {
using namespace trafficFrame;
static unsigned alignCalls,lightsSent,submissions;
static float shown;
static void __cdecl direction(const float* v,float* axis){
    ++alignCalls;memset(axis,0,36);memcpy(axis+3,v,12);
    axis[0]=v[1];axis[8]=1;
}
static void __fastcall lighting(Byte*,void*,Byte*,float){++lightsSent;}
static void __cdecl showVehicle(unsigned slot,const Byte* pose){
    assert(slot==0 && word(pose)==0x310006 && word(pose+52)==0x3f800000);
    ++submissions;shown=scene::scalar(pose+4);
}
static void rangeAt(Byte* p,void* startPtr,unsigned bytes){
    unsigned lo=unsigned(startPtr);
    sim16::put(p,lo);sim16::put(p+4,lo+bytes);sim16::put(p+8,lo+bytes);
}
struct World {
    Byte game[0x1910]={},graphics[0x820]={},handler[0x40]={},shared[0x30]={};
    Byte models[40]={},tx[92]={},pose[56]={},fixture[32]={},bulb[96]={};
    unsigned stamp=2,tick=99;
    float axis[9]={},v[3]={0,1,0};
    World(){
        sim16::put(graphics,0xd24e54u);sim16::put(game,0xd20888u);
        sim16::put(graphics+12,game+0);sim16::put(graphics+0x80c,handler+0);
        sim16::put(handler,0xd26b84u);sim16::put(handler+12,shared+0);
        sim16::put(game+0x1798,10.f);sim16::put(tx+72,12.f);
        sim16::put(pose,0x310006u);sim16::put(pose+52,1.f);
        rangeAt(graphics+0x164,models,40);rangeAt(game+0x165c,&stamp,4);
        rangeAt(shared+0x14,tx,92);rangeAt(fixture+8,bulb,96);sim16::put(bulb+84,3u);
    }
};
static World* world;
static bool __cdecl effect(Byte* out,unsigned slot,Byte* game,unsigned arg){
    assert(slot==0 && game==world->game);
    if(!arg)return false;
    memcpy(out,world->pose,56);
    sim16::put(out+4,scene::scalar(out+4)+2.f);
    return true;
}
static void __fastcall decal(Byte* manager,void*,const Byte* pose,unsigned entry){
    assert(manager==world->shared && entry==9 && scene::scalar(pose+4)==shown);
    assert(word(pose+52)==0x3f800000);
}
static void __fastcall frame(Byte* graphics,void*,float dt){
    auto& w=*world;
    assert(graphics==w.graphics);
    Byte snapshot[56];memcpy(snapshot,w.pose,56);
    vehicle(0,w.pose);
    volume(w.shared,nullptr,w.pose,9);
    assert(!current || !current->pending);
    assert(!memcmp(snapshot,w.pose,56));
    orient<false>(w.v,w.axis);orient<true>(w.v,w.axis);
    light(w.fixture,nullptr,w.game,dt);
}
static void check(){
    World w{};world=&w;
    loadtest::mock(nativeVolume,decal);
    nativeSource=effect;
    nativeVehicle=showVehicle;nativeAlign=direction;
    loadtest::mock(nativeLight,lighting);loadtest::mock(nativeUpdate,frame);
    auto prior=InterlockedExchangePointer(&sdkTerrain,w.game);
    unsigned mxcsr=_mm_getcsr();_mm_setcsr(0x1f80);
    auto run=[&](unsigned tick,float alpha,float x,float dt=0.025f){
        sim16::put(w.game+0x17a0,tick);sim16::put(w.game+0x179c,alpha);
        sim16::put(w.pose+4,x);
        update(w.graphics,nullptr,dt);
        assert(!current && !inside);
        Byte copy[56]={};
        assert(!source(copy,0,w.game,0) && !word(copy));
        assert(source(copy,0,w.game,1) && scene::scalar(copy+4)==shown+2);
        assert(word(copy+52)==word(w.pose+52));
        return shown;
    };
    assert(run(99,0,1)==1 && alignCalls==2 && lightsSent==1);
    assert(run(99,.5f,1)==1 && alignCalls==2 && lightsSent==1);
    assert(run(100,.25f,2)==1.25f);
    assert(run(100,.75f,2)==1.75f && lightsSent==2);
    w.stamp+=2;
    assert(run(101,.25f,3)==3);
    assert(run(101,.75f,3)==3);
    sim16::put(w.models+32,2u);
    assert(run(102,.5f,4)==4);
    assert(run(102,.75f,4)==4);
    assert(run(103,.25f,50)==50);
    assert(run(103,.75f,50)==50);
    assert(run(104,.5f,49)==49);
    assert(run(104,.75f,49)==49);
    assert(run(106,.25f,50)==50);
    assert(run(106,.5f,50)==50);
    assert(run(107,.25f,51,0)==51);
    assert(run(107,.5f,51)==51);
    assert(run(107,.75f,52)==52);
    assert(run(108,.5f,53)==53);
    sim16::put(w.bulb+84,2u);
    unsigned was=lightsSent;
    assert(run(108,.75f,53)==53 && lightsSent==was+1);
    sceneDevice::lost();assert(run(109,.5f,54)==54);sceneDevice::restored();
    assert(run(109,.75f,54)==54);
    ++w.stamp;assert(run(110,.5f,55)==55);++w.stamp;
    assert(run(110,.75f,55)==55);
    sim16::put(w.handler+0x30,0xcad37bd0u);assert(run(111,.5f,56)==56);
    w.v[0]=1;was=alignCalls;
    assert(run(111,.75f,56)==56 && alignCalls==was+2);
    sim16::put(w.bulb+84,1u);sim16::put(w.handler+0x30,0u);
    run(112,0,57,0);
    alignCalls=lightsSent=submissions=0;
    for(unsigned i=0;i<64;++i)run(112+i/8,float(i%8)/8,57,1.f/64);
    assert(alignCalls==18 && lightsSent==16 && submissions==64);
    History h;Frame f;
    assert(start(h,w.graphics,w.game,.01f,5,4,f));
    h.slots[0].frame=7;
    assert(start(h,w.graphics,w.game,.01f,6,4,f) && h.slots[0].frame==0);
    unsigned slot=0;
    rangeAt(w.graphics+0x1a4,&slot,4);
    sim16::put(w.graphics+0x804,.01f);
    assert(!stationary(f,0,7,1.f,0.f));
    ++h.frame;assert(stationary(f,0,7,-1.f,0.f));
    ++h.frame;assert(!stationary(f,0,7,-1.f,0.f));
    ++h.frame;assert(!stationary(f,0,8,1.f,0.f));
    w.stamp+=2;
    ++h.frame;assert(!stationary(f,0,8,-1.f,0.f));
    ++h.frame;assert(!stationary(f,1,8,0.f,0.f));
    ++h.frame;assert(!stationary(f,0,8,1.f,0.f));
    trafficMode::assisted=true;
    Sample s{};Position p{};
    auto braking=[&](unsigned tick,float x,float speed){
        h.tick=tick;h.rate=10;h.alpha=.5f;++h.frame;
        return interpolate(s,h,2,4,1,8,{x,0,0},{speed,0,0},p);
    };
    assert(!braking(1,0,10) && !braking(1,0,10));
    assert(braking(2,1,10) && p.x==.5f);
    assert(braking(3,1.75f,5) && p.x==1.375f);
    assert(!braking(4,1.75f,0));
    trafficMode::assisted=false;
    puts("PASS pedestrian oscillation, continuous walking, slot reuse and bounded deceleration");
    _mm_setcsr(mxcsr);
    InterlockedExchangePointer(&sdkTerrain,prior);
    world=nullptr;
    puts("PASS EA traffic 64 callbacks, 10 vehicle and 8 pedestrian headings, 16 lights, tick interpolation, reuse, pause, teleport and city switch");
}
static void verify(Byte* base,bool enabled){
    assert(matches(base));
    for(unsigned i:{0x920a60u,0x926ca8u,0x926ed8u,0x926bccu,0x28c338u,0x28b22cu,
                    0x43c260u,0x1e4900u,0x321d3au,0x33dbdau,0x64adc0u,0x41efb0u,0x2ffd80u,0x2ff840u,0x281400u,0x2839f2u}){
        base[i]^=1;assert(!matches(base));base[i]^=1;
    }
    auto site=[&](unsigned at,unsigned from,unsigned to,bool selected=true){
        unsigned hits=0;
        if(at==0x28b22c)assert(word(base+at)==from+0x400000);
        else assert(base[at]==0xe8 && target(base+at)==base+from);
        for(const auto& p:patches)if(p.site==base+at){
            if(at==0x28b22c)assert(p.after.size()==4 && word(p.after.data())==to);
            else assert(p.after.size()==5 && p.after[0]==0xe8 &&
                        unsigned(p.site)+5+word(p.after.data()+1)==to);
            ++hits;
        }
        assert(hits==unsigned(enabled && selected));
    };
    site(0x2839f2,0x281400,unsigned(source));
    site(0x43c3e2,0x2ffd80,unsigned(volume));
    site(0x28c338,0x28ae40,unsigned(update));site(0x28b22c,0x27fda0,unsigned(vehicle));
    site(0x321d3a,0x64adc0,unsigned(orient<false>));site(0x33dbda,0x64adc0,unsigned(orient<true>));
    site(0x27fd82,0x41efb0,unsigned(light));site(0x27fe43,0x41efb0,unsigned(light));
    assert(gaitLayout(base));
    for(unsigned i:{0x28b64eu,0x28b7a4u,0x37f198u}){
        base[i]^=1;assert(!gaitLayout(base));base[i]^=1;
    }
    site(0x28b64e,0x37f050,unsigned(gaitRetail),trafficMode::assisted);
    site(0x28b7a4,0x37f050,unsigned(gaitRetail),trafficMode::assisted);
    puts("PASS EA transport and optional pedestrian gait calls with mismatch guards");
}
}
