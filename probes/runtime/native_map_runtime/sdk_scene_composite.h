#pragma once
// One game scene, one compute dispatch. Consume the actual geometry,
// animation, traffic and lighting at the final LDR blit, before HUD drawing.
// No copied game objects and no references survive the frame.
namespace composite {
using Device=IDirect3DDevice9;
using Surface=IDirect3DSurface9;
using Shader=IDirect3DPixelShader9;
using Microsoft::WRL::ComPtr;
struct Frame {
    Device* device=nullptr;
    Surface* depth=nullptr;
    Surface* sceneColor=nullptr;
    Surface* back=nullptr;
    uintptr_t inheritedZ=0;
    Shader* combine=nullptr;
    UINT width=0,height=0;
    LONG epoch=0;
    bool useDepth=false;
    bool mainDepth=false;
    bool simple=false;
    bool done=false;
};
static thread_local Frame frame;
static thread_local bool held=false,enabled=true;
static bool end(Device* d){
    const bool done=frame.device==d && frame.done;
    if(frame.depth)frame.depth->Release();
    if(frame.sceneColor)frame.sceneColor->Release();
    if(frame.back)frame.back->Release();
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
    if(!r || city_vk::admittedEpoch!=sdkCityRenderEpoch())return;
#ifndef OPENSCP_SCENE77
    if(!r->sceneStorage || authoredMapActive())return;
#endif
    frame.useDepth=r->sceneStorage;
#ifdef OPENSCP_SCENE107
    // The 106 reference on authored maps used the two-color-plane resolve.
    // Retain the allocation, but don't sample depth while comparing.
    if(authoredMapActive() && !city_vk::illuminate)frame.useDepth=false;
#endif
    if(FAILED(d->GetBackBuffer(0,0,D3DBACKBUFFER_TYPE_MONO,&frame.back)))return;
    frame.device=d;frame.width=r->width;frame.height=r->height;
    frame.epoch=city_vk::admittedEpoch;
}
static bool full(Device* d){
    D3DVIEWPORT9 v{};
    return SUCCEEDED(d->GetViewport(&v)) && !v.X && !v.Y &&
           v.Width==frame.width && v.Height==frame.height;
}
static bool usable(Device* d){
    return draw::scenePass(d) && draw::sdkCityFrameReady() && frame.epoch==sdkCityRenderEpoch() &&
           sdkCityActive() && full(d);
}
static bool combinePass(Device* d,Shader* shader,bool& simple){
    if(!shader || !variantIndex.mayCombine(shader))return false;
    AcquireSRWLockShared(&variantLock);
    bool match=false;
    for(unsigned link=variantIndex.first(shader);link;link=variantIndex.next[link-1]){
        const auto& v=variants[link-1];
        if(v.key==shader && (!v.device || v.device==d) &&
           (v.mode==VariantMode::SimpleQuad || v.mode==VariantMode::ClearBloom)){
            match=true;simple=v.mode==VariantMode::SimpleQuad;break;
        }
    }
    ReleaseSRWLockShared(&variantLock);
    return match;
}
// SCMain D828DE6D blits RT[9] via simpleQuad. In 40212005 the HUD
// continues on BackBuffer, but in 40212015 layer 4B07FF08 renders it
// into RT[9] and blits that texture again. Resolve the shared input once
// when both shader and texture have been bound, in either order.
// Only accept the full-sized single-mip LDR RT just left for BackBuffer.
static void sourceBound(Device* d,IDirect3DBaseTexture9* value){
    if(frame.device!=d || frame.done || !frame.sceneColor || (frame.combine && !frame.simple) ||
       !usable(d) || value->GetType()!=D3DRTYPE_TEXTURE)return;
    auto* texture=static_cast<IDirect3DTexture9*>(value);
    ComPtr<Surface> src;
    if(texture->GetLevelCount()!=1 || FAILED(texture->GetSurfaceLevel(0,&src)) ||
       src.Get()!=frame.sceneColor)return;
    // A simpleQuad may already be bound on the offscreen target. D3D9
    // preserves it across SetRenderTarget and the game can elide the
    // second SetPixelShader. Verify the actual pair, including the target.
    ComPtr<Shader> shader;
    ComPtr<Surface> target;
    if(FAILED(d->GetRenderTarget(0,&target)) || target.Get()!=frame.back ||
       FAILED(d->GetPixelShader(&shader)))return;
    if(frame.combine){
        if(shader.Get()!=frame.combine)return;
    }else{
        bool simple=false;
        if(!combinePass(d,shader.Get(),simple) || !simple)return;
    }
    frame.combine=nullptr;
#ifdef OPENSCP_SCENE111
    frame.done=city_vk::finish(d,true,comparisonAtResolve(),frame.depth,true,src.Get());
    // The HUD may blit this source again after overwriting BackBuffer.
    // Draw only after the 9On12 resource has been returned to the game.
    if(frame.done)facadeCompare::showComparison(d,facadeCompare::feedback,src.Get());
#else
    frame.done=city_vk::finish(d,true,cityChord(VK_F8),frame.depth,true,src.Get());
#endif
}
static void shaderBound(Device* d,Shader* shader,HRESULT hr){
    if(frame.device!=d || !shader || frame.combine!=shader)return;
    if(FAILED(hr)){frame.combine=nullptr;return;}
    if(frame.simple && frame.sceneColor){
        ComPtr<IDirect3DBaseTexture9> src;
        if(SUCCEEDED(d->GetTexture(0,&src)) && src)sourceBound(d,src.Get());
    }
}
static void rememberDepth(Device* d,bool allowReadOnlyZ=false){
    // Full resolution alone does not distinguish RT[12] from the default
    // depth, selectionDepth or dataVisDepth. Prefer the depth paired with
    // RT[8] HDRColor even when the transparent tail leaves writes disabled.
    if(!frame.useDepth || frame.mainDepth || !full(d))return;
    DWORD test=0,write=0;
    if(FAILED(d->GetRenderState(D3DRS_ZENABLE,&test)) || test==D3DZB_FALSE ||
       FAILED(d->GetRenderState(D3DRS_ZWRITEENABLE,&write)))return;
    if(!write && !allowReadOnlyZ)return;
    ComPtr<Surface> color;
    D3DSURFACE_DESC rt{};
    if(FAILED(d->GetRenderTarget(0,&color)) || FAILED(color->GetDesc(&rt)) ||
       rt.Width!=frame.width || rt.Height!=frame.height || rt.MultiSampleType!=D3DMULTISAMPLE_NONE)return;
    const bool hdr=rt.Format==D3DFMT_A16B16G16R16F;
    if(!hdr && frame.depth)return;
    ComPtr<Surface> z;
    D3DSURFACE_DESC desc{};
    if(SUCCEEDED(d->GetDepthStencilSurface(&z)) && SUCCEEDED(z->GetDesc(&desc)) &&
       desc.Width==frame.width && desc.Height==frame.height &&
       desc.MultiSampleType==D3DMULTISAMPLE_NONE &&
       (desc.Format==D3DFMT_D24S8 || desc.Format==D3DFMT_D24X8 || desc.Format==D3DFMT_D32F_LOCKABLE)){
        if(frame.depth)frame.depth->Release();
        frame.depth=z.Detach();
        frame.mainDepth=hdr;
    }
}
static void leavingDepth(Device* d,Surface* next){
    if(frame.device!=d || frame.done)return;
    if(frame.useDepth && !frame.mainDepth){
        ComPtr<Surface> cur;
        // SetRenderTarget followed by SetDepthStencilSurface briefly pairs
        // a new camera's color with the old camera's depth.
        if(SUCCEEDED(d->GetDepthStencilSurface(&cur)) && cur && cur.Get()!=next &&
           reinterpret_cast<uintptr_t>(cur.Get())!=frame.inheritedZ)
            rememberDepth(d,true);
        frame.inheritedZ=0;
    }
}
static void leavingTarget(Device* d,Surface* next){
    if(frame.device!=d || frame.done)return;
    const bool toBack=next && frame.back==next;
    ComPtr<Surface> old;
    // A redundant BackBuffer bind does not replace the last LDR source.
    if(toBack && SUCCEEDED(d->GetRenderTarget(0,&old)) && old.Get()==next)return;
    if(frame.sceneColor){frame.sceneColor->Release();frame.sceneColor=nullptr;}
    if(frame.useDepth && !frame.mainDepth){
        ComPtr<Surface> cur;
        d->GetDepthStencilSurface(&cur);
        frame.inheritedZ=reinterpret_cast<uintptr_t>(cur.Get());
    }
    if(toBack && full(d)){
        D3DSURFACE_DESC desc{};
        if(old && SUCCEEDED(old->GetDesc(&desc)) && desc.Format==D3DFMT_A8R8G8B8 &&
           desc.Width==frame.width && desc.Height==frame.height &&
           desc.MultiSampleType==D3DMULTISAMPLE_NONE && (desc.Usage&D3DUSAGE_RENDERTARGET))
            frame.sceneColor=old.Detach();
    }
    if(frame.combine){
        if(!toBack)frame.combine=nullptr;
    }else rememberDepth(d,true);
}
static void beforeShader(Device* d,Shader* shader){
    if(frame.device!=d || frame.done)return;
    if(!draw::scenePass(d)){frame.combine=nullptr;return;}
    if(frame.combine){
        if(frame.combine==shader)return;
        frame.combine=nullptr;
        if(!usable(d))return;
        ComPtr<Surface> target;
        if(FAILED(d->GetRenderTarget(0,&target)) || frame.back!=target.Get())return;
        // Only suppress the EndScene fallback when the pre-UI resolve actually succeeded.
#ifdef OPENSCP_SCENE111
        frame.done=city_vk::finish(d,true,comparisonAtResolve(),frame.depth,true);
        if(frame.done)facadeCompare::showComparison(d,facadeCompare::feedback,frame.back);
#else
        frame.done=city_vk::finish(d,true,cityChord(VK_F8),frame.depth,true);
#endif
        return;
    }
    // Look up the original key even when compilation of its twin was deferred.
    // Retail applyBloom targets offscreen HDRColor across all 4 quality tiers;
    // retail simpleQuad blits LDRColor -> BackBuffer directly before HUD UI.
    bool simple=false;
    if(combinePass(d,shader,simple) && full(d)){
        ComPtr<Surface> target;
        if(SUCCEEDED(d->GetRenderTarget(0,&target)) && frame.back==target.Get()){
            rememberDepth(d,false);
            frame.combine=shader;
            frame.simple=simple;
        }
    }
}
}
