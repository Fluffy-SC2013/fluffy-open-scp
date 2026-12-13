#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <d3d9.h>
#include <cstdio>
#include "system_d3d9.h"
static IDirect3D9* WINAPI basic(UINT) { return nullptr; }
static bool basicOnly() {
    FARPROC table[23]{};
    if (!system_d3d9::resolve(table, [](LPCSTR name) -> FARPROC {
        return !IS_INTRESOURCE(name) && !strcmp(name,"Direct3DCreate9")
            ? reinterpret_cast<FARPROC>(basic) : nullptr;
    })) return false;
    if (table[21] != reinterpret_cast<FARPROC>(basic) || table[22]) return false;
    reinterpret_cast<decltype(&D3DPERF_SetMarker)>(table[15])(0,L"test");
    return reinterpret_cast<decltype(&D3DPERF_BeginEvent)>(table[11])(0,L"test") == -1
        && reinterpret_cast<decltype(&D3DPERF_EndEvent)>(table[12])() == -1;
}
int wmain(int argc,wchar_t** argv) {
    if(!basicOnly())return 6;
    if(argc!=2)return 1;
    HMODULE module=LoadLibraryW(argv[1]);if(!module){printf("LoadLibrary failed: %lu\n",GetLastError());return 2;}
    for(unsigned i=16;i<=38;i++)if(!GetProcAddress(module,MAKEINTRESOURCEA(i))){printf("Missing ordinal: %u\n",i);return 3;}
    auto status=reinterpret_cast<DWORD(WINAPI*)()>(GetProcAddress(module,"D3DPERF_GetStatus"));
    auto create=reinterpret_cast<IDirect3D9*(WINAPI*)(UINT)>(GetProcAddress(module,"Direct3DCreate9"));
    if(!status||!create)return 4;
    status();IDirect3D9* object=create(D3D_SDK_VERSION);if(!object){puts("D3D9 factory unavailable");return 5;}
    object->Release();puts("PASS: all 23 exports, system forwarding, Direct3DCreate9 and Release");
    return 0;
}
