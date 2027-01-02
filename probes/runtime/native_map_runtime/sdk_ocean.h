#pragma once
// Included inside contour. Only exact, successfully compiled water programs
// use the phase register. Keep no COM reference across a release or Reset.
namespace ocean {
using Shader=IDirect3DPixelShader9;
using Device=IDirect3DDevice9;
extern "C" unsigned sdk_swell_variant(const DWORD*,unsigned,DWORD*,unsigned,bool);
extern "C" unsigned sdk_ocean_variant(const DWORD*,unsigned,DWORD*,unsigned,bool);
// c215 is scoped to a single bound water, atmosphere or road program. Reuse the
// existing save / restore guards for state blocks, device loss and reset.
static std::atomic<Shader*> programs[96]{};
static thread_local float wet,mist,flash;
static thread_local bool enabledSky;
static bool track(Shader* shader,bool road=false,bool fog=false){
    const unsigned first=fog?64:road?32:0;
    for(unsigned i=first;i<first+32;++i){
        auto& slot=programs[i];
        Shader* empty=nullptr;
        if(slot.compare_exchange_strong(empty,shader) || empty==shader)return true;
    }
    return false;
}
static void forget(Shader* shader){
    for(auto& slot:programs)if(slot.load(std::memory_order_relaxed)==shader){
        auto key=shader;
        slot.compare_exchange_strong(key,nullptr);
    }
}
static unsigned kind(Shader* shader){
    if(shader)for(unsigned i=0;i<96;++i)
        if(programs[i].load(std::memory_order_relaxed)==shader)return i<32?1:i<64?2:3;
    return 0;
}
[[maybe_unused]] static bool matches(Shader* shader){return kind(shader)==1;}
struct Phase {
    Device* device;
    float saved[4],value[4];
};
static SRWLOCK phaseLock=SRWLOCK_INIT;
static Phase phase;
static bool boundTo(Device* d){
    AcquireSRWLockShared(&phaseLock);
    const bool hit=d && phase.device==d;
    ReleaseSRWLockShared(&phaseLock);
    return hit;
}
static Phase snapshot(Device* d){
    AcquireSRWLockShared(&phaseLock);
    const Phase copy=phase.device==d?phase:Phase{};
    ReleaseSRWLockShared(&phaseLock);
    return copy;
}
static void clearDevice(Device* d){
    AcquireSRWLockExclusive(&phaseLock);
    if(phase.device==d)phase={};
    ReleaseSRWLockExclusive(&phaseLock);
}
static void reapply(Device* d,const Phase& wave){
    if(wave.device==d && SUCCEEDED(d->SetPixelShaderConstantF(215,wave.value,1))){
        AcquireSRWLockExclusive(&phaseLock);
        phase=wave;
        ReleaseSRWLockExclusive(&phaseLock);
    }
}
static bool maskConstant(Device* d,UINT first,UINT n,const float* p,float* scratch){
    AcquireSRWLockExclusive(&phaseLock);
    if(phase.device!=d){
        ReleaseSRWLockExclusive(&phaseLock);
        return false;
    }
    const unsigned offset=4*(215u-first);
    memcpy(scratch,p,n*16);
    memcpy(phase.saved,p+offset,16);
    memcpy(scratch+offset,phase.value,16);
    ReleaseSRWLockExclusive(&phaseLock);
    return true;
}
// Travel is reduced in double precision before it reaches the GPU.
// The integer lattice repeats after 1024 cells, never at a frame boundary.
static void cycles(double seconds,float* out){
    constexpr double hz[]={.186,.312,0.};
    for(int i=0;i<3;++i){
        const double t=seconds*(hz[i]/1024.);
        out[i]=float(t-std::floor(t));
    }
    out[3]=1;
}
static void restore(Device* d){
    if(!d)return;
    Phase copy{};
    AcquireSRWLockExclusive(&phaseLock);
    if(phase.device==d){
        copy=phase;
        phase.device=nullptr;
    }
    ReleaseSRWLockExclusive(&phaseLock);
    if(!copy.device)return;
    float value[4]{};
    // Do not undo a newer game write or an applied state block.
    if(SUCCEEDED(d->GetPixelShaderConstantF(215,value,1)) &&
       !memcmp(value,copy.value,sizeof(value)))
        d->SetPixelShaderConstantF(215,copy.saved,1);
}
// V2 has no rain or wind worker. Drive just the sky shader, on its own
// monotonic clock. Never import fog, flash or wetness from another profile.
static void cloudOnly(Device* d,bool inCity,bool skyOnly=false){
    Phase next{};
    if(FAILED(d->GetPixelShaderConstantF(215,next.saved,1)))return;
    static const ULONGLONG origin=GetTickCount64();
    const float time=float(GetTickCount64()-origin)*.001f;
    next.value[0]=time*.74f;
    next.value[1]=time*.31f;
    next.value[2]=0;
    next.value[3]=inCity?(skyOnly?-2.f:-1.f):0.f;
    if(SUCCEEDED(d->SetPixelShaderConstantF(215,next.value,1))){
        next.device=d;
        AcquireSRWLockExclusive(&phaseLock);
        phase=next;
        ReleaseSRWLockExclusive(&phaseLock);
    }
}
static void update(Device* d,Shader* shader,unsigned swellPercent=100){
    const unsigned type=kind(shader);
    Phase next{};
    if(!type || FAILED(d->GetPixelShaderConstantF(215,next.saved,1)))return;
    if(type==3){
        // Dawn uses the shader's own c13 solar direction, including
        // split uploads. Distance is derived from the native depth map.
        next.value[0]=cityWind::active?float(cityWind::motion.driftX):0;
        next.value[1]=cityWind::active?float(cityWind::motion.driftY):0;
        next.value[2]=enabledSky?.29f*flash:0;
        next.value[3]=enabledSky?1.f+mist:0;
    }else if(type==2){
        next.value[0]=-.39f*wet;
        next.value[1]=1.35f*wet;
        next.value[2]=.8f*wet;
        next.value[3]=.18f*wet;
    }else{
        LARGE_INTEGER now{},rate{};
        if(!QueryPerformanceFrequency(&rate) || !QueryPerformanceCounter(&now))return;
        cycles(double(now.QuadPart)/double(rate.QuadPart),next.value);
        if(cityWind::active)cityWind::motion.waves(next.value);
        next.value[3]=float(swellPercent)*.01f;
    }
    if(SUCCEEDED(d->SetPixelShaderConstantF(215,next.value,1))){
        next.device=d;
        AcquireSRWLockExclusive(&phaseLock);
        phase=next;
        ReleaseSRWLockExclusive(&phaseLock);
    }
}
}
