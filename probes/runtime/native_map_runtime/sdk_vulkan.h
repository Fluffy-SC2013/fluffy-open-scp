#pragma once
// System 9On12 owns the original devices, scene, UI and presentation. Borrow
// the completed scene before UI when matched, otherwise at EndScene.
#include <d3d9on12.h>
#include <wrl/client.h>
#include <new>
#include <memory>
#include <initializer_list>
#include "sdk_va_budget.h"
#ifdef OPENSCP_SKYLINE_WORKER64
#include "sdk_vulkan_remote.h"
#ifdef OPENSCP_CAPTURE86
#include "sdk_capture_publisher.h"
#endif
#endif

extern "C" void sdkTrimLoadCaches();
#ifdef OPENSCP_SKYLINE_UNIFIED
#if !defined(OPENSCP_SKYLINE_WORKER64) || !defined(OPENSCP_SKYLINE_FENCE) || defined(OPENSCP_SKYLINE_ISOLATE)
#error Unified cities require the bounded x64 worker without stock-only gating
#endif
extern "C" LONG sdkCityRenderEpoch();
#ifdef OPENSCP_SKYLINE_MEMORY
extern "C" bool sdkConsumePendingEvict();
#endif
#endif

#if defined(OPENSCP_SKYLINE_FENCE) || defined(OPENSCP_SKYLINE_ISOLATE)
extern "C" bool authoredMapActive();
#endif
namespace city_vk {
#ifdef OPENSCP_SCENE107
inline thread_local bool illuminate=false;
#ifdef OPENSCP_SDK_PRELOAD
extern "C" unsigned sdkFacadeTier();
extern "C" unsigned sdkSelectedMaterials();
inline bool ultraProfile(){return sdkFacadeTier()==3 && !sdkSelectedMaterials();}
#endif
#endif
#ifdef OPENSCP_SKYLINE_ISOLATE
// Device selection happens before the map is known. Do not force 9On12
// on a normal launch. An exact process-local opt-in permits stock cities.
inline bool stockOptIn(){
    static const bool requested=[](){
        wchar_t value[2]={};
        return GetEnvironmentVariableW(L"OPENSCP_EA64_VULKAN_2K",value,2)==1 && value[0]==L'1';
    }();
    return requested;
}
#endif
using Microsoft::WRL::ComPtr;
extern "C" int sdk_vk_open(FARPROC,UINT64,HANDLE,HANDLE,UINT64,UINT,UINT,UINT,void**);
#ifdef OPENSCP_SKYLINE_HDR10
extern "C" int sdk_vk_open_hdr10(FARPROC,UINT64,HANDLE,HANDLE,UINT64,UINT,UINT,UINT,float,float,void**);
#endif
extern "C" bool sdk_vk_submit(void*,UINT64,bool);
extern "C" void sdk_vk_close(void*);
inline int vaHeadroomOverride=-1; // test-only: -1=live query, 0=force deny, 1=force allow

struct Handle {
    HANDLE value=nullptr;
    ~Handle(){ if(value)CloseHandle(value); }
};
#if defined(OPENSCP_SCENE78) && defined(OPENSCP_SKYLINE_WORKER64) && !defined(OPENSCP_SKYLINE_HDR10)
#define OPENSCP_ASYNC_RETURN 1
#include "sdk_vulkan_handoff.h"
#ifdef OPENSCP_SCENE80
#define OPENSCP_ASYNC_START 1
#endif
#endif
struct Slot {
    ComPtr<ID3D12CommandAllocator> allocator;
    ComPtr<ID3D12GraphicsCommandList> before,after;
    UINT64 done=0;
};
struct Resolve {
#ifdef OPENSCP_CAPTURE86
    frame_export::Publisher capture;
#endif
    ComPtr<ID3D12CommandQueue> queue;
    ComPtr<ID3D12Heap> heap;
    ComPtr<ID3D12Resource> buffer;
    ComPtr<ID3D12Fence> sync;
#ifdef OPENSCP_ASYNC_RETURN
    Handoff handoff;
    bool asyncReady=false;
#endif
#ifdef OPENSCP_SKYLINE_WORKER64
    // Synchronous frames retire the previous slot on the next observed
    // output. A pre-UI handoff instead checks its own copy completion.
    static constexpr unsigned slotCount=2;
#else
    static constexpr unsigned slotCount=3;
#endif
    Slot slots[slotCount];
    UINT width=0,height=0,stride=0,index=0;
    UINT outputStride=0;
    UINT64 outputOffset=0;
    UINT64 sequence=0;
    LUID adapter{};
#ifdef OPENSCP_SKYLINE_WORKER64
    Remote remote;
    bool opened() const {return remote.process.h!=nullptr;}
#else
    HMODULE loader=nullptr;
    void* vk=nullptr;
    bool opened() const {return loader!=nullptr;}
#endif

#ifdef OPENSCP_ASYNC_START
    // The render thread owns admission, dimensions, epoch and 9On12.
    // The one-shot job owns the new private D3D12 objects and Remote until
    // publication. No D3D9 device, borrowed surface or city lock crosses over.
    PTP_WORK startup=nullptr;
    ComPtr<ID3D12Device> setupDevice;
    UINT64 setupBytes=0;
    volatile LONG setupStatus=0; // 1 pending, 0 usable, negative init error
    LONG creationResult() const {return ReadAcquire(&setupStatus);}
    static void CALLBACK prepare(PTP_CALLBACK_INSTANCE,void* ctx,PTP_WORK){
        auto& r=*static_cast<Resolve*>(ctx);
        const int status=r.createStorage(r.setupDevice.Get(),r.width,r.height,r.setupBytes);
        r.setupDevice.Reset();
        InterlockedExchange(&r.setupStatus,status);
    }
#else
    LONG creationResult() const {return 0;}
#endif
    bool creating() const {return creationResult()>0;}

