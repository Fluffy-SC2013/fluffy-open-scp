#pragma once
// Retail 0x69ebfe4d. FlushScreenshots normally allocates 4*w*h bytes on
// the shared EA heap, then Raster::Extract allocates a second SYSTEMMEM
// surface and copies pitch*h into that vector. Keep the engine's request
// accounting, playback barrier, filename (including named captures), PNG
// encoder and UI notification. Only the screenshot owns the readback.
#include <d3d9.h>
#include <wrl/client.h>
#ifdef OPENSCP_CAPTURE86
#include "sdk_capture_wire.h"
namespace frame_export {
static void videoEvents();
static bool takeNotice(void*);
}
#endif

namespace screenshot {
using Microsoft::WRL::ComPtr;
using Surface=IDirect3DSurface9;
using Device=IDirect3DDevice9;
using Write=bool (__cdecl *)(const void*,unsigned,unsigned,Byte*,unsigned,unsigned);
using Flush=bool (__thiscall *)(Byte*,void*);
struct Vector {Byte *begin,*end,*capacity;};
static_assert(sizeof(Vector)==12);
struct Frame {
    ComPtr<Surface> source;
    unsigned bytes=0;
    bool saved=false;
#ifdef OPENSCP_CAPTURE86
    bool external=false;
#endif
};
static thread_local Frame* current;
static Flush original;
static Write png;
#ifdef OPENSCP_CAPTURE86
static void (__thiscall *requestScene)(Byte*);
// Only the UI tick owns this ticket. Never dereference the saved address.
// The game can issue its own named requests on the same frame capture object.
struct SceneTicket {
    Byte* owner=nullptr;
    unsigned number=0;
    bool takeReady(Byte* c){
        if(!owner)return false;
        if(owner!=c || !c || word(c+0x14)<number || word(c)!=word(c+4)){
            *this={};
            return false;
        }
        if(word(c+0x1c)<number)return false;
        *this={};
        return true;
    }
    void schedule(Byte* c){
        if(!requestScene || owner || !c || !frame_export::wantsScene() ||
           !ReadAcquire(&frame_export::available) || !frame_export::submitScene.load() ||
           !ReadAcquire(&frame_export::needGameScene))return;
        // 0x391d40 resets the counters immediately after this flush if all
        // requests were retired. Do not jump ahead of work owned by the game.
        const auto n=word(c+0x14);
        if(word(c)!=word(c+4) || word(c+0x10) || n!=word(c+0x1c) || n!=word(c+0x20))return;
        InterlockedExchange(&frame_export::needGameScene,0);
        requestScene(c);
        owner=c;
        number=n+1;
    }
};
static SceneTicket ticket;
#endif

// The native vector is always empty, including on exception cleanup. No
// borrowed driver pointer can reach operator delete at RVA 0x39272d.
static Vector* __fastcall empty(Vector* v,void*,unsigned bytes,const void*){
    *v={};
    if(current)current->bytes=bytes;
    return v;
}

// Acquire the same surface as Raster::Extract, after FinishPlayback.
// The device and dimensions come from the referenced surface, never
// from the primary swapchain (a named capture can be a different size).
static BOOL __fastcall take(Byte* raster,void*,Byte* pixels,unsigned bytes,Surface* mip){
    auto f=current;
    if(!f || !raster || pixels || !bytes || f->bytes!=bytes || mip || f->source)return FALSE;
    const unsigned flags=word(raster+4);
    auto resource=*reinterpret_cast<IUnknown**>(raster+8);
    if(!(flags&1) || !resource)return FALSE;
    if(flags&0x1000){
        auto face=D3DCUBEMAP_FACES(raster[0x12]);
        if(face>D3DCUBEMAP_FACE_NEGATIVE_Z)return FALSE;
        return SUCCEEDED(static_cast<IDirect3DCubeTexture9*>(resource)->GetCubeMapSurface(face,0,&f->source));
    }
    if(flags&8)return SUCCEEDED(static_cast<IDirect3DTexture9*>(resource)->GetSurfaceLevel(0,&f->source));
    f->source=static_cast<Surface*>(resource);
    return TRUE;
}

static bool validSize(unsigned width,unsigned height,unsigned bytes){
    return width && height && width<=16384 && height<=16384 && 4ull*width*height==bytes;
}
static bool packRows(D3DLOCKED_RECT r,unsigned width,unsigned height){
    if(!r.pBits || !width || !height || r.Pitch<=0 || UINT(r.Pitch)<4ull*width ||
       UINT64(r.Pitch)*height>UINT_MAX)return false;
    auto p=static_cast<Byte*>(r.pBits);
    const UINT row=4*width;
    // Only our disposable, writable staging surface is modified. Strip
    // padding in place even when source and destination rows overlap.
    if(UINT(r.Pitch)!=row)for(UINT i=1;i<height;++i)
        memmove(p+row*i,p+UINT(r.Pitch)*i,row);
    return true;
}

static bool encode(Surface* source,const void* path,unsigned w,unsigned h,Write writer){
    D3DSURFACE_DESC desc{};
    ComPtr<Device> dev;
    if(!source || !path || !writer || FAILED(source->GetDesc(&desc)) ||
       desc.Width!=w || desc.Height!=h || desc.Pool!=D3DPOOL_DEFAULT ||
       !(desc.Usage&D3DUSAGE_RENDERTARGET) ||
       (desc.Format!=D3DFMT_A8R8G8B8 && desc.Format!=D3DFMT_X8R8G8B8) ||
       FAILED(source->GetDevice(&dev)))return false;
    ComPtr<Surface> resolved,staging;
    if(desc.MultiSampleType!=D3DMULTISAMPLE_NONE){
        if(FAILED(dev->CreateRenderTarget(w,h,desc.Format,D3DMULTISAMPLE_NONE,0,FALSE,&resolved,nullptr)) ||
           FAILED(dev->StretchRect(source,nullptr,resolved.Get(),nullptr,D3DTEXF_NONE)))return false;
        source=resolved.Get();
    }
    if(FAILED(dev->CreateOffscreenPlainSurface(w,h,desc.Format,D3DPOOL_SYSTEMMEM,&staging,nullptr)) ||
       FAILED(dev->GetRenderTargetData(source,staging.Get())))return false;
    resolved.Reset();
    D3DLOCKED_RECT r{};
    if(FAILED(staging->LockRect(&r,nullptr,0)))return false;
    struct Unlock { Surface* s; ~Unlock(){s->UnlockRect();} } release{staging.Get()};
    return packRows(r,w,h) && writer(path,w,h,static_cast<Byte*>(r.pBits),32,0);
}
static bool __cdecl save(const void* path,unsigned w,unsigned h,Byte* pixels,unsigned depth,unsigned alpha){
    auto f=current;
    if(!f || pixels || depth!=32 || alpha || !validSize(w,h,f->bytes))return false;
#ifdef OPENSCP_CAPTURE86
    if(f->external){
        if(auto send=frame_export::submitScene.load())send(f->source.Get());
        return false; // Only the x64 PNG writer can confirm a saved picture.
    }
#endif
    f->saved=encode(f->source.Get(),path,w,h,png);
    return f->saved;
}
static bool __fastcall flush(Byte* capture,void*,void* filename){
    // The original still increments mNumScreenshotsFlushed on failure,
    // so Update can retire the request and will not retry every frame.
    // Suppress the native "saved" event unless the encoder succeeded.
    Frame f;
    struct Restore { Frame* prior; ~Restore(){current=prior;} } restore{current};
    current=&f;
#ifdef OPENSCP_CAPTURE86
    f.external=ticket.takeReady(capture);
    // If no new render pass ran, retail would flush the stale texture again.
    const bool waiting=ticket.owner && !word(capture+0x10) &&
        word(capture+0x1c)==word(capture+0x20);
    const bool result=!waiting && original(capture,filename) && f.saved;
    ticket.schedule(capture);
#else
    const bool result=original(capture,filename) && f.saved;
#endif
#ifdef OPENSCP_CAPTURE86
    frame_export::videoEvents();
    return result || frame_export::takeNotice(filename);
#else
    return result;
#endif
}
static bool matches(const Byte* base){
    auto body=[&](unsigned at,unsigned n,unsigned hash){
        unsigned v=2166136261u;
        for(unsigned i=0;i<n;++i)v=(v^base[at+i])*16777619u;
        return v==hash;
    };
    return base && body(0x370c6b,0x84,0x4340534au) && body(0x392560,0x1ff,0x7d5f6148u) &&
        body(0xba20,0x55,0xf6f86b18u) && body(0x86430,0x1bf,0xeb1815acu) &&
        body(0x36880,0x12a,0x1eae51c7u);
}
struct Site {unsigned at;Byte* target;};
static const Site sites[]={
    {0x370c85,reinterpret_cast<Byte*>(flush)},
    {0x3925ab,reinterpret_cast<Byte*>(empty)},
    {0x3925f1,reinterpret_cast<Byte*>(take)},
    {0x3926eb,reinterpret_cast<Byte*>(save)}
};
static void prepare(Byte* base){
    if(!matches(base) || sdk_va::envFlag("OPENSCP_DISABLE_SCREENSHOT_READBACK"))return;
    original=reinterpret_cast<Flush>(base+0x392560);
    png=reinterpret_cast<Write>(base+0x36880);
    for(auto s:sites){
        auto at=base+s.at;
        Bytes code;
        branch(code,at,s.target,0xe8);
        patches.push_back({at,Bytes(at,at+5),code});
    }
}
}
