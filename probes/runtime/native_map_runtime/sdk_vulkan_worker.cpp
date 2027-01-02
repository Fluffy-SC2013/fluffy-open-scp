// Optional x64 compute owner. No presentation, game files or input window.
#define WIN32_LEAN_AND_MEAN
#include "sdk_vulkan_wire.h"
#include <shlobj.h>
#include <cwchar>
#include <cstdlib>
#include <cmath>

static_assert(sizeof(void*)==8);
#pragma comment(lib,"shell32.lib")
extern "C" void sdk_vk_worker_cache(const wchar_t*,UINT);
extern "C" int sdk_vk_open(FARPROC,UINT64,HANDLE,HANDLE,UINT64,UINT,UINT,UINT,void**);
extern "C" int sdk_vk_open_hdr10(FARPROC,UINT64,HANDLE,HANDLE,UINT64,UINT,UINT,UINT,float,float,void**);
extern "C" int sdk_vk_open_scene(FARPROC,UINT64,HANDLE,HANDLE,UINT64,UINT,UINT,UINT,void**);
extern "C" bool sdk_vk_submit_scene(void*,UINT64,UINT);
extern "C" void sdk_vk_close(void*);

// Only the standalone owner opts in. Never accept a directory from the
// shared request, a redirected test environment or a network drive.
static void enableLocalCache(){
    wchar_t local[MAX_PATH]{},env[MAX_PATH]{};
    const auto n=GetEnvironmentVariableW(L"LOCALAPPDATA",env,_countof(env));
    if(!n || n>=_countof(env) ||
       SHGetFolderPathW(nullptr,CSIDL_LOCAL_APPDATA|CSIDL_FLAG_DONT_VERIFY,nullptr,
                        SHGFP_TYPE_CURRENT,local)!=S_OK ||
       CompareStringOrdinal(local,-1,env,-1,TRUE)!=CSTR_EQUAL ||
       n<4 || local[1]!=L':' || local[2]!=L'\\')return;
    const wchar_t drive[]={local[0],L':',L'\\',0};
    if(GetDriveTypeW(drive)==DRIVE_FIXED)sdk_vk_worker_cache(local,n);
}

static int serve(city_vk::Wire& request,HANDLE parent,HANDLE wake,HANDLE heap,HANDLE fence){
    const auto w=request.width,h=request.height,pitch=request.pitch;
    const float white=request.white,peak=request.peak;
    const bool hdr=white!=0 || peak!=0;
    if(request.version!=city_vk::wireVersion || w==0 || w>8192 || h==0 || h>8192 ||
       pitch!=((w+63u)&~63u)*(hdr?2u:1u) ||
       (hdr && !(white>=1.f && white<peak && peak<=10000.f)))return 3;
    const UINT64 in=(UINT64(pitch)*h*4+511u)&~511ull;
    const bool scene=request.reserved==1;
    if(request.reserved>1 || (hdr && scene))return 3;
    const UINT64 total=scene ? 2*in+UINT64((pitch+127u)&~127u)*h*4 : in+UINT64(pitch)*h*(hdr?2u:4u);
    if(request.bytes<total || request.bytes-total>4*1024*1024)return 4;
    const auto loader=LoadLibraryExW(L"vulkan-1.dll",nullptr,LOAD_LIBRARY_SEARCH_SYSTEM32);
    const auto proc=loader?GetProcAddress(loader,"vkGetInstanceProcAddr"):nullptr;
    if(!proc)return 5;
    enableLocalCache();
    void* vk=nullptr;
    const int rc=hdr?sdk_vk_open_hdr10(proc,request.adapter,heap,fence,request.bytes,w,h,pitch,white,peak,&vk)
                    :(scene?sdk_vk_open_scene:sdk_vk_open)(proc,request.adapter,heap,fence,request.bytes,w,h,pitch,&vk);
    if(rc!=0 || !vk)return 6;
    InterlockedExchange(&request.status,1);
    HANDLE events[]={parent,wake};
    int result=0;
    while(WaitForMultipleObjects(2,events,FALSE,INFINITE)==WAIT_OBJECT_0+1){
        if(InterlockedCompareExchange(&request.stop,0,0))break;
        const UINT64 wait=request.wait;
        const DWORD split=request.split;
        // Modes 2/3 need only the two color planes. Never accept a depth
        // mode on an SDR allocation, or a comparison on an HDR surface.
        const bool ultra=scene && split>=10 && split<=15;
        if((!ultra && split>(scene?7u:3u)) || (hdr && split) || !sdk_vk_submit_scene(vk,wait,split)){
            result=7;
            break;
        }
    }
    InterlockedExchange(&request.status,-1);
    sdk_vk_close(vk);
    FreeLibrary(loader);
    return result;
}

int wmain(int argc,wchar_t** argv){
    if(argc!=7 || wcscmp(argv[1],L"--skyline-v1")!=0)return 1;
    HANDLE handles[5]{};
    for(int i=0;i<5;++i){
        wchar_t* end=nullptr;
        const auto n=wcstoull(argv[i+2],&end,10);
        if(!n || n>UINT32_MAX || *end)return 1;
        handles[i]=reinterpret_cast<HANDLE>(n);
    }
    auto wire=static_cast<city_vk::Wire*>(MapViewOfFile(handles[0],FILE_MAP_WRITE,0,0,sizeof(city_vk::Wire)));
    if(!wire)return 2;
    const int rc=serve(*wire,handles[1],handles[2],handles[3],handles[4]);
    UnmapViewOfFile(wire);
    for(auto handle:handles)CloseHandle(handle);
    return rc;
}
