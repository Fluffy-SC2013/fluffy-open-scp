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
inline HRESULT WINAPI unavailable(UINT, IDirect3D9Ex** out) {
    if (out) *out = nullptr;
    return D3DERR_NOTAVAILABLE;
}
template<class Lookup>
bool resolve(FARPROC (&table)[23], Lookup lookup) {
    static_assert(_countof(names) == _countof(table));
    for (unsigned i = 0; i < _countof(table); ++i)
        table[i] = lookup(names[i] ? names[i] : MAKEINTRESOURCEA(i + 16));
    // Profiling is optional. Preserve each x86 calling convention and stack size.
    if (!table[11]) table[11] = reinterpret_cast<FARPROC>(begin);
    if (!table[12]) table[12] = reinterpret_cast<FARPROC>(end);
    if (!table[13]) table[13] = reinterpret_cast<FARPROC>(status);
    if (!table[14]) table[14] = reinterpret_cast<FARPROC>(repeat);
    if (!table[15]) table[15] = reinterpret_cast<FARPROC>(marker);
    if (!table[16]) table[16] = reinterpret_cast<FARPROC>(options);
    if (!table[17]) table[17] = reinterpret_cast<FARPROC>(marker);
    return table[21] || table[22];
}
}
