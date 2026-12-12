#pragma once
// Optional retail test build only. The system export table and 8K bootstrap
// stay in the original proxy. Never interpret DXVK ordinals as Windows ones.
namespace graphics_test {
using Factory = IDirect3D9* (WINAPI*)(UINT);

static IDirect3D9* create(UINT version, Factory systemFactory) {
    HMODULE self = nullptr;
    wchar_t path[MAX_PATH]{};
    if (!GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS |
                            GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                            reinterpret_cast<LPCWSTR>(&create), &self))
        return systemFactory(version);
    DWORD n = GetModuleFileNameW(self, path, MAX_PATH);
    if (!n || n >= MAX_PATH) return systemFactory(version);
    auto name = wcsrchr(path, L'\\');
    if (!name || MAX_PATH - (name - path) < 40) return systemFactory(version);
    ++name;
    auto room = MAX_PATH - size_t(name - path);
    wcscpy_s(name, room, L"OpenSCP-dxvk-x86.dll");
    if (GetFileAttributesW(path) == INVALID_FILE_ATTRIBUTES) {
        mapDiagnostic("graphics: system D3D9");
        return systemFactory(version);
    }
    // Use the map runtime log directory for this process only.
    wchar_t ini[MAX_PATH]{}, directory[MAX_PATH]{};
    wcscpy_s(ini, path);
    wcscpy_s(ini + (name - path), room, L"OpenSCP-map-runtime.ini");
    DWORD count = GetPrivateProfileStringW(L"runtime", L"log", L"", directory, MAX_PATH, ini);
    if (count && count < MAX_PATH-1) {
        if (auto end = wcsrchr(directory, L'\\')) {
            *end = 0;
            SetEnvironmentVariableW(L"DXVK_LOG_PATH", directory);
            SetEnvironmentVariableW(L"DXVK_SHADER_CACHE_PATH", directory);
        }
    }
    SetEnvironmentVariableW(L"DXVK_HUD", L"devinfo,fps,frametimes,gpuload,compiler,memory");
    // Pin the single factory for all subsequent calls. A loaded backend owns
    // the vtables of every object it creates until process exit.
    static HMODULE backend = LoadLibraryExW(path, nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32);
    auto factory = backend ? reinterpret_cast<Factory>(GetProcAddress(backend,"Direct3DCreate9")) : nullptr;
    if (factory) {
        if (auto object = factory(version)) {
            mapDiagnostic("graphics: DXVK D3D9 factory created");
            return object;
        }
    }
    mapDiagnostic("graphics: DXVK factory unavailable, using system D3D9");
    return systemFactory(version);
}
}
