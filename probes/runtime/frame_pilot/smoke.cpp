#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <d3d9.h>
#include <cstdio>
int wmain(int argc,wchar_t** argv) {
    if(argc!=2)return 1;
    auto module=LoadLibraryW(argv[1]);
    if(!module)return 2;
    for(unsigned i=16;i<=38;i++)if(!GetProcAddress(module,MAKEINTRESOURCEA(i)))return 3;
    using Factory=IDirect3D9* (WINAPI*)(UINT);
    auto create=reinterpret_cast<Factory>(GetProcAddress(module,"Direct3DCreate9"));
    if(!create)return 4;
    auto factory=create(D3D_SDK_VERSION);
    if(!factory)return 5;
    HWND w=CreateWindowW(L"STATIC",L"OpenSCP test",WS_POPUP,0,0,320,240,nullptr,nullptr,GetModuleHandleW(nullptr),nullptr);
    D3DPRESENT_PARAMETERS pp{};
    pp.Windowed=TRUE;
    pp.SwapEffect=D3DSWAPEFFECT_DISCARD;
    pp.hDeviceWindow=w;
    pp.BackBufferWidth=320;
    pp.BackBufferHeight=240;
    IDirect3DDevice9* device=nullptr;
    if(FAILED(factory->CreateDevice(0,D3DDEVTYPE_HAL,w,D3DCREATE_HARDWARE_VERTEXPROCESSING,&pp,&device)))return 6;
    LARGE_INTEGER freq{};
    QueryPerformanceFrequency(&freq);
    for(int i=0;i<242;i++){
        if(i==65)Sleep(65);
        if(FAILED(device->BeginScene()))return 9;
        if(i>=121){
            LARGE_INTEGER start{},now{};
            QueryPerformanceCounter(&start);
            do { QueryPerformanceCounter(&now); } while(now.QuadPart-start.QuadPart < freq.QuadPart/250);
        }
        if(FAILED(device->Clear(0,nullptr,D3DCLEAR_TARGET,0xff334455+i,1.f,0)))return 7;
        if(FAILED(device->EndScene()))return 10;
        if(FAILED(device->Present(nullptr,nullptr,nullptr,nullptr)))return 8;
    }
    device->Release();
    factory->Release();
    DestroyWindow(w);
    puts("242 presents OK");
    return 0;
}
