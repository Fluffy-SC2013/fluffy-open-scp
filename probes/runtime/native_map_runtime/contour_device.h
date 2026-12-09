#pragma once
#include <d3d9.h>
#include "contour_shader.h"

extern "C" bool authoredMapActive();
extern "C" void mapDiagnostic(const char*);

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
// Avoid fetching bytecode on every bind of a known unrelated shader.
static IDirect3DPixelShader9* unrelated[4096];
static unsigned bucket(IDirect3DPixelShader9* shader) {
    return (reinterpret_cast<uintptr_t>(shader) >> 5) % 4096;
}
static SRWLOCK variantLock = SRWLOCK_INIT;
static unsigned nextVariant;

static void remember(IDirect3DPixelShader9* shader, const DWORD* candidate) {
    AcquireSRWLockExclusive(&variantLock);
    // A new COM object can reuse an address from a released shader.
    for (auto& v : variants) if (v.key == shader) v.key = nullptr;
    unrelated[bucket(shader)] = candidate ? nullptr : shader;
    if (candidate) {
        auto& v = variants[nextVariant++ % 64];
        v.key = shader;
        memcpy(v.code, candidate, sizeof(v.code));
    }
    ReleaseSRWLockExclusive(&variantLock);
}

static HRESULT WINAPI createShader(IDirect3DDevice9* device, const DWORD* code,
                                   IDirect3DPixelShader9** result) {
    const HRESULT hr = originalShader(device, code, result);
    if (FAILED(hr) || !result || !*result) return hr;
    DWORD candidate[896] = {};
    bool changed = false;
    __try { changed = rewrite(code, candidate); }
    __except(EXCEPTION_EXECUTE_HANDLER) { changed = false; }
    remember(*result, changed ? candidate : nullptr);
    return hr;
}

// GetFunction reports original bytecode, sometimes with debug comments stripped.
// Query its length first, since the retail and rewritten buffers differ in size.
static bool recover(IDirect3DPixelShader9* shader, DWORD (&code)[896]) {
    UINT bytes = 0;
    if (FAILED(shader->GetFunction(nullptr,&bytes)) || bytes < 2144 ||
        bytes > 262144 || bytes % sizeof(DWORD)) return false;
    auto raw = static_cast<DWORD*>(HeapAlloc(GetProcessHeap(),0,bytes));
    if (!raw) return false;
    bool matched = false;
    if (SUCCEEDED(shader->GetFunction(raw,&bytes))) {
        __try { matched = rewrite(raw,code); }
        __except(EXCEPTION_EXECUTE_HANDLER) { matched = false; }
    }
    HeapFree(GetProcessHeap(),0,raw);
    if (matched) remember(shader,code);
    return matched;
}

static void checkBinding(IDirect3DDevice9* device, IDirect3DPixelShader9* corrected, bool recovered) {
    static volatile LONG reported;
    const LONG bit = recovered ? 2 : 1;
    if (InterlockedOr(&reported, bit) & bit) return;
    IDirect3DPixelShader9* bound = nullptr;
    const HRESULT hr = device->GetPixelShader(&bound);
    if (FAILED(hr) || bound != corrected) mapDiagnostic("contour: binding readback failed");
    else mapDiagnostic(recovered ? "contour: recovered and bound 8K shader" :
                                   "contour: cached 8K shader binding verified");
    if (bound) bound->Release();
}

static HRESULT WINAPI setShader(IDirect3DDevice9* device, IDirect3DPixelShader9* shader) {
    if (!shader || !authoredMapActive()) return originalSet(device, shader);
    DWORD code[896];
    bool found = false;
    AcquireSRWLockShared(&variantLock);
    if (unrelated[bucket(shader)] == shader) {
        ReleaseSRWLockShared(&variantLock);
        return originalSet(device, shader);
    }
    for (auto& v : variants) if (v.key == shader) {
        memcpy(code, v.code, sizeof(code));
        found = true;
        break;
    }
    ReleaseSRWLockShared(&variantLock);
    if (!found) {
        memset(code,0,sizeof(code));
        if (!recover(shader,code)) return originalSet(device,shader);
    }
    IDirect3DPixelShader9* corrected = nullptr;
    HRESULT hr = originalShader(device, code, &corrected);
    if (FAILED(hr)) return hr;
    hr = originalSet(device, corrected);
    if (SUCCEEDED(hr)) checkBinding(device,corrected,!found);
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
