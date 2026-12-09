#pragma once
#include <d3d9.h>
#include "contour_shader.h"

extern "C" bool authoredMapActive();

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

using SetShader = HRESULT (WINAPI*)(IDirect3DDevice9*, IDirect3DPixelShader9*);
static SetShader originalSet;

// D3D caches shaders across cities. Always return the unmodified shader to the
// game. Remember executable code only, never retain a COM reference to a device.
struct Variant {
    IDirect3DPixelShader9* key;
    DWORD code[896];
};
static Variant variants[64];
static SRWLOCK variantLock = SRWLOCK_INIT;
static unsigned nextVariant;

static HRESULT WINAPI createShader(IDirect3DDevice9* device, const DWORD* code,
                                   IDirect3DPixelShader9** result) {
    const HRESULT hr = originalShader(device, code, result);
    if (FAILED(hr) || !result || !*result) return hr;
    DWORD candidate[896] = {};
    bool changed = false;
    __try { changed = rewrite(code, candidate); }
    __except(EXCEPTION_EXECUTE_HANDLER) { changed = false; }
    AcquireSRWLockExclusive(&variantLock);
    // A new COM object can reuse an address from a released shader.
    for (auto& v : variants) if (v.key == *result) v.key = nullptr;
    if (changed) {
        auto& v = variants[nextVariant++ % 64];
        v.key = *result;
        memcpy(v.code, candidate, sizeof(candidate));
    }
    ReleaseSRWLockExclusive(&variantLock);
    return hr;
}

static HRESULT WINAPI setShader(IDirect3DDevice9* device, IDirect3DPixelShader9* shader) {
    if (!shader || !authoredMapActive()) return originalSet(device, shader);
    DWORD code[896];
    bool found = false;
    AcquireSRWLockShared(&variantLock);
    for (auto& v : variants) if (v.key == shader) {
        memcpy(code, v.code, sizeof(code));
        found = true;
        break;
    }
    ReleaseSRWLockShared(&variantLock);
    if (!found) return originalSet(device, shader);
    IDirect3DPixelShader9* corrected = nullptr;
    HRESULT hr = originalShader(device, code, &corrected);
    if (FAILED(hr)) return hr;
    hr = originalSet(device, corrected);
    corrected->Release();
    return hr;
}

static HRESULT WINAPI createDevice(IDirect3D9* factory, UINT adapter, D3DDEVTYPE type,
                                   HWND focus, DWORD flags, D3DPRESENT_PARAMETERS* params,
                                   IDirect3DDevice9** output) {
    HRESULT hr = originalDevice(factory, adapter, type, focus, flags, params, output);
    if (SUCCEEDED(hr) && output && *output) {
        bind(*output, 106, createShader, originalShader);
        bind(*output, 107, setShader, originalSet);
    }
    return hr;
}
}
