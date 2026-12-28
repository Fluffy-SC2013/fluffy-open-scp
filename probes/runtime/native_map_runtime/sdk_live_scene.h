#pragma once
#include "sdk_live_input.h"
// Opt-in 1031 trial. Keep the production Skyline64 worker, UI and
// presentation chain intact. No wait for scene loading or a GPU readback.
namespace live73 {
using Microsoft::WRL::ComPtr;
using Device=IDirect3DDevice9;
using Shader=IDirect3DPixelShader9;
struct Session {
    city_vk::Remote::Owner process,wake;
    Frame* frame=nullptr;
    Device* device=nullptr;
    LONG epoch=0;
    ULONGLONG uploaded=0;
    ComPtr<IDirect3DTexture9> texture;
    ComPtr<Shader> shader,original;
    bool bound=false;
    bool open(Device* d,LONG generation,UINT width,UINT height){
        if(width<640 || height<360 || width>3840 || height>2160)return false;
        sdk_va::Headroom room{};
        if(!sdk_va::queryHeadroom(&room) || !sdk_va::admitVulkanResolve(room,width,height,
            UINT64(width)*height*8+sizeof(Frame),sdk_va::envFlag("OPENSCP_VK_DISABLE")))return false;
        wchar_t path[1024]{};
        const auto chars=GetModuleFileNameW(nullptr,path,_countof(path));
        if(!chars || chars>=990)return false;
        auto slash=wcsrchr(path,L'\\');
        if(!slash)return false;
        wcscpy_s(slash+1,_countof(path)-(slash+1-path),L"Scene73.exe");
        city_vk::Remote::Owner file,map,parent;
        file.h=CreateFileW(path,GENERIC_READ,FILE_SHARE_READ,nullptr,OPEN_EXISTING,FILE_ATTRIBUTE_NORMAL,nullptr);
        if(!city_vk::Remote::verified(file.h,OPENSCP_SCENE73))return false;
        SECURITY_ATTRIBUTES sa{sizeof(sa),nullptr,TRUE};
        const DWORD size=DWORD(sizeof(Frame))+width*height*4;
        map.h=CreateFileMappingW(INVALID_HANDLE_VALUE,&sa,PAGE_READWRITE,0,size,nullptr);
        wake.h=CreateEventW(&sa,FALSE,FALSE,nullptr);
        HANDLE self=GetCurrentProcess();
        if(!map.h || !wake.h || !DuplicateHandle(self,self,self,&parent.h,SYNCHRONIZE,TRUE,0))return false;
        frame=static_cast<Frame*>(MapViewOfFile(map.h,FILE_MAP_WRITE,0,0,size));
        if(!frame)return false;
        frame->magic=0x53433733;frame->width=width;frame->height=height;
        SIZE_T bytes=0;
        InitializeProcThreadAttributeList(nullptr,1,0,&bytes);
        std::unique_ptr<BYTE[]> storage(new(std::nothrow) BYTE[bytes]);
        if(!storage)return false;
        STARTUPINFOEXW si{};si.StartupInfo.cb=sizeof(si);
        si.lpAttributeList=reinterpret_cast<LPPROC_THREAD_ATTRIBUTE_LIST>(storage.get());
        if(!InitializeProcThreadAttributeList(si.lpAttributeList,1,0,&bytes))return false;
        HANDLE list[]={map.h,parent.h,wake.h};
        wchar_t cmd[160]{};
        swprintf_s(cmd,L"Scene73.exe --scene73 %u %u %u",HandleToULong(map.h),HandleToULong(parent.h),HandleToULong(wake.h));
        PROCESS_INFORMATION pi{};
        const bool ok=UpdateProcThreadAttribute(si.lpAttributeList,0,PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
            list,sizeof(list),nullptr,nullptr) && CreateProcessW(path,cmd,nullptr,nullptr,TRUE,
            CREATE_NO_WINDOW|EXTENDED_STARTUPINFO_PRESENT,nullptr,nullptr,&si.StartupInfo,&pi);
        DeleteProcThreadAttributeList(si.lpAttributeList);
        SetHandleInformation(wake.h,HANDLE_FLAG_INHERIT,0);
        if(!ok)return false;
        CloseHandle(pi.hThread);
        process.h=pi.hProcess;
        device=d;epoch=generation;
        AcquireSRWLockExclusive(&inputLock);
        input=frame;ready=wake.h;
        InterlockedExchange(&enabled,1);
        ReleaseSRWLockExclusive(&inputLock);
        return true;
    }
    ~Session(){
        if(frame){
            AcquireSRWLockExclusive(&inputLock);
            InterlockedExchange(&enabled,0);
            input=nullptr;ready=nullptr;
            InterlockedExchange(&frame->stop,1);
            SetEvent(wake.h);
            UnmapViewOfFile(frame);
            ReleaseSRWLockExclusive(&inputLock);
        }
    }
    bool alive()const{
        return ReadAcquire(&frame->state)>=0 && WaitForSingleObject(process.h,0)==WAIT_TIMEOUT;
    }
    // ps_3_0, VPOS. Sample s15 at exact pixel centres, with a cyan
    // 42x4 corner mark so fallback is visible. No change to HUD draws.
    bool prepare(HRESULT (WINAPI* create)(Device*,const DWORD*,Shader**)){
        if(!texture && FAILED(device->CreateTexture(frame->width,frame->height,1,D3DUSAGE_DYNAMIC,
           D3DFMT_A8R8G8B8,D3DPOOL_DEFAULT,&texture,nullptr)))return false;
        if(shader)return true;
        DWORD code[]={
            0xffff0300,0x5000051,0xa00f0000,0xc2280000,0xc0800000,0x80000000,0xbf800000,
            0x5000051,0xa00f0001,0,0,0,0,0x5000051,0xa00f0002,0,0,0,0,
            0x200001f,0x80000000,0x90031000,0x200001f,0x90000000,0xa00f080f,
            0x3000002,0x80030000,0xa0e40000,0x90e41000,0x4000058,0x80020000,
            0x80550000,0xa0aa0000,0xa0ff0000,0x4000058,0x80010000,0x80000000,0xa1aa0000,
            0x80550000,0x2000001,0x80070001,0xa0e40001,0x4000004,0x800f0001,0x90041000,
            0x80a40001,0xa0a40002,0x300005f,0x800f0001,0x80e40001,0xa0e4080f,0x4000058,
            0x80070800,0x80000000,0x80e40001,0xa1fe0000,0x2000001,0x80080800,0xa1ff0000,0xffff
        };
        float scale[]={1.f/frame->width,1.f/frame->height};
        memcpy(code+9,scale,8);scale[0]*=.5f;scale[1]*=.5f;memcpy(code+15,scale,8);
        return SUCCEEDED(create(device,code,&shader));
    }
    bool bind(HRESULT (WINAPI* create)(Device*,const DWORD*,Shader**)){
        const auto now=GetTickCount64();
        if(!alive())return false;
        D3DVIEWPORT9 vp{};
        if(FAILED(device->GetViewport(&vp)) || vp.X || vp.Y || vp.Width!=frame->width || vp.Height!=frame->height)return false;
        if(ReadAcquire(&frame->state)==3){
            // Drop a stale first frame after baking shadows. No late
            // frame can cross a reset or a city generation.
            if(now-submitted>150){
                InterlockedExchange(&frame->state,1);return false;
            }
            if(!prepare(create))return false;
            D3DLOCKED_RECT rect{};
            if(FAILED(texture->LockRect(0,&rect,nullptr,D3DLOCK_DISCARD)))return false;
            auto src=reinterpret_cast<const BYTE*>(frame+1);
            for(UINT y=0;y<frame->height;++y)
                memcpy(static_cast<BYTE*>(rect.pBits)+y*rect.Pitch,src+y*frame->width*4,frame->width*4);
            uploaded=submitted;
            const auto ok=texture->UnlockRect(0);
            InterlockedExchange(&frame->state,1);
            if(FAILED(ok)){uploaded=0;return false;}
        }
        if(!uploaded || now-uploaded>150 || !shader)return false;
        ComPtr<IDirect3DBaseTexture9> prior;
        DWORD srgb=0;
        if(FAILED(device->GetTexture(15,&prior)) || prior ||
           FAILED(device->GetSamplerState(15,D3DSAMP_SRGBTEXTURE,&srgb)) || srgb)return false;
        bound=SUCCEEDED(device->SetTexture(15,texture.Get()));
        return bound;
    }
    void unbind(){
        original.Reset();
        if(bound){
            ComPtr<IDirect3DBaseTexture9> current;
            if(SUCCEEDED(device->GetTexture(15,&current)) && current.Get()==texture.Get())
                device->SetTexture(15,nullptr);
            bound=false;
        }
    }
};
static Session* active=nullptr;
// Device callbacks may originate on separate playback threads. Never
// contend with scene setup from an unrelated shader submission.
static SRWLOCK drawLock=SRWLOCK_INIT;
struct Guard {
    bool held;
    explicit Guard(bool wait=false):held(wait || TryAcquireSRWLockExclusive(&drawLock)!=FALSE){
        if(wait)AcquireSRWLockExclusive(&drawLock);
    }
    ~Guard(){if(held)ReleaseSRWLockExclusive(&drawLock);}
};
static bool held=false;
static void close(){
    if(active){active->unbind();delete active;active=nullptr;}
}
static void begin(Device* d,bool eligible,bool down,LONG generation){
    Guard lock;
    if(!lock.held)return;
    const bool toggle=down && !held;
    held=down;
    if(active && (!eligible || active->epoch!=generation || !active->alive() || toggle)){
        close();return;
    }
    if(!eligible || !toggle || active)return;
    ComPtr<IDirect3DSurface9> back;
    D3DSURFACE_DESC desc{};
    if(FAILED(d->GetBackBuffer(0,0,D3DBACKBUFFER_TYPE_MONO,&back)) || FAILED(back->GetDesc(&desc)))return;
    std::unique_ptr<Session> next(new(std::nothrow) Session());
    if(next && next->open(d,generation,desc.Width,desc.Height))active=next.release();
}
}