    // All waits on this resolve are serialized. Keep one auto-reset event
    // for allocator retirement and bounded output waits. Drop it if a late
    // notification could otherwise wake a different wait.
    Handle progress;
    HRESULT waitUntil(UINT64 target,DWORD budgetMs){
        auto completed=sync->GetCompletedValue();
        if(completed==UINT64_MAX)return DXGI_ERROR_DEVICE_REMOVED;
        if(completed>=target)return S_OK;
        if(!progress.value)progress.value=CreateEventW(nullptr,FALSE,FALSE,nullptr);
        if(!progress.value)return E_FAIL;
        const auto hr=sync->SetEventOnCompletion(target,progress.value);
        if(FAILED(hr))return hr;
        const auto result=WaitForSingleObject(progress.value,budgetMs);
        if(result!=WAIT_OBJECT_0){
            CloseHandle(progress.value);
            progress.value=nullptr;
            return result==WAIT_TIMEOUT?S_FALSE:E_FAIL;
        }
        completed=sync->GetCompletedValue();
        return completed!=UINT64_MAX && completed>=target?S_OK:E_FAIL;
    }

#ifdef OPENSCP_SKYLINE_FENCE
    // Vulkan only touches the separate heap. Never queue a dependency
    // from the game's destination onto a future Vulkan value on large maps.
    // A slow resolve can finish later without holding up the back buffer.
    bool late=false;
#ifdef OPENSCP_SKYLINE_WORKER64
    // Only CPU-observed completions prove that older allocator slots are
    // reusable. A queue-side Wait or a submitted Signal is not sufficient.
    UINT64 confirmed=0;
#endif
    bool waitForOutput(bool bounded,DWORD budgetMs=33){
        if(!bounded){
            if(sync->GetCompletedValue()==UINT64_MAX)return false;
            return SUCCEEDED(queue->Wait(sync.Get(),sequence));
        }
        late=waitUntil(sequence,budgetMs)!=S_OK;
#ifdef OPENSCP_SKYLINE_WORKER64
        if(!late)confirmed=sequence;
#endif
        return !late;
    }
    bool busy() const {
        if(creating())return true;
#ifdef OPENSCP_CAPTURE86
        if(capture.busy())return true;
#endif
        if(!late)return false;
        auto value=sync->GetCompletedValue();
        // A removed device is not a completion signal. Do not enter
        // vkDeviceWaitIdle on an unresolved external dependency.
#ifdef OPENSCP_SKYLINE_WORKER64
        // A dead owner can never signal the result. Only the already
        // submitted input copy must retire. Never recycle this context.
        if(remote.exited())return value!=UINT64_MAX && value<sequence-1;
#endif
        return value==UINT64_MAX || value<sequence;
    }
#endif

#ifdef OPENSCP_SKYLINE_UNIFIED
    bool drainedOnLoad=false;
    bool retireOnLoad(){
        const auto status=creationResult();
        if(status)return status<0;
#ifdef OPENSCP_CAPTURE86
        capture.beginShutdown();
        if(capture.busy())return false;
#endif
#ifdef OPENSCP_ASYNC_RETURN
        if(!handoff.settle(false,late,confirmed))return false;
#endif
        const auto done=sync->GetCompletedValue();
        if(done==UINT64_MAX){
            if(remote.exited())return true;
            remote.stop();
            return false;
        }
        if(done>=sequence)return true;
        // A late frame has no copy-back. Only the input (sequence-1)
        // was submitted by this host. Keep both planes until it retires.
        if(!late || done!=sequence-1)return false;
        // This city is being discarded. Ask the owner to drain and exit
        // without waiting here. Only observed exit or the actual output
        // signal permits destruction. Never synthesize a timeline value.
        if(remote.exited())return true;
        remote.stop();
        return false;
    }
#endif
    ~Resolve(){
#ifdef OPENSCP_ASYNC_START
        if(startup){
            WaitForThreadpoolWorkCallbacks(startup,FALSE);
            CloseThreadpoolWork(startup);
        }
        if(!sequence){
#ifdef OPENSCP_CAPTURE86
            capture.beginShutdown();
            capture.drainGpu(2000);
#endif
            remote.stop();
            return; // no copy was submitted during startup
        }
#endif
#ifdef OPENSCP_SKYLINE_UNIFIED
        if(drainedOnLoad){
#ifdef OPENSCP_CAPTURE86
            capture.beginShutdown();
            capture.drainGpu(2000);
#endif
            remote.stop();
            return; // no new queue signal, event registration or CPU wait
        }
#endif
        // Reset/exit only. Drain D3D12 work BEFORE destroying Vulkan objects or
        // unloading vulkan-1.dll, while preserving 63-EA's unresolved-fence guard.
        bool skipDrain=false;
#ifdef OPENSCP_SKYLINE_FENCE
        skipDrain=late;
#endif
#ifdef OPENSCP_CAPTURE86
        capture.beginShutdown();
        capture.drainGpu(2000);
#endif
        if(!skipDrain && queue && sync){
            const UINT64 drainTarget=sequence+1;
            if(SUCCEEDED(queue->Signal(sync.Get(),drainTarget)))sequence=drainTarget;
        }
#ifdef OPENSCP_SKYLINE_WORKER64
        remote.stop();
        if(sync && sequence)waitUntil(skipDrain?sequence-1:sequence,2000);
#else
        if(sync && sequence)waitUntil(sequence,2000);
        if(vk)sdk_vk_close(vk);
        if(loader)FreeLibrary(loader);
#endif
    }

