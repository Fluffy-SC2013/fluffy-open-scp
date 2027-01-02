#pragma once
#include "sdk_capture_wire.h"
#include <string>
#include <utility>
namespace frame_export {
using Microsoft::WRL::ComPtr;
using Owner=city_vk::Remote::Owner;

struct Publisher {
    struct Slot {
        ComPtr<ID3D12CommandAllocator> allocator;
        ComPtr<ID3D12GraphicsCommandList> list;
        UINT64 fence=0;
    } cmd[slots];
    ComPtr<ID3D12Resource> pixels;
    ComPtr<ID3D12Fence> done;
    Owner child,wake,doneEvent;
    Wire* wire=nullptr;
    LONG serial=0;
    UINT64 plane=0,lastFrame=0,firstMs=0,awaitingSince=0;
    bool connected=false,sceneSent=false;
    LONG awaitingSession=0;
    unsigned firstSlot=slots;
    static constexpr UINT64 firstFrameTimeoutMs=8000;
    bool open(ID3D12Device* device,UINT w,UINT h){
        if(!ReadAcquire(&installed) || !valid(w,h))return false;
        wchar_t path[1024]{};
        const auto length=GetModuleFileNameW(nullptr,path,_countof(path));
        if(!length || length>=_countof(path))return false;
        auto base=wcsrchr(path,L'\\');
#ifdef OPENSCP_SCENE116
        constexpr auto image=L"Capture116.exe";
#else
        constexpr auto image=L"Capture86.exe";
#endif
        if(!base || wcscpy_s(base+1,_countof(path)-(base+1-path),image))return false;
        Owner file,mem,fence,map,parent;
        file.h=CreateFileW(path,GENERIC_READ,FILE_SHARE_READ,nullptr,OPEN_EXISTING,FILE_ATTRIBUTE_NORMAL,nullptr);
        if(!city_vk::Remote::verified(file.h,OPENSCP_CAPTURE86))return false;
        const UINT pitch=pitchFor(w);
        plane=(UINT64(pitch)*h+511)&~511ull;
        D3D12_RESOURCE_DESC desc{};
        desc.Dimension=D3D12_RESOURCE_DIMENSION_BUFFER;
        desc.Width=plane*slots;
        desc.Height=desc.SampleDesc.Count=1;
        desc.DepthOrArraySize=desc.MipLevels=1;
        desc.Layout=D3D12_TEXTURE_LAYOUT_ROW_MAJOR;
        D3D12_HEAP_PROPERTIES props{};props.Type=D3D12_HEAP_TYPE_DEFAULT;
        if(FAILED(device->CreateCommittedResource(&props,D3D12_HEAP_FLAG_SHARED,&desc,D3D12_RESOURCE_STATE_COMMON,
                                                  nullptr,IID_PPV_ARGS(&pixels))) ||
           FAILED(device->CreateFence(0,D3D12_FENCE_FLAG_SHARED,IID_PPV_ARGS(&done))))return false;
        doneEvent.h=CreateEventW(nullptr,FALSE,FALSE,nullptr);
        if(!doneEvent.h)return false;
        for(auto& s:cmd){
            if(FAILED(device->CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT,IID_PPV_ARGS(&s.allocator))) ||
               FAILED(device->CreateCommandList(0,D3D12_COMMAND_LIST_TYPE_DIRECT,s.allocator.Get(),nullptr,
                                                 IID_PPV_ARGS(&s.list))) || FAILED(s.list->Close()))return false;
            s.fence=0;
        }
        SECURITY_ATTRIBUTES sa{sizeof(sa),nullptr,TRUE};
        auto self=GetCurrentProcess();
        map.h=CreateFileMappingW(INVALID_HANDLE_VALUE,&sa,PAGE_READWRITE,0,sizeof(Wire),nullptr);
        wake.h=CreateEventW(&sa,FALSE,FALSE,nullptr);
        if(!map.h || !wake.h || FAILED(device->CreateSharedHandle(pixels.Get(),&sa,GENERIC_ALL,nullptr,&mem.h)) ||
           FAILED(device->CreateSharedHandle(done.Get(),&sa,GENERIC_ALL,nullptr,&fence.h)) ||
           !DuplicateHandle(self,self,self,&parent.h,SYNCHRONIZE|PROCESS_QUERY_LIMITED_INFORMATION,TRUE,0))return false;
        wire=static_cast<Wire*>(MapViewOfFile(map.h,FILE_MAP_WRITE,0,0,sizeof(Wire)));
        if(!wire)return false;
        wire->magic=version;wire->width=w;wire->height=h;wire->pitch=pitch;wire->adapter=device->GetAdapterLuid();
        HANDLE handles[]={map.h,mem.h,fence.h,parent.h,wake.h};
        SIZE_T n=0;
        InitializeProcThreadAttributeList(nullptr,1,0,&n);
        std::unique_ptr<BYTE[]> data(new(std::nothrow) BYTE[n]);
        if(!data)return false;
        STARTUPINFOEXW si{};si.StartupInfo.cb=sizeof(si);
        si.lpAttributeList=reinterpret_cast<LPPROC_THREAD_ATTRIBUTE_LIST>(data.get());
        if(!InitializeProcThreadAttributeList(si.lpAttributeList,1,0,&n))return false;
        PROCESS_INFORMATION pi{};
        wchar_t args[192]{};
        swprintf_s(args,L"%ls --frames-v1 %u %u %u %u %u",image,HandleToULong(map.h),HandleToULong(mem.h),
                   HandleToULong(fence.h),HandleToULong(parent.h),HandleToULong(wake.h));
        bool ok=UpdateProcThreadAttribute(si.lpAttributeList,0,PROC_THREAD_ATTRIBUTE_HANDLE_LIST,handles,
                                          sizeof(handles),nullptr,nullptr) &&
            CreateProcessW(path,args,nullptr,nullptr,TRUE,CREATE_NO_WINDOW|EXTENDED_STARTUPINFO_PRESENT,
                           nullptr,nullptr,&si.StartupInfo,&pi);
        DeleteProcThreadAttributeList(si.lpAttributeList);
        SetHandleInformation(wake.h,HANDLE_FLAG_INHERIT,0);
        if(!ok)return false;
        child.h=pi.hProcess;
        CloseHandle(pi.hThread);
        return true;
    }
    bool busy() const {
        if(!done || !serial)return false;
        const auto completed=done->GetCompletedValue();
        return completed!=UINT64_MAX && completed<UINT64(serial);
    }
    void stopMovie(){
        if(wire && ReadAcquire(&wire->movie)){
            InterlockedExchange64(&wire->stoppedAt,clockMs());
            InterlockedExchange(&wire->movie,0);
            SetEvent(wake.h);
        }
    }
    void beginShutdown(){
        if(connected)resetRequests();
        connected=false;
        awaitingSession=0;
        awaitingSince=0;
        if(wire){
            stopMovie();
            InterlockedExchange(&wire->quit,1);
            if(wake.h)SetEvent(wake.h);
        }
    }
    void drainGpu(DWORD budgetMs=2000){
        if(!done || !serial)return;
        const UINT64 target=UINT64(serial);
        const auto completed=done->GetCompletedValue();
        if(completed==UINT64_MAX || completed>=target)return;
        if(doneEvent.h && SUCCEEDED(done->SetEventOnCompletion(target,doneEvent.h)))
            WaitForSingleObject(doneEvent.h,budgetMs);
    }
    ~Publisher(){
        beginShutdown();
        // Wait for submitted capture copies before releasing D3D12 allocators,
        // shared buffer, or fence. Child keeps its own handle to the wire map.
        drainGpu(2000);
        if(child.h)WaitForSingleObject(child.h,2000);
        if(wire){
            UnmapViewOfFile(wire);
            wire=nullptr;
        }
    }
    void disconnect(){
        InterlockedExchange(&captureDenied,1);
        beginShutdown();
    }
    bool service(){
        if(!wire || !child.h || ReadAcquire(&wire->quit))return false;
        if(ReadAcquire(&wire->ready)!=1 || WaitForSingleObject(child.h,0)!=WAIT_TIMEOUT){
            if(connected)disconnect();
            else if(WaitForSingleObject(child.h,0)!=WAIT_TIMEOUT || ReadAcquire(&wire->ready)<0)
                InterlockedExchange(&captureDenied,1);
            return false;
        }
        if(!connected){
            connected=true;
            InterlockedExchange(&captureDenied,0);
            InterlockedExchange(&available,1);
        }
        if(ReadAcquire(&wire->saved) && TryAcquireSRWLockExclusive(&noticeLock)){
            memcpy(notice,wire->filename,sizeof(notice));
            notice[_countof(notice)-1]=0;
            InterlockedExchange(&wire->saved,0);
            ReleaseSRWLockExclusive(&noticeLock);
        }
        const LONG failed=InterlockedExchange(&wire->failed,0);
        if(failed){
            InterlockedCompareExchange(&recording,0,failed);
            if(awaitingSession==failed){awaitingSession=0;awaitingSince=0;}
        }
        checkFirstFrame(clockMs());
        if(!ReadAcquire(&recording))stopMovie();
        return true;
    }
    void checkFirstFrame(UINT64 now){
        // Start the deadline even when no compatible frame can be queued.
        // A stop/restart invalidates both the previous slot and its timeout.
        const LONG requested=ReadAcquire(&recording);
        if(!requested || requested==ReadAcquire(&received)){
            awaitingSession=0;
            return;
        }
        if(awaitingSession!=requested){
            awaitingSession=requested;
            awaitingSince=now;
            firstSlot=slots;
        }
        if(firstSlot<slots && !ReadAcquire(&wire->ring[firstSlot].sequence)){
            if(ReadAcquire(&recording)==awaitingSession)
                InterlockedExchange(&received,awaitingSession);
            awaitingSession=0;
        }else if(now-awaitingSince>=firstFrameTimeoutMs){
            if(InterlockedCompareExchange(&recording,0,awaitingSession)==awaitingSession)
                InterlockedIncrement(&firstFrameFailed);
            awaitingSession=0;
        }
    }

