#pragma once
#include <algorithm>
#include <vector>
// Standalone hardware regression only. The retail renderer never reads
// back pixels. The test drives the same EndScene and device-reset path.
extern "C" __declspec(dllexport) DWORD NvOptimusEnablement=1;
#ifdef OPENSCP_SKYLINE_WORKER64
static void waitWorker(city_vk::Resolve& resolve){
    const auto deadline=GetTickCount64()+10000;
    while(resolve.creating() && GetTickCount64()<deadline)Sleep(1);
    assert(resolve.creationResult()==0);
    auto& worker=resolve.remote;
    while(!worker.state())Sleep(2);
    if(worker.state()!=1){
        DWORD status=0;
        GetExitCodeProcess(worker.process.h,&status);
        fprintf(stderr,"Vulkan worker startup failed: %ux%u exit=%lu wire=%ld elapsed=%llu ms\n",
            resolve.width,resolve.height,status,worker.wire?worker.wire->status:-999L,
            GetTickCount64()-worker.started);
    }
    assert(worker.state()==1);
    assert(GetProcessId(worker.process.h)!=GetCurrentProcessId());
}
#endif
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
#ifdef OPENSCP_SKYLINE_WORKER64
    waitWorker(hdr);
#endif
    assert(hdr.stride==2*hdr.outputStride && !(hdr.outputOffset%512));
    assert(hdr.buffer->GetDesc().Width==UINT64(hdr.outputStride)*h*3);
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

static void checkSplitPixels(IDirect3DDevice9* dev,IDirect3DSurface9* back,
                             IDirect3DSurface9* copy,UINT width,UINT height){
    // Compare both modes against the same non-uniform image. Poison both
    // shared planes between them so the left half cannot pass by accident.
    const auto original=[](UINT x,UINT y){
        return 0xff000000u | ((x*0x2110du+y*0x70413u+(x^y)*53u)&0xffffffu);
    };
    std::vector<DWORD> full(size_t(width)*height);
    const auto first=city_vk::active->index;
    for(unsigned pass=0;pass<2;++pass){
        D3DLOCKED_RECT rect{};
        assert(SUCCEEDED(copy->LockRect(&rect,nullptr,0)));
        for(UINT y=0;y<height;++y){
            auto line=reinterpret_cast<DWORD*>(static_cast<BYTE*>(rect.pBits)+y*rect.Pitch);
            for(UINT x=0;x<width;++x)line[x]=original(x,y);
        }
        assert(SUCCEEDED(copy->UnlockRect()));
        assert(SUCCEEDED(dev->UpdateSurface(copy,nullptr,back,nullptr)));
        city_vk::finish(dev,true,pass!=0);
        assert(SUCCEEDED(dev->GetRenderTargetData(back,copy)));
        assert(SUCCEEDED(copy->LockRect(&rect,nullptr,D3DLOCK_READONLY)));
        for(UINT y=0;y<height;++y){
            auto line=reinterpret_cast<const DWORD*>(static_cast<const BYTE*>(rect.pBits)+y*rect.Pitch);
            for(UINT x=0;x<width;++x){
                const auto i=size_t(y)*width+x;
                if(!pass)full[i]=line[x];
                else{
                    const auto expected=x<width/2?original(x,y):x==width/2?0xffffbc42u:full[i];
                    assert(((line[x]^expected)&0xffffffu)==0);
                }
            }
        }
        assert(SUCCEEDED(copy->UnlockRect()));
        if(!pass){
            assert(SUCCEEDED(dev->ColorFill(back,nullptr,0xff221144u)));
            city_vk::finish(dev,true,false);
        }
    }
    assert(city_vk::active && city_vk::active->index==first+3);
    printf("PASS split %ux%u original left, divider and exact full-resolve RGB on right\n",width,height);
}

