// Independent x64 proof only. Keep this executable outside the game directory.
// Compile with cl /std:c++17 /W4 /WX /O2 address_space_test.cpp d3d9.lib user32.lib
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <d3d9.h>
#include <cstdint>
#include <cstdio>
#include <cstring>

#define CHECK(expr) do { if(!(expr)){ std::fprintf(stderr,"failed at %d\n",__LINE__);return 1; } } while(false)
static_assert(sizeof(void*)==8,"Run with the x64 toolchain");
constexpr size_t boundary=1ull<<32;
static unsigned char* resolve(unsigned char* base,size_t size,uint64_t offset,size_t length){
    if(offset>size || length>size-offset)return nullptr;
    return base+offset;
}
int main(){
    SYSTEM_INFO info{};
    GetSystemInfo(&info);
    const size_t page=info.dwPageSize, total=boundary+page;
    auto arena=static_cast<unsigned char*>(VirtualAlloc(nullptr,total,MEM_RESERVE,PAGE_NOACCESS));
    CHECK(arena);
    CHECK(!resolve(arena,total,UINT64_MAX,1) && !resolve(arena,total,total-1,2));
    auto farPage=resolve(arena,total,boundary,page);
    CHECK(farPage && uintptr_t(farPage)-uintptr_t(arena)==boundary);
    CHECK(VirtualAlloc(arena,page,MEM_COMMIT,PAGE_READWRITE)==arena);
    CHECK(VirtualAlloc(farPage,page,MEM_COMMIT,PAGE_READWRITE)==farPage);
    std::memset(arena,0x35,page);
    std::memset(farPage,0x36,page);
    CHECK(uint32_t(uintptr_t(arena))==uint32_t(uintptr_t(farPage)));
    CHECK(arena[0]==0x35 && farPage[0]==0x36);

    auto factory=Direct3DCreate9(D3D_SDK_VERSION);
    CHECK(factory);
    D3DPRESENT_PARAMETERS pp{};
    pp.Windowed=TRUE;
    pp.BackBufferWidth=pp.BackBufferHeight=1;
    pp.SwapEffect=D3DSWAPEFFECT_DISCARD;
    pp.hDeviceWindow=GetDesktopWindow();
    IDirect3DDevice9* dev=nullptr;
    CHECK(SUCCEEDED(factory->CreateDevice(0,D3DDEVTYPE_HAL,pp.hDeviceWindow,
        D3DCREATE_HARDWARE_VERTEXPROCESSING,&pp,&dev)));
    IDirect3DVertexBuffer9* vb=nullptr;
    CHECK(SUCCEEDED(dev->CreateVertexBuffer(info.dwPageSize,0,0,D3DPOOL_SYSTEMMEM,&vb,nullptr)));
    void* mapped=nullptr;
    CHECK(SUCCEEDED(vb->Lock(0,0,&mapped,0)));
    std::memcpy(mapped,farPage,page);
    CHECK(SUCCEEDED(vb->Unlock()));
    CHECK(SUCCEEDED(vb->Lock(0,0,&mapped,D3DLOCK_READONLY)));
    CHECK(std::memcmp(mapped,farPage,page)==0 && std::memcmp(mapped,arena,page)!=0);
    CHECK(SUCCEEDED(vb->Unlock()));
    vb->Release();
    dev->Release();
    factory->Release();
    CHECK(VirtualFree(arena,0,MEM_RELEASE));
    std::printf("PASS x64 D3D9 vertex buffer, reserved=%zu committed=%zu offset=%zu\n",total,page*2,boundary);
}
