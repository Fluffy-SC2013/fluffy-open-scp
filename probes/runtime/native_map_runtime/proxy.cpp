// Forward the Windows d3d9 ABI or chain an adjacent external D3D9 provider
// (such as dgVoodoo2/DXVK preserved as OpenSCP-d3d9-backend.dll). Bootstrap
// only from factory entrypoints, outside DllMain.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <cstring>
#include <cwchar>
#include "system_d3d9.h"
extern "C" void bootstrap();
extern "C" void setD3d9BackendLabel(const char*);
extern "C" FARPROC forwarders[23]={};
static INIT_ONCE loaded=INIT_ONCE_STATIC_INIT;
#if defined(OPENSCP_SKYLINE_VULKAN) && defined(OPENSCP_SDK_PRELOAD)
static bool systemProvider=false;
#endif
__declspec(thread) static int factoryCallDepth;

static bool isSafeBackendName(const wchar_t* candidate, const wchar_t* selfName) {
    if (!candidate || !candidate[0]) return false;
    const size_t len = wcslen(candidate);
    if (len >= 96) return false;
    if (wcschr(candidate, L'\\') || wcschr(candidate, L'/') || wcschr(candidate, L':')
        || wcsstr(candidate, L"..")) return false;
    if (selfName && !_wcsicmp(candidate, selfName)) return false;
    return true;
}

// Reject accidental copies of any OpenSCP d3d9 runtime (R5..R12+) renamed to
// OpenSCP-d3d9-backend.dll before invoking its factory entrypoint.
static bool isOpenScpRuntimeImageRaw(const unsigned char* base) {
    if (!base) return false;
    auto dos = reinterpret_cast<const IMAGE_DOS_HEADER*>(base);
    if (dos->e_magic != IMAGE_DOS_SIGNATURE || dos->e_lfanew <= 0 || dos->e_lfanew > 0x1000) return false;
    auto nt = reinterpret_cast<const IMAGE_NT_HEADERS32*>(base + dos->e_lfanew);
    if (nt->Signature != IMAGE_NT_SIGNATURE || nt->FileHeader.Machine != IMAGE_FILE_MACHINE_I386) return false;
    unsigned total = nt->OptionalHeader.SizeOfImage;
    if (total < 0x1000 || total > 0x4000000) return false;
    static const wchar_t kMarker[] = L"OpenSCP-map-runtime.ini";
    const size_t markerBytes = sizeof(kMarker) - sizeof(wchar_t);
    auto sections = IMAGE_FIRST_SECTION(nt);
    for (unsigned i = 0; i < nt->FileHeader.NumberOfSections; ++i) {
        if (!(sections[i].Characteristics & IMAGE_SCN_MEM_READ)
            || (sections[i].Characteristics & IMAGE_SCN_MEM_DISCARDABLE)) continue;
        unsigned rva = sections[i].VirtualAddress;
        unsigned span = sections[i].Misc.VirtualSize ? sections[i].Misc.VirtualSize : sections[i].SizeOfRawData;
        if (rva >= total) continue;
        if (span > total - rva) span = total - rva;
        if (span < markerBytes) continue;
        const unsigned char* start = base + rva;
        for (unsigned off = 0; off + markerBytes <= span; off += 2) {
            if (start[off] == 'O' && !memcmp(start + off, kMarker, markerBytes)) return true;
        }
    }
    return false;
}

static bool isOpenScpRuntimeImage(HMODULE module) {
    const auto addr = reinterpret_cast<uintptr_t>(module) & ~uintptr_t(3);
    __try { return isOpenScpRuntimeImageRaw(reinterpret_cast<const unsigned char*>(addr)); }
    __except (EXCEPTION_EXECUTE_HANDLER) { return false; }
}

static void recordBackendWideName(const wchar_t* wide) {
    char utf8[128] = {};
    if (wide && wide[0] && WideCharToMultiByte(CP_UTF8, 0, wide, -1, utf8, sizeof(utf8), nullptr, nullptr) > 0) {
        setD3d9BackendLabel(utf8);
    }
}