static void checkVulkan(IDirect3DDevice9* dev,D3DPRESENT_PARAMETERS& pp){
    using Microsoft::WRL::ComPtr;
#ifdef OPENSCP_SKYLINE_HDR10
    checkHdr10(dev,1351,759);
    checkHdr10(dev,3840,2160);
#endif
    // Verify x86 VA admission guards before touching Vulkan or 9On12.
    {
        // All 12-page layouts, including an interval straddling a probe,
        // a short trailing hole and a region ending at the address limit.
        for(UINT mask=0;mask<4096;++mask){
            for(UINT need=1;need<=13;++need){
                const UINT run=(1u<<need)-1;
                bool expected=false;
                for(UINT i=0;i+need<=12;++i)expected|=((mask>>i)&run)==run;
                const auto query=[mask](uintptr_t at,uintptr_t& end,bool& available){
                    assert(at<12);
                    available=((mask>>at)&1)!=0;
                    end=at;
                    while(end<11 && (((mask>>(end+1))&1)!=0)==available)++end;
                    return true;
                };
                assert(sdk_va::fitsInterval(0,11,need,query)==expected);
            }
        }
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
            unsigned scans=0;
            auto interval=[&](SIZE_T min){++scans;assert(min==128u<<20);return SIZE_T(128u<<20);};
            assert(!sdk_va::checkResolve(0,1920,1080,1920ull*1080*8,false,interval) && !scans);
            assert(sdk_va::checkResolve(4095,1920,1080,1920ull*1080*8,false,interval) && scans==1);
            assert(!sdk_va::checkResolve(4095,4096,4096,4096ull*4096*8,false,[](SIZE_T min){
                assert(min==192u<<20);return min-1;
            }));
        }
        assert(!sdk_va::admitVulkanResolve(healthy,1920,1080,1920ull*1080*8,true));
        puts("PASS x86 VA admission guards for 9On12 and Vulkan resolve");
    }
#if defined(OPENSCP_ASYNC_START) && defined(OPENSCP_SKYLINE_UNIFIED)
    {
        // Model a held startup publication, then a failed launch without
        // a fence. No surface or worker field may be used in either case.
        auto pending=new city_vk::Resolve();
        InterlockedExchange(&pending->setupStatus,1);
        city_vk::active=pending;
        assert(pending->busy() && !pending->retireOnLoad());
        assert(!pending->run(nullptr,nullptr,false));
        city_vk::reset();
        assert(!city_vk::active && city_vk::retiring==pending && !city_vk::collect());
        city_vk::loading();
        assert(city_vk::retiring==pending);
        InterlockedExchange(&pending->setupStatus,-18);
        assert(pending->run(nullptr,nullptr,false)==-18);
        city_vk::loading();
        assert(!city_vk::retiring);
        puts("PASS asynchronous reset, load and partial startup failure");
    }
