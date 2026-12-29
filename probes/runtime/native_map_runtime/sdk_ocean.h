#pragma once
// Included inside contour. Only exact, successfully compiled water programs
// use the phase register. Keep no COM reference across a release or Reset.
namespace ocean {
using Shader=IDirect3DPixelShader9;
using Device=IDirect3DDevice9;
extern "C" unsigned sdk_ocean_variant(const DWORD*,unsigned,DWORD*,unsigned,bool);
static std::atomic<Shader*> programs[32]{};
static bool track(Shader* shader){
    for(auto& slot:programs){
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
static bool matches(Shader* shader){
    if(shader)for(auto& slot:programs)if(slot.load(std::memory_order_relaxed)==shader)return true;
    return false;
}
struct Phase {
    Device* device;
    float saved[4],value[4];
};
static thread_local Phase phase;
// Deep-water dispersion f=sqrt(g*|k|/(2*pi)), k in cycles per metre.
// Reduce time in double precision before passing cycles to the shader.
static void cycles(double seconds,float* out){
    constexpr double hz[]={0.19083,0.28032,0.41637};
    for(int i=0;i<3;++i){
        const double t=seconds*hz[i];
        out[i]=float(t-double(UINT64(t)));
    }
    out[3]=0;
}
static void restore(Device* d){
    if(phase.device!=d)return;
    float value[4]{};
    phase.device=nullptr;
    // Do not undo a newer game write or an applied state block.
    if(SUCCEEDED(d->GetPixelShaderConstantF(215,value,1)) &&
       !memcmp(value,phase.value,sizeof(value)))
        d->SetPixelShaderConstantF(215,phase.saved,1);
}
static void update(Device* d,Shader* shader){
    if(!matches(shader))return;
    LARGE_INTEGER now{},rate{};
    if(!QueryPerformanceFrequency(&rate) || !QueryPerformanceCounter(&now) ||
       FAILED(d->GetPixelShaderConstantF(215,phase.saved,1)))return;
    cycles(double(now.QuadPart)/double(rate.QuadPart),phase.value);
    if(SUCCEEDED(d->SetPixelShaderConstantF(215,phase.value,1)))phase.device=d;
}
}