static bool tryLoadExternalBackend() {
    HMODULE self = nullptr;
    if (!GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS |
                            GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                            reinterpret_cast<LPCWSTR>(&tryLoadExternalBackend), &self))
        return false;
    wchar_t dirPath[1024] = {};
    const DWORD n = GetModuleFileNameW(self, dirPath, _countof(dirPath));
    if (!n || n >= _countof(dirPath)) return false;
    wchar_t* slash = wcsrchr(dirPath, L'\\');
    if (!slash) return false;
    wchar_t selfName[96] = {};
    if (wcscpy_s(selfName, slash + 1) != 0) return false;
    const size_t prefixLen = static_cast<size_t>(slash + 1 - dirPath);
    if (_countof(dirPath) - prefixLen < 100) return false;

    wchar_t iniPath[1024] = {};
    wcscpy_s(iniPath, dirPath);
    wcscpy_s(iniPath + prefixLen, _countof(iniPath) - prefixLen, L"OpenSCP-map-runtime.ini");
    wchar_t configured[128] = {};
    if (GetFileAttributesW(iniPath) != INVALID_FILE_ATTRIBUTES) {
        GetPrivateProfileStringW(L"runtime", L"backend", L"", configured, _countof(configured), iniPath);
    }
    if (configured[0] && !_wcsicmp(configured, L"system")) {
        setD3d9BackendLabel("system");
        return false;
    }

    const wchar_t* targetName = L"OpenSCP-d3d9-backend.dll";
    const bool explicitConfig = configured[0] != 0;
    if (explicitConfig) {
        if (!isSafeBackendName(configured, selfName)) {
            setD3d9BackendLabel("system (invalid backend setting)");
            return false;
        }
        targetName = configured;
    } else if (!_wcsicmp(targetName, selfName)) {
        return false;
    }

    wchar_t candidatePath[1024] = {};
    wcscpy_s(candidatePath, dirPath);
    wcscpy_s(candidatePath + prefixLen, _countof(candidatePath) - prefixLen, targetName);
    if (GetFileAttributesW(candidatePath) == INVALID_FILE_ATTRIBUTES) {
        if (explicitConfig) setD3d9BackendLabel("system (configured backend missing)");
        return false;
    }

    HMODULE backend = LoadLibraryW(candidatePath);
    if (!backend) {
        setD3d9BackendLabel("system (backend load failed)");
        return false;
    }
    if (backend == self || isOpenScpRuntimeImage(backend)) {
        if (backend != self) FreeLibrary(backend);
        setD3d9BackendLabel("system (rejected recursive backend)");
        return false;
    }
    if (!system_d3d9::resolveExternal(forwarders, [backend](LPCSTR name) {
            return GetProcAddress(backend, name);
        })) {
        FreeLibrary(backend);
        memset(forwarders, 0, sizeof(forwarders));
        setD3d9BackendLabel("system (backend missing D3D9 exports)");
        return false;
    }
    recordBackendWideName(targetName);
    return true;
}

static BOOL CALLBACK load(PINIT_ONCE,PVOID,PVOID*) {
    if (tryLoadExternalBackend()) return TRUE;
    wchar_t path[MAX_PATH];UINT length=GetSystemDirectoryW(path,MAX_PATH);
    if(!length||length+10>=MAX_PATH)return FALSE;
    wcscat_s(path,L"\\d3d9.dll");
    HMODULE module=LoadLibraryExW(path,nullptr,LOAD_LIBRARY_SEARCH_SYSTEM32);
    if(!module)return FALSE;
#if defined(OPENSCP_SKYLINE_VULKAN) && defined(OPENSCP_SDK_PRELOAD)
    systemProvider=true;
#endif
    return system_d3d9::resolve(forwarders, [module](LPCSTR name) {
        return GetProcAddress(module, name);
    });
}
extern "C" void __cdecl ensure(unsigned index) {
    if(!InitOnceExecuteOnce(&loaded,load,nullptr,nullptr)||!forwarders[index]) {
        RaiseException(ERROR_PROC_NOT_FOUND,EXCEPTION_NONCONTINUABLE,0,nullptr);return;
    }
}
#define THUNK(N,I) extern "C" __declspec(naked) void Proxy##N() { \
    __asm { pushfd } __asm { pushad } __asm { push I } __asm { call ensure } \
    __asm { add esp,4 } __asm { popad } __asm { popfd } __asm { jmp dword ptr [forwarders+I*4] } }
