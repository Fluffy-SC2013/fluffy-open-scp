#pragma once
#include <d3d9.h>
#include "contour_shader.h"

namespace contour {
using CreateShader = HRESULT (WINAPI*)(IDirect3DDevice9*, const DWORD*, IDirect3DPixelShader9**);
using CreateDevice = HRESULT (WINAPI*)(IDirect3D9*, UINT, D3DDEVTYPE, HWND, DWORD,
                                      D3DPRESENT_PARAMETERS*, IDirect3DDevice9**);
static CreateShader originalShader;
static CreateDevice originalDevice;

// Only install once for a shared system vtable. Leave foreign implementations alone.
template<class Fn>
void bind(void* object, unsigned index, Fn replacement, Fn& original) {
    static SRWLOCK lock = SRWLOCK_INIT;
    auto slot = *reinterpret_cast<void***>(object) + index;
    AcquireSRWLockExclusive(&lock);
    DWORD protection;
    if (!original && VirtualProtect(slot, sizeof(void*), PAGE_READWRITE, &protection)) {
        original = reinterpret_cast<Fn>(*slot);
        void* prior = InterlockedCompareExchangePointer(slot, reinterpret_cast<void*>(replacement),
                                                        reinterpret_cast<void*>(original));
        if (prior != reinterpret_cast<void*>(original)) original = nullptr;
        DWORD ignored;
        VirtualProtect(slot, sizeof(void*), protection, &ignored);
    }
    ReleaseSRWLockExclusive(&lock);
}

static HRESULT WINAPI createShader(IDirect3DDevice9* device, const DWORD* code,
                                   IDirect3DPixelShader9** result) {
    DWORD candidate[896];
    bool changed = false;
    __try { changed = rewrite(code, candidate); }
    __except(EXCEPTION_EXECUTE_HANDLER) { changed = false; }
    if (changed) return originalShader(device, candidate, result);
    return originalShader(device, code, result);
}

static HRESULT WINAPI createDevice(IDirect3D9* factory, UINT adapter, D3DDEVTYPE type,
                                   HWND focus, DWORD flags, D3DPRESENT_PARAMETERS* params,
                                   IDirect3DDevice9** output) {
    HRESULT hr = originalDevice(factory, adapter, type, focus, flags, params, output);
    if (SUCCEEDED(hr) && output && *output) bind(*output, 106, createShader, originalShader);
    return hr;
}
}
