#pragma once
namespace swarmTest {
static void check(){
    using namespace swarm;
    auto clocks=std::make_unique<Clocks>();
    Byte w[96]={},a[0x180]={},b[0x180]={},stats[0x4c]={};
    sim16::put(w+0x14,1u);sim16::put(w+0x18,2u);sim16::put(w+0x28,1u);
    sim16::put(a+0x24,1u);sim16::put(a+0x44,2u);
    sim16::put(a+0x140,0x1000u);sim16::put(a+0x144,0x1058u);
    sim16::put(a+0x160,-1.f);
    memcpy(b,a,sizeof(a));
    unsigned epoch=12,device=2;
    auto frame=[&](float t){return begin(*clocks,w,t,stats,epoch,device);};
    constexpr float dt=1.f/64;
    auto initial=frame(dt);
    assert(split(&initial,0x693c55,a,dt,stats)==dt);
    assert(split(&initial,0x693c8a,b,dt,stats)==dt);
    unsigned steps=0;
    double total=0;
    for(unsigned i=0;i<64;i++){
        auto p=frame(dt);
        float x=split(&p,0x693c55,a,dt,stats);
        float y=split(&p,0x693c8a,b,dt,stats);
        assert(x==y && x<=.0667f);
        steps+=unsigned(x>0);
        total+=x;
        assert(split(&p,0x693cae,nullptr,dt,stats)==dt);
        assert(split(&p,0x693c55,nullptr,dt,stats+4)==dt);
    }
    assert(steps==20 && total==1.);
    auto step=[&](float game,float real){
        auto p=frame(real);
        return split(&p,0x693c55,a,game,stats);
    };
    assert(!step(dt,dt) && !step(0,dt) && !step(0,0));
    assert(step(.25f,.25f)==.25f);
    assert(!step(dt,dt) && !step(dt,dt) && !step(dt,dt));
    assert(step(dt,dt)==.0667f);
    assert(!step(dt,dt));
    sim16::put(a+0x24,3u);
    assert(step(dt,dt)==dt);
    sim16::put(a+0x44,3u);
    assert(step(dt,dt)==dt);
    assert(!step(dt,dt));
    sim16::put(a+0x28,0x1000u);
    assert(step(dt,dt)==dt);
    sim16::put(a+0x28,0u);
    assert(step(dt,dt)==dt);
    sim16::put(a+0x160,0.f);
    assert(step(dt,dt)==dt);
    sim16::put(a+0x160,-1.f);
    assert(step(dt,dt)==dt);
    assert(!step(dt,dt));++epoch;assert(step(dt,dt)==dt);
    ++device;assert(step(dt,dt)==dt);++device;assert(step(dt,dt)==dt);
    sim16::put(w+0x28,0u);
    auto real=frame(dt);
    assert(split(&real,0x693c8a,nullptr,dt,stats)==dt);
    assert(split(nullptr,0x693c55,nullptr,dt,stats)==dt);
    assert(step(-1,dt)==-1);
    // Child transforms have already been published and dirty bit 4
    // cleared by A95110. A changed stamp must not wait for a 20 Hz step.
    assert(step(dt,dt)==dt);
    assert(!step(dt,dt));
    sim16::put(a+0x108,0xffff0004u);
    assert(step(dt,dt)==2*dt);
    sim16::put(a+0x108,4u); // source modification count wraps
    assert(step(dt,dt)==dt);
    assert(!step(dt,dt));
    sim16::put(a+0xd0,0x10000u);
    assert(!step(0,dt));
    assert(step(dt,dt)==2*dt); // paused movement, then resume
    for(unsigned i=2;i<66;++i){
        sim16::put(a+0xd0,i<<16);
        assert(step(dt,dt)==dt);
    }
    assert(!step(dt,dt)); // a stationary source can batch again
    sim16::put(a+0x108,0x10004u);
    assert(step(.06f,.06f)==.0667f);
    sim16::put(a+0x108,0x20004u);
    assert(std::fabs(step(dt,dt)-(2*dt+.06f-.0667f))<.000001f);
    clocks->serial=UINT_MAX;
    assert(step(dt,dt)==dt);
    puts("PASS EA Swarm 64 frames, 20 game-time steps in two groups, real-time, pause, fast-forward, LOD, reuse, device, wrap");
}
static void verify(Byte* base,bool enabled){
    assert(swarm::matches(base));
    for(unsigned at:{0x968068u,0x9680acu,0x8f7eecu,0x68f545u,0x693c53u,0x693c88u,0x694d35u,
                     0x6952c8u,0x6952d9u,0xbba35u}){
        base[at]^=1;assert(!swarm::matches(base));base[at]^=1;
    }
    for(unsigned at:{0x693430u,0x694c40u}){
        unsigned hits=0;
        for(const auto& p:patches)if(p.site==base+at){
            assert(p.after.size()==(at==0x693430?6u:7u) && p.after[0]==0xe9);
            assert(unsigned(p.site)+5+word(p.after.data()+1)==
                (at==0x693430?unsigned(swarm::world):unsigned(swarm::group)));
            ++hits;
        }
        assert(hits==unsigned(enabled));
    }
}
}
