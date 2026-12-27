#pragma once
// Standalone hardware regression only. The retail renderer never reads
// back pixels. The test drives the same EndScene and device-reset path.
extern "C" __declspec(dllexport) DWORD NvOptimusEnablement=1;
#ifdef OPENSCP_SKYLINE_HDR10
static void checkHdr10(IDirect3DDevice9* dev,UINT w,UINT h){
    using Microsoft::WRL::ComPtr;
    ComPtr<IDirect3DDevice9On12> provider;
    ComPtr<ID3D12Device> device;
    assert(SUCCEEDED(dev->QueryInterface(IID_PPV_ARGS(&provider))));
    assert(SUCCEEDED(provider->GetD3D12Device(IID_PPV_ARGS(&device))));
    city_vk::Resolve hdr;
    assert(hdr.initHdr10(device.Get(),w,h,203,203)<0);
    assert(hdr.initHdr10(device.Get(),w,h,203,10001)<0);
    assert(!hdr.heap && hdr.initHdr10(device.Get(),w,h,203,1000)==0);
    ComPtr<IDirect3DSurface9> src,dst,upload,read;
    constexpr auto fp=D3DFMT_A16B16G16R16F;
    constexpr auto ten=D3DFMT_A2B10G10R10;
    assert(SUCCEEDED(dev->CreateRenderTarget(w,h,fp,D3DMULTISAMPLE_NONE,0,FALSE,&src,nullptr)));
    assert(SUCCEEDED(dev->CreateRenderTarget(w,h,ten,D3DMULTISAMPLE_NONE,0,FALSE,&dst,nullptr)));
    assert(SUCCEEDED(dev->CreateOffscreenPlainSurface(w,h,fp,D3DPOOL_SYSTEMMEM,&upload,nullptr)));
    assert(SUCCEEDED(dev->CreateOffscreenPlainSurface(w,h,ten,D3DPOOL_SYSTEMMEM,&read,nullptr)));
    // Half float black, 1x/4x neutral, primaries, 16x neutral and negative.
    constexpr WORD one=0x3c00,four=0x4400,high=0x4c00;
    constexpr WORD samples[][4]={{0,0,0,one},{one,one,one,0},{four,four,four,one},
        {one,0,0,one},{0,one,0,one},{0,0,one,one},{high,high,high,one},{0xbc00,0,0,one}};
    // Independent ST 2084 reference, diffuse white 203 nits / peak 1000 nits.
    constexpr int codes[][3]={{0,0,0},{594,594,594},{702,702,702},{545,335,225},
        {479,585,355},{296,201,582},{749,749,749},{0,0,0}};
    D3DLOCKED_RECT rect{};
    assert(SUCCEEDED(upload->LockRect(&rect,nullptr,0)));
    for(UINT y=0;y<h;++y){
        auto row=static_cast<BYTE*>(rect.pBits)+y*rect.Pitch;
        for(UINT x=0;x<w;++x)memcpy(row+8*x,samples[(x+y)%8],8);
    }
    assert(SUCCEEDED(upload->UnlockRect()));
    assert(SUCCEEDED(dev->UpdateSurface(upload.Get(),nullptr,src.Get(),nullptr)));
    assert(hdr.run(provider.Get(),src.Get(),false)==-17);
    assert(hdr.run(provider.Get(),src.Get(),false,src.Get())==-17);
    assert(hdr.run(provider.Get(),dst.Get(),false,src.Get())==-11);
    for(int i=0;i<4;++i)assert(hdr.run(provider.Get(),src.Get(),false,dst.Get())==1);
    assert(SUCCEEDED(dev->GetRenderTargetData(dst.Get(),read.Get())));
    assert(SUCCEEDED(read->LockRect(&rect,nullptr,D3DLOCK_READONLY)));
    for(UINT y=0;y<h;++y){
        auto row=reinterpret_cast<const DWORD*>(static_cast<const BYTE*>(rect.pBits)+y*rect.Pitch);
        for(UINT x=0;x<w;++x){
            assert((row[x]>>30)==3);
            for(int c=0;c<3;++c){
                int code=int((row[x]>>(10*c))&1023u);
                assert(abs(code-codes[(x+y)%8][c])<=1);
            }
        }
    }
    assert(SUCCEEDED(read->UnlockRect()));
    // Source must stay linear. Reuse and read the source after the GPU fence.
    assert(SUCCEEDED(dev->GetRenderTargetData(src.Get(),upload.Get())));
    assert(SUCCEEDED(upload->LockRect(&rect,nullptr,D3DLOCK_READONLY)));
    assert(!memcmp(rect.pBits,samples,sizeof(samples)));
    assert(SUCCEEDED(upload->UnlockRect()));
    printf("PASS Vulkan FP16 to BT.2020/PQ RGB10A2 %ux%u, +/-1 code, source preserved\n",w,h);
}
#endif