THUNK(16,0) THUNK(17,1) THUNK(18,2) THUNK(19,3) THUNK(20,4) THUNK(21,5)
THUNK(22,6) THUNK(23,7) THUNK(24,8) THUNK(25,9) THUNK(26,10) THUNK(27,11)
THUNK(28,12) THUNK(29,13) THUNK(30,14) THUNK(31,15) THUNK(32,16) THUNK(33,17)
THUNK(34,18) THUNK(35,19) THUNK(36,20)

#include "contour_device.h"
#include "sdk_va_budget.h"
#ifdef OPENSCP_GRAPHICS_TEST
#include "graphics_test.h"
#endif
extern "C" bool contourEnabled;
extern "C" IDirect3D9* WINAPI Proxy37(UINT version) {
    if (factoryCallDepth > 0) return nullptr;
    struct DepthGuard { DepthGuard() { ++factoryCallDepth; } ~DepthGuard() { --factoryCallDepth; } } guard;
    if (!InitOnceExecuteOnce(&loaded,load,nullptr,nullptr) || !forwarders[21]) return nullptr;
    bootstrap();
    auto create = reinterpret_cast<IDirect3D9*(WINAPI*)(UINT)>(forwarders[21]);
#ifdef OPENSCP_GRAPHICS_TEST
    IDirect3D9* factory = graphics_test::create(version, create);
#elif defined(OPENSCP_SKYLINE_VULKAN) && defined(OPENSCP_SDK_PRELOAD)
    // Use the managed-pool-compatible factory only when x86 VA headroom allows
    // 9On12 + D3D12 + Vulkan without starving 8K city allocations.
    IDirect3D9* factory = nullptr;
    if(systemProvider && contourEnabled && contour::sdkMaterialsEnabled() && forwarders[4]
#ifdef OPENSCP_SKYLINE_ISOLATE
       && city_vk::stockOptIn()
#endif
       && sdk_va::canUse9On12()){
        D3D9ON12_ARGS options{};
        options.Enable9On12=TRUE;
        factory=reinterpret_cast<PFN_Direct3DCreate9On12>(forwarders[4])(version,&options,1);
    }
    if(!factory)factory=create(version);
#else
    IDirect3D9* factory = create(version);
#endif
    if (factory && contourEnabled)
        contour::bind(factory, 16, contour::createDevice, contour::originalDevice);
    return factory;
}

extern "C" HRESULT WINAPI Proxy38(UINT version, IDirect3D9Ex** out) {
    if (factoryCallDepth > 0) return system_d3d9::unavailable(version, out);
    struct DepthGuard { DepthGuard() { ++factoryCallDepth; } ~DepthGuard() { --factoryCallDepth; } } guard;
    if (!InitOnceExecuteOnce(&loaded,load,nullptr,nullptr) || !forwarders[22])
        return system_d3d9::unavailable(version, out);
    bootstrap();
    const HRESULT hr = reinterpret_cast<decltype(&Direct3DCreate9Ex)>(forwarders[22])(version, out);
    if (SUCCEEDED(hr) && out && *out && contourEnabled) {
        contour::bind(*out, 16, contour::createDevice, contour::originalDevice);
        contour::bind(*out, 20, contour::createDeviceEx, contour::originalDeviceEx);
    }
    return hr;
}
