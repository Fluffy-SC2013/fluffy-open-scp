// Forward the Windows d3d9 ABI. Bootstrap only from factory entrypoints, outside DllMain.
// Export inventory cross-checked against the local Simoder exports.rs and system DLL.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include "system_d3d9.h"
extern "C" void bootstrap();
extern "C" FARPROC forwarders[23]={};
static INIT_ONCE loaded=INIT_ONCE_STATIC_INIT, booted=INIT_ONCE_STATIC_INIT;
static BOOL CALLBACK load(PINIT_ONCE,PVOID,PVOID*) {
    wchar_t path[MAX_PATH];UINT length=GetSystemDirectoryW(path,MAX_PATH);
    if(!length||length+10>=MAX_PATH)return FALSE;
    wcscat_s(path,L"\\d3d9.dll");
    HMODULE module=LoadLibraryExW(path,nullptr,LOAD_LIBRARY_SEARCH_SYSTEM32);
    if(!module)return FALSE;
    return system_d3d9::resolve(forwarders, [module](LPCSTR name) {
        return GetProcAddress(module, name);
    });
}
static BOOL CALLBACK start(PINIT_ONCE,PVOID,PVOID*) {bootstrap();return TRUE;}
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
#ifdef OPENSCP_GRAPHICS_TEST
#include "graphics_test.h"
#endif
extern "C" bool contourEnabled;
extern "C" IDirect3D9* WINAPI Proxy37(UINT version) {
    if (!InitOnceExecuteOnce(&loaded,load,nullptr,nullptr) || !forwarders[21]) return nullptr;
    InitOnceExecuteOnce(&booted,start,nullptr,nullptr);
    auto create = reinterpret_cast<IDirect3D9*(WINAPI*)(UINT)>(forwarders[21]);
#ifdef OPENSCP_GRAPHICS_TEST
    IDirect3D9* factory = graphics_test::create(version, create);
#else
    IDirect3D9* factory = create(version);
#endif
    if (factory && contourEnabled)
        contour::bind(factory, 16, contour::createDevice, contour::originalDevice);
    return factory;
}

extern "C" HRESULT WINAPI Proxy38(UINT version, IDirect3D9Ex** out) {
    if (!InitOnceExecuteOnce(&loaded,load,nullptr,nullptr) || !forwarders[22])
        return system_d3d9::unavailable(version, out);
    InitOnceExecuteOnce(&booted,start,nullptr,nullptr);
    return reinterpret_cast<decltype(&Direct3DCreate9Ex)>(forwarders[22])(version, out);
}
