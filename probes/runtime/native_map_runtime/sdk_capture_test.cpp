// Independent x86/x64 research harness. Synthetic surfaces only, no game code,
// input listener, desktop capture, audio or changes to a running installation.
// Build twice in an isolated directory alongside the pinned Skyline worker.
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <d3d12.h>
#include <dxgi1_4.h>
#include <wrl/client.h>
#include <cstdio>
#include <cassert>
#include <algorithm>
#include <cmath>
#include <cstdint>
#include <vector>
#include <chrono>
#include <memory>
#include <string>
#include <thread>
using Microsoft::WRL::ComPtr;
using Clock=std::chrono::steady_clock;
using Ms=std::chrono::duration<double,std::milli>;
#ifdef NDEBUG
#error This independent test requires assertions.
#endif
constexpr int frames=240;
constexpr UINT testWidth=1920,testHeight=1080,testStride=testWidth*4,testBytes=testStride*testHeight;
constexpr LONG testCapacity=4;
constexpr LONG stillSlot=testCapacity-1;
struct Control {
    LUID adapter;
    volatile LONG ready,stop;
    struct Request {volatile LONG seq;LONG frame;} slots[testCapacity];
};
static_assert(sizeof(Control)==48 && sizeof(LUID)==8);
static void check(HRESULT hr){
    if(FAILED(hr)){fprintf(stderr,"HRESULT %08lX\n",DWORD(hr));abort();}
}
static long long ticks(){LARGE_INTEGER t;QueryPerformanceCounter(&t);return t.QuadPart;}
static double elapsed(long long t){
    LARGE_INTEGER f;QueryPerformanceFrequency(&f);return (ticks()-t)*1000./f.QuadPart;
}
static ComPtr<ID3D12Resource> makeBuffer(ID3D12Device* dev,bool readback){
    D3D12_HEAP_PROPERTIES props{};
    props.Type=readback?D3D12_HEAP_TYPE_READBACK:D3D12_HEAP_TYPE_DEFAULT;
    D3D12_RESOURCE_DESC desc{};
    desc.Dimension=D3D12_RESOURCE_DIMENSION_BUFFER;
    desc.Width=readback?testBytes:UINT64(testBytes)*testCapacity;
    desc.Height=desc.SampleDesc.Count=1;
    desc.DepthOrArraySize=desc.MipLevels=1;
    desc.Layout=D3D12_TEXTURE_LAYOUT_ROW_MAJOR;
    ComPtr<ID3D12Resource> buf;
    check(dev->CreateCommittedResource(&props,readback?D3D12_HEAP_FLAG_NONE:D3D12_HEAP_FLAG_SHARED,
        &desc,readback?D3D12_RESOURCE_STATE_COPY_DEST:D3D12_RESOURCE_STATE_COMMON,nullptr,IID_PPV_ARGS(&buf)));
    return buf;
}
struct Commands {
    ComPtr<ID3D12CommandAllocator> alloc;
    ComPtr<ID3D12GraphicsCommandList> list;
    void init(ID3D12Device* dev){
        check(dev->CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT,IID_PPV_ARGS(&alloc)));
        check(dev->CreateCommandList(0,D3D12_COMMAND_LIST_TYPE_DIRECT,alloc.Get(),nullptr,IID_PPV_ARGS(&list)));
        check(list->Close());
    }
    void reset(){check(alloc->Reset());check(list->Reset(alloc.Get(),nullptr));}
    void submit(ID3D12CommandQueue* queue,ID3D12Fence* signal,UINT64 value){
        check(list->Close());
        ID3D12CommandList* data=list.Get();queue->ExecuteCommandLists(1,&data);
        check(queue->Signal(signal,value));
    }
};
#ifdef _WIN64
#include <wincodec.h>
#pragma comment(lib,"windowscodecs.lib")
#pragma comment(lib,"ole32.lib")
static void savePng(BYTE* data){
    ComPtr<IWICImagingFactory> factory;
    check(CoCreateInstance(CLSID_WICImagingFactory,nullptr,CLSCTX_INPROC_SERVER,IID_PPV_ARGS(&factory)));
    ComPtr<IWICStream> stream;
    check(factory->CreateStream(&stream));
    check(stream->InitializeFromFilename(L"frame.png",GENERIC_WRITE));
    ComPtr<IWICBitmapEncoder> encoder;
    check(factory->CreateEncoder(GUID_ContainerFormatPng,nullptr,&encoder));
    check(encoder->Initialize(stream.Get(),WICBitmapEncoderNoCache));
    ComPtr<IWICBitmapFrameEncode> frame;
    check(encoder->CreateNewFrame(&frame,nullptr));check(frame->Initialize(nullptr));
    check(frame->SetSize(testWidth,testHeight));
    auto format=GUID_WICPixelFormat24bppBGR;
    check(frame->SetPixelFormat(&format));assert(format==GUID_WICPixelFormat24bppBGR);
    ComPtr<IWICBitmap> pixels;
    check(factory->CreateBitmapFromMemory(testWidth,testHeight,GUID_WICPixelFormat32bppBGR,testStride,testBytes,data,&pixels));
    ComPtr<IWICFormatConverter> converted;
    check(factory->CreateFormatConverter(&converted));
    check(converted->Initialize(pixels.Get(),format,WICBitmapDitherTypeNone,nullptr,0,WICBitmapPaletteTypeCustom));
    check(frame->WriteSource(converted.Get(),nullptr));check(frame->Commit());check(encoder->Commit());
}
// Only the 64-bit consumer owns a CPU-accessible staging allocation. In this
// test its stdout is connected directly to a Vulkan Video encoder by the runner.
int wmain(int argc,wchar_t** argv){
    assert(argc==7);
    check(CoInitializeEx(nullptr,COINIT_MULTITHREADED));
    auto handle=[&](int i){return ULongToHandle(wcstoul(argv[i],nullptr,10));};
    auto c=static_cast<Control*>(MapViewOfFile(handle(1),FILE_MAP_WRITE,0,0,sizeof(Control)));
    assert(c);
    ComPtr<IDXGIFactory4> factory;
    ComPtr<IDXGIAdapter1> adapter;
    check(CreateDXGIFactory1(IID_PPV_ARGS(&factory)));
    check(factory->EnumAdapterByLuid(c->adapter,IID_PPV_ARGS(&adapter)));
    ComPtr<ID3D12Device> dev;
    check(D3D12CreateDevice(adapter.Get(),D3D_FEATURE_LEVEL_11_0,IID_PPV_ARGS(&dev)));
    ComPtr<ID3D12Resource> buffer;
    ComPtr<ID3D12Fence> pending,done;
    ComPtr<ID3D12CommandQueue> queue;
    check(dev->OpenSharedHandle(handle(2),IID_PPV_ARGS(&buffer)));
    check(dev->OpenSharedHandle(handle(3),IID_PPV_ARGS(&pending)));
    assert(buffer->GetDesc().Width==UINT64(testBytes)*testCapacity);
    D3D12_COMMAND_QUEUE_DESC q{};
    check(dev->CreateCommandQueue(&q,IID_PPV_ARGS(&queue)));
    check(dev->CreateFence(0,D3D12_FENCE_FLAG_NONE,IID_PPV_ARGS(&done)));
    auto videoStage=makeBuffer(dev.Get(),true);
    auto photoStage=makeBuffer(dev.Get(),true);
    auto event=CreateEventW(nullptr,FALSE,FALSE,nullptr);assert(event);
    Commands commands;commands.init(dev.Get());
    HANDLE waits[]={handle(4),handle(5)};
    LONG count=0,shots=0,repeated=0,consumed=0;
    std::thread png;
    std::vector<BYTE> photo;
    if(wcstoul(argv[6],nullptr,10))photo.resize(testBytes);
    InterlockedExchange(&c->ready,1);
    auto start=ticks();
    auto writeFrame=[&](BYTE* pixels){
        DWORD n=0;
        return WriteFile(GetStdHandle(STD_OUTPUT_HANDLE),pixels,testBytes,&n,nullptr) && n==testBytes;
    };
    auto holdLast=[&](LONG until){
        if(count==until)return true;
        if(!count || count>until || until>frames)return false;
        void* map=nullptr;D3D12_RANGE read{0,testBytes},none{};
        check(videoStage->Map(0,&read,&map));
        while(count<until && writeFrame(static_cast<BYTE*>(map))){
            ++repeated;
            ++count;
        }
        videoStage->Unmap(0,&none);
        return count==until;
    };
    LONG next=1;
    for(;;){
        const bool stopping=ReadAcquire(&c->stop)!=0;
        const LONG best=next;
        LONG choice=-1;
        for(LONG i=0;i<testCapacity;++i){
            auto seq=ReadAcquire(&c->slots[i].seq);
            if(seq==best){choice=i;break;}
        }
        if(choice<0){
            if(stopping){
                // A saturated ring can also lose the last presentation. No
                // subsequent packet will supply its missing timestamp.
                if(!holdLast(frames))return 5;
                break;
            }
            if(WaitForMultipleObjects(2,waits,FALSE,5000)!=WAIT_OBJECT_0+1)break;
            continue;
        }
        ++next;
        auto& item=c->slots[choice];
        const LONG frame=item.frame;
        if(choice!=stillSlot && !holdLast(frame))return 5;
        auto& stage=choice==stillSlot?photoStage:videoStage;
        check(pending->SetEventOnCompletion(best,event));
        assert(WaitForSingleObject(event,3000)==WAIT_OBJECT_0);
        commands.reset();
        commands.list->CopyBufferRegion(stage.Get(),0,buffer.Get(),UINT64(choice)*testBytes,testBytes);
        commands.submit(queue.Get(),done.Get(),best);
        check(done->SetEventOnCompletion(best,event));
        assert(WaitForSingleObject(event,3000)==WAIT_OBJECT_0);
        InterlockedExchange(&item.seq,0);
        void* map=nullptr;D3D12_RANGE read{0,testBytes};check(stage->Map(0,&read,&map));
        auto pixels=static_cast<BYTE*>(map);
        if(choice==stillSlot){
            assert(!png.joinable() && !photo.empty());
            memcpy(photo.data(),pixels,testBytes);
            png=std::thread([&]{auto t=ticks();savePng(photo.data());fprintf(stderr,"PNG worker %.3f ms\n",elapsed(t));});
            ++shots;
        }else{
            // A raw frame pipe carries no timestamps. Fill missed presentation
            // slots only on the sink side so a stall never speeds up the clip.
            assert(count==frame && frame<frames);
            if(!writeFrame(pixels))return 5;
            ++count;
            ++consumed;
            if(frame==86 && GetEnvironmentVariableW(L"STALL_CAPTURE",nullptr,0))Sleep(200);
        }
        D3D12_RANGE none{};stage->Unmap(0,&none);
    }
    if(png.joinable())png.join();
    fprintf(stderr,"x64 video=%ld shots=%ld consumed=%ld repeated=%ld elapsed=%.1f ms\n",count,shots,consumed,repeated,elapsed(start));
    CloseHandle(event);
    return 0;
}
#else
#include <d3d9.h>
#define OPENSCP_SKYLINE_FENCE 1
#define OPENSCP_SKYLINE_UNIFIED 1
#define OPENSCP_SKYLINE_MEMORY 1
#define OPENSCP_SKYLINE_VULKAN 1
#define OPENSCP_SCENE74 1
#define OPENSCP_SCENE84 1
#define OPENSCP_SKYLINE_WORKER64 "7ec0d6882a47e60dbeec6020b04f51db71ebcb26610f26df82665cd14cacf812"
#include "sdk_vulkan.h"
extern "C" __declspec(dllexport) DWORD NvOptimusEnablement=1;
extern "C" void sdkTrimLoadCaches(){}
extern "C" bool authoredMapActive(){return true;}
extern "C" LONG sdkCityRenderEpoch(){return 1;}
extern "C" bool sdkConsumePendingEvict(){return false;}
static UINT available(){sdk_va::Headroom h{};assert(sdk_va::queryTotals(&h));return h.availVirtualMiB;}
struct Producer {
    Control* c=nullptr;
    ComPtr<ID3D12Fence> signal;
    ComPtr<ID3D12Resource> shared;
    Commands slots[testCapacity];
    HANDLE wake=nullptr,child=nullptr;
    LONG serial=0;
    void init(ID3D12Device* dev){
        shared=makeBuffer(dev,false);
        for(auto& slot:slots)slot.init(dev);
        check(dev->CreateFence(0,D3D12_FENCE_FLAG_SHARED,IID_PPV_ARGS(&signal)));
        SECURITY_ATTRIBUTES sa{sizeof(sa),nullptr,TRUE};
        HANDLE map=CreateFileMappingW(INVALID_HANDLE_VALUE,&sa,PAGE_READWRITE,0,sizeof(Control),nullptr);
        c=static_cast<Control*>(MapViewOfFile(map,FILE_MAP_WRITE,0,0,sizeof(Control)));assert(c);
        c->adapter=dev->GetAdapterLuid();
        HANDLE surface=nullptr,fence=nullptr,owner=nullptr;
        check(dev->CreateSharedHandle(shared.Get(),&sa,GENERIC_ALL,nullptr,&surface));
        check(dev->CreateSharedHandle(signal.Get(),&sa,GENERIC_ALL,nullptr,&fence));
        auto self=GetCurrentProcess();
        assert(DuplicateHandle(self,self,self,&owner,SYNCHRONIZE,TRUE,0));
        wake=CreateEventW(&sa,FALSE,FALSE,nullptr);assert(wake);
        wchar_t cmd[256]{};
        swprintf_s(cmd,L"sink.exe %u %u %u %u %u 1",HandleToULong(map),HandleToULong(surface),
            HandleToULong(fence),HandleToULong(owner),HandleToULong(wake));
        STARTUPINFOW info{};info.cb=sizeof(info);info.dwFlags=STARTF_USESTDHANDLES;
        info.hStdOutput=GetStdHandle(STD_OUTPUT_HANDLE);info.hStdError=GetStdHandle(STD_ERROR_HANDLE);
        assert(SetHandleInformation(info.hStdOutput,HANDLE_FLAG_INHERIT,HANDLE_FLAG_INHERIT));
        assert(SetHandleInformation(info.hStdError,HANDLE_FLAG_INHERIT,HANDLE_FLAG_INHERIT));
        PROCESS_INFORMATION pi{};
        wchar_t path[1024]{};
        DWORD len=GetModuleFileNameW(nullptr,path,_countof(path));
        assert(len && len<_countof(path));
        auto file=wcsrchr(path,L'\\');assert(file);
        wcscpy_s(file+1,_countof(path)-(file+1-path),L"sink.exe");
        assert(CreateProcessW(path,cmd,nullptr,nullptr,TRUE,CREATE_NO_WINDOW,nullptr,nullptr,&info,&pi));
        child=pi.hProcess;
        for(auto h:{map,surface,fence,owner,pi.hThread})CloseHandle(h);
        auto start=ticks();
        while(!ReadAcquire(&c->ready)){assert(WaitForSingleObject(child,1)==WAIT_TIMEOUT && elapsed(start)<8000);}
        fprintf(stderr,"x64 initialization %.1f ms\n",elapsed(start));
    }
    // The frame source never waits on the sink, the PNG encoder or disk.
    bool send(IDirect3DDevice9On12* provider,IDirect3DSurface9* surface,city_vk::Resolve& vk,LONG frame,bool photo){
        LONG i=photo?stillSlot:0;
        while(i<(photo?testCapacity:stillSlot) && ReadAcquire(&c->slots[i].seq))++i;
        if(i==(photo?testCapacity:stillSlot))return false;
        auto& cmd=slots[i];cmd.reset();
        auto queue=vk.queue.Get();
        if(!surface){
            // Synthetic full-frame SDR, successful synchronous resolve only.
            // This copy follows the return copy and precedes the next input
            // on the same queue. No additional D3D9 checkout or CPU readback.
            assert(vk.outputStride==testStride && vk.width==testWidth && vk.height==testHeight);
            cmd.list->CopyBufferRegion(shared.Get(),UINT64(i)*testBytes,vk.buffer.Get(),
                                       vk.outputOffset,testBytes);
            cmd.submit(queue,signal.Get(),++serial);
        }else{
            captureHud(provider,surface,queue,i,cmd);
        }
        c->slots[i].frame=frame;
        InterlockedExchange(&c->slots[i].seq,serial);SetEvent(wake);
        return true;
    }
    void captureHud(IDirect3DDevice9On12* provider,IDirect3DSurface9* surface,
                    ID3D12CommandQueue* queue,LONG i,Commands& cmd){
        ComPtr<ID3D12Resource> color;
        check(provider->UnwrapUnderlyingResource(surface,queue,IID_PPV_ARGS(&color)));
        auto desc=color->GetDesc();
        assert(desc.Width==testWidth && desc.Height==testHeight && desc.SampleDesc.Count==1 &&
            (desc.Format==DXGI_FORMAT_B8G8R8A8_UNORM || desc.Format==DXGI_FORMAT_B8G8R8X8_UNORM));
        D3D12_TEXTURE_COPY_LOCATION src{},dst{};
        src.pResource=color.Get();src.Type=D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
        dst.pResource=shared.Get();dst.Type=D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
        dst.PlacedFootprint={UINT64(i)*testBytes,{desc.Format,testWidth,testHeight,1,testStride}};
        D3D12_RESOURCE_BARRIER b{};
        b.Type=D3D12_RESOURCE_BARRIER_TYPE_TRANSITION;
        b.Transition={color.Get(),0,D3D12_RESOURCE_STATE_COMMON,D3D12_RESOURCE_STATE_COPY_SOURCE};
        cmd.list->ResourceBarrier(1,&b);
        cmd.list->CopyTextureRegion(&dst,0,0,0,&src,nullptr);
        std::swap(b.Transition.StateAfter,b.Transition.StateBefore);
        cmd.list->ResourceBarrier(1,&b);
        UINT64 n=++serial;
        cmd.submit(queue,signal.Get(),n);
        auto f=signal.Get();
        check(provider->ReturnUnderlyingResource(surface,1,&n,&f));
    }
    void finish(){
        InterlockedExchange(&c->stop,1);SetEvent(wake);
        assert(WaitForSingleObject(child,10000)==WAIT_OBJECT_0);
        DWORD code=1;assert(GetExitCodeProcess(child,&code) && code==0);
        CloseHandle(child);CloseHandle(wake);UnmapViewOfFile(c);
    }
};
int main(){
    D3D9ON12_ARGS args{};args.Enable9On12=TRUE;
    ComPtr<IDirect3D9> factory;factory.Attach(Direct3DCreate9On12(32,&args,1));assert(factory);
    D3DPRESENT_PARAMETERS pp{};pp.Windowed=TRUE;pp.SwapEffect=D3DSWAPEFFECT_DISCARD;
    pp.BackBufferWidth=pp.BackBufferHeight=1;pp.hDeviceWindow=GetDesktopWindow();
    ComPtr<IDirect3DDevice9> dev;
    check(factory->CreateDevice(0,D3DDEVTYPE_HAL,pp.hDeviceWindow,
          D3DCREATE_HARDWARE_VERTEXPROCESSING|D3DCREATE_MULTITHREADED,&pp,&dev));
    ComPtr<IDirect3DDevice9On12> provider;check(dev.As(&provider));
    ComPtr<ID3D12Device> device;check(provider->GetD3D12Device(IID_PPV_ARGS(&device)));
    ComPtr<IDirect3DSurface9> target;
    check(dev->CreateRenderTarget(testWidth,testHeight,D3DFMT_A8R8G8B8,D3DMULTISAMPLE_NONE,0,FALSE,&target,nullptr));
    city_vk::Resolve vk;
    int status=vk.init(device.Get(),testWidth,testHeight);
    assert(!status);auto start=ticks();
    while(vk.creationResult()>0 || !vk.remote.state()){assert(elapsed(start)<12000);Sleep(2);}
    assert(vk.remote.state()==1);
    Producer producer;producer.init(device.Get());
    auto draw=[&](int i){
        check(dev->ColorFill(target.Get(),nullptr,0xff182433u));
        for(int j=0;j<96;++j){
            LONG x=(j*131+i*7)%1852,y=(j*227+i*2)%1000;
            RECT r{x,y,x+62,y+64};
            check(dev->ColorFill(target.Get(),&r,0xff000000u|((0x4c98beu*(j+1))&0xffffff)));
        }
        return vk.run(provider.Get(),target.Get(),false);
    };
    for(int i=0;i<12;++i){assert(draw(i)>=0);Sleep(5);}
    std::vector<void*> reservations;
    if(GetEnvironmentVariableW(L"LIMIT_VA",nullptr,0)){
        for(UINT mb:{64u,16u,4u,1u})while(available()>=184+mb){
            auto p=VirtualAlloc(nullptr,mb<<20,MEM_RESERVE,PAGE_NOACCESS);
            if(!p)break;
            reservations.push_back(p);
        }
    }
    if(GetEnvironmentVariableW(L"FRAGMENT_VA",nullptr,0)){
        for(uintptr_t at=0;;){
            MEMORY_BASIC_INFORMATION region{};
            if(!VirtualQuery(reinterpret_cast<void*>(at),&region,sizeof(region)))break;
            auto next=uintptr_t(region.BaseAddress)+region.RegionSize;
            if(next<=at)break;
            if(region.State==MEM_FREE && region.RegionSize>(5u<<20)){
                auto slot=(at+0xffffu+(4u<<20))&~0xffffu;
                auto p=VirtualAlloc(reinterpret_cast<void*>(slot),65536,MEM_RESERVE,PAGE_NOACCESS);
                if(p){reservations.push_back(p);next=slot+65536;}
            }
            at=next;
        }
        assert(!VirtualAlloc(nullptr,testBytes,MEM_RESERVE,PAGE_NOACCESS));
        fprintf(stderr,"x86 cannot reserve %u bytes after warmup\n",testBytes);
    }
    UINT before=available();
    const bool sceneOnly=GetEnvironmentVariableW(L"SCENE_ONLY",nullptr,0)!=0;
    const bool omitLast=GetEnvironmentVariableW(L"STALL_CAPTURE",nullptr,0)!=0;
    std::vector<double> costs;costs.reserve(frames);
    unsigned resolved=0,dropped=0;
    auto base=Clock::now();
    for(int i=0;i<frames;++i){
        std::this_thread::sleep_until(base+std::chrono::microseconds(1000000LL*i/60));
        int result=draw(i);assert(result>=0);resolved+=result==1;
        // A white stripe acts as a HUD. The still is before it, video after.
        if(i==90){
            if(GetEnvironmentVariableW(L"FRAGMENT_VA",nullptr,0))
                assert(!VirtualAlloc(nullptr,testBytes,MEM_RESERVE,PAGE_NOACCESS));
            auto t=ticks();
            assert(producer.send(provider.Get(),result==1?nullptr:target.Get(),vk,i,true));
            fprintf(stderr,"photo submit %.3f ms\n",elapsed(t));
        }
        RECT hud{0,0,LONG(testWidth),18};
        if(!sceneOnly)check(dev->ColorFill(target.Get(),&hud,0xffffffffu));
        if(omitLast && i+1==frames){++dropped;continue;}
        auto t=ticks();
        if(!producer.send(provider.Get(),sceneOnly && result==1?nullptr:target.Get(),vk,i,false))++dropped;
        else costs.push_back(elapsed(t));
    }
    assert(costs.size() && resolved>0);
    double total=Ms(Clock::now()-base).count(),first=costs[0];
    std::sort(costs.begin(),costs.end());
    fprintf(stderr,"x86 VA %u -> %u MiB, frames=%d skyline=%u sent=%zu dropped=%u elapsed=%.1f ms\n",
            before,available(),frames,resolved,costs.size(),dropped,total);
    fprintf(stderr,"video submit ms first=%.3f p50=%.3f p95=%.3f p99=%.3f max=%.3f\n",first,
        costs[costs.size()/2],costs[costs.size()*95/100],costs[costs.size()*99/100],costs.back());
    producer.finish();
    for(auto p:reservations)VirtualFree(p,0,MEM_RELEASE);
    return 0;
}
#endif
