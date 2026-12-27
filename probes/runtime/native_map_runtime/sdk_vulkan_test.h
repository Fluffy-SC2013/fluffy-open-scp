#pragma once
// Standalone hardware regression only. The retail renderer never reads
// back pixels. The test drives the same EndScene and device-reset path.
extern "C" __declspec(dllexport) DWORD NvOptimusEnablement=1;
static void checkVulkan(IDirect3DDevice9* dev,D3DPRESENT_PARAMETERS& pp){
    using Microsoft::WRL::ComPtr;
    constexpr DWORD dark=0x00516273;
    for(UINT w:{1920u,1351u,3840u}){
        pp.BackBufferWidth=w;
        pp.BackBufferHeight=w*9/16;
        assert(SUCCEEDED(dev->Reset(&pp)));
        assert(!city_vk::active);
        ComPtr<IDirect3DSurface9> back,copy,off;
        assert(SUCCEEDED(dev->GetBackBuffer(0,0,D3DBACKBUFFER_TYPE_MONO,&back)));
        assert(SUCCEEDED(dev->CreateOffscreenPlainSurface(w,pp.BackBufferHeight,pp.BackBufferFormat,
            D3DPOOL_SYSTEMMEM,&copy,nullptr)));
        assert(SUCCEEDED(dev->CreateRenderTarget(w,pp.BackBufferHeight,pp.BackBufferFormat,
            D3DMULTISAMPLE_NONE,0,FALSE,&off,nullptr)));
        auto frame=[&](){
            assert(SUCCEEDED(dev->BeginScene()));
            assert(SUCCEEDED(dev->Clear(0,nullptr,D3DCLEAR_TARGET,0xff000000|dark,0,0)));
            assert(SUCCEEDED(dev->EndScene()));
        };
        auto check=[&](bool processed,bool split){
            assert(SUCCEEDED(dev->GetRenderTargetData(back.Get(),copy.Get())));
            D3DLOCKED_RECT rect{};
            assert(SUCCEEDED(copy->LockRect(&rect,nullptr,D3DLOCK_READONLY)));
            auto row=reinterpret_cast<const DWORD*>(static_cast<const BYTE*>(rect.pBits)+(pp.BackBufferHeight/2)*rect.Pitch);
            const auto rgb=[&](unsigned x){return row[x]&0x00ffffff;};
            assert(rgb(0)==dark && rgb(w-1)==dark);
            assert((rgb(w-2)!=dark)==processed);
            assert(rgb(10)==(split?dark:rgb(w-2)));
            assert(rgb(w/2)==(split?0xffbc42:rgb(w-2)));
            assert(SUCCEEDED(copy->UnlockRect()));
        };
        city=false;
        frame(); check(false,false);
        city=true;
        frameReady=false;
        for(unsigned n=0;n<8;++n)frame();
        check(false,false);
        assert(!city_vk::active && !city_vk::unsupported);
        frameReady=true;
        assert(SUCCEEDED(dev->SetRenderTarget(0,off.Get())));
        frame();
        assert(!city_vk::active);
        assert(SUCCEEDED(dev->SetRenderTarget(0,back.Get())));
        frame(); check(true,false);
        assert(city_vk::active && city_vk::active->index==1);
        assert(SUCCEEDED(dev->ColorFill(back.Get(),nullptr,0xff000000|dark)));
        city_vk::finish(dev,true,true);
        check(true,true);
        for(unsigned n=0;n<9;++n){frame();check(true,false);}
        assert(city_vk::active->index==11);
        if(w==1920){
            // No readback between frames: exercise actual allocator reuse.
            for(unsigned i=0;i<120;++i)frame();
            check(true,false);
            assert(city_vk::active->index==131);
            puts("PASS 120/120 Vulkan submissions without per-frame readback");
        }
        frameReady=false;
        auto resolve=city_vk::active;
        const auto submits=resolve->index;
        frame(); check(false,false);
        assert(city_vk::active==resolve && resolve->index==submits);
#ifdef OPENSCP_SKYLINE_MEMORY
        ComPtr<IDirect3DTexture9> managed;
        assert(SUCCEEDED(dev->CreateTexture(64,64,1,0,D3DFMT_A8R8G8B8,D3DPOOL_MANAGED,&managed,nullptr)));
        D3DLOCKED_RECT tex{};
        assert(SUCCEEDED(managed->LockRect(0,&tex,nullptr,0)));
        *static_cast<DWORD*>(tex.pBits)=0xff31acde;
        assert(SUCCEEDED(managed->UnlockRect(0)));
        managed->PreLoad();
#endif
        city=false;
        frame(); check(false,false);
        assert(!city_vk::active);
#ifdef OPENSCP_SKYLINE_MEMORY
        assert(SUCCEEDED(managed->LockRect(0,&tex,nullptr,D3DLOCK_READONLY)));
        assert(*static_cast<DWORD*>(tex.pBits)==0xff31acde);
        assert(SUCCEEDED(managed->UnlockRect(0)));
        managed->PreLoad();
        frame(); check(false,false);
#endif
        frameReady=true;
        city=true;
        frame(); check(true,false);
        printf("PASS Vulkan city %ux%u, menu, loading bypass, offscreen, split, three slots, re-entry and reset\n",w,pp.BackBufferHeight);
    }
    assert(SUCCEEDED(dev->Reset(&pp)) && !city_vk::active);
}
