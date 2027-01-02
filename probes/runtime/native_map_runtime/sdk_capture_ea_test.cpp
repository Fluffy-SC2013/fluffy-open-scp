// Isolated x86 caller for the actual paired x64 executable. No game code.
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <d3d9.h>
#include <d3d12.h>
#include <cassert>
#include <chrono>
#include <thread>
#include <vector>
#include "sdk_vulkan.h"
extern "C" __declspec(dllexport) DWORD NvOptimusEnablement=1;
extern "C" void sdkTrimLoadCaches(){}
extern "C" bool authoredMapActive(){return true;}
extern "C" LONG sdkCityRenderEpoch(){return 1;}
extern "C" bool sdkConsumePendingEvict(){return false;}
using Microsoft::WRL::ComPtr;
namespace captureTest { using namespace frame_export;
static void check(HRESULT hr){assert(SUCCEEDED(hr));}
static void checkFirstFrameTimeout(){
    Publisher sink;
    Wire wire{};
    sink.wire=&wire;
    InterlockedExchange(&available,1);
    const LONG failures=ReadAcquire(&firstFrameFailed);
    assert(toggle(true));
    sink.checkFirstFrame(100);
    sink.checkFirstFrame(8099);
    assert(ReadAcquire(&recording)<0 && !recordingStarted());
    sink.checkFirstFrame(8100);
    assert(!ReadAcquire(&recording) && ReadAcquire(&firstFrameFailed)==failures+1);
    assert(toggle(false));
    sink.checkFirstFrame(9000);
    sink.firstSlot=0;
    wire.ring[0].sequence=1;
    assert(toggle(false) && toggle(true));
    sink.checkFirstFrame(17001);
    assert(ReadAcquire(&recording)<0 && !recordingStarted() && sink.firstSlot==slots);
    sink.firstSlot=1;
    sink.checkFirstFrame(17002);
    assert(recordingStarted() && ReadAcquire(&firstFrameFailed)==failures+1);
    sink.wire=nullptr;
    resetRequests();
    puts("PASS no submitted frame, restart across old deadline, fresh slot confirmation");
}
static UINT availableMiB(){sdk_va::Headroom h{};assert(sdk_va::queryTotals(&h));return h.availVirtualMiB;}
static void waitIdle(Publisher& sink){
    auto deadline=GetTickCount64()+10000;
    for(;;){
        assert(sink.service() && GetTickCount64()<deadline);
        bool busy=false;
        for(auto& s:sink.wire->ring)busy|=ReadAcquire(&s.sequence)!=0;
        if(!busy)break;
        Sleep(5);
    }
}
int run(){
    assert(!photo(false) && !toggle(true));
    InterlockedExchange(&installed,1);
    D3D9ON12_ARGS args{};args.Enable9On12=TRUE;
    ComPtr<IDirect3D9> factory;factory.Attach(Direct3DCreate9On12(32,&args,1));assert(factory);
    D3DPRESENT_PARAMETERS pp{};pp.Windowed=TRUE;pp.SwapEffect=D3DSWAPEFFECT_DISCARD;
    pp.BackBufferWidth=pp.BackBufferHeight=1;pp.hDeviceWindow=GetDesktopWindow();
    ComPtr<IDirect3DDevice9> dev;
    check(factory->CreateDevice(0,D3DDEVTYPE_HAL,pp.hDeviceWindow,
          D3DCREATE_HARDWARE_VERTEXPROCESSING|D3DCREATE_MULTITHREADED,&pp,&dev));
    ComPtr<IDirect3DDevice9On12> provider;check(dev.As(&provider));
    ComPtr<ID3D12Device> device;check(provider->GetD3D12Device(IID_PPV_ARGS(&device)));
    constexpr unsigned w=1920,h=1080;
    ComPtr<IDirect3DSurface9> target;
    check(dev->CreateRenderTarget(w,h,D3DFMT_A8R8G8B8,D3DMULTISAMPLE_NONE,0,FALSE,&target,nullptr));
    HANDLE child=nullptr;
    {
        city_vk::Resolve vk;
        auto& sink=vk.capture;
        auto t=GetTickCount64();
        assert(vk.init(device.Get(),w,h)==0);
        while(vk.creationResult()>0 || !vk.remote.state() || !sink.service()){
            assert(GetTickCount64()-t<16000);
            Sleep(5);
        }
        assert(vk.creationResult()==0 && vk.remote.state()==1);
        assert(DuplicateHandle(GetCurrentProcess(),sink.child.h,GetCurrentProcess(),&child,0,FALSE,DUPLICATE_SAME_ACCESS));
        printf("ready %llu ms\n",GetTickCount64()-t);
        std::vector<void*> reservations;
        for(UINT mb:{64u,16u,4u,1u})while(availableMiB()>=184+mb){
            auto p=VirtualAlloc(nullptr,mb<<20,MEM_RESERVE,PAGE_NOACCESS);
            if(!p)break;
            reservations.push_back(p);
        }
        for(bool scene:{false,true}){
            using Clock=std::chrono::steady_clock;
            auto base=Clock::now();
            assert(toggle(scene));
            LONG session=ReadAcquire(&recording);
            assert(scene?session<0:session>0);
            unsigned before=availableMiB(),success=0;
            for(int i=0;i<150;++i){
                std::this_thread::sleep_until(base+std::chrono::microseconds(1000000LL*i/60));
                check(dev->ColorFill(target.Get(),nullptr,0xff254161u));
                LONG x=i*11;
                RECT r{x,120,x+150,420};check(dev->ColorFill(target.Get(),&r,0xffff8722u));
                if(i==40 || i==60)assert(photo(scene));
                auto result=vk.run(provider.Get(),target.Get(),false,nullptr,true);
                assert(result>=0);
                if(result>0){
                    ++success;
                    sink.offer(provider.Get(),target.Get(),vk.queue.Get(),true);
                }
                RECT hud{0,0,1920,32};check(dev->ColorFill(target.Get(),&hud,0xffffffffu));
                vk.handoff.assist();
                sink.offer(provider.Get(),target.Get(),vk.queue.Get(),false);
                assert(ReadAcquire(&recording)==session);
            }
            assert(toggle(scene) && !ReadAcquire(&recording));
            waitIdle(sink);
            printf("scene=%d resolved=%u serial=%ld free=%u -> %u MiB\n",int(scene),success,sink.serial,before,availableMiB());
            assert(success>100 && *notice && !ReadAcquire(&photoHud) && !ReadAcquire(&photoScene));
            Sleep(850);
        }
        for(auto p:reservations)VirtualFree(p,0,MEM_RELEASE);
    }
    DWORD code=0;
    assert(WaitForSingleObject(child,30000)==WAIT_OBJECT_0 && GetExitCodeProcess(child,&code) && code==0);
    CloseHandle(child);
    assert(!ReadAcquire(&available));
    puts("PASS C and V: external worker, two modes, two sessions, drain and disconnect"); return 0;
}
}
int main(){captureTest::checkFirstFrameTimeout();return captureTest::run();}
