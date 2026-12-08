#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <d3d9.h>
#include <cstdio>
int wmain(int argc,wchar_t** argv) {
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