    static constexpr int lowAddressSpace=-19;
    bool rechecking=false;
    bool sceneStorage=false;
    UINT frameMode=0;
    D3D12_PLACED_SUBRESOURCE_FOOTPRINT depthPlane{};
    // A depth surface must match the exact color extent. D24S8 is planar.
    // Use only plane zero, never the adjacent stencil plane or a scaled view.
    UINT depthMode(ID3D12Resource* z){
        const auto desc=z->GetDesc();
        if(desc.Width!=width || desc.Height!=height || desc.SampleDesc.Count!=1 ||
           desc.Dimension!=D3D12_RESOURCE_DIMENSION_TEXTURE2D || desc.DepthOrArraySize!=1 ||
           desc.MipLevels!=1 || !(desc.Flags&D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL))return 0;
        const bool d24=desc.Format==DXGI_FORMAT_R24G8_TYPELESS || desc.Format==DXGI_FORMAT_D24_UNORM_S8_UINT;
        if(!d24 && desc.Format!=DXGI_FORMAT_R32_TYPELESS && desc.Format!=DXGI_FORMAT_D32_FLOAT)return 0;
        ComPtr<ID3D12Device> device;
        if(FAILED(z->GetDevice(IID_PPV_ARGS(&device))))return 0;
        UINT rows=0;
        UINT64 bytes=0;
        device->GetCopyableFootprints(&desc,0,1,2*outputOffset,&depthPlane,&rows,&bytes,nullptr);
        const UINT pitch=(width*4+511u)&~511u;
        if(rows!=height || bytes!=4*width || depthPlane.Offset!=2*outputOffset ||
           depthPlane.Footprint.RowPitch>pitch)return 0;
        depthPlane.Footprint.RowPitch=pitch;
        return d24?4u:6u;
    }
#ifdef OPENSCP_SKYLINE_HDR10
    bool hdr=false;
    int initHdr10(ID3D12Device* device,UINT w,UINT h,float white,float peak){
        if(opened() || !(white>=1.f && white<peak && peak<=10000.f))return -1;
        hdr=true;
        return initStorage(device,w,h,white,peak);
    }
    int init(ID3D12Device* device,UINT w,UINT h){
        if(opened() || hdr)return -1;
        return initStorage(device,w,h,0.f,0.f);
    }
    int initStorage(ID3D12Device* device,UINT w,UINT h,float white,float peak){
#else
    int init(ID3D12Device* device,UINT w,UINT h){
#endif
        if(!w || !h || w>8192 || h>8192)return -1;
        width=w; height=h; stride=outputStride=(w*4+255u)&~255u;
#ifdef OPENSCP_SKYLINE_HDR10
        // FP16 input is two words per pixel. RGB10A2 and SDR outputs
        // both need only one word and the same 256-byte row alignment.
        if(hdr)stride*=2;
#endif
        outputOffset=(UINT64(stride)*h+511u)&~511ull;
        UINT64 sharedBytes=outputOffset+UINT64(outputStride)*h;
        if(sceneStorage)sharedBytes=2*outputOffset+UINT64((stride+511u)&~511u)*h;
        if(!rechecking)sdkTrimLoadCaches();
        const bool disabled=sdk_va::envFlag("OPENSCP_DISABLE_VULKAN");
        if(disabled)return -17;
        if(vaHeadroomOverride==0)return lowAddressSpace;
        if(vaHeadroomOverride<0){
            sdk_va::Headroom headroom{};
            if(!sdk_va::queryTotals(&headroom))return -17;
            if(!sdk_va::checkResolve(headroom.availVirtualMiB,w,h,sharedBytes,false,sdk_va::resolveInterval))
                return w<=4096 && h<=4096?lowAddressSpace:-17;
        }
        adapter=device->GetAdapterLuid();
#ifdef OPENSCP_ASYNC_START
        startup=CreateThreadpoolWork(prepare,this,nullptr);
        if(!startup)return createStorage(device,w,h,sharedBytes);
        setupDevice=device;
        setupBytes=sharedBytes;
        InterlockedExchange(&setupStatus,1);
        SubmitThreadpoolWork(startup);
        return 0;
    }
    int createStorage(ID3D12Device* device,UINT w,UINT h,UINT64 sharedBytes){
#endif
#ifndef OPENSCP_SKYLINE_WORKER64
        loader=LoadLibraryExW(L"vulkan-1.dll",nullptr,LOAD_LIBRARY_SEARCH_SYSTEM32);
        auto proc=loader?GetProcAddress(loader,"vkGetInstanceProcAddr"):nullptr;
        if(!proc)return -2;
#endif
        D3D12_COMMAND_QUEUE_DESC qdesc{};
        if(FAILED(device->CreateCommandQueue(&qdesc,IID_PPV_ARGS(&queue))) ||
           FAILED(device->CreateFence(0,D3D12_FENCE_FLAG_SHARED,IID_PPV_ARGS(&sync))))return -3;
        // A single shared heap. Copy the complete, pitched input image to
        // plane zero; Vulkan writes a distinct result into plane one.
        D3D12_RESOURCE_DESC rd{};
        rd.Dimension=D3D12_RESOURCE_DIMENSION_BUFFER;
        rd.Width=sharedBytes;
        rd.Height=rd.DepthOrArraySize=rd.MipLevels=1;
        rd.SampleDesc.Count=1;
        rd.Layout=D3D12_TEXTURE_LAYOUT_ROW_MAJOR;
        D3D12_HEAP_DESC desc{};
        desc.Properties.Type=D3D12_HEAP_TYPE_DEFAULT;
        desc.Properties.CreationNodeMask=desc.Properties.VisibleNodeMask=1;
        desc.SizeInBytes=device->GetResourceAllocationInfo(0,1,&rd).SizeInBytes;
        desc.Flags=D3D12_HEAP_FLAG_SHARED | D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS;
        if(FAILED(device->CreateHeap(&desc,IID_PPV_ARGS(&heap))) ||
           FAILED(device->CreatePlacedResource(heap.Get(),0,&rd,D3D12_RESOURCE_STATE_COMMON,nullptr,IID_PPV_ARGS(&buffer))))return -4;
        for(auto& slot:slots){
            if(FAILED(device->CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT,IID_PPV_ARGS(&slot.allocator))))return -5;
            for(auto p:{std::addressof(slot.before),std::addressof(slot.after)}){
                if(FAILED(device->CreateCommandList(0,D3D12_COMMAND_LIST_TYPE_DIRECT,slot.allocator.Get(),nullptr,
                    IID_PPV_ARGS(p->ReleaseAndGetAddressOf()))) || FAILED((*p)->Close()))return -6;
            }
        }
        Handle mem,fence;
        if(FAILED(device->CreateSharedHandle(heap.Get(),nullptr,GENERIC_ALL,nullptr,&mem.value)) ||
            FAILED(device->CreateSharedHandle(sync.Get(),nullptr,GENERIC_ALL,nullptr,&fence.value)))return -7;
        UINT64 id=(UINT64(UINT(adapter.HighPart))<<32)|adapter.LowPart;
#ifdef OPENSCP_SKYLINE_WORKER64
#ifndef OPENSCP_SKYLINE_HDR10
        constexpr float white=0.f,peak=0.f;
#endif
#ifdef OPENSCP_ASYNC_RETURN
        asyncReady=handoff.init(device,sync.Get());
#endif
        if(!remote.launch(id,mem.value,fence.value,desc.SizeInBytes,w,h,stride/4,white,peak,sceneStorage))return -18;
#ifdef OPENSCP_CAPTURE86
        // This runs in the existing asynchronous device creation job.
        if(!capture.open(device,w,h))InterlockedExchange(&frame_export::captureDenied,1);
#endif
        return 0;
#else
#ifdef OPENSCP_SKYLINE_HDR10
        if(hdr)return sdk_vk_open_hdr10(proc,id,mem.value,fence.value,desc.SizeInBytes,w,h,stride/4,white,peak,&vk);
#endif
        return sdk_vk_open(proc,id,mem.value,fence.value,desc.SizeInBytes,w,h,stride/4,&vk);
#endif
    }

