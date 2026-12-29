// Standalone Win32 /LARGEADDRESSAWARE test with a real graphics device.
// No game process or game code is used. Link d3d9.lib and run outside the proxy directory.
#define OPENSCP_INDEPENDENT_OWNER
#include "runtime.cpp"
#include <cassert>
#include <d3d9on12.h>

namespace shotTest {
using namespace screenshot;
struct Request {
    unsigned width,height;
    bool black=false,failWrite=false;
    unsigned writes=0,retired=0;
};
static bool __cdecl write(const void* file,unsigned w,unsigned h,Byte* pixels,unsigned bits,unsigned alpha){
    auto& r=*static_cast<Request*>(const_cast<void*>(file));
    ++r.writes;
    assert(pixels && bits==32 && !alpha && w==r.width && h==r.height);
    auto data=reinterpret_cast<const DWORD*>(pixels);
    for(unsigned i=0;i<h;++i){
        DWORD color=r.black?0u:(i==0?0xff112233u:(i+1==h?0xff00ff00u:0xff776655u));
        for(unsigned j=0;j<w;++j)assert(data[w*i+j]==color);
    }
    return !r.failWrite;
}
static bool __fastcall native(Byte* raster,void*,void* file){
    auto& r=*static_cast<Request*>(file);
    if(!raster)return false;
    unsigned size=r.width*r.height*4;
    Vector buffer{raster,raster,raster};
    assert(empty(&buffer,nullptr,size,nullptr)==&buffer);
    assert(!buffer.begin && !buffer.end && !buffer.capacity);
    take(raster,nullptr,buffer.begin,size,nullptr);
    save(file,r.width,r.height,buffer.begin,32,0);
    ++r.retired;
    return true; // As in the retail caller, both inner return values are ignored.
}
static unsigned avail(){
    sdk_va::Headroom h{};
    assert(sdk_va::queryTotals(&h));
    return h.availVirtualMiB;
}
struct Reserve {
    std::vector<void*> ranges;
    void limit(unsigned left){
        for(unsigned step:{64u,16u,4u,1u})while(avail()>=left+step){
            auto p=VirtualAlloc(nullptr,step<<20,MEM_RESERVE,PAGE_NOACCESS);
            if(!p)break;
            ranges.push_back(p);
        }
    }
    // Split the remaining address space without committing memory. Total
    // free VA alone cannot predict whether a full frame will fit.
    void fragment(){
        for(uintptr_t at=0;;){
            MEMORY_BASIC_INFORMATION region{};
            if(!VirtualQuery(reinterpret_cast<void*>(at),&region,sizeof(region)))break;
            auto next=uintptr_t(region.BaseAddress)+region.RegionSize;
            if(next<=at)break;
            if(region.State==MEM_FREE && region.RegionSize>5u<<20){
                auto slot=(at+0xffffu+ (4u<<20))&~0xffffu;
                auto p=VirtualAlloc(reinterpret_cast<void*>(slot),65536,MEM_RESERVE,PAGE_NOACCESS);
                if(p){ranges.push_back(p);next=slot+65536;}
            }
            at=next;
        }
    }
    ~Reserve(){for(auto p:ranges)assert(VirtualFree(p,0,MEM_RELEASE));}
};
static void run(Device* dev,unsigned w,unsigned h,unsigned count){
    ComPtr<IDirect3DTexture9> texture;
    ComPtr<Surface> surface;
    assert(SUCCEEDED(dev->CreateTexture(w,h,1,D3DUSAGE_RENDERTARGET,D3DFMT_A8R8G8B8,
                                       D3DPOOL_DEFAULT,&texture,nullptr)));
    assert(SUCCEEDED(texture->GetSurfaceLevel(0,&surface)));
    auto fill=[&](unsigned top,unsigned bottom,DWORD color){
        RECT rect={0,LONG(top),LONG(w),LONG(bottom)};
        assert(SUCCEEDED(dev->ColorFill(surface.Get(),&rect,color)));
    };
    fill(0,h,0xff776655u);fill(0,1,0xff112233u);fill(h-1,h,0xff00ff00u);
    struct Raster { unsigned unused,flags; IUnknown* resource; Byte extra[12]; };
    Raster src{0,9,texture.Get(),{}};
    auto raster=reinterpret_cast<Byte*>(&src);
    Request r{w,h};
    assert(!flush(nullptr,nullptr,&r) && !current && !r.retired);
    auto refs=[&]{surface->AddRef();return surface->Release();};
    assert(flush(raster,nullptr,&r) && r.writes==1 && !current);
    const auto initial=refs();
    {
        Reserve pages;
        pages.limit(184);
        const unsigned before=avail();
        assert(before<=185);
        for(unsigned i=0;i<count;++i){
            assert(flush(raster,nullptr,&r) && !current && refs()==initial);
        }
        assert(r.writes==count+1 && r.retired==r.writes);
        printf("PASS %ux%u x%u pixel-exact, VA free %u -> %u MiB\n",w,h,count,before,avail());
        if(w==1920){
            Reserve fragments;
            fragments.fragment();
            assert(!VirtualAlloc(nullptr,w*h*4,MEM_RESERVE,PAGE_NOACCESS));
            Request retry{w,h};
            // A driver may also satisfy the readback from a cached allocation.
            bool ok=flush(raster,nullptr,&retry);
            assert(retry.retired==1 && retry.writes==unsigned(ok) && !current && refs()==initial);
            printf("PASS fragmented %u MiB, no 8294400-byte interval, writes=%u\n",avail(),retry.writes);
        }
    }
    src.resource=nullptr;
    assert(!flush(raster,nullptr,&r) && !current);
    src.resource=surface.Get();src.flags=1;
    --r.width;
    assert(!flush(raster,nullptr,&r) && !current);
    ++r.width;
    assert(r.writes==count+1 && r.retired==count+3);
    r.failWrite=true;
    assert(!flush(raster,nullptr,&r) && !current && r.writes==count+2);
    r.failWrite=false;
    fill(0,h,0);r.black=true;
    assert(flush(raster,nullptr,&r) && r.writes==count+3 && refs()==initial);
    assert(r.retired==count+5 && !current);
}
static void device(bool translated){
    D3D9ON12_ARGS opt{};opt.Enable9On12=TRUE;
    ComPtr<IDirect3D9> factory;
    factory.Attach(translated?Direct3DCreate9On12(32,&opt,1):Direct3DCreate9(D3D_SDK_VERSION));
    assert(factory);
    D3DPRESENT_PARAMETERS pp{};
    pp.Windowed=TRUE;pp.SwapEffect=D3DSWAPEFFECT_DISCARD;
    pp.BackBufferWidth=pp.BackBufferHeight=1;
    pp.hDeviceWindow=GetDesktopWindow();
    ComPtr<Device> dev;
    assert(SUCCEEDED(factory->CreateDevice(0,D3DDEVTYPE_HAL,pp.hDeviceWindow,
            D3DCREATE_HARDWARE_VERTEXPROCESSING|D3DCREATE_MULTITHREADED,&pp,&dev)));
    puts(translated?"D3D9On12":"D3D9");
    run(dev.Get(),1920,1080,32);
    run(dev.Get(),1351,759,8);
}
static void check(){
    auto entry=&native;
    memcpy(&original,&entry,sizeof(original));
    png=write;
    assert(validSize(1920,1080,8294400) && !validSize(1920,1080,8294464));
    assert(!validSize(65536,65536,0) && !validSize(0,0,0));
    Byte buf[48]{};
    for(unsigned i=0;i<48;++i)buf[i]=Byte(i);
    assert(!packRows({-16,buf},3,3) && !packRows({8,buf},3,3) && !packRows({16,nullptr},3,3));
    assert(packRows({16,buf},3,3));
    for(unsigned j=0;j<36;++j)assert(buf[j]==j+j/12*4);
    device(true);device(false);
    puts("PASS retire once, failed read/write, recovery, real black, pitch and size guards");
}
}
int main(){shotTest::check();}