static void checkVulkan(IDirect3DDevice9* dev,D3DPRESENT_PARAMETERS& pp){
    using Microsoft::WRL::ComPtr;
#ifdef OPENSCP_SKYLINE_HDR10
    checkHdr10(dev,1351,759);
    checkHdr10(dev,3840,2160);
#endif
    // Verify x86 VA admission guards before touching Vulkan or 9On12.
    {
        sdk_va::Headroom healthy{SIZE_T(2048u)<<20,SIZE_T(1024u)<<20,2048u,8192u};
        sdk_va::Headroom lowVa{SIZE_T(400u)<<20,SIZE_T(300u)<<20,400u,8192u};
        sdk_va::Headroom frag{SIZE_T(1500u)<<20,SIZE_T(96u)<<20,1500u,8192u};
        assert(sdk_va::admit9On12(healthy,false) && !sdk_va::admit9On12(healthy,true));
        if constexpr (sizeof(void*)==4){
            assert(!sdk_va::admit9On12(lowVa,false) && !sdk_va::admit9On12(frag,false));
            assert(sdk_va::admitVulkanResolve(healthy,1920,1080,1920ull*1080*8,false));
            assert(sdk_va::admitVulkanResolve(healthy,3840,2160,3840ull*2160*8,false));
            assert(!sdk_va::admitVulkanResolve(healthy,8192,8192,8192ull*8192*8,false));
            assert(!sdk_va::admitVulkanResolve(lowVa,1920,1080,1920ull*1080*8,false));
            assert(!sdk_va::admitVulkanResolve(frag,1920,1080,1920ull*1080*8,false));
        }
        assert(!sdk_va::admitVulkanResolve(healthy,1920,1080,1920ull*1080*8,true));
        puts("PASS x86 VA admission guards for 9On12 and Vulkan resolve");
    }
    constexpr DWORD dark=0x00516273;
    for(UINT w:{1920u,1351u,3840u}){
        pp.BackBufferWidth=w;
        pp.BackBufferHeight=w*9/16;
        assert(SUCCEEDED(dev->Reset(&pp)));
        assert(!city_vk::active);
        if(w==1920){
            // Low-VA override must trim load caches and skip Vulkan cleanly without crashing.
            const unsigned beforeTrim=trimCalls;
            city_vk::vaHeadroomOverride=0;
            city=true;frameReady=true;
            assert(SUCCEEDED(dev->BeginScene()) && SUCCEEDED(dev->EndScene()));
            assert(!city_vk::active && city_vk::unsupported && trimCalls>beforeTrim);
            city_vk::vaHeadroomOverride=-1;
            city_vk::reset();
            assert(!city_vk::unsupported);
        }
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
#ifdef OPENSCP_SKYLINE_FENCE
        authored=true;
        // Real Vulkan submissions on the protected path, including slot reuse.
        for(unsigned i=0;i<8;++i){frame();check(true,false);}
        auto delayed=city_vk::active;
        assert(!delayed->late);
        const auto count=delayed->index;
        // Model a missing output signal on an idle shared fence. No queue
        // waits for this synthetic value. The same back buffer must stay usable.
        auto withhold=[&](){
            assert(delayed->sync->GetCompletedValue()==delayed->sequence);
            ++delayed->sequence;
            assert(!delayed->waitForOutput(true,1) && delayed->busy());
        };
        withhold();
        frame();check(false,false);
        assert(delayed->index==count && delayed->busy());
        assert(SUCCEEDED(delayed->sync->Signal(delayed->sequence)));
        frame();check(true,false);
        assert(delayed->index==count+1 && !delayed->late);
        withhold();
        city=false;
        frame();check(false,false);
        assert(!city_vk::active && city_vk::retiring==delayed);
        city=true;
        frame();check(false,false);
        assert(!city_vk::active && city_vk::retiring==delayed);
        assert(SUCCEEDED(delayed->sync->Signal(delayed->sequence)));
        frame();check(true,false);
        assert(city_vk::active && !city_vk::retiring);
        authored=false;
        puts("PASS authored Vulkan bounded wait, withheld signal, native frame, deferred cleanup and recovery");
#endif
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
