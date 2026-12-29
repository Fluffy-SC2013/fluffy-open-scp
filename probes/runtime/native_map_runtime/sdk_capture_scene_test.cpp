// Independent x86 UI/renderer integration. No game code or live process.
// Build like sdk-test with the release capture pair, d3d9.lib + d3d12.lib.
// Run as CaptureTest86.exe next to both verified workers in a test directory.
#define OPENSCP_INDEPENDENT_OWNER
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <d3d9.h>
#include <vector>
#include <d3d12.h>
#include "sdk_vulkan.h"
#include "runtime.cpp"
#include <cassert>
extern "C" __declspec(dllexport) DWORD NvOptimusEnablement=1;

namespace captureSceneTest {
using Microsoft::WRL::ComPtr;
using namespace frame_export;
constexpr UINT w=1920,h=1080;
struct Capture {
    unsigned name[2],pad[2],hud,requested,hudDone,copied,flushed;
    struct {unsigned unused,flags;IDirect3DTexture9* texture;} raster;
};
static_assert(offsetof(Capture,requested)==0x14 && offsetof(Capture,flushed)==0x20);
static void __fastcall request(Byte* object,void*){
    ++reinterpret_cast<Capture*>(object)->requested;
}
static bool __fastcall flush(Byte* object,void*,void*){
    auto& c=*reinterpret_cast<Capture*>(object);
    if(!c.copied)return false;
    assert(c.copied==c.flushed+1 && screenshot::current->external);
    screenshot::Vector v{};
    screenshot::empty(&v,nullptr,w*h*4,nullptr);
    assert(screenshot::take(reinterpret_cast<Byte*>(&c.raster),nullptr,v.begin,w*h*4,nullptr));
    assert(!screenshot::save(nullptr,w,h,v.begin,32,0));
    ++c.flushed;
    return true;
}
static void tick(Capture& c){
    assert(!screenshot::flush(reinterpret_cast<Byte*>(&c),nullptr,nullptr));
    if(c.copied==c.requested && c.flushed==c.requested)c.copied=c.requested=c.flushed=0;
}
static void check(HRESULT hr){assert(SUCCEEDED(hr));}
static void run(){
    auto rq=&request;
    auto fx=&flush;
    memcpy(&screenshot::requestScene,&rq,sizeof(rq));
    memcpy(&screenshot::original,&fx,sizeof(fx));
    InterlockedExchange(&installed,1);
    D3D9ON12_ARGS args{};args.Enable9On12=TRUE;
    ComPtr<IDirect3D9> factory;factory.Attach(Direct3DCreate9On12(32,&args,1));assert(factory);
    D3DPRESENT_PARAMETERS pp{};pp.Windowed=TRUE;pp.SwapEffect=D3DSWAPEFFECT_DISCARD;
    pp.BackBufferWidth=w;pp.BackBufferHeight=h;pp.BackBufferFormat=D3DFMT_X8R8G8B8;
    pp.hDeviceWindow=CreateWindowExW(0,L"STATIC",L"test",WS_POPUP,0,0,w,h,nullptr,nullptr,GetModuleHandleW(nullptr),nullptr);
    assert(pp.hDeviceWindow);
    ComPtr<IDirect3DDevice9> dev;
    check(factory->CreateDevice(0,D3DDEVTYPE_HAL,pp.hDeviceWindow,
        D3DCREATE_HARDWARE_VERTEXPROCESSING|D3DCREATE_MULTITHREADED,&pp,&dev));
    ComPtr<IDirect3DDevice9On12> provider;check(dev.As(&provider));
    ComPtr<ID3D12Device> device;check(provider->GetD3D12Device(IID_PPV_ARGS(&device)));
    ComPtr<IDirect3DSurface9> back,scene;
    check(dev->GetBackBuffer(0,0,D3DBACKBUFFER_TYPE_MONO,&back));
    ComPtr<IDirect3DTexture9> tex;
    check(dev->CreateTexture(w,h,1,D3DUSAGE_RENDERTARGET,D3DFMT_A8R8G8B8,D3DPOOL_DEFAULT,&tex,nullptr));
    check(tex->GetSurfaceLevel(0,&scene));
    Capture c{};c.raster={0,9,tex.Get()};
    HANDLE child=nullptr;
    {
        city_vk::Resolve vk;
        city_vk::active=&vk;
        assert(vk.init(device.Get(),w,h)==0);
        auto start=clockMs();
        while(vk.creating() || !vk.remote.state() || !vk.capture.service()){
            assert(clockMs()-start<20000);Sleep(5);
        }
        assert(DuplicateHandle(GetCurrentProcess(),vk.capture.child.h,GetCurrentProcess(),&child,0,FALSE,DUPLICATE_SAME_ACCESS));
        auto frame=[&](int i){
            check(dev->BeginScene());
            check(dev->Clear(0,nullptr,D3DCLEAR_TARGET,0xff254161u,1,0));
            LONG x=i*7;
            RECT r{x,100,x+150,460};check(dev->ColorFill(back.Get(),&r,0xffef7221u));
            // No recognized shader. The only clean image comes from the
            // game's captureScreenNoUI ordering, before the white HUD.
            if(c.requested>c.copied){
                check(dev->StretchRect(back.Get(),nullptr,scene.Get(),nullptr,D3DTEXF_LINEAR));
                ++c.copied;
            }
            RECT hud{0,0,1920,32};check(dev->ColorFill(back.Get(),&hud,0xffffffffu));
            check(dev->EndScene());
            city_vk::captureEnd(dev.Get());
            check(dev->Present(nullptr,nullptr,nullptr,nullptr));
            tick(c);
            tick(c); // More UI updates than render passes must not flush stale pixels.
        };
        frame(0);
        assert(photo(true));
        c.name[1]=2;frame(0);assert(!c.requested);
        c.name[1]=0;
        frame(0);assert(c.requested==1 && vk.capture.serial==0);
        frame(1);assert(!photoScene && vk.capture.serial==1);
        assert(photo(false));frame(2);assert(!photoHud && vk.capture.serial==2);
        for(unsigned round=0;round<2;++round){
            assert(toggle(true) && !recordingStarted());
            frame(0);assert(!recordingStarted());
            start=clockMs();
            for(int i=0;i<90;++i){
                if(i==32)assert(photo(true));
                frame(i);
                while(clockMs()<start+UINT64(i+1)*1000/60)Sleep(1);
            }
            assert(recordingStarted() && !photoScene && toggle(true) && !recordingStarted());
            frame(0);assert(!c.requested && !screenshot::ticket.owner);
            printf("PASS hidden HUD session %u, serial %ld\n",round,vk.capture.serial);
            Sleep(700);
        }
        frame(0);assert(*notice);
        city_vk::active=nullptr;
    }
    DWORD code=1;
    assert(WaitForSingleObject(child,30000)==WAIT_OBJECT_0 && GetExitCodeProcess(child,&code) && !code);
    CloseHandle(child);
    assert(!available && !recordingStarted());
    puts("PASS missed pre-UI match, standalone C, both HUD modes, native ticket retirement and V acknowledgement");
}
}
int main(){captureSceneTest::run();}