    // Never wait for the reader. A screenshot has separate slots even when
    // every video buffer is busy. An async return is read from the actual
    // surface, never from an unconfirmed Vulkan output plane.
    void offer(IDirect3DDevice9On12* provider,IDirect3DSurface9* surface,ID3D12CommandQueue* queue,
               bool scene,ID3D12Resource* resolved=nullptr,UINT64 offset=0){
        if(!service())return;
        auto& pending=scene?photoScene:photoHud;
        LONG session=ReadAcquire(&recording);
        const bool photoDue=ReadAcquire(&pending)>0;
        bool videoDue=session && (session<0)==scene;
        if(!photoDue && !videoDue)return;
        const auto now=clockMs();
        if(videoDue && wire->movie!=session){
            firstMs=now;lastFrame=UINT64_MAX;
            InterlockedExchange(&wire->movie,session);
        }
        const UINT64 frame=((now-firstMs)*60+500)/1000;
        if(videoDue && frame==lastFrame)videoDue=false;
        if(!photoDue && !videoDue)return;
        unsigned photoSlot=slots,videoSlot=slots;
        if(photoDue)for(unsigned i=videoSlots;i<slots;++i)
            if(!ReadAcquire(&wire->ring[i].sequence)){photoSlot=i;break;}
        if(videoDue)for(unsigned i=0;i<videoSlots;++i)
            if(!ReadAcquire(&wire->ring[i].sequence)){videoSlot=i;break;}
        if(photoSlot==slots && videoSlot==slots)return;
        auto& s=cmd[videoSlot!=slots?videoSlot:photoSlot];
        if(s.fence){
            const auto completed=done->GetCompletedValue();
            if(completed==UINT64_MAX){disconnect();return;}
            if(completed<s.fence)return;
        }
        if(FAILED(s.allocator->Reset()) || FAILED(s.list->Reset(s.allocator.Get(),nullptr))){disconnect();return;}
        ComPtr<ID3D12Resource> color;
        D3D12_RESOURCE_BARRIER barrier{};
        DXGI_FORMAT format{};
        if(!resolved){
            if(!surface || FAILED(provider->UnwrapUnderlyingResource(surface,queue,IID_PPV_ARGS(&color)))){
                s.list->Close();return;
            }
            const auto desc=color->GetDesc();
            format=desc.Format;
            if(desc.Width!=wire->width || desc.Height!=wire->height || desc.SampleDesc.Count!=1 ||
               (format!=DXGI_FORMAT_B8G8R8A8_UNORM && format!=DXGI_FORMAT_B8G8R8X8_UNORM)){
                // Skip a transient surface mismatch without killing Capture86.
                provider->ReturnUnderlyingResource(surface,0,nullptr,nullptr);
                s.list->Close();return;
            }
            barrier.Type=D3D12_RESOURCE_BARRIER_TYPE_TRANSITION;
            barrier.Transition={color.Get(),0,D3D12_RESOURCE_STATE_COMMON,D3D12_RESOURCE_STATE_COPY_SOURCE};
            s.list->ResourceBarrier(1,&barrier);
        }
        for(auto i:{videoSlot,photoSlot})if(i!=slots){
            if(resolved)s.list->CopyBufferRegion(pixels.Get(),i*plane,resolved,offset,UINT64(wire->pitch)*wire->height);
            else{
                D3D12_TEXTURE_COPY_LOCATION src{},dst{};
                src.pResource=color.Get();src.Type=D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
                dst.pResource=pixels.Get();dst.Type=D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
                dst.PlacedFootprint={i*plane,{format,wire->width,wire->height,1,wire->pitch}};
                s.list->CopyTextureRegion(&dst,0,0,0,&src,nullptr);
            }
        }
        if(color){
            std::swap(barrier.Transition.StateAfter,barrier.Transition.StateBefore);
            s.list->ResourceBarrier(1,&barrier);
        }
        bool ok=SUCCEEDED(s.list->Close());
        LONG last=serial+int(videoSlot!=slots)+int(photoSlot!=slots);
        UINT64 fenceValue=UINT64(last);
        if(ok){
            ID3D12CommandList* batch=s.list.Get();
            queue->ExecuteCommandLists(1,&batch);
            ok=SUCCEEDED(queue->Signal(done.Get(),fenceValue));
            if(ok)s.fence=fenceValue;
        }
        if(color){
            auto fence=done.Get();
            if(FAILED(provider->ReturnUnderlyingResource(surface,ok?1:0,ok?&fenceValue:nullptr,ok?&fence:nullptr)))ok=false;
        }
        if(!ok){disconnect();return;}
        for(auto i:{videoSlot,photoSlot})if(i!=slots){
            auto& p=wire->ring[i];
            p.timeMs=now;
            p.session=i==videoSlot?session:0;
            InterlockedExchange(&p.sequence,++serial);
        }
        if(videoSlot!=slots){
            lastFrame=frame;
            if(session!=ReadAcquire(&received) && session==ReadAcquire(&recording) &&
               (session!=awaitingSession || firstSlot==slots)){
                if(session!=awaitingSession){
                    awaitingSession=session;
                    awaitingSince=now;
                }
                firstSlot=videoSlot;
            }
        }
        if(photoSlot!=slots)InterlockedDecrement(&pending);
        SetEvent(wake.h);
    }
};
}
