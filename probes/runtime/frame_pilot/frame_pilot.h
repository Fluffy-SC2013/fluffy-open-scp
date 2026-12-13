#pragma once
// Included inside contour in the test build only, after its device declarations.
namespace pilot {
using Present = HRESULT (WINAPI*)(IDirect3DDevice9*, const RECT*, const RECT*, HWND, const RGNDATA*);
static Present original;
struct Window {
    ULONGLONG outside, present, maxOutside, maxPresent;
    DWORD frames, slow, slowPresent, slowOutside;
};
static_assert(sizeof(Window)==48 && offsetof(Window, frames)==32);
extern "C" DWORD __cdecl openscp_record(Window*, ULONGLONG, ULONGLONG, ULONGLONG, ULONGLONG);

struct Parts {
    ULONGLONG beforeScene, afterScene, outsideCpu, cpuWall;
    DWORD scenes, samples;
};
static_assert(sizeof(Parts)==40 && offsetof(Parts, scenes)==32);
extern "C" void __cdecl openscp_parts(Parts*, ULONGLONG, ULONGLONG, ULONGLONG, ULONGLONG, ULONGLONG);

static ULONGLONG threadCpu() {
    FILETIME created, exited, kernel, user;
    if (!GetThreadTimes(GetCurrentThread(),&created,&exited,&kernel,&user)) return ~0ULL;
    return ((ULONGLONG(kernel.dwHighDateTime)<<32) | kernel.dwLowDateTime)
         + ((ULONGLONG(user.dwHighDateTime)<<32) | user.dwLowDateTime);
}

static SRWLOCK gate = SRWLOCK_INIT;
static IDirect3DDevice9* owner;
static DWORD threadId;
static LARGE_INTEGER scene{};
using Begin = HRESULT (WINAPI*)(IDirect3DDevice9*);
static Begin originalBegin;
static HRESULT WINAPI beginScene(IDirect3DDevice9* device) {
    LARGE_INTEGER at{};
    QueryPerformanceCounter(&at);
    const HRESULT hr = originalBegin(device);
    if (SUCCEEDED(hr) && TryAcquireSRWLockExclusive(&gate)) {
        if (!scene.QuadPart && owner==device && threadId==GetCurrentThreadId()) scene=at;
        ReleaseSRWLockExclusive(&gate);
    }
    return hr;
}

static HRESULT WINAPI timed(IDirect3DDevice9* device, const RECT* src, const RECT* dst,
                            HWND window, const RGNDATA* dirty) {
    static Parts parts{};
    static Window data{};
    static ULONGLONG lastCpu;
    static bool city;
    static LARGE_INTEGER last{}, hz{};
    LARGE_INTEGER begin{}, end{};
    const auto cpu=threadCpu();
    QueryPerformanceCounter(&begin);
    const HRESULT hr = original(device,src,dst,window,dirty);
    QueryPerformanceCounter(&end);
    const auto endCpu=threadCpu();
    const DWORD tid=GetCurrentThreadId();
    if (!TryAcquireSRWLockExclusive(&gate)) return hr;
    const bool active = authoredMapActive();
    if (!hz.QuadPart) QueryPerformanceFrequency(&hz);
    if (hr!=D3D_OK || owner!=device || tid!=threadId || active!=city || !last.QuadPart ||
        !openscp_record(&data,last.QuadPart,begin.QuadPart,end.QuadPart,hz.QuadPart)) {
        data = {};
        parts = {};
    } else {
        openscp_parts(&parts,last.QuadPart,begin.QuadPart,scene.QuadPart,lastCpu,cpu);
    }
    scene.QuadPart=0;
    threadId=tid;
    lastCpu=endCpu;
    owner = device;
    city = active;
    last.QuadPart = hr==D3D_OK ? end.QuadPart : 0;
    if (data.frames==120) {
        char line[640];
        sprintf_s(line,"sdk-present-v2 pid=%lu active=%u hz=%llu end=%llu frames=%lu outside=%llu present=%llu max_outside=%llu max_present=%llu slow=%lu slow_present=%lu slow_outside=%lu tid=%lu scenes=%lu before_scene=%llu after_scene=%llu cpu_samples=%lu outside_cpu_100ns=%llu cpu_wall=%llu",
            GetCurrentProcessId(),unsigned(city),ULONGLONG(hz.QuadPart),ULONGLONG(end.QuadPart),
            data.frames,data.outside,data.present,data.maxOutside,data.maxPresent,
            data.slow,data.slowPresent,data.slowOutside,tid,parts.scenes,parts.beforeScene,
            parts.afterScene,parts.samples,parts.outsideCpu,parts.cpuWall);
        data = {};
        last.QuadPart = 0; // Never charge log I/O to the next measured interval.
        mapDiagnostic(line);
    }
    ReleaseSRWLockExclusive(&gate);
    return hr;
}
static void attach(IDirect3DDevice9* device) {
    bind(device,17,timed,original);
    if(original) bind(device,41,beginScene,originalBegin);
    mapDiagnostic(original ? "sdk-present-v2 ready" : "sdk-present-v2 unavailable");
}
}
