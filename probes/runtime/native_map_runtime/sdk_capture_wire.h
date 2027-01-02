#pragma once
#include <windows.h>
#include <cstdint>
#include <cstddef>
#include <atomic>

struct IDirect3DSurface9;

// x86 -> x64. The shared handle owns only GPU bytes. No game pointers,
// filenames, user input or process-global audio are carried by this ABI.
namespace frame_export {
inline UINT64 clockMs(){
    LARGE_INTEGER t{},f{};
    QueryPerformanceCounter(&t);QueryPerformanceFrequency(&f);
    return UINT64(t.QuadPart/f.QuadPart)*1000+UINT64(t.QuadPart%f.QuadPart)*1000/UINT64(f.QuadPart);
}
constexpr DWORD version=0x43560001u;
constexpr unsigned videoSlots=4,slots=videoSlots+2;
struct Packet {
    volatile LONG sequence; // producer publishes last, consumer releases after its copy
    LONG session;           // zero denotes an independent screenshot
    UINT64 timeMs;
};
struct alignas(8) Wire {
    DWORD magic,width,height,pitch;
    LUID adapter;
    volatile LONG ready,quit,movie,failed;
    volatile LONG64 stoppedAt;
    Packet ring[slots];
    volatile LONG saved;
    wchar_t filename[512];
};
static_assert(sizeof(Packet)==16 && offsetof(Wire,ring)==48 && sizeof(Wire)==1176);
inline bool valid(unsigned w,unsigned h){
    return w>=16 && h>=16 && w<=8192 && h<=8192 && UINT64(w)*h<=16777216;
}
inline UINT pitchFor(UINT w){return ((w+63u)&~63u)*4;}
#ifndef _WIN64
// UI and render entry points are in separate translation units.
inline volatile LONG installed=0,available=0,recording=0,nextSession=0;
inline volatile LONG captureDenied=0,firstFrameFailed=0;
inline volatile LONG photoHud=0,photoScene=0;
inline volatile LONG received=0;
// Borrowed only until the GPU copy is submitted, never retained across frames.
using SubmitScene=void (*)(IDirect3DSurface9*);
inline std::atomic<SubmitScene> submitScene{};
inline volatile LONG needGameScene=0;
inline bool wantsScene(){
    return ReadAcquire(&photoScene)>0 || ReadAcquire(&recording)<0;
}
inline bool recordingStarted(){
    const auto token=ReadAcquire(&recording);
    return token && ReadAcquire(&received)==token;
}
inline SRWLOCK noticeLock=SRWLOCK_INIT;
inline wchar_t notice[512]{};
inline bool photo(bool scene){
    if(!ReadAcquire(&available))return false;
    auto& count=scene?photoScene:photoHud;
    for(;;){
        const LONG current=ReadAcquire(&count);
        if(current>=4)return false;
        if(InterlockedCompareExchange(&count,current+1,current)==current)return true;
    }
}
inline bool toggle(bool scene){
    if(InterlockedExchange(&recording,0))return true;
    if(!ReadAcquire(&available))return false;
    LONG token=InterlockedIncrement(&nextSession);
    if(token<=0 || token>=0x3fffffffL){
        InterlockedCompareExchange(&nextSession,1,token);
        token=1;
    }
    InterlockedExchange(&recording,scene?-token:token);
    return true;
}
inline void resetRequests(){
    InterlockedExchange(&available,0);
    InterlockedExchange(&received,0);
    InterlockedExchange(&needGameScene,0);
    InterlockedExchange(&recording,0);
    InterlockedExchange(&photoHud,0);
    InterlockedExchange(&photoScene,0);
}
#endif
}
