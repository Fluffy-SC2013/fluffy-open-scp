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

static HRESULT WINAPI timed(IDirect3DDevice9* device, const RECT* src, const RECT* dst,
                            HWND window, const RGNDATA* dirty) {
    static SRWLOCK gate = SRWLOCK_INIT;
    static Window data{};
    static IDirect3DDevice9* owner;
    static bool city;
    static LARGE_INTEGER last{}, hz{};
    LARGE_INTEGER begin{}, end{};
    QueryPerformanceCounter(&begin);
    const HRESULT hr = original(device,src,dst,window,dirty);
    QueryPerformanceCounter(&end);
    if (!TryAcquireSRWLockExclusive(&gate)) return hr;
    const bool active = authoredMapActive();
    if (!hz.QuadPart) QueryPerformanceFrequency(&hz);
    if (hr!=D3D_OK || owner!=device || active!=city || !last.QuadPart ||
        !openscp_record(&data,last.QuadPart,begin.QuadPart,end.QuadPart,hz.QuadPart)) {
        data = {};
    }
    owner = device;
    city = active;
    last.QuadPart = hr==D3D_OK ? end.QuadPart : 0;
    if (data.frames==120) {
        char line[384];
        sprintf_s(line,"sdk-present-v1 pid=%lu active=%u hz=%llu end=%llu frames=%lu outside=%llu present=%llu max_outside=%llu max_present=%llu slow=%lu slow_present=%lu slow_outside=%lu",
            GetCurrentProcessId(),unsigned(city),ULONGLONG(hz.QuadPart),ULONGLONG(end.QuadPart),
            data.frames,data.outside,data.present,data.maxOutside,data.maxPresent,
            data.slow,data.slowPresent,data.slowOutside);
        data = {};
        last.QuadPart = 0; // Never charge log I/O to the next measured interval.
        mapDiagnostic(line);
    }
    ReleaseSRWLockExclusive(&gate);
    return hr;
}
static void attach(IDirect3DDevice9* device) {
    bind(device,17,timed,original);
    mapDiagnostic(original ? "sdk-present-v1 ready" : "sdk-present-v1 unavailable");
}
}
