#pragma once
#include <d3d9.h>

namespace system_d3d9 {
// The proxy's public ordinal table is stable. The provider's named exports
// must be resolved by name, independently of its ordinal assignments.
inline constexpr const char* names[] = {
    nullptr, nullptr, nullptr, nullptr, "Direct3DCreate9On12", "Direct3DCreate9On12Ex",
    nullptr, nullptr, "Direct3DShaderValidatorCreate9", "PSGPError", "PSGPSampleTexture",
    "D3DPERF_BeginEvent", "D3DPERF_EndEvent", "D3DPERF_GetStatus",
    "D3DPERF_QueryRepeatFrame", "D3DPERF_SetMarker", "D3DPERF_SetOptions",
    "D3DPERF_SetRegion", "DebugSetLevel", "DebugSetMute",
    "Direct3D9EnableMaximizedWindowedModeShim", "Direct3DCreate9", "Direct3DCreate9Ex"
};
inline int WINAPI begin(D3DCOLOR, LPCWSTR) { return -1; }
inline int WINAPI end() { return -1; }
inline DWORD WINAPI status() { return 0; }
inline BOOL WINAPI repeat() { return FALSE; }
inline void WINAPI marker(D3DCOLOR, LPCWSTR) {}
inline void WINAPI options(DWORD) {}
inline void* WINAPI noValidator() { return nullptr; }
inline int WINAPI noDebugLevel() { return 0; }
inline void WINAPI noDebugMute() {}
inline DWORD WINAPI noop1(DWORD) { return 0; }
inline DWORD WINAPI noop2(DWORD, DWORD) { return 0; }
inline void WINAPI noop5(DWORD, DWORD, DWORD, DWORD, DWORD) {}
inline IDirect3D9* WINAPI no9On12(UINT, void*, UINT) { return nullptr; }
inline HRESULT WINAPI no9On12Ex(UINT, void*, UINT, IDirect3D9Ex** out) {
    if (out) *out = nullptr;
    return D3DERR_NOTAVAILABLE;
}
inline HRESULT WINAPI unavailable(UINT, IDirect3D9Ex** out) {
    if (out) *out = nullptr;
    return D3DERR_NOTAVAILABLE;
}
inline void fillOptionalFallbacks(FARPROC (&table)[23]) {
    // Profiling is optional. Preserve each x86 calling convention and stack size.
    if (!table[11]) table[11] = reinterpret_cast<FARPROC>(begin);
    if (!table[12]) table[12] = reinterpret_cast<FARPROC>(end);
    if (!table[13]) table[13] = reinterpret_cast<FARPROC>(status);
    if (!table[14]) table[14] = reinterpret_cast<FARPROC>(repeat);
    if (!table[15]) table[15] = reinterpret_cast<FARPROC>(marker);
    if (!table[16]) table[16] = reinterpret_cast<FARPROC>(options);
    if (!table[17]) table[17] = reinterpret_cast<FARPROC>(marker);
}
template<class Lookup>
bool resolve(FARPROC (&table)[23], Lookup lookup) {
    static_assert(_countof(names) == _countof(table));
    for (unsigned i = 0; i < _countof(table); ++i)
        table[i] = lookup(names[i] ? names[i] : MAKEINTRESOURCEA(i + 16));
    fillOptionalFallbacks(table);
    return table[21] || table[22];
}
// Third-party D3D9 providers (dgVoodoo2, DXVK, ReShade) assign their own PE
// ordinals starting at 1. Never probe Windows unnamed ordinals 16..23 on them,
// and preserve exact stdcall stack cleanup for Windows-only shim exports such
// as Direct3D9EnableMaximizedWindowedModeShim without loading System32\d3d9.dll.
template<class Lookup>
bool resolveExternal(FARPROC (&table)[23], Lookup lookup) {
    static_assert(_countof(names) == _countof(table));
    for (unsigned i = 0; i < _countof(table); ++i)
        table[i] = names[i] ? lookup(names[i]) : nullptr;
    if (!table[0]) table[0] = reinterpret_cast<FARPROC>(noop1);
    if (!table[1]) table[1] = reinterpret_cast<FARPROC>(noop2);
    if (!table[2]) table[2] = reinterpret_cast<FARPROC>(noop1);
    if (!table[3]) table[3] = reinterpret_cast<FARPROC>(noop1);
    if (!table[4]) table[4] = reinterpret_cast<FARPROC>(no9On12);
    if (!table[5]) table[5] = reinterpret_cast<FARPROC>(no9On12Ex);
    if (!table[6]) table[6] = reinterpret_cast<FARPROC>(noop1);
    if (!table[7]) table[7] = reinterpret_cast<FARPROC>(noop1);
    if (!table[8]) table[8] = reinterpret_cast<FARPROC>(noValidator);
    if (!table[9]) table[9] = reinterpret_cast<FARPROC>(noop5);
    if (!table[10]) table[10] = reinterpret_cast<FARPROC>(noop5);
    fillOptionalFallbacks(table);
    if (!table[18]) table[18] = reinterpret_cast<FARPROC>(noDebugLevel);
    if (!table[19]) table[19] = reinterpret_cast<FARPROC>(noDebugMute);
    if (!table[20]) table[20] = reinterpret_cast<FARPROC>(noop1);
    return table[21] || table[22];
}
}
