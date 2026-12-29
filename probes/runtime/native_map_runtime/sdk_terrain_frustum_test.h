#pragma once
namespace frustumTest {
namespace f=terrainBand::frustum;
static unsigned reference(const f::Plane* planes,const float* a,const float* b){
    const float v[]={a[0],a[1],a[2],b[0],b[1],b[2]};
    for(unsigned index:{0u,1u,2u,4u,5u,3u}){
        const auto& p=planes[index];
        const auto c=p.coeff;
        const auto s=p.indices;
        const float value=((c[2]*v[s[4]]+c[1]*v[s[2]])+v[s[0]]*c[0])+c[3];
        unsigned bits;
        memcpy(&bits,&value,4);
        if(!(bits>>31))return 0x40;
    }
    return 0x180;
}
static unsigned __fastcall fallback(const Byte*,void*,const float*,const float*){return 42;}
static void __fastcall leaves(Byte*,void*,const Byte* camera,const float* a,const float* b,int n){
    assert(a[0]==1 && b[1]==2 && n==7);
    assert(f::active && f::active->source==camera+0x2b4);
}
static bool __fastcall select(Byte*,void*,Byte*,unsigned mode,const Byte* camera,
                              const float* a,const float* b,int x,int y,int lod){
    assert(x==8 && y==9 && lod==4);
    if(mode==3){assert(!f::active);return false;}
    auto outer=f::active;
    assert(outer && outer->source==camera+0x2b4);
    f::leafRoot(nullptr,nullptr,camera,a,b,7);
    assert(f::active==outer);
    return true;
}
static void check(){
    auto test=f::nativeTest;
    auto root=f::nativeSelect;
    auto leaf=f::nativeLeaves;
    loadtest::mock(f::nativeTest,fallback);
    loadtest::mock(f::nativeSelect,select);
    loadtest::mock(f::nativeLeaves,leaves);
    const auto saved=_mm_getcsr();
    Bytes camera(0x3a4);
    auto p=camera.data()+0x2b4;
    auto planes=reinterpret_cast<f::Plane*>(p);
    auto prior=InterlockedExchangePointer(&sdkTerrain,camera.data());
    unsigned seed=757;
    auto sample=[&](){
        seed=1664525*seed+1013904223;
        return float(int(seed>>9)-4194304)/4194304.f;
    };
    for(unsigned mx:{0x1f80u,0x9f80u}){
        _mm_setcsr(mx);
        unsigned hit=0;
        for(unsigned frame=0;frame<256;++frame){
            for(unsigned i=0;i<6;i++){
                auto& plane=planes[i];
                for(unsigned k=0;k<3;k++){
                    plane.coeff[k]=sample();
                    plane.indices[k*2]=k+3*(((frame+i)>>k)&1);
                }
                plane.coeff[3]=sample()*8192.f-4096.f;
            }
            f::Scope guard(camera.data());
            assert(f::active && f::outside(p+4,nullptr,nullptr,nullptr)==42);
            for(unsigned n=0;n<256;++n){
                float a[3],b[3];
                for(unsigned k=0;k<3;k++){
                    a[k]=sample()*8192.f;
                    b[k]=a[k]+sample()*2048.f;
                }
                unsigned actual=f::outside(p,nullptr,a,b);
                assert(actual==reference(planes,a,b));
                hit+=actual==0x180;
            }
        }
        assert(hit && hit<65536 && !f::active);
        float a[]={1.f,2.f,3.f},b[]={1.f,2.f,3.f};
        assert(f::selectRoot(nullptr,nullptr,nullptr,0,camera.data(),a,b,8,9,4));
        assert(!f::selectRoot(nullptr,nullptr,nullptr,3,camera.data(),a,b,8,9,4));
        assert(f::outside(p,nullptr,a,b)==42 && !f::active);
        for(unsigned i=0;i<6;++i)
            for(float& v:planes[i].coeff)v=-0.f;
        for(unsigned i=0;i<6;++i){
            for(float w:{-0.f,0.f,-FLT_MIN,FLT_MIN}){
                planes[i].coeff[3]=w;
                f::Scope guard(camera.data());
                assert(f::outside(p,nullptr,a,b)==reference(planes,a,b));
            }
            planes[i].coeff[3]=-0.f;
        }
    }
    _mm_setcsr(0x3f80);
    {f::Scope guard(camera.data());assert(!f::active);}
    _mm_setcsr(0x1f80);
    const auto index=planes[3].indices[2];
    planes[3].indices[2]=2;
    {f::Scope guard(camera.data());assert(!f::active);}
    planes[3].indices[2]=index;
    sim16::put(reinterpret_cast<Byte*>(&planes[2].coeff[3]),0x7fc00000u);
    {f::Scope guard(camera.data());assert(!f::active);}
    planes[2].coeff[3]=0;
    InterlockedExchangePointer(&sdkTerrain,nullptr);
    {f::Scope guard(camera.data());assert(!f::active);}
    InterlockedExchangePointer(&sdkTerrain,prior);
    f::nativeTest=test;f::nativeSelect=root;f::nativeLeaves=leaf;
    _mm_setcsr(saved);
    puts("PASS EA terrain frustum 131072 boxes, six planes, signed zero, FTZ, scopes and native fallback");
}
static void verify(Byte* base,bool enabled){
    assert(f::matches(base));
    for(unsigned at:{0xac1b0u,0xac255u,0x9e7be8u,0x7fc2d0u,0x7fc850u,0x8037e0u}){
        base[at]^=1;assert(!f::matches(base));base[at]^=1;
    }
    auto checkSite=[&](unsigned at,unsigned before,unsigned after){
        assert(target(base+at)==base+before);
        base[at]^=1;assert(!f::matches(base));base[at]^=1;
        unsigned hits=0;
        for(const auto& patch:patches)if(patch.site==base+at){
            assert(patch.before==Bytes(base+at,base+at+5));
            assert(patch.after.size()==5 && patch.after[0]==0xe8);
            assert(unsigned(patch.site)+5+word(patch.after.data()+1)==after);
            ++hits;
        }
        assert(hits==unsigned(enabled));
    };
    checkSite(0x7fd17a,0x7fc850,unsigned(f::selectRoot));
    checkSite(0x803ca4,0x8037e0,unsigned(f::leafRoot));
    for(unsigned at:f::sites)checkSite(at,0xac1b0,unsigned(f::outside));
}
}