    bool submit(UINT64 ready,bool split){
#ifdef OPENSCP_SKYLINE_WORKER64
        return remote.submit(ready,frameMode | UINT(split));
#else
        return sdk_vk_submit(vk,ready,split);
#endif
    }

    HRESULT record(ID3D12Resource* color,DXGI_FORMAT fmt,Slot& slot,bool output,bool split,ID3D12Resource* depth=nullptr){
        auto list=output?slot.after.Get():slot.before.Get();
        HRESULT hr=list->Reset(slot.allocator.Get(),nullptr);
        if(FAILED(hr))return hr;
        D3D12_TEXTURE_COPY_LOCATION texture{},plane{};
        texture.pResource=color;
        texture.Type=D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
        plane.pResource=buffer.Get();
        plane.Type=D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
        plane.PlacedFootprint.Offset=output?outputOffset:0;
        plane.PlacedFootprint.Footprint={fmt,width,height,1,output?outputStride:stride};
        // The borrowed texture starts in COMMON. Both copy uses promote
        // implicitly. The read-only use and buffer decay after execution.
        // Split is in-place SDR. Keep the original left half on the game
        // surface. The divider column supplies alpha and the first processed
        // pixel's left neighbour. Never shift the aligned footprint address.
        const UINT left=split?width/2:0;
        const D3D12_BOX box{left,0,0,width,height,1};
        const auto region=split?&box:nullptr;
        if(output){
#ifdef OPENSCP_ASYNC_RETURN
            if(handoff.pending){
                // Both branches return the texture to COMMON, even if the
                // copy is skipped and cannot promote the destination.
                D3D12_RESOURCE_BARRIER bar{};
                bar.Type=D3D12_RESOURCE_BARRIER_TYPE_TRANSITION;
                bar.Transition={color,0,D3D12_RESOURCE_STATE_COMMON,D3D12_RESOURCE_STATE_COPY_DEST};
                list->ResourceBarrier(1,&bar);
                list->SetPredication(handoff.predicate.Get(),0,D3D12_PREDICATION_OP_EQUAL_ZERO);
            }
#endif
            list->CopyTextureRegion(&texture,left,0,0,&plane,region);
        }
        else list->CopyTextureRegion(&plane,left,0,0,&texture,region);
        if(depth){
            // Depth resources cannot rely on implicit promotion. Restore
            // ownership in COMMON before returning the borrowed surface.
            D3D12_RESOURCE_BARRIER bar{};
            bar.Type=D3D12_RESOURCE_BARRIER_TYPE_TRANSITION;
            bar.Transition={depth,0,D3D12_RESOURCE_STATE_COMMON,D3D12_RESOURCE_STATE_COPY_SOURCE};
            list->ResourceBarrier(1,&bar);
            texture.pResource=depth;
            plane.PlacedFootprint=depthPlane;
            list->CopyTextureRegion(&plane,0,0,0,&texture,nullptr);
            bar.Transition.StateBefore=D3D12_RESOURCE_STATE_COPY_SOURCE;
            bar.Transition.StateAfter=D3D12_RESOURCE_STATE_COMMON;
            list->ResourceBarrier(1,&bar);
        }
        // The write on the direct queue still needs an explicit return.
        if(output){
            D3D12_RESOURCE_BARRIER transition{};
            transition.Type=D3D12_RESOURCE_BARRIER_TYPE_TRANSITION;
            transition.Transition={color,0,D3D12_RESOURCE_STATE_COPY_DEST,D3D12_RESOURCE_STATE_COMMON};
            list->ResourceBarrier(1,&transition);
        }
        return list->Close();
    }

#ifdef OPENSCP_SKYLINE_HDR10
    // Encoding only. Presentation must separately establish a PQ color
    // space. Never write PQ into a surface intended for SDR presentation.
    int run(IDirect3DDevice9On12* provider,IDirect3DSurface9* surface,bool split,
            IDirect3DSurface9* pq=nullptr){
        if(hdr!=bool(pq) || (hdr && (pq==surface || split)))return -17;
#else
    int run(IDirect3DDevice9On12* provider,IDirect3DSurface9* surface,bool split,
            IDirect3DSurface9* depth=nullptr,bool preUI=false){
#endif
#ifdef OPENSCP_SKYLINE_FENCE
        const auto prepared=creationResult();
        if(prepared)return prepared>0?0:prepared;
#ifdef OPENSCP_ASYNC_RETURN
        if(!handoff.settle(true,late,confirmed))return 0;
#endif
        if(busy())return 0;
        late=false;
#ifdef OPENSCP_SKYLINE_WORKER64
        // Startup is asynchronous. Never lend a surface while the child
        // initializes, or enqueue a GPU wait that depends on its survival.
        const int state=remote.state();
        if(state<=0)return state;
        constexpr bool bounded=true;
#else
        const bool bounded=authoredMapActive();
#endif
#endif
        auto& slot=slots[index%slotCount];
        // An unrestricted Present can outrun the allocators. Reuse
        // only the oldest one once its copy back is complete. Keep device
        // loss bounded rather than alternating processed and raw frames.
#ifdef OPENSCP_SKYLINE_WORKER64
        const auto retired=slot.done<=confirmed ? S_OK : waitUntil(slot.done,100);
#else
        const auto retired=waitUntil(slot.done,100);
#endif
        if(retired==S_FALSE)return 0;
        if(FAILED(retired))return retired==DXGI_ERROR_DEVICE_REMOVED?-8:-16;
        if(FAILED(slot.allocator->Reset()))return -9;
        ComPtr<ID3D12Resource> color;
        if(FAILED(provider->UnwrapUnderlyingResource(surface,queue.Get(),IID_PPV_ARGS(&color))))return -10;
        // No IDirect3DDevice9 calls while checked out. Always return the
        // surface, including unsupported formats and partial submissions.
        int status=-11;
        UINT64 ready=0;
        auto fence=sync.Get();
        const auto desc=color->GetDesc();
        const DXGI_FORMAT fmt=desc.Format;
        bool valid=fmt==DXGI_FORMAT_B8G8R8A8_UNORM || fmt==DXGI_FORMAT_B8G8R8X8_UNORM;
        auto result=color.Get();
        auto outFormat=fmt;
#ifdef OPENSCP_SKYLINE_HDR10
        ComPtr<ID3D12Resource> encoded;
        if(hdr){
            valid=false;
            if(fmt==DXGI_FORMAT_R16G16B16A16_FLOAT &&
               SUCCEEDED(provider->UnwrapUnderlyingResource(pq,queue.Get(),IID_PPV_ARGS(&encoded)))){
                result=encoded.Get();
                const auto out=result->GetDesc();
                outFormat=out.Format;
                valid=outFormat==DXGI_FORMAT_R10G10B10A2_UNORM && out.Width==width &&
                      out.Height==height && out.SampleDesc.Count==1;
            }
        }
#endif
#ifdef OPENSCP_SKYLINE_WORKER64
        constexpr bool overlap=true;
#else
        constexpr bool overlap=false;
#endif
        frameMode=0;
        ComPtr<ID3D12Resource> z;
        ID3D12Resource* sourceDepth=nullptr;
#if defined(OPENSCP_SCENE74) && !defined(OPENSCP_SKYLINE_HDR10)
        if(preUI){
            frameMode=2;
            if(sceneStorage && depth && depth!=surface &&
               SUCCEEDED(provider->UnwrapUnderlyingResource(depth,queue.Get(),IID_PPV_ARGS(&z)))){
                if(const auto mode=depthMode(z.Get())){
                    frameMode=mode;
                    sourceDepth=z.Get();
                }
            }
#ifdef OPENSCP_SCENE107
            // The 107 worker only admits the extra command variants on a
            // scene allocation. Never grade the HUD or read missing depth.
            if(illuminate && sceneStorage)frameMode|=8u;
#endif
        }
#elif !defined(OPENSCP_SKYLINE_HDR10)
        (void)depth;(void)preUI;
#endif
        auto recordOutput=[&](){return SUCCEEDED(record(result,outFormat,slot,true,split));};
        if(valid && desc.Width==width && desc.Height==height && desc.SampleDesc.Count==1 &&
           SUCCEEDED(record(color.Get(),fmt,slot,false,split,sourceDepth)) && (overlap || recordOutput())){
            ID3D12CommandList* toGpu=slot.before.Get();
            ID3D12CommandList* toGame=slot.after.Get();
            queue->ExecuteCommandLists(1,&toGpu);
            status=-12;
            if(SUCCEEDED(queue->Signal(sync.Get(),sequence+1))){
                ready=++sequence;
                status=-13;
                if(submit(ready,split)){
                    ++sequence;
                    status=-14;
#ifdef OPENSCP_SKYLINE_FENCE
#ifdef OPENSCP_SCENE107
                    const DWORD outputBudget=(frameMode&8u)?120u:33u;
#else
                    constexpr DWORD outputBudget=33u;
#endif
                    // After waking the worker we can record the return copy
                    // without resetting the allocator. The input list is closed.
                    // Retire the submission even if recording fails. Never
                    // give 9On12 a fence for a copy we did not enqueue.
#ifdef OPENSCP_ASYNC_RETURN
                    if(preUI && asyncReady && handoff.arm(sequence,outputBudget)){
                        // Queue both the conditional copy and its private
                        // return signal before returning the borrowed surface.
                        // The CPU never signals the Vulkan timeline.
                        if(recordOutput() && SUCCEEDED(queue->Wait(handoff.gate.Get(),sequence))){
                            queue->ExecuteCommandLists(1,&toGame);
                            if(SUCCEEDED(queue->Signal(handoff.returned.Get(),sequence))){
                                fence=handoff.returned.Get();
                                ready=sequence;
                                slot.done=sequence;
                                ++index;
                                status=1;
                            }
                        }else{
                            // No copy was submitted. Retire the input only,
                            // without claiming a shared output completion.
                            queue->Signal(handoff.returned.Get(),sequence);
                            status=-11;
                        }
                    }else
#endif
                    {
                        const bool recorded=!overlap || recordOutput();
                        const bool complete=waitForOutput(bounded,outputBudget);
                        if(!recorded)status=-11;
                        else if(!complete){
                            if(late){slot.done=ready;status=0;}
                        }else{
#else
                        if(SUCCEEDED(queue->Wait(sync.Get(),sequence))){
#endif
                            queue->ExecuteCommandLists(1,&toGame);
                            if(SUCCEEDED(queue->Signal(sync.Get(),sequence+1))){
                                ready=++sequence;
                                slot.done=ready;
                                ++index;
                                status=1;
                            }else{
                                slot.done=sequence;
                            }
                        }
#ifdef OPENSCP_SKYLINE_FENCE
                    }
#endif
                }
            }
        }
        auto giveBack=[&](IDirect3DSurface9* borrowed){
            return provider->ReturnUnderlyingResource(borrowed,ready?1:0,ready?&ready:nullptr,ready?&fence:nullptr);
        };
#ifdef OPENSCP_SKYLINE_HDR10
        if(encoded && FAILED(giveBack(pq)))status=-15;
#endif
#if defined(OPENSCP_SCENE74) && !defined(OPENSCP_SKYLINE_HDR10)
        if(z && FAILED(giveBack(depth)))status=-15;
#endif
#ifdef OPENSCP_ASYNC_RETURN
        handoff.assist();
#endif
        return FAILED(giveBack(surface))?-15:status;
    }
};

// No COM reference to the game is retained, including across a Reset. Never
// run GPU teardown inside DllMain or a static destructor under loader lock.
inline SRWLOCK lock=SRWLOCK_INIT;
inline Resolve* active=nullptr;
#ifdef OPENSCP_CAPTURE86
// Called after the game's own playback barrier. This is the destination of
// captureScreenNoUI. Never substitute a back buffer that already contains HUD.
inline void captureGameScene(IDirect3DSurface9* source){
    if(!source || !frame_export::wantsScene() || !TryAcquireSRWLockExclusive(&lock))return;
    struct Unlock {~Unlock(){ReleaseSRWLockExclusive(&lock);}} unlock;
    if(!active || active->creating())return;
    ComPtr<IDirect3DDevice9> dev;
    ComPtr<IDirect3DDevice9On12> provider;
    D3DSURFACE_DESC desc{};
    if(SUCCEEDED(source->GetDesc(&desc)) && desc.Width==active->width && desc.Height==active->height &&
       desc.MultiSampleType==D3DMULTISAMPLE_NONE && SUCCEEDED(source->GetDevice(&dev)) &&
       SUCCEEDED(dev.As(&provider)))
        active->capture.offer(provider.Get(),source,active->queue.Get(),true);
}
inline void captureEnd(IDirect3DDevice9* dev){
    if(!TryAcquireSRWLockExclusive(&lock))return;
    struct Unlock {~Unlock(){ReleaseSRWLockExclusive(&lock);}} unlock;
    if(!active || active->creating() || !active->capture.service())return;
    if(!frame_export::submitScene.load())frame_export::submitScene.store(captureGameScene);
    if(frame_export::wantsScene() && !active->capture.sceneSent)
        InterlockedExchange(&frame_export::needGameScene,1);
    active->capture.sceneSent=false;
    if(ReadAcquire(&frame_export::recording)<=0 && !ReadAcquire(&frame_export::photoHud))return;
    ComPtr<IDirect3DDevice9On12> provider;
    ComPtr<IDirect3DSurface9> back;
    if(SUCCEEDED(dev->QueryInterface(IID_PPV_ARGS(&provider))) &&
       SUCCEEDED(dev->GetBackBuffer(0,0,D3DBACKBUFFER_TYPE_MONO,&back)))
        active->capture.offer(provider.Get(),back.Get(),active->queue.Get(),false);
}
#endif
#ifdef OPENSCP_ASYNC_RETURN
inline void releaseReadyCopy(){
    if(!TryAcquireSRWLockExclusive(&lock))return;
    if(active && !active->creating())active->handoff.assist();
    ReleaseSRWLockExclusive(&lock);
}
#endif
inline bool unsupported=false;
#ifdef OPENSCP_SKYLINE_UNIFIED
// Either city's upload peak can outlive the loading UI. Recheck only
// pressure refusals, once at each deadline, with no repeated cache trim.
struct AdmissionRetry {
    ULONGLONG due=0;
    unsigned attempts=0;
    void denied(int status,ULONGLONG now){
        due=0;
        if(status==Resolve::lowAddressSpace && attempts<3){
            due=now+(1000ull<<attempts);
            ++attempts;
        }
    }
};
inline AdmissionRetry retry;
#endif
struct Guard{
    Guard(){AcquireSRWLockExclusive(&lock);}
    ~Guard(){ReleaseSRWLockExclusive(&lock);}
};
#ifdef OPENSCP_SKYLINE_FENCE
// At most one private heap may be outstanding. No new instance until it
// retires. A pending startup may retain only the underlying D3D12 device.
inline Resolve* retiring=nullptr;
inline bool collect(){
    if(!retiring)return true;
    if(retiring->creating())return false;
#ifdef OPENSCP_ASYNC_RETURN
    if(!retiring->handoff.settle(false,retiring->late,retiring->confirmed))return false;
#endif
    if(retiring->busy())return false;
    delete retiring;
    retiring=nullptr;
    return true;
}
#endif
inline void release(){
#ifdef OPENSCP_ASYNC_RETURN
    if(active && (active->creating() || !active->handoff.settle(false,active->late,active->confirmed))){
        retiring=active;
        active=nullptr;
        return;
    }
#endif
#ifdef OPENSCP_SKYLINE_FENCE
    if(active && active->busy()){
        retiring=active;
        active=nullptr;
        return;
    }
#endif
    delete active;
    active=nullptr;
}
inline void reset(){
    Guard guard;
    release();
    unsupported=false;
#ifdef OPENSCP_SKYLINE_UNIFIED
    retry={};
#endif
}

#ifdef OPENSCP_SKYLINE_UNIFIED
inline LONG admittedEpoch=0;
inline bool passFirstBackBuffer=false;
// Under lock. Only discard a retired owner or one from an older city.
inline bool retirePrevious(Resolve*& prior){
    if(!prior->retireOnLoad())return false;
    prior->drainedOnLoad=true;
    delete prior;
    prior=nullptr;
    return true;
}
// A direct city switch may never render a menu. Retire the previous
// private heap while streaming, without borrowing a surface, trimming
// EA textures or waiting for the render lock, queue or worker.
inline void loading(){
    if(!TryAcquireSRWLockExclusive(&lock))return;
    Resolve*& prior=retiring?retiring:active;
    if(prior && (retiring || admittedEpoch!=sdkCityRenderEpoch()))retirePrevious(prior);
    ReleaseSRWLockExclusive(&lock);
}
#endif

inline bool finish(IDirect3DDevice9* dev,bool city,bool split
#ifdef OPENSCP_SCENE74
                   ,IDirect3DSurface9* depth=nullptr,bool preUI=false,IDirect3DSurface9* sceneColor=nullptr
#endif
                   ){
#ifdef OPENSCP_SKYLINE_ISOLATE
    // Never borrow an authored map's surface, even after switching from
    // a stock city on an opted-in device. Keep menu/reset cleanup intact.
    if(!stockOptIn() || (city && authoredMapActive()))return false;
#endif
    Guard guard;
#ifdef OPENSCP_SKYLINE_MEMORY
    static bool hadCity=false;
    if(city)hadCity=true;
#endif
#ifdef OPENSCP_SKYLINE_UNIFIED
    if(!city){
        retry={};
        unsupported=false;
#ifdef OPENSCP_SKYLINE_MEMORY
        // Both triggers used to evict the entire managed pool on the same
        // menu frame. Consume the notification even on the transition.
        const bool evict=sdkConsumePendingEvict() || hadCity || active;
        hadCity=false;
#endif
        // The final copy already has a completion value. Do not append a
        // queue signal and block the first menu frame waiting for its GPU.
        if(active){retiring=active;active=nullptr;}
        if(retiring)retirePrevious(retiring);
#ifdef OPENSCP_SKYLINE_MEMORY
        if(evict)dev->EvictManagedResources();
#endif
        return false;
    }
    // No loading frame is guaranteed after the last input retires. A
    // missing output must not block the epoch change behind busy().
    Resolve*& prior=retiring?retiring:active;
    if(prior && (retiring || (prior->late && admittedEpoch!=sdkCityRenderEpoch())) &&
       !retirePrevious(prior))return false;
#endif
#ifdef OPENSCP_SKYLINE_FENCE
    if(!collect()){
        if(!city)unsupported=false;
        return false;
    }
    if(active && active->busy()){
        if(!city){release();unsupported=false;}
        return false;
    }
#endif
#ifndef OPENSCP_SKYLINE_UNIFIED
    if(!city){
#ifdef OPENSCP_SKYLINE_MEMORY
        const bool departing=hadCity || active!=nullptr;
        hadCity=false;
#endif
        release();
        unsupported=false;
#ifdef OPENSCP_SKYLINE_MEMORY
        // Once per city -> menu edge, even when Vulkan was inactive or denied.
        // Trim only the managed GPU copies. System copies stay with EA.
        // Never run this during a load, inside BeginScene or each menu frame.
        if(departing)dev->EvictManagedResources();
#endif
        return false;
    }
#endif
#ifdef OPENSCP_SKYLINE_UNIFIED
    // Direct city changes need not pass through a menu frame. Recheck
    // admission after the new city UI is ready, even at identical extents.
    // The busy/retiring checks above prevent overlapping private heaps.
    const LONG epoch=sdkCityRenderEpoch();
    if(admittedEpoch!=epoch){
        release();
        unsupported=false;
        admittedEpoch=epoch;
        passFirstBackBuffer=true;
        retry={};
    }
    if(unsupported && retry.due && GetTickCount64()>=retry.due){
        retry.due=0;
        unsupported=false;
    }
#endif
    if(unsupported)return false;
    ComPtr<IDirect3DSurface9> target,back;
    if(FAILED(dev->GetRenderTarget(0,&target)) ||
        FAILED(dev->GetBackBuffer(0,0,D3DBACKBUFFER_TYPE_MONO,&back)) ||
        target.Get()!=back.Get())return false;
    D3DSURFACE_DESC image{};
    if(FAILED(back->GetDesc(&image)) || image.Width<64 || image.Height<64 ||
        image.MultiSampleType!=D3DMULTISAMPLE_NONE ||
        (image.Format!=D3DFMT_A8R8G8B8 && image.Format!=D3DFMT_X8R8G8B8))return false;
#ifdef OPENSCP_SKYLINE_UNIFIED
    // UI return is not a Present. Let the first eligible main scene
    // through before VA scans, heap creation and process startup.
    if(passFirstBackBuffer){
        passFirstBackBuffer=false;
        return false;
    }
#endif
    ComPtr<IDirect3DDevice9On12> provider;
    ComPtr<ID3D12Device> device;
    if(FAILED(dev->QueryInterface(IID_PPV_ARGS(&provider))) ||
       FAILED(provider->GetD3D12Device(IID_PPV_ARGS(&device)))){
#ifdef OPENSCP_SKYLINE_UNIFIED
        // The system device fallback has no 9On12 provider. Do not retry
        // QueryInterface on every frame of the same city.
        unsupported=true;
#endif
        return false;
    }
    const auto id=device->GetAdapterLuid();
    if(active && (image.Width!=active->width || image.Height!=active->height ||
        id.LowPart!=active->adapter.LowPart || id.HighPart!=active->adapter.HighPart)){
        release();
#ifdef OPENSCP_ASYNC_RETURN
        if(retiring)return false;
#endif
    }
    if(!active){
        std::unique_ptr<Resolve> next(new(std::nothrow) Resolve());
#ifdef OPENSCP_SKYLINE_UNIFIED
        if(next)next->rechecking=retry.attempts!=0;
#endif
#ifdef OPENSCP_SCENE74
        // Allocate for the selected tier, even if the first frame is a
        // comparison or EndScene has already cleared the per-frame flag.
#if defined(OPENSCP_SCENE107) && defined(OPENSCP_SDK_PRELOAD)
        if(next)next->sceneStorage=!authoredMapActive() || ultraProfile();
#else
        if(next)next->sceneStorage=!authoredMapActive();
#endif
#endif
        int status=next?next->init(device.Get(),image.Width,image.Height):-1;
#ifdef OPENSCP_SCENE74
        // A low-VA rejection precedes all allocations. Preserve the legacy
        // two-plane path where the third plane would exclude the city.
        if(next && next->sceneStorage && status==Resolve::lowAddressSpace){
            next->sceneStorage=false;
            next->rechecking=true;
            status=next->init(device.Get(),image.Width,image.Height);
        }
#endif
        if(status!=0){
#ifdef OPENSCP_SKYLINE_UNIFIED
            retry.denied(status,GetTickCount64());
#endif
            unsupported=true;
            return false;
        }
#ifdef OPENSCP_SKYLINE_UNIFIED
        retry={};
#endif
        active=next.release();
    }
    auto* color=back.Get();
#ifdef OPENSCP_SCENE74
    if(sceneColor){
        if(!preUI)return false;
#ifndef OPENSCP_SCENE77
        if(!active->sceneStorage)return false;
#endif
        color=sceneColor;
    }
#endif
    const int ran=active->run(provider.Get(),color,split
#ifdef OPENSCP_SCENE74
                              ,depth,preUI
#endif
                              );
#ifdef OPENSCP_CAPTURE86
    if(preUI && ran>0 && (ReadAcquire(&frame_export::recording)<0 || ReadAcquire(&frame_export::photoScene))){
        bool direct=!split && active->outputStride==frame_export::pitchFor(active->width);
#ifdef OPENSCP_ASYNC_RETURN
        direct=direct && !active->handoff.pending;
#endif
        const auto before=active->capture.serial;
        active->capture.offer(provider.Get(),color,active->queue.Get(),true,
                              direct?active->buffer.Get():nullptr,active->outputOffset);
        if(before!=active->capture.serial)active->capture.sceneSent=true;
    }
#endif
    if(ran<0){
        release();
        unsupported=true;
        return false;
    }
    return ran>0;
}
}
