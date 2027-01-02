#pragma once
#include <cmath>
// EA cGraphicsGame::UpdateSunSky (0x00682740) has two paths:
// 1. Simple orbit ([day_sky+0xe5] != 0): calls SetTime(floor(h) + saturate(frac(h) * 20)).
//    Patching the 20.0 operand to 1.0 makes simple-orbit lighting continuous.
// 2. Retail 24-hour city schedule ([day_sky+0xe5] == 0, all 24 stock presets lack
//    sunLatLon 0x0d0592b3): jumps 13..17 deg in 1.50 wall-clock seconds each hour
//    and freezes 58.5 s. Hook UpdateSunSky to spherically interpolate (slerp) the
//    24 retail 0x0c24000f unit sun vectors continuously from PeriodTime(0) so direct
//    sunlight, CSM shadows, and cloud-shadow parallax move smoothly at 1x/2x/3x.
namespace sunMotion {
constexpr unsigned scaleOperand=0x2827ef, oneOperand=0x2827b2;
constexpr unsigned updateEntry=0x282740, setSunDirRva=0x7eaa30, getDaySkyRva=0x7e4620;

static constexpr float retailSun[24][3]={
    {-0.9636928f, -0.2474343f, +0.1003617f}, // 00:00
    {-0.9566932f, +0.0060111f, +0.2910361f}, // 01:00
    {-0.9202255f, +0.2548553f, +0.2970416f}, // 02:00
    {-0.8578722f, +0.5073443f, +0.0815907f}, // 03:00
    {-0.6971094f, +0.7059250f, -0.1253331f}, // 04:00 (below horizon)
    {+0.9624992f, +0.1961726f, -0.1873811f}, // 05:00 (below horizon)
    {+0.9975343f, -0.0627596f, +0.0314107f}, // 06:00
    {+0.9363504f, -0.3173015f, +0.1502255f}, // 07:00
    {+0.8057832f, -0.5402398f, +0.2425993f}, // 08:00
    {+0.6231630f, -0.7158571f, +0.3149865f}, // 09:00
    {+0.4106340f, -0.8315854f, +0.3739591f}, // 10:00
    {+0.1751288f, -0.8877173f, +0.4257793f}, // 11:00
    {-0.0555841f, -0.8834845f, +0.4651510f}, // 12:00
    {-0.2760248f, -0.8316993f, +0.4817537f}, // 13:00
    {-0.4817316f, -0.7283694f, +0.4872501f}, // 14:00
    {-0.6595849f, -0.5815023f, +0.4762382f}, // 15:00
    {-0.8014549f, -0.4020388f, +0.4427583f}, // 16:00
    {-0.8992665f, -0.1832848f, +0.3971479f}, // 17:00
    {-0.9411298f, +0.0592108f, +0.3328195f}, // 18:00
    {-0.9207434f, +0.3055768f, +0.2425993f}, // 19:00
    {-0.8246131f, +0.5453856f, +0.1502255f}, // 20:00
    {-0.6611944f, +0.7499778f, +0.0188484f}, // 21:00
    {-0.4404411f, +0.8780091f, -0.1873811f}, // 22:00 (below horizon)
    {-0.8633221f, -0.4888421f, -0.1253331f}, // 23:00 (below horizon)
};

static inline void sampleRetailSun(float periodTime,float out[3]){
    float t=periodTime-std::floor(periodTime);
    if(!(t>=0.f && t<1.f))t=0.f;
    const float h=t*24.f;
    const unsigned i0=unsigned(h)%24u;
    const unsigned i1=(i0+1u)%24u;
    const float f=h-std::floor(h);
    const float* a=retailSun[i0];
    const float* b=retailSun[i1];
    float dot=a[0]*b[0]+a[1]*b[1]+a[2]*b[2];
    if(dot>1.f)dot=1.f;
    if(dot<-1.f)dot=-1.f;
    float w0=1.f-f,w1=f;
    if(dot<0.9999f && dot>-0.9999f){
        const float theta=std::acos(dot);
        const float sinT=std::sin(theta);
        if(sinT>1e-5f){
            w0=std::sin((1.f-f)*theta)/sinT;
            w1=std::sin(f*theta)/sinT;
        }
    }
    float x=w0*a[0]+w1*b[0],y=w0*a[1]+w1*b[1],z=w0*a[2]+w1*b[2];
    const float len=std::sqrt(x*x+y*y+z*z);
    if(len>1e-6f){out[0]=x/len;out[1]=y/len;out[2]=z/len;}
    else{out[0]=a[0];out[1]=a[1];out[2]=a[2];}
}

using UpdateSunSkyFn=void(__thiscall*)(Byte*,float);
using SetSunDirFn=void(__thiscall*)(Byte*,const float*);
using GetDaySkyFn=Byte*(__cdecl*)(Byte*);
static UpdateSunSkyFn stockUpdate=nullptr;
static SetSunDirFn setSunDir=nullptr;
static GetDaySkyFn getDaySky=nullptr;

static bool matches(const Byte* base){
    // Validate both time gates, the interpolation, SetTime and shadow handoff.
    unsigned hash=2166136261u;
    for(unsigned i=0x282769;i<0x282869;++i)hash=(hash^base[i])*16777619u;
    return hash==0xbb6bc723 && word(base+0x9248c8)==0x41c00000 && // 24 hours
        word(base+scaleOperand)==0xd85198 && word(base+0x985198)==0x41a00000 &&
        word(base+oneOperand)==0xd84cdc && word(base+0x984cdc)==0x3f800000;
}

static bool smoothMatches(const Byte* base){
    auto digest=[&](unsigned start,unsigned length){
        unsigned hash=2166136261u;
        for(unsigned i=0;i<length;++i)hash=(hash^base[start+i])*16777619u;
        return hash;
    };
    return matches(base) &&
        digest(updateEntry,0x190)==0xb32445eau &&
        digest(setSunDirRva,0x7f)==0x59065300u &&
        base[getDaySkyRva]==0x8b && base[getDaySkyRva+1]==0x4c &&
        base[getDaySkyRva+9]==0x68 && word(base+getDaySkyRva+10)==0x0c1978c8u;
}

static bool retailScheduleMatch(const float cur[3],const float smooth[3],
                                float periodTime,bool hasLast,const float last[3]){
    float t=periodTime-std::floor(periodTime);
    if(!(t>=0.f && t<1.f))return false;
    const unsigned i0=unsigned(t*24.f)%24u;
    const unsigned i1=(i0+1u)%24u;
    auto dot3=[](const float u[3],const float v[3]){
        return u[0]*v[0]+u[1]*v[1]+u[2]*v[2];
    };
    if(dot3(cur,retailSun[i0])>=0.50f || dot3(cur,retailSun[i1])>=0.50f)return true;
    if(hasLast && dot3(cur,last)>=0.50f)return true;
    // Allow below-horizon flip hours (04:00..05:00, 22:00..23:00).
    return cur[2]<=0.05f && smooth[2]<=0.05f;
}

static void __fastcall updateSunSky(Byte* self,void*,float dt){
    if(!stockUpdate)return;
    if(!self || !(inSdkCity() || !nativeProfile::legacy()) ||
       sdk_va::envFlag("OPENSCP_DISABLE_SMOOTH_SUN") || !setSunDir || !getDaySky){
        stockUpdate(self,dt);
        return;
    }
    Byte* mgr=reinterpret_cast<Byte*>(word(self+0x2c));
    Byte* eco=reinterpret_cast<Byte*>(word(self+0x0c));
    if(!mgr || !eco){
        stockUpdate(self,dt);
        return;
    }
    using GetWorldFn=Byte*(__thiscall*)(Byte*,unsigned);
    using PeriodTimeFn=float(__thiscall*)(Byte*,unsigned);
    auto mgrVtbl=reinterpret_cast<void**>(word(mgr));
    auto ecoVtbl=reinterpret_cast<void**>(word(eco));
    if(!mgrVtbl || !ecoVtbl){
        stockUpdate(self,dt);
        return;
    }
    auto getWorld=reinterpret_cast<GetWorldFn>(mgrVtbl[0x148/4]);
    auto periodTime=reinterpret_cast<PeriodTimeFn>(ecoVtbl[0x208/4]);
    Byte* world=getWorld?getWorld(mgr,0):nullptr;
    Byte* daySky=world?getDaySky(world):nullptr;
    if(!world || !daySky || daySky[0xe5]!=0 || !periodTime){
        stockUpdate(self,dt);
        return;
    }
    const float t=periodTime(eco,0);
    if(!(t>=0.f && t<=1.f)){
        stockUpdate(self,dt);
        return;
    }
    float dir[3];
    sampleRetailSun(t,dir);
    float cur[3];
    memcpy(cur,daySky+0x1c,sizeof(cur));
    static thread_local Byte* lastSky=nullptr;
    static thread_local float lastDir[3]{};
    const bool sameSky=lastSky==daySky;
    if(!retailScheduleMatch(cur,dir,t,sameSky,lastDir)){
        stockUpdate(self,dt);
        return;
    }
    lastSky=daySky;
    memcpy(lastDir,dir,sizeof(lastDir));
    setSunDir(daySky,dir);
    stockUpdate(self,dt);
    // During retail's 1.50 s hourly config transition ([world+0x604] > 0),
    // world->Update blends sky/fog colors cleanly but overwrites daySky's
    // sun direction and world+0x14c4 with the discrete linear blend.
    // Re-assert smoothDir so direct shadows and shader mSunDir stay C1 smooth.
    if(daySky==world+0x614){
        float trans=0.f;
        memcpy(&trans,world+0x604,4);
        if(trans>0.f){
            setSunDir(daySky,dir);
            memcpy(world+0x14c4,dir,sizeof(dir));
        }
    }
}

static void prepare(Byte* base){
    if(!matches(base))return;
    auto site=base+scaleOperand;
    auto one=base+oneOperand;
    patches.push_back({site,Bytes(site,site+4),Bytes(one,one+4)});
    if(smoothMatches(base)){
        setSunDir=reinterpret_cast<SetSunDirFn>(base+setSunDirRva);
        getDaySky=reinterpret_cast<GetDaySkyFn>(base+getDaySkyRva);
        auto entry=base+updateEntry;
        expect(entry,{0x83,0xec,0x18,0x56,0x8b,0xf1});
        stockUpdate=reinterpret_cast<UpdateSunSkyFn>(trampoline(entry,6));
        patch(entry,6,reinterpret_cast<Byte*>(updateSunSky));
    }
}
}
