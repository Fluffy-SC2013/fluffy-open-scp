#pragma once
#include "sdk_terrain_frustum.h"
// EA BFC850 cTerrainRegion::LODSelect uses BF8830 twice. Unlike the
// earlier retail build, the radius excludes Z and BF7CB0 expands both
// band edges independently. Keep the existing recursion and mode tests.
namespace terrainBand {
using Intersect=bool(__thiscall*)(Byte*,const Byte*,const float*,const float*,int);
static Intersect native;
struct Band {float minDistance,maxDistance;};
static Band band(float factor,float blend,float scale,int lod){
    const float lower=lod>0?float(1u<<(lod-1)):0.f;
    const float previous=lod>1?float(1u<<(lod-2)):0.f;
    const float upper=float(1u<<lod);
    const float next=float(1u<<(lod+1));
    return {factor*(lower-(lower-previous)*blend)*scale,
            factor*((next-upper)*blend+upper)*scale};
}
static bool intersects(Band limits,const float* eye,const float* lo,const float* hi){
    // Inputs are three floats, not padded vectors. Keep the native
    // summation order and pack only the two independent square roots.
    float x=(lo[0]+hi[0])*.5f,y=(hi[1]+lo[1])*.5f,z=(lo[2]+hi[2])*.5f;
    float rx=x-lo[0],ry=y-lo[1],dx=x-eye[0],dy=y-eye[1],dz=z-eye[2];
    float r2=ry*ry+rx*rx,d2=(dz*dz+dy*dy)+dx*dx;
    auto pair=_mm_sqrt_ps(_mm_setr_ps(r2,d2,0,0));
    float radius=_mm_cvtss_f32(pair);
    float distance=_mm_cvtss_f32(_mm_shuffle_ps(pair,pair,0x55));
    float nearEdge=(std::max)(0.f,distance-radius);
    float farEdge=(std::max)(0.f,distance+radius);
    return !(nearEdge>limits.maxDistance || limits.minDistance>=farEdge);
}
static bool __fastcall selectBand(Byte* region,void*,const Byte* camera,const float* lo,const float* hi,int lod){
    // EA starts with FTZ (0x9f80). SQRTPS and the retail SQRTSS obey
    // the same MXCSR. Reject DAZ, unmasked exceptions and directed rounding.
    if(!inSdkCity() || unsigned(lod)>29 || !retail::supportedMxcsr(_mm_getcsr()))
        return native(region,camera,lo,hi,lod);
    float eye[3];memcpy(eye,camera+0x3a4,sizeof(eye));
    Band limits=band(scene::scalar(region+0x25100),scene::scalar(region+0x25104),
                     scene::scalar(region+0x25170),lod);
    return intersects(limits,eye,lo,hi);
}
static bool matches(const Byte* base){
    auto dig=[&](unsigned rva,unsigned n,unsigned expected){
        unsigned v=2166136261u;
        for(unsigned i=0;i<n;i++)v=(v^base[rva+i])*16777619u;
        return v==expected;
    };
    return word(base+0x9852bc)==0x3f000000 && dig(0x7f8830,0x15a,0x4c38beaf) &&
        dig(0x7f7cb0,0xb0,0xd0146747) && dig(0x7fc850,0x5ac,0x3c01a40a);
}
static void prepare(){
    if(!matches(image))return;
    frustum::prepare();
    native=reinterpret_cast<Intersect>(image+0x7f8830);
    for(unsigned rva:{0x7fc9b3u,0x7fca96u}){
        auto site=image+rva;
        Bytes code;
        branch(code,site,reinterpret_cast<Byte*>(selectBand),0xe8);
        patches.push_back({site,Bytes(site,site+5),code});
    }
}
}