#endif
    constexpr DWORD dark=0x00516273;
    // 1282x721 needs 256 bytes of padding before the output plane.
    for(UINT w:{1920u,1351u,1282u,3840u}){
        pp.BackBufferWidth=w;
        pp.BackBufferHeight=w*9/16;
        assert(SUCCEEDED(dev->Reset(&pp)));
        assert(!city_vk::active);
        if(w==1920){
            // Low-VA override must trim load caches and skip Vulkan cleanly without crashing.
            const unsigned beforeTrim=trimCalls;
            city_vk::vaHeadroomOverride=0;
            city=true;frameReady=true;
#ifdef OPENSCP_SKYLINE_UNIFIED
            assert(SUCCEEDED(dev->BeginScene()) && SUCCEEDED(dev->EndScene()));
            assert(!city_vk::active && !city_vk::unsupported && trimCalls==beforeTrim);
#endif
            assert(SUCCEEDED(dev->BeginScene()) && SUCCEEDED(dev->EndScene()));
#ifdef OPENSCP_SKYLINE_ISOLATE
            // On the default system device we must not even reach VA
            // admission. Run the rejection path with stock 9On12 enabled.
            if(!city_vk::stockOptIn()){
                assert(!city_vk::active && !city_vk::unsupported && trimCalls==beforeTrim);
            }else
#endif
            {assert(!city_vk::active && city_vk::unsupported && trimCalls>beforeTrim);}
            city_vk::vaHeadroomOverride=-1;
            city_vk::reset();
            assert(!city_vk::unsupported);
#ifdef OPENSCP_SKYLINE_WORKER64
            if(GetEnvironmentVariableW(L"OPENSCP_TEST_WORKER_DENIED",nullptr,0)){
                for(unsigned i=0;i<2;++i){
                    assert(SUCCEEDED(dev->BeginScene()) && SUCCEEDED(dev->EndScene()));
#ifdef OPENSCP_ASYNC_START
                    if(auto pending=city_vk::active){
                        const auto deadline=GetTickCount64()+10000;
                        while(pending->creating() && GetTickCount64()<deadline)Sleep(1);
                        assert(pending->creationResult()==-18);
                        assert(SUCCEEDED(dev->BeginScene()) && SUCCEEDED(dev->EndScene()));
                    }
#endif
                    assert(!city_vk::active && city_vk::unsupported);
                }
                city_vk::reset();
                puts("PASS missing or mismatched worker leaves system frame available");
                return;
            }
#endif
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
        auto start=[&](){
            sdk_va::Headroom before{},after{};
            const bool measure=GetEnvironmentVariableW(L"OPENSCP_TEST_RESOLVE_COST",nullptr,0)!=0;
            if(measure)assert(sdk_va::queryHeadroom(&before));
            frame();
#ifdef OPENSCP_SKYLINE_WORKER64
            assert(city_vk::active);
            if(!city_vk::active->index){
                check(false,false);
                waitWorker(*city_vk::active);
                frame();
            }
#endif
            check(true,false);
            if(measure){
                assert(sdk_va::queryHeadroom(&after));
                printf("BENCH host %ux%u VA free %u -> %u MiB, contiguous %u -> %u MiB, loader %u\n",
                    w,pp.BackBufferHeight,before.availVirtualMiB,after.availVirtualMiB,
                    unsigned(before.largestFree>>20),unsigned(after.largestFree>>20),
                    unsigned(GetModuleHandleW(L"vulkan-1.dll")!=nullptr));
            }
        };
        city=false;
        frame(); check(false,false);
        city=true;
        frameReady=false;
        for(unsigned n=0;n<8;++n)frame();
        check(false,false);
        assert(!city_vk::active && !city_vk::unsupported);
        frameReady=true;
#ifdef OPENSCP_SKYLINE_ISOLATE
        authored=true;
        for(unsigned n=0;n<120;++n)frame();
        check(false,false);
        city_vk::finish(dev,true,true);
        check(false,false);
        assert(!city_vk::active && !city_vk::unsupported);
        authored=false;
        if(!city_vk::stockOptIn()){
            frame();check(false,false);
            city=false;
            frame();check(false,false);
            assert(!city_vk::active && !city_vk::unsupported);
            printf("PASS system device %ux%u, load, 120 authored frames, stock and menu without interop\n",
                   w,pp.BackBufferHeight);
            continue;
        }
#endif
#ifdef OPENSCP_SKYLINE_UNIFIED
        ++testRenderEpoch;
#endif
        assert(SUCCEEDED(dev->SetRenderTarget(0,off.Get())));
        frame();
        assert(!city_vk::active);
        assert(SUCCEEDED(dev->SetRenderTarget(0,back.Get())));
#ifdef OPENSCP_SKYLINE_UNIFIED
        frame();check(false,false);
        assert(!city_vk::active && !city_vk::unsupported);
#endif
        start();
        assert(city_vk::active && city_vk::active->index==1);
        assert(SUCCEEDED(dev->ColorFill(back.Get(),nullptr,0xff000000|dark)));
        city_vk::finish(dev,true,true);
        check(true,true);
        for(unsigned n=0;n<9;++n){frame();check(true,false);}
        assert(city_vk::active->index==11);
        if(w==1920){
            // No readback between frames. A fast device may never wait,
            // but all successful waits must share the same event.
            HANDLE wake=nullptr;
            for(unsigned i=0;i<120;++i){
                frame();
                assert(city_vk::active);
                const auto current=city_vk::active->progress.value;
                if(wake)assert(wake==current);
                wake=current;
            }
            check(true,false);
            assert(city_vk::active->index==131);
#ifdef OPENSCP_SKYLINE_WORKER64
            // The final D3D copy is still allowed to be in flight. Only
            // the earlier Vulkan signal proves the older slots reusable.
            const auto& current=*city_vk::active;
            assert(current.confirmed+1==current.sequence);
            static_assert(city_vk::Resolve::slotCount==2);
            for(unsigned i=0;i<current.slotCount;++i)
                assert((current.slots[i].done>current.confirmed)==(i==(current.index-1)%current.slotCount));
#endif
            puts("PASS 120/120 Vulkan submissions without per-frame readback");
        }
#ifdef OPENSCP_SKYLINE_ISOLATE
        auto stock=city_vk::active;
        const auto before=stock->index;
        authored=true;
        frame();check(false,false);
        assert(city_vk::active==stock && stock->index==before);
        city=false;
        frame();check(false,false);
        assert(!city_vk::active);
        city=true;
        frame();check(false,false);
        assert(!city_vk::active && !city_vk::unsupported);
        authored=false;
        start();
        assert(city_vk::active && city_vk::active->index==1);
        puts("PASS opted-in stock Vulkan, authored bypass, menu cleanup and stock recovery");
#elif defined(OPENSCP_SKYLINE_FENCE)
        authored=true;
#ifdef OPENSCP_SKYLINE_UNIFIED
        // Switch directly on the same device and resolution. No load frame
        // can borrow the previous city's surface or admit a new worker.
        const auto beforeSwitch=trimCalls;
        auto previous=city_vk::active;
        const auto submitsBeforeSwitch=previous->index;
        const auto heapBytes=previous->heap->GetDesc().SizeInBytes;
        assert(previous->sync->GetCompletedValue()==previous->sequence);
        city_vk::Remote::Owner oldWorker;
        assert(DuplicateHandle(GetCurrentProcess(),previous->remote.process.h,GetCurrentProcess(),
            &oldWorker.h,SYNCHRONIZE,FALSE,0));
        ++testRenderEpoch;
        frameReady=false;
        // A late worker still owns its buffer. Hold back completion
        // to prove the load never waits on it or submits to it again.
        ++previous->sequence;
        assert(!previous->waitForOutput(true,1));
        frame();check(false,false);
        assert(city_vk::active==previous && previous->index==submitsBeforeSwitch);
        assert(SUCCEEDED(previous->sync->Signal(previous->sequence)));
        frame();check(false,false);
        assert(!city_vk::active && !city_vk::retiring && trimCalls==beforeSwitch);
        assert(WaitForSingleObject(oldWorker.h,5000)==WAIT_OBJECT_0);
        for(unsigned i=0;i<8;++i)frame();
        check(false,false);
        assert(!city_vk::active && trimCalls==beforeSwitch);
        printf("PASS load retired %llu byte heap and old worker after fence, no load submission\n",heapBytes);
        frameReady=true;
        city_vk::vaHeadroomOverride=0;
        frame();check(false,false);
        assert(!city_vk::active && !city_vk::unsupported && trimCalls==beforeSwitch);
        frame();check(false,false);
        assert(!city_vk::active && city_vk::unsupported && trimCalls>beforeSwitch);
        const auto refused=trimCalls;
        assert(city_vk::retry.due && city_vk::retry.attempts==1);
        city_vk::retry.due=ULLONG_MAX;
        city_vk::vaHeadroomOverride=-1;
        frame();check(false,false);
        assert(!city_vk::active && trimCalls==refused);
        city_vk::retry.due=1;
        start();
        assert(trimCalls==refused && !city_vk::retry.due && !city_vk::retry.attempts);
        assert(city_vk::active && !city_vk::active->sceneStorage);
#ifdef OPENSCP_SCENE84
        if(!sdk_va::envFlag("OPENSCP_DISABLE_9ON12_PAGES"))checkSectionReadback(dev);
#endif
        puts("PASS authored Vulkan resumes in the same city after VA recovery, no extra trim");
        // Same stock city, no reset or map change. Drive deadlines without
        // sleeping on the test GPU. Denials must not trim caches again.
        authored=false;
        ++testRenderEpoch;
        city_vk::vaHeadroomOverride=0;
        frame();frame();check(false,false);
        assert(city_vk::unsupported && city_vk::retry.due && city_vk::retry.attempts==1);
        const auto trimmed=trimCalls;
        city_vk::retry.due=ULLONG_MAX;
        for(unsigned n=0;n<8;++n)frame();
        assert(!city_vk::active && city_vk::unsupported && city_vk::retry.attempts==1);
        city_vk::retry.due=1;
        frame();check(false,false);
        assert(city_vk::unsupported && city_vk::retry.attempts==2);
        city_vk::vaHeadroomOverride=-1;
        city_vk::retry.due=1;
        start();
        assert(trimCalls==trimmed && !city_vk::retry.due && !city_vk::retry.attempts);
        city_vk::AdmissionRetry budget;
        for(unsigned n=0;n<3;++n){
            budget.denied(city_vk::Resolve::lowAddressSpace,50);
            assert(budget.due==50+(1000ull<<n));
        }
        budget.denied(city_vk::Resolve::lowAddressSpace,50);
        assert(!budget.due);
        budget={};
        budget.denied(-18,50);
        assert(!budget.due && !budget.attempts);
        puts("PASS stock Vulkan recovery after transient VA pressure, no extra trim");
        for(bool custom:{false,true}){
            authored=custom;
            ++testRenderEpoch;
            frame();check(false,false);
            assert(!city_vk::active && !city_vk::unsupported);
            start();
            assert(city_vk::active->index==1 && !city_vk::unsupported);
        }
        puts("PASS one device stock -> low-VA authored fallback -> stock -> authored Vulkan");
        // Simulate a still-queued copy-back, without a missing worker output.
        // A menu must never append a second signal to bypass the pending value.
        {
            auto pending=city_vk::active;
            auto timeline=pending->sync;
            assert(timeline->GetCompletedValue()==pending->sequence && !pending->late);
            const auto target=++pending->sequence;
            city=false;
            frame();check(false,false);
            assert(!city_vk::active && city_vk::retiring==pending && timeline->GetCompletedValue()==target-1);
            assert(SUCCEEDED(timeline->Signal(target)));
            frame();check(false,false);
            assert(!city_vk::retiring && timeline->GetCompletedValue()==target);
            city=true;
            start();
            puts("PASS nonblocking menu retirement, no synthetic copy completion");
        }
#endif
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
#ifdef OPENSCP_SKYLINE_WORKER64
            const auto completed=delayed->confirmed;
#endif
            assert(!delayed->waitForOutput(true,1) && delayed->busy());
#ifdef OPENSCP_SKYLINE_WORKER64
            assert(delayed->confirmed==completed && completed<delayed->sequence);
#endif
            assert(!delayed->progress.value); // timed-out notifications cannot be reused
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
        start();
        assert(city_vk::active && !city_vk::retiring);
        authored=false;
        puts("PASS authored Vulkan bounded wait, withheld signal, native frame, deferred cleanup and recovery");
#endif
        assert(city_vk::active && !(city_vk::active->outputOffset%512));
        const UINT64 inputBytes=UINT64(city_vk::active->stride)*pp.BackBufferHeight;
        assert(city_vk::active->outputOffset==inputBytes+(w==1282?256:0));
        checkSplitPixels(dev,back.Get(),copy.Get(),w,pp.BackBufferHeight);
        if(GetEnvironmentVariableW(L"OPENSCP_TEST_RESOLVE_COST",nullptr,0)){
            ComPtr<IDirect3D9> api;
            D3DDEVICE_CREATION_PARAMETERS info{};
            D3DADAPTER_IDENTIFIER9 adapter{};
            assert(SUCCEEDED(dev->GetDirect3D(&api)) && SUCCEEDED(dev->GetCreationParameters(&info)));
            assert(SUCCEEDED(api->GetAdapterIdentifier(info.AdapterOrdinal,0,&adapter)));
            printf("BENCH adapter %04x:%04x %s\n",adapter.VendorId,adapter.DeviceId,adapter.Description);
#if defined(OPENSCP_SKYLINE_FENCE) && !defined(OPENSCP_SKYLINE_ISOLATE)
            // Compare both Vulkan owners with the same host-side fence policy.
            authored=GetEnvironmentVariableW(L"OPENSCP_TEST_RESOLVE_BOUNDED",nullptr,0)!=0;
            if(authored)puts("BENCH bounded host waits");
#endif
            // Compare the same 9On12 device with and without just the final
            // Vulkan pass. One synchronizing readback at each batch end,
            // matching both sides. Neither batch times game rendering or FPS.
            constexpr unsigned rounds=11, batch=40;
            for(unsigned warm=0;warm<120;++warm)frame();
            check(true,false);
            double elapsed[3][rounds]={},delta[2][rounds]={};
            LARGE_INTEGER hz{};
            assert(QueryPerformanceFrequency(&hz));
            for(unsigned r=0;r<=rounds;++r){
                for(unsigned j=0;j<3;++j){
                    const auto mode=(r+j)%3;
                    frameReady=mode==1;
                    const auto first=city_vk::active->index;
                    LARGE_INTEGER t{},end{};
                    assert(QueryPerformanceCounter(&t));
                    for(unsigned i=0;i<batch;++i){
                        frame();
                        if(mode==2)city_vk::finish(dev,true,true);
                    }
                    check(mode!=0,mode==2);
                    assert(QueryPerformanceCounter(&end));
                    assert(city_vk::active && city_vk::active->index==first+(mode?batch:0u));
                    if(r)elapsed[mode][r-1]=double(end.QuadPart-t.QuadPart)*1000./hz.QuadPart/batch;
                }
                if(r)for(unsigned j=0;j<2;++j)delta[j][r-1]=elapsed[j+1][r-1]-elapsed[0][r-1];
            }
            for(auto& times:elapsed)std::sort(times,times+rounds);
            for(auto& times:delta)std::sort(times,times+rounds);
            printf("BENCH %ux%u clear %.4f ms, paired Vulkan full %.4f ms, split %.4f ms (%u x %u)\n",
                   w,pp.BackBufferHeight,elapsed[0][rounds/2],delta[0][rounds/2],
                   delta[1][rounds/2],rounds,batch);
            frameReady=true;
            authored=false;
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
        start();
#ifdef OPENSCP_SKYLINE_UNIFIED
        // An old city can lose its worker before the input copy retires.
        // Neither dropping the heap early nor holding it until the next
        // city's first usable frame is safe under x86 load pressure.
        for(unsigned path=0;path<3;++path){
            const bool viaMenu=path==1,skipLoading=path==2;
            auto old=city_vk::active;
            const auto beforeTrim=trimCalls;
            assert(old && old->sync->GetCompletedValue()==old->sequence);
            const auto input=old->sequence+1;
            old->sequence=input+1;
            assert(!old->waitForOutput(true,1));
            if(viaMenu){
                city=false;
                frame();check(false,false);
                assert(!city_vk::active && city_vk::retiring==old);
                city=true;
            }
            if(!viaMenu && !skipLoading){
                old->remote.stop();
                assert(WaitForSingleObject(old->remote.process.h,5000)==WAIT_OBJECT_0);
            }
            ++testRenderEpoch;
            frameReady=skipLoading;
            frame();check(false,false);
            assert((viaMenu?city_vk::retiring:city_vk::active)==old);
            auto timeline=old->sync;
            assert(SUCCEEDED(timeline->Signal(input)));
            frame();check(false,false);
            if(viaMenu || skipLoading){
                // Even a live but idle owner with no result must be asked
                // to stop. Only the independent test waits on the child.
                assert((viaMenu?city_vk::retiring:city_vk::active)==old && !old->remote.wire);
                assert(WaitForSingleObject(old->remote.process.h,5000)==WAIT_OBJECT_0);
                frame();check(false,false);
            }
            assert(!city_vk::active && !city_vk::retiring);
            assert(timeline->GetCompletedValue()==input && trimCalls==beforeTrim);
            frameReady=true;
            if(!skipLoading){frame();check(false,false);}
            start();
        }
        puts("PASS worker exit during direct and menu loads, input retired, no fake output, next city recovered");
#endif
#ifdef OPENSCP_SKYLINE_WORKER64
        auto& remote=city_vk::active->remote;
        // Lose the owner with a pending result. We must not wait for an
        // unreachable fence value, reuse the slot, or respawn each frame.
        assert(city_vk::active->sync->GetCompletedValue()==city_vk::active->sequence);
        ++city_vk::active->sequence;
        assert(!city_vk::active->waitForOutput(true,1) && city_vk::active->busy());
        remote.stop();
        assert(WaitForSingleObject(remote.process.h,5000)==WAIT_OBJECT_0);
        DWORD childExit=1;
        assert(GetExitCodeProcess(remote.process.h,&childExit) && !childExit);
        assert(!city_vk::active->busy());
        frame(); check(false,false);
        assert(!city_vk::active && city_vk::unsupported);
        frame(); check(false,false);
        puts("PASS x64 Vulkan worker shutdown, original frame and no respawn");
#endif
        printf("PASS Vulkan city %ux%u, menu, loading bypass, offscreen, split, %u slots, re-entry and reset\n",
               w,pp.BackBufferHeight,city_vk::Resolve::slotCount);
    }
    assert(SUCCEEDED(dev->Reset(&pp)) && !city_vk::active);
}
