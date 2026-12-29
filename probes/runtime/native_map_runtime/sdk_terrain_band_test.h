#pragma once
namespace bandTest {
static unsigned misses;
static bool __fastcall fallback(Byte*,void*,const Byte*,const float*,const float*,int){
    ++misses;return true;
}
static float square(float v){return v*v;}
static bool reference(float factor,float blend,float scale,int lod,const float* eye,const float* a,const float* b){
    float x=.5f*(a[0]+b[0]),y=.5f*(b[1]+a[1]),z=.5f*(a[2]+b[2]);
    float radius=sqrtf(square(y-a[1])+square(x-a[0]));
    float delta=square(z-eye[2])+square(y-eye[1])+square(x-eye[0]);
    float close=sqrtf(delta)-radius,faraway=sqrtf(delta)+radius;
    float right=std::ldexp(1.f,lod);
    float left=lod?right*.5f:0;
    float prev=lod>1?left*.5f:0;
    float high=(right+right*blend)*factor*scale;
    float low=(left-(left-prev)*blend)*factor*scale;
    return (close>0?close:0)<=high && low<(faraway>0?faraway:0);
}
static void check(){
    using namespace terrainBand;
    Bytes region(0x25180),camera(0x3b0);
    auto prior=InterlockedExchangePointer(&sdkTerrain,region.data());
    unsigned saved=_mm_getcsr();_mm_setcsr(0x1f80);
    loadtest::mock(native,fallback);
    unsigned seed=29,accepted=0;
    auto number=[&](){seed=1664525*seed+1013904223;return float(int(seed>>9)-4194304)/4194304.f;};
    for(unsigned j=0;j<131072;j++){
        const float size=(j&1)?2048.f:8192.f;
        float a[3]={number()*size,number()*size,number()*200};
        float span=1+float((j>>2)%128);
        float b[3]={a[0]+span,a[1]+span,a[2]+100};
        float eye[3]={number()*size,number()*size,number()*1000};
        float factor=float(j%63)+1,blend=float(j%17)/32.f,scale=1.f+number()*.75f;
        int lod=int((j>>1)%15);
        sim16::put(region.data()+0x25100,factor);
        sim16::put(region.data()+0x25104,blend);
        sim16::put(region.data()+0x25170,scale);
        memcpy(camera.data()+0x3a4,eye,12);
        bool hit=selectBand(region.data(),nullptr,camera.data(),a,b,lod);
        assert(hit==reference(factor,blend,scale,lod,eye,a,b));
        accepted+=unsigned(hit);
    }
    assert(accepted && accepted<131072 && !misses);
    float a[3]={0,0,-100},b[3]={0,0,100};
    for(int lod=0;lod<30;lod++){
        Band limits=band(1,0,1,lod);
        float eye[3]={limits.minDistance,0,0};
        assert(!intersects(limits,eye,a,b));
        eye[0]=limits.maxDistance;
        assert(intersects(limits,eye,a,b));
        eye[0]=std::nextafter(eye[0],FLT_MAX);
        assert(!intersects(limits,eye,a,b));
    }
    assert(selectBand(nullptr,nullptr,nullptr,nullptr,nullptr,-1));
    assert(selectBand(nullptr,nullptr,nullptr,nullptr,nullptr,30));
    _mm_setcsr(0x9fc0);
    assert(selectBand(nullptr,nullptr,nullptr,nullptr,nullptr,1));
    _mm_setcsr(saved);
    InterlockedExchangePointer(&sdkTerrain,nullptr);
    assert(selectBand(nullptr,nullptr,nullptr,nullptr,nullptr,1));
    InterlockedExchangePointer(&sdkTerrain,prior);
    assert(misses==4);
    printf("PASS EA terrain bands 131072 comparisons, %u hits, 90 edge checks, 4 fallbacks\n",accepted);
}
static void verify(Byte* base,bool enabled){
    assert(terrainBand::matches(base));
    for(unsigned at:{0x9852bcu,0x7f8830u,0x7f7cb0u,0x7fc9b3u,0x7fca96u}){
        base[at]^=1;assert(!terrainBand::matches(base));base[at]^=1;
    }
    for(auto at:{0x7fc9b3u,0x7fca96u}){
        assert(target(base+at)==base+0x7f8830);
        unsigned hits=0;
        for(const auto& p:patches)if(p.site==base+at){
            assert(p.after.size()==5 && p.after[0]==0xe8);
            assert(unsigned(p.site)+5+word(p.after.data()+1)==unsigned(terrainBand::selectBand));
            ++hits;
        }
        assert(hits==unsigned(enabled));
    }
}
}
