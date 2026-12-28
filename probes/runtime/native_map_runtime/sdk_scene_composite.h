#pragma once
// One game scene, one compute dispatch. Consume the actual geometry,
// animation, traffic and lighting after the final scene blit to BackBuffer
// (simpleQuad) or ClearBloom on BackBuffer, before the next UI shader.
// No copied game objects and no references survive the frame.
namespace composite {
using Device=IDirect3DDevice9;
using Surface=IDirect3DSurface9;
using Shader=IDirect3DPixelShader9;
using Microsoft::WRL::ComPtr;
struct Frame {
    Device* device=nullptr;
    Surface* depth=nullptr;
    Shader* combine=nullptr;
    UINT width=0,height=0;
    LONG epoch=0;
    bool depthOpaque=false;
    bool done=false;
};
static thread_local Frame frame;
static thread_local bool held=false,enabled=true;
static bool end(Device* d){
    const bool done=frame.device==d && frame.done;
    if(frame.depth)frame.depth->Release();
    frame={};
    return done;
}
static void begin(Device* d,bool ready,bool down){
    end(d);
    if(ready && down && !held)enabled=!enabled;
    held=down;
    if(!ready || !enabled)return;
    // Launch and retire workers only at the normal EndScene boundary.
    city_vk::Guard guard;
    auto r=city_vk::active;
    if(!r || !r->sceneStorage || city_vk::admittedEpoch!=sdkCityRenderEpoch())return;
    frame.device=d;frame.width=r->width;frame.height=r->height;
    frame.epoch=city_vk::admittedEpoch;
}
static bool full(Device* d){
    D3DVIEWPORT9 v{};
    return SUCCEEDED(d->GetViewport(&v)) && !v.X && !v.Y &&
           v.Width==frame.width && v.Height==frame.height;
}
static void rememberDepth(Device* d,bool allowReadOnlyZ=false){
    // Keep the first full-res opaque scene depth buffer (RT[12] depthSurface)
    // and never let later selectionDepth/dataVisDepth passes overwrite it.
    if((frame.depth && frame.depthOpaque) || !full(d))return;
    DWORD test=0,write=0;
    if(FAILED(d->GetRenderState(D3DRS_ZENABLE,&test)) || test==D3DZB_FALSE ||
       FAILED(d->GetRenderState(D3DRS_ZWRITEENABLE,&write)))return;
    if(!write && (!allowReadOnlyZ || frame.depth))return;
    ComPtr<Surface> color;
    D3DSURFACE_DESC rt{};
    if(FAILED(d->GetRenderTarget(0,&color)) || FAILED(color->GetDesc(&rt)) ||
       rt.Width!=frame.width || rt.Height!=frame.height || rt.MultiSampleType!=D3DMULTISAMPLE_NONE)return;
    ComPtr<Surface> z;
    D3DSURFACE_DESC desc{};
    if(SUCCEEDED(d->GetDepthStencilSurface(&z)) && SUCCEEDED(z->GetDesc(&desc)) &&
       desc.Width==frame.width && desc.Height==frame.height &&
       desc.MultiSampleType==D3DMULTISAMPLE_NONE &&
       (desc.Format==D3DFMT_D24S8 || desc.Format==D3DFMT_D24X8 || desc.Format==D3DFMT_D32F_LOCKABLE)){
        if(frame.depth)frame.depth->Release();
        frame.depth=z.Detach();
        frame.depthOpaque=write!=FALSE;
    }
}
static void leavingDepth(Device* d,Surface* next){
    if(frame.device!=d || frame.done)return;
    if(!frame.depth || !frame.depthOpaque){
        ComPtr<Surface> cur;
        if(SUCCEEDED(d->GetDepthStencilSurface(&cur)) && cur && cur.Get()!=next)
            rememberDepth(d,true);
    }
}
static void leavingTarget(Device* d,Surface* next){
    if(frame.device!=d || frame.done)return;
    if(frame.combine){
        ComPtr<Surface> back;
        if(FAILED(d->GetBackBuffer(0,0,D3DBACKBUFFER_TYPE_MONO,&back)) || back.Get()!=next)
            frame.combine=nullptr;
    }else rememberDepth(d,true);
}
static void beforeShader(Device* d,Shader* shader){
    if(frame.device!=d || frame.done)return;
    if(!draw::scenePass(d)){frame.combine=nullptr;return;}
    if(frame.combine){
        if(frame.combine==shader)return;
        frame.combine=nullptr;
        if(!draw::sdkCityFrameReady() || frame.epoch!=sdkCityRenderEpoch() || !sdkCityActive() ||
           authoredMapActive() || !full(d))return;
        ComPtr<Surface> target,back;
        if(FAILED(d->GetRenderTarget(0,&target)) ||
           FAILED(d->GetBackBuffer(0,0,D3DBACKBUFFER_TYPE_MONO,&back)) || back.Get()!=target.Get())return;
        // Only suppress the EndScene fallback when the pre-UI resolve actually succeeded.
        frame.done=city_vk::finish(d,true,cityChord(VK_F8),frame.depth,true);
        return;
    }
    if(!shader)return;
    // Look up the original key even when compilation of its twin was deferred.
    // Retail applyBloom targets offscreen HDRColor across all 4 quality tiers;
    // retail simpleQuad blits LDRColor -> BackBuffer directly before HUD UI.
    AcquireSRWLockShared(&variantLock);
    bool match=false;
    for(unsigned link=variantIndex.first(shader);link;link=variantIndex.next[link-1]){
        const auto& v=variants[link-1];
        if(v.key==shader && (!v.device || v.device==d) &&
           (v.mode==VariantMode::SimpleQuad || v.mode==VariantMode::ClearBloom)){
            match=true;break;
        }
    }
    ReleaseSRWLockShared(&variantLock);
    if(match && full(d)){
        ComPtr<Surface> target,back;
        if(SUCCEEDED(d->GetRenderTarget(0,&target)) &&
           SUCCEEDED(d->GetBackBuffer(0,0,D3DBACKBUFFER_TYPE_MONO,&back)) && back.Get()==target.Get()){
            rememberDepth(d,false);
            frame.combine=shader;
        }
    }
}
}
