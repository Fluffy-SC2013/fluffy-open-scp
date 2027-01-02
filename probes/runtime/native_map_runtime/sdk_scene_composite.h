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
// Device-scoped frame state so BeginScene (main thread) and RenderCmdQueue
// playback + EndScene (render worker thread) share the exact same frame.
// Never hold lock across city_vk::finish, variantLock, or COM Release().
static SRWLOCK lock=SRWLOCK_INIT;
static Frame frame;
static bool held=false,enabled=true;
static bool end(Device* d){
    Surface *depth=nullptr,*sceneColor=nullptr,*back=nullptr;
    bool done=false;
    AcquireSRWLockExclusive(&lock);
    if(frame.device==d || !d){
        done=frame.device==d && frame.done;
        depth=frame.depth;
        sceneColor=frame.sceneColor;
        back=frame.back;
        frame={};
    }
    ReleaseSRWLockExclusive(&lock);
    if(depth)depth->Release();
    if(sceneColor)sceneColor->Release();
    if(back)back->Release();
    return done;
}
static void begin(Device* d,bool ready,bool down){
    end(d);
    bool active=false;
    AcquireSRWLockExclusive(&lock);
    if(ready && down && !held)enabled=!enabled;
    held=down;
    active=ready && enabled;
    ReleaseSRWLockExclusive(&lock);
    if(!active)return;
    // Launch and retire workers only at the normal EndScene boundary.
    UINT width=0,height=0;
    LONG epoch=0;
    bool useDepth=false;
    {
        city_vk::Guard guard;
        auto r=city_vk::active;
        if(!r || city_vk::admittedEpoch!=sdkCityRenderEpoch())return;
#ifndef OPENSCP_SCENE77
        if(!r->sceneStorage || authoredMapActive())return;
#endif
        useDepth=r->sceneStorage;
#ifdef OPENSCP_SCENE107
        // The 106 reference on authored maps used the two-color-plane resolve.
        // Retain the allocation, but don't sample depth while comparing.
        if(authoredMapActive() && !city_vk::illuminate)useDepth=false;
#endif
        width=r->width;
        height=r->height;
        epoch=city_vk::admittedEpoch;
    }
    ComPtr<Surface> back;
    if(FAILED(d->GetBackBuffer(0,0,D3DBACKBUFFER_TYPE_MONO,&back)))return;
    Surface *oldDepth=nullptr,*oldScene=nullptr,*oldBack=nullptr;
    AcquireSRWLockExclusive(&lock);
    oldDepth=frame.depth;
    oldScene=frame.sceneColor;
    oldBack=frame.back;
    frame={};
    frame.device=d;
    frame.back=back.Detach();
    frame.width=width;
    frame.height=height;
    frame.epoch=epoch;
    frame.useDepth=useDepth;
    ReleaseSRWLockExclusive(&lock);
    if(oldDepth)oldDepth->Release();
    if(oldScene)oldScene->Release();
    if(oldBack)oldBack->Release();
}
static bool full(Device* d,UINT width,UINT height){
    D3DVIEWPORT9 v{};
    return SUCCEEDED(d->GetViewport(&v)) && !v.X && !v.Y &&
           v.Width==width && v.Height==height;
}
static bool usable(Device* d,LONG epoch,UINT width,UINT height){
    return draw::scenePass(d) && draw::sdkCityFrameReady() && epoch==sdkCityRenderEpoch() &&
           sdkCityActive() && full(d,width,height);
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
    if(!value || value->GetType()!=D3DRTYPE_TEXTURE)return;
    ComPtr<Surface> sceneColor,back,depth;
    Shader* combine=nullptr;
    UINT width=0,height=0;
    LONG epoch=0;
    bool ok=false;
    AcquireSRWLockShared(&lock);
    if(frame.device==d && !frame.done && frame.sceneColor && (!frame.combine || frame.simple)){
        sceneColor=frame.sceneColor;
        back=frame.back;
        depth=frame.depth;
        combine=frame.combine;
        width=frame.width;
        height=frame.height;
        epoch=frame.epoch;
        ok=true;
    }
    ReleaseSRWLockShared(&lock);
    if(!ok || !usable(d,epoch,width,height))return;
    auto* texture=static_cast<IDirect3DTexture9*>(value);
    ComPtr<Surface> src;
    if(texture->GetLevelCount()!=1 || FAILED(texture->GetSurfaceLevel(0,&src)) ||
       src.Get()!=sceneColor.Get())return;
    // A simpleQuad may already be bound on the offscreen target. D3D9
    // preserves it across SetRenderTarget and the game can elide the
    // second SetPixelShader. Verify the actual pair, including the target.
    ComPtr<Shader> shader;
    ComPtr<Surface> target;
    if(FAILED(d->GetRenderTarget(0,&target)) || target.Get()!=back.Get() ||
       FAILED(d->GetPixelShader(&shader)))return;
    if(combine){
        if(shader.Get()!=combine)return;
    }else{
        bool simple=false;
        if(!combinePass(d,shader.Get(),simple) || !simple)return;
    }
    AcquireSRWLockExclusive(&lock);
    if(frame.device!=d || frame.done){
        ReleaseSRWLockExclusive(&lock);
        return;
    }
    frame.combine=nullptr;
    ReleaseSRWLockExclusive(&lock);
#ifdef OPENSCP_SCENE111
    const bool done=city_vk::finish(d,true,comparisonAtResolve(),depth.Get(),true,src.Get());
    // The HUD may blit this source again after overwriting BackBuffer.
    // Draw only after the 9On12 resource has been returned to the game.
    if(done)facadeCompare::showComparison(d,facadeCompare::feedback,src.Get());
#else
    const bool done=city_vk::finish(d,true,cityChord(VK_F8),depth.Get(),true,src.Get());
#endif
    AcquireSRWLockExclusive(&lock);
    if(frame.device==d)frame.done=done;
    ReleaseSRWLockExclusive(&lock);
}
static void shaderBound(Device* d,Shader* shader,HRESULT hr){
    if(!shader)return;
    bool trigger=false;
    AcquireSRWLockExclusive(&lock);
    if(frame.device==d && frame.combine==shader){
        if(FAILED(hr))frame.combine=nullptr;
        else trigger=frame.simple && frame.sceneColor!=nullptr;
    }
    ReleaseSRWLockExclusive(&lock);
    if(trigger){
        ComPtr<IDirect3DBaseTexture9> src;
        if(SUCCEEDED(d->GetTexture(0,&src)) && src)sourceBound(d,src.Get());
    }
}
static void rememberDepth(Device* d,bool allowReadOnlyZ=false){
    // Full resolution alone does not distinguish RT[12] from the default
    // depth, selectionDepth or dataVisDepth. Prefer the depth paired with
    // RT[8] HDRColor even when the transparent tail leaves writes disabled.
    UINT width=0,height=0;
    bool hasDepth=false;
    AcquireSRWLockShared(&lock);
    const bool want=frame.device==d && frame.useDepth && !frame.mainDepth;
    if(want){width=frame.width;height=frame.height;hasDepth=frame.depth!=nullptr;}
    ReleaseSRWLockShared(&lock);
    if(!want || !full(d,width,height))return;
    DWORD test=0,write=0;
    if(FAILED(d->GetRenderState(D3DRS_ZENABLE,&test)) || test==D3DZB_FALSE ||
       FAILED(d->GetRenderState(D3DRS_ZWRITEENABLE,&write)))return;
    if(!write && !allowReadOnlyZ)return;
    ComPtr<Surface> color;
    D3DSURFACE_DESC rt{};
    if(FAILED(d->GetRenderTarget(0,&color)) || FAILED(color->GetDesc(&rt)) ||
       rt.Width!=width || rt.Height!=height || rt.MultiSampleType!=D3DMULTISAMPLE_NONE)return;
    const bool hdr=rt.Format==D3DFMT_A16B16G16R16F;
    if(!hdr && hasDepth)return;
    ComPtr<Surface> z;
    D3DSURFACE_DESC desc{};
    if(SUCCEEDED(d->GetDepthStencilSurface(&z)) && SUCCEEDED(z->GetDesc(&desc)) &&
       desc.Width==width && desc.Height==height &&
       desc.MultiSampleType==D3DMULTISAMPLE_NONE &&
       (desc.Format==D3DFMT_D24S8 || desc.Format==D3DFMT_D24X8 || desc.Format==D3DFMT_D32F_LOCKABLE)){
        Surface* old=nullptr;
        AcquireSRWLockExclusive(&lock);
        if(frame.device==d && frame.useDepth && !frame.mainDepth && (hdr || !frame.depth)){
            old=frame.depth;
            frame.depth=z.Detach();
            frame.mainDepth=hdr;
        }
        ReleaseSRWLockExclusive(&lock);
        if(old)old->Release();
    }
}
static void leavingDepth(Device* d,Surface* next){
    bool check=false;
    uintptr_t inherited=0;
    AcquireSRWLockShared(&lock);
    if(frame.device==d && !frame.done && frame.useDepth && !frame.mainDepth){
        check=true;
        inherited=frame.inheritedZ;
    }
    ReleaseSRWLockShared(&lock);
    if(!check)return;
    ComPtr<Surface> cur;
    // SetRenderTarget followed by SetDepthStencilSurface briefly pairs
    // a new camera's color with the old camera's depth.
    if(SUCCEEDED(d->GetDepthStencilSurface(&cur)) && cur && cur.Get()!=next &&
       reinterpret_cast<uintptr_t>(cur.Get())!=inherited)
        rememberDepth(d,true);
    AcquireSRWLockExclusive(&lock);
    if(frame.device==d)frame.inheritedZ=0;
    ReleaseSRWLockExclusive(&lock);
}
static void leavingTarget(Device* d,Surface* next){
    ComPtr<Surface> back;
    UINT width=0,height=0;
    bool useDepth=false,mainDepth=false,hasCombine=false;
    AcquireSRWLockShared(&lock);
    const bool active=frame.device==d && !frame.done;
    if(active){
        back=frame.back;
        width=frame.width;
        height=frame.height;
        useDepth=frame.useDepth;
        mainDepth=frame.mainDepth;
        hasCombine=frame.combine!=nullptr;
    }
    ReleaseSRWLockShared(&lock);
    if(!active)return;
    const bool toBack=next && back.Get()==next;
    ComPtr<Surface> old;
    // A redundant BackBuffer bind does not replace the last LDR source.
    if(toBack && SUCCEEDED(d->GetRenderTarget(0,&old)) && old.Get()==next)return;
    uintptr_t inherited=0;
    if(useDepth && !mainDepth){
        ComPtr<Surface> cur;
        d->GetDepthStencilSurface(&cur);
        inherited=reinterpret_cast<uintptr_t>(cur.Get());
    }
    ComPtr<Surface> nextSceneColor;
    if(toBack && full(d,width,height)){
        D3DSURFACE_DESC desc{};
        if(old && SUCCEEDED(old->GetDesc(&desc)) && desc.Format==D3DFMT_A8R8G8B8 &&
           desc.Width==width && desc.Height==height &&
           desc.MultiSampleType==D3DMULTISAMPLE_NONE && (desc.Usage&D3DUSAGE_RENDERTARGET))
            nextSceneColor=old;
    }
    Surface* dropScene=nullptr;
    AcquireSRWLockExclusive(&lock);
    if(frame.device==d && !frame.done){
        dropScene=frame.sceneColor;
        frame.sceneColor=nextSceneColor.Detach();
        if(frame.useDepth && !frame.mainDepth)frame.inheritedZ=inherited;
        if(frame.combine && !toBack)frame.combine=nullptr;
        hasCombine=frame.combine!=nullptr;
    }
    ReleaseSRWLockExclusive(&lock);
    if(dropScene)dropScene->Release();
    if(!hasCombine)rememberDepth(d,true);
}
static void beforeShader(Device* d,Shader* shader){
    ComPtr<Surface> back,depth;
    Shader* combine=nullptr;
    UINT width=0,height=0;
    LONG epoch=0;
    AcquireSRWLockShared(&lock);
    const bool active=frame.device==d && !frame.done;
    if(active){
        back=frame.back;
        depth=frame.depth;
        combine=frame.combine;
        width=frame.width;
        height=frame.height;
        epoch=frame.epoch;
    }
    ReleaseSRWLockShared(&lock);
    if(!active)return;
    if(!draw::scenePass(d)){
        AcquireSRWLockExclusive(&lock);
        if(frame.device==d)frame.combine=nullptr;
        ReleaseSRWLockExclusive(&lock);
        return;
    }
    if(combine){
        if(combine==shader)return;
        AcquireSRWLockExclusive(&lock);
        if(frame.device==d)frame.combine=nullptr;
        ReleaseSRWLockExclusive(&lock);
        if(!usable(d,epoch,width,height))return;
        ComPtr<Surface> target;
        if(FAILED(d->GetRenderTarget(0,&target)) || back.Get()!=target.Get())return;
        // Only suppress the EndScene fallback when the pre-UI resolve actually succeeded.
#ifdef OPENSCP_SCENE111
        const bool done=city_vk::finish(d,true,comparisonAtResolve(),depth.Get(),true);
        if(done)facadeCompare::showComparison(d,facadeCompare::feedback,back.Get());
#else
        const bool done=city_vk::finish(d,true,cityChord(VK_F8),depth.Get(),true);
#endif
        AcquireSRWLockExclusive(&lock);
        if(frame.device==d)frame.done=done;
        ReleaseSRWLockExclusive(&lock);
        return;
    }
    // Look up the original key even when compilation of its twin was deferred.
    // Retail applyBloom targets offscreen HDRColor across all 4 quality tiers;
    // retail simpleQuad blits LDRColor -> BackBuffer directly before HUD UI.
    bool simple=false;
    if(combinePass(d,shader,simple) && full(d,width,height)){
        ComPtr<Surface> target;
        if(SUCCEEDED(d->GetRenderTarget(0,&target)) && back.Get()==target.Get()){
            rememberDepth(d,false);
            AcquireSRWLockExclusive(&lock);
            if(frame.device==d && !frame.done){
                frame.combine=shader;
                frame.simple=simple;
            }
            ReleaseSRWLockExclusive(&lock);
        }
    }
}
}
