#pragma once
// EA only. LODSelect and BuildLeaves recurse synchronously with a const
// cTerrainCamera. The former also passes that camera to the skirt tests.
// Pack the six clip planes only within one invocation of either tree.
namespace terrainBand::frustum {
using Test=unsigned(__thiscall*)(const Byte*,const float*,const float*);
using Select=bool(__thiscall*)(Byte*,Byte*,unsigned,const Byte*,const float*,const float*,int,int,int);
using Leaves=void(__thiscall*)(Byte*,const Byte*,const float*,const float*,int);
static Test nativeTest;
static Select nativeSelect;
static Leaves nativeLeaves;
struct Plane {
    float coeff[4];
    unsigned indices[6];
};
static_assert(sizeof(Plane)==40 && offsetof(Plane,indices)==16);
struct Pack {
    __m128 x,y,z,w,mx,my,mz;
    void load(const Plane& a,const Plane& b,const Plane& c,const Plane& d){
        x=_mm_loadu_ps(a.coeff);y=_mm_loadu_ps(b.coeff);
        z=_mm_loadu_ps(c.coeff);w=_mm_loadu_ps(d.coeff);
        _MM_TRANSPOSE4_PS(x,y,z,w);
        // Use the stored selectors, even for reversed boxes or -0.
        auto upper=[&](unsigned i){
            return _mm_castsi128_ps(_mm_setr_epi32(-int(a.indices[i]>=3),-int(b.indices[i]>=3),
                                                  -int(c.indices[i]>=3),-int(d.indices[i]>=3)));
        };
        mx=upper(0);my=upper(2);mz=upper(4);
    }
    __forceinline __m128 test(__m128 a,__m128 b,__m128 c,__m128 dx,__m128 dy,__m128 dz)const{
        auto vx=_mm_xor_ps(a,_mm_and_ps(mx,dx));
        auto vy=_mm_xor_ps(b,_mm_and_ps(my,dy));
        auto vz=_mm_xor_ps(c,_mm_and_ps(mz,dz));
        // 4AC227..4AC255 uses ((z + y) + x) + w and tests the sign bit.
        auto zy=_mm_add_ps(_mm_mul_ps(z,vz),_mm_mul_ps(y,vy));
        return _mm_add_ps(_mm_add_ps(zy,_mm_mul_ps(vx,x)),w);
    }
};
struct Planes {
    Pack first,last;
    const Byte* source;
    bool load(const Byte* camera){
        if(!camera || !inSdkCity() || !retail::supportedMxcsr(_mm_getcsr()))return false;
        source=camera+0x2b4;
        auto p=reinterpret_cast<const Plane*>(source);
        for(unsigned i=0;i<6;++i){
            const auto s=p[i].indices;
            if((s[0]!=0 && s[0]!=3) || (s[2]!=1 && s[2]!=4) || (s[4]!=2 && s[4]!=5))return false;
            const auto coeff=_mm_loadu_ps(p[i].coeff);
            auto exponent=_mm_set1_epi32(0x7f800000);
            auto bits=_mm_and_si128(_mm_castps_si128(coeff),exponent);
            if(_mm_movemask_epi8(_mm_cmpeq_epi32(bits,exponent)))return false;
        }
        first.load(p[0],p[1],p[2],p[4]);
        last.load(p[5],p[3],p[5],p[3]);
        return true;
    }
};
static thread_local const Planes* active;
struct Scope {
    Planes planes;
    const Planes* previous;
    explicit Scope(const Byte* camera):previous(active){
        active=planes.load(camera)?&planes:nullptr;
    }
    ~Scope(){active=previous;}
};
static unsigned __fastcall outside(const Byte* source,void*,const float* lo,const float* hi){
    auto p=active;
    if(!p || p->source!=source)return nativeTest(source,lo,hi);
    // The bounds are exactly three floats each. No 16-byte padded load.
    auto x=_mm_set1_ps(lo[0]),y=_mm_set1_ps(lo[1]),z=_mm_set1_ps(lo[2]);
    auto dx=_mm_xor_ps(x,_mm_set1_ps(hi[0])),dy=_mm_xor_ps(y,_mm_set1_ps(hi[1]));
    auto dz=_mm_xor_ps(z,_mm_set1_ps(hi[2]));
    auto a=p->first.test(x,y,z,dx,dy,dz),b=p->last.test(x,y,z,dx,dy,dz);
    return _mm_movemask_ps(_mm_and_ps(a,b))==15?0x180u:0x40u;
}
static bool __fastcall selectRoot(Byte* region,void*,Byte* nodes,unsigned mode,const Byte* camera,
                                  const float* lo,const float* hi,int x,int y,int lod){
    // A shadow root and a bottom-level node have no tree to amortize setup.
    Scope guard(mode!=3 && lod>0?camera:nullptr);
    return nativeSelect(region,nodes,mode,camera,lo,hi,x,y,lod);
}
static void __fastcall leafRoot(Byte* mgr,void*,const Byte* camera,const float* lo,const float* hi,int n){
    Scope guard(n>0?camera:nullptr);
    nativeLeaves(mgr,camera,lo,hi,n);
}
static constexpr unsigned sites[]={0x7fc41d,0x7fc563,0x7fc6a5,0x7fc7e5,0x7fc977,0x803838};
static bool matches(const Byte* base){
    auto dig=[&](unsigned start,unsigned size,unsigned expected){
        unsigned v=2166136261u;
        for(unsigned i=0;i<size;i++)v=(v^base[start+i])*16777619u;
        return v==expected;
    };
    // Include the complete test, its plane remap, both callers of the
    // recursive roots, the recursive bodies and the skirt helper.
    return dig(0xac1b0,0xd4,0x8cf1fe8fu) && dig(0x9e7be8,0x18,0x2d53d184u) &&
           dig(0x7fc2d0,0x57e,0x33411d35u) && dig(0x7fc850,0x5b0,0xbd68d434u) &&
           dig(0x7fd130,0x1af,0xd962c12fu) && dig(0x8037e0,0x326,0x81f7f2dau) &&
           dig(0x803b10,0x1a3,0x7483a228u);
}
static void prepare(){
    if(!matches(image))return;
    nativeTest=reinterpret_cast<Test>(image+0xac1b0);
    nativeSelect=reinterpret_cast<Select>(image+0x7fc850);
    nativeLeaves=reinterpret_cast<Leaves>(image+0x8037e0);
    auto replace=[](unsigned at,Byte* handler){
        auto site=image+at;
        Bytes code;branch(code,site,handler,0xe8);
        patches.push_back({site,Bytes(site,site+5),code});
    };
    replace(0x7fd17a,reinterpret_cast<Byte*>(selectRoot));
    replace(0x803ca4,reinterpret_cast<Byte*>(leafRoot));
    for(unsigned at:sites)replace(at,reinterpret_cast<Byte*>(outside));
}
}
