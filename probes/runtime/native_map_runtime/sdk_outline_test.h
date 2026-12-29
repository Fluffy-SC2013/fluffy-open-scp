#pragma once
namespace outlineTest {
static unsigned order;
static void __fastcall draw(Byte*,void*,unsigned flags,unsigned,Byte**,void*){
    order=order*10+flags;
}
static void __fastcall drawPath(Byte*,void*,unsigned flags,unsigned,Byte**,void*,unsigned highlight){
    assert(flags==highlight+3);order=order*10+flags;
}
static void check(){
    using namespace outline;
    loadtest::mock(hover,draw);loadtest::mock(selected,draw);loadtest::mock(paths,drawPath);
    Byte v[0x2b8]={},camera[0x60]={},raster[20]={},map[0x260]={};
    Byte lots[56*6]={},buckets[0x258*5]={};
    Byte* viewer=v;
    sim16::put(v+0x2a4,camera+0);sim16::put(camera+0x40,raster+0);
    sim16::put(v+0x2a8,raster+0);
    trafficTest::rangeAt(map+0x104,lots,168);trafficTest::rangeAt(map+0x114,lots+168,168);
    trafficTest::rangeAt(map+0x250,buckets,sizeof(buckets));
    auto prior=InterlockedExchangePointer(&sdkTerrain,v);
    auto passes=[&](unsigned layer=0xc575ad7){
        order=0;
        lot<false>(map,nullptr,1,layer,&viewer,nullptr);
        lot<true>(map,nullptr,3,layer,&viewer,nullptr);
        road(map,nullptr,4,layer,&viewer,nullptr,1);
        road(map,nullptr,5,layer,&viewer,nullptr,2);
        return order;
    };
    for(unsigned width:{2048u,8192u}){
        sim16::put(raster+12,width|((width/2)<<16));
        assert(passes()==1345);
        sim16::put(v+0x2ac,width);sim16::put(v+0x2b0,width/2);
        assert(!passes() && passes(0)==1345);
        for(unsigned mask=0;mask<16;mask++){
            unsigned expected=0;
            unsigned ids[]={1,3,4,5};
            for(unsigned i=0;i<4;i++)if(mask&(1u<<i))expected=expected*10+ids[i];
            for(unsigned j=0;j<15;j++){
                auto a=lots+56*(j%3)+20;
                auto b=buckets+0x258*(j%5);
                *a=Byte(mask&1);a[168]=Byte(mask&2);b[0x84]=Byte(mask&4);b[0xbc]=Byte(mask&8);
                assert(passes()==expected);
                *a=a[168]=b[0x84]=b[0xbc]=0;
            }
        }
        sceneDevice::lost();assert(passes()==1345);sceneDevice::restored();
        sim16::put(map+0x254,buckets+1);assert(passes()==45);
        trafficTest::rangeAt(map+0x250,buckets,sizeof(buckets));
    }
    InterlockedExchangePointer(&sdkTerrain,nullptr);assert(passes()==1345);
    InterlockedExchangePointer(&sdkTerrain,prior);
    puts("PASS 2K/8K empty outline, 480 combinations, all hovered and selected buckets in order, reset and resize");
}
static void verify(Byte* base,bool enabled){
    using namespace outline;
    assert(matches(base));
    for(unsigned at:{0x27f57eu,0x2d4170u,0x2d4200u,0x3fa9e0u,0x3fa8ceu,0x3a370u}){
        base[at]^=1;assert(!matches(base));base[at]^=1;
    }
    auto site=[&](unsigned at,unsigned from,unsigned to){
        assert(base[at]==0xe8 && target(base+at)==base+from);
        unsigned hits=0;
        for(const auto& p:patches)if(p.site==base+at){
            assert(p.after.size()==5 && p.after[0]==0xe8 &&
                   unsigned(p.site)+5+word(p.after.data()+1)==to);
            ++hits;
        }
        assert(hits==unsigned(enabled));
    };
    site(0x27f592,0x2d4170,unsigned(lot<false>));site(0x27f5e5,0x2d4200,unsigned(lot<true>));
    site(0x27f608,0x3fa9e0,unsigned(road));site(0x27f62b,0x3fa9e0,unsigned(road));
}
}
