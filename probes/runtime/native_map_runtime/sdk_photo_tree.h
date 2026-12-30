#pragma once
// Included inside contour::draw. One-time program creation, no per-draw
// work, retained shader pointers or changes to device depth state.
extern "C" bool sdk_tree_depth(DWORD*,unsigned);
using CreateTreeVS=HRESULT(WINAPI*)(Device*,const DWORD*,IDirect3DVertexShader9**);
static SlotTable<CreateTreeVS> vertexPrograms;
#ifdef OPENSCP_SKYLINE_UNIFIED
#include "sdk_batch_animation.h"
#endif

static bool treeProgram(const DWORD* code,DWORD (&copy)[441]){
    __try{
        if(!code || (uintptr_t(code)&3) || *code!=0xfffe0300)return false;
        const DWORD* body=code+1;
        while((*body&65535)==65534){
            body+=1+((*body>>16)&32767);
            if(body-code>65536)return false;
        }
        unsigned n=0;
        while(n<440 && body[n]!=65535)n+=1+((body[n]>>24)&15);
        if(n>=440)return false;
        copy[0]=*code;
        memcpy(copy+1,body,(n+1)*sizeof(DWORD));
        return sdk_tree_depth(copy+1,n+1);
    }__except(EXCEPTION_EXECUTE_HANDLER){return false;}
}
static HRESULT WINAPI createVertexProgram(Device* d,const DWORD* code,IDirect3DVertexShader9** out){
    auto original=vertexPrograms.get(d);
#ifdef OPENSCP_SKYLINE_UNIFIED
    DWORD animation[batchAnimation::capacity];
    if(out && batchAnimation::rewrite(code,animation)){
        Microsoft::WRL::ComPtr<IDirect3DDevice9On12> provider;
        if(SUCCEEDED(d->QueryInterface(IID_PPV_ARGS(&provider)))){
            Microsoft::WRL::ComPtr<IDirect3DVertexShader9> vs;
            if(SUCCEEDED(original(d,animation,&vs)) && vs){
                *out=vs.Detach();
                return D3D_OK;
            }
        }
    }
#endif
#ifdef OPENSCP_OCEAN_PHASE
    DWORD forestCode[464];
    if(out && weatherMaterial::tryForest(code,forestCode)){
        Microsoft::WRL::ComPtr<IDirect3DVertexShader9> vs;
        if(SUCCEEDED(original(d,forestCode,&vs)) && vs){
            *out=vs.Detach();
            return D3D_OK;
        }
    }
#endif
    DWORD corrected[441];
    if(out && treeProgram(code,corrected)){
        IDirect3DVertexShader9* vs=nullptr;
        HRESULT hr=original(d,corrected,&vs);
        if(SUCCEEDED(hr) && vs){
            *out=vs;
            return hr;
        }
    }
    return original(d,code,out);
}
