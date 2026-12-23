#pragma once
namespace poseTest {
static unsigned sent,brakes;
static void __fastcall ordinary(Byte*,void*,unsigned slot,const Byte*){
    assert(slot==1);++sent;
}
static void __fastcall braking(Byte*,void*,unsigned slot,const Byte*,const Byte*){
    assert(slot==1);++brakes;
}
static void check(){
    using namespace transportPose;
    struct Pose {unsigned short flags,revision;float data[13];};
    struct Item {unsigned prefix;Pose pose;};
    struct Color {unsigned prefix,rgba[4];};
    static_assert(sizeof(Item)==60 && sizeof(Color)==20);
    Item items[3]={};Color colors[3]={};
    Byte modelSet[0x1c0]={};
    auto models=items;auto palette=colors;
    memcpy(modelSet+0x198,&models,4);memcpy(modelSet+0x1b0,&palette,4);
    loadtest::mock(plainStock,ordinary);loadtest::mock(coloredStock,braking);
    auto& dst=items[1].pose;
    dst.flags=2;dst.revision=65535;
    Pose src=dst;src.revision=8;
    src.data[0]=-0.f;
    Color tint={};
    auto dispatchBoth=[&](){
        auto p=reinterpret_cast<const Byte*>(&src);
        plain(modelSet,nullptr,1,p);
        colored(modelSet,nullptr,1,p,reinterpret_cast<const Byte*>(tint.rgba));
    };
    dispatchBoth();assert(sent==1 && brakes==1);
    InterlockedExchangePointer(&sdkTerrain,state);
    for(unsigned i=0;i<1024;i++)dispatchBoth();
    assert(sent==1 && brakes==1);
    for(auto& f:src.data){
        f=1;dispatchBoth();f=0;
    }
    assert(sent==14 && brakes==14);
    src.flags=0;dispatchBoth();
    dst.flags=0;src.data[12]=1;dispatchBoth();
    assert(sent==15 && brakes==15);
    for(auto& c:tint.rgba){
        c=0x3f800000;dispatchBoth();c=0;
    }
    assert(sent==15 && brakes==19);
    unsigned nan=0x7fc00001;
    memcpy(src.data,&nan,4);memcpy(dst.data,&nan,4);dispatchBoth();
    assert(sent==16 && brakes==20);
    Item other[3]={};models=other;memcpy(modelSet+0x198,&models,4);
    src={};dispatchBoth();
    other[1].pose.data[3]=2;dispatchBoth();
    assert(sent==17 && brakes==21);
    InterlockedExchangePointer(&sdkTerrain,nullptr);
    puts("PASS transport pose 2048 idle writes skipped, all 13 components, rotation flag, RGBA, revision, NaN and slot reuse");
}
static void verify(Byte* base,bool enabled){
    assert(transportPose::matches(base));
    for(unsigned at:{0x28b22cu,0x28b23bu,0x27fd57u,0x27fe18u,
                     0x813b20u,0x813aa0u,0xbb9d0u,0x291b0u}){
        base[at]^=1;
        assert(!transportPose::matches(base));
        base[at]^=1;
    }
    auto checkCall=[&](unsigned source,unsigned original,auto destination){
        auto site=base+source;
        assert(*site==0xe8 && target(site)==base+original);
        unsigned count=0;
        for(const auto& p:patches)if(p.site==site){
            assert(p.after.size()==5 && p.after[0]==0xe8);
            assert(unsigned(site)+5+word(p.after.data()+1)==unsigned(destination));
            ++count;
        }
        assert(count==unsigned(enabled));
    };
    checkCall(0x27fd57,0x813b20,transportPose::plain);
    checkCall(0x27fe18,0x813aa0,transportPose::colored);
    puts("PASS detached EA pose callbacks and setters, eight mutations rejected");
}
}
