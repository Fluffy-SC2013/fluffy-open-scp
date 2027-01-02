#pragma once
// A real driver can accept a nominally unsupported resource. Force the
// rejection deterministically in the standalone device's forwarding table.
static HRESULT WINAPI rejectReflection(IDirect3DDevice9*,DWORD stage,IDirect3DBaseTexture9*){
    assert(stage==6);
    return D3DERR_INVALIDCALL;
}
static void checkSelectionHints(IDirect3DDevice9* dev){
    using Microsoft::WRL::ComPtr;
    namespace g=contour::draw;
    // Deliberate bucket collision with a non-composite variant. Removing
    // either combine pass must preserve any remaining candidate in the set.
    static contour::Variant slots[64]{};
    contour::VariantIndex index;
    auto a=reinterpret_cast<IDirect3DPixelShader9*>(uintptr_t(0x10ff0));
    auto b=reinterpret_cast<IDirect3DPixelShader9*>(uintptr_t(0x11ff0));
    slots[0].key=a;slots[0].mode=contour::VariantMode::Terrain;
    slots[1].key=b;slots[1].mode=contour::VariantMode::SimpleQuad;
    slots[2].key=a;slots[2].mode=contour::VariantMode::ClearBloom;
    index.rebuild(slots);
    assert(index.mayCombine(a) && index.mayCombine(b));
    slots[2].key=nullptr;
    index.rebuild(slots);
    assert(index.mayCombine(a) && index.mayCombine(b));
    slots[1].key=nullptr;
    index.rebuild(slots);
    assert(!index.mayCombine(a) && !index.mayCombine(b) && index.first(a)==1);

    // GetTexture at scene entry, consecutive requests, consecutive binds,
    // then a state-block replay which changes s6 without SetTexture.
    ComPtr<IDirect3DStateBlock9> saved,block;
    ComPtr<IDirect3DCubeTexture9> cube;
    ComPtr<IDirect3DTexture9> flat;
    assert(dev->CreateStateBlock(D3DSBT_ALL,&saved)==S_OK);
    assert(dev->CreateCubeTexture(8,4,0,D3DFMT_A8R8G8B8,D3DPOOL_MANAGED,&cube,nullptr)==S_OK);
    assert(dev->CreateTexture(8,8,4,0,D3DFMT_A8R8G8B8,D3DPOOL_MANAGED,&flat,nullptr)==S_OK);
    assert(dev->SetTexture(6,cube.Get())==S_OK);
    const bool priorCity=city;
    city=true;
    assert(dev->BeginScene()==S_OK && g::eligible(dev));
    auto verifyBias=[&](DWORD expected){
        DWORD actual=0;
        assert(dev->GetSamplerState(6,D3DSAMP_MIPMAPLODBIAS,&actual)==S_OK);
        assert(actual==expected);
    };
    verifyBias(g::cubeLodBiasOverrideBits); // already bound before BeginScene
    assert(dev->SetTexture(6,flat.Get())==S_OK);
    assert(dev->SetSamplerState(6,D3DSAMP_MIPMAPLODBIAS,0x3f000000u)==S_OK);
    assert(dev->SetTexture(6,cube.Get())==S_OK);
    verifyBias(g::cubeLodBiasOverrideBits); // sampler first
    assert(dev->SetTexture(6,nullptr)==S_OK);
    verifyBias(0x3f000000u);
    assert(dev->SetTexture(6,cube.Get())==S_OK);
    verifyBias(g::cubeLodBiasOverrideBits); // no second sampler write
    assert(dev->EndScene()==S_OK);
    verifyBias(0x3f000000u);
    assert(dev->BeginScene()==S_OK);
    verifyBias(g::cubeLodBiasOverrideBits);
    auto check=[&](DWORD requested,bool isCube){
        DWORD actual=0;
        assert(dev->SetSamplerState(6,D3DSAMP_MIPMAPLODBIAS,requested)==S_OK);
        assert(dev->GetSamplerState(6,D3DSAMP_MIPMAPLODBIAS,&actual)==S_OK);
        assert(actual==(isCube?g::cubeLodBiasOverrideBits:requested));
    };
    check(0,true);
    check(0x3f000000u,true);
    bool failedBind=false;
    for(auto& slot:g::textures.entries){
        if(slot.vtable.load()!=*reinterpret_cast<void**>(dev))continue;
        const auto prior=slot.original.exchange(rejectReflection);
        assert(dev->SetTexture(6,flat.Get())==D3DERR_INVALIDCALL);
        slot.original.store(prior);
        check(0x3e800000u,true);
        failedBind=true;
        break;
    }
    assert(failedBind);
    // D3DSBT_PIXELSTATE restores the bias but leaves the texture binding
    // alone on 9On12. Capture the texture too for this transition.
    assert(dev->CreateStateBlock(D3DSBT_ALL,&block)==S_OK);
    assert(dev->SetTexture(6,flat.Get())==S_OK);
    check(0,false);
    assert(dev->SetTexture(6,cube.Get())==S_OK && dev->SetTexture(6,flat.Get())==S_OK);
    check(0x3f000000u,false);
    assert(block->Apply()==S_OK);
    check(0,true);
    // Loss of numeric cache coherence must not disable s6 processing.
    alignas(4) BYTE constants[17]{};
    assert(dev->SetPixelShaderConstantF(5,reinterpret_cast<const float*>(constants+1),1)==S_OK);
    assert(!g::eligible(dev) && g::scenePass(dev));
    assert(dev->SetTexture(6,flat.Get())==S_OK);
    check(0,false);
    assert(dev->SetTexture(6,cube.Get())==S_OK);
    verifyBias(g::cubeLodBiasOverrideBits);
    check(0x3f000000u,true);
    assert(dev->SetTexture(6,nullptr)==S_OK);
    check(0x3f000000u,false);
    assert(dev->EndScene()==S_OK && saved->Apply()==S_OK);
    city=priorCity;
    puts("PASS shader candidate collisions, stage 6 prebound cube, alternating textures and replay");
}

// Isolate the exact FRC/MAD/fetch sequence on a scrolling textured quad.
// Mips 0-2 are green, coarser mips white. Check eight sub-texel phases,
// then minify enough that coarse sampling is actually required.
static void movingSeam(IDirect3DDevice9* dev){
    using Microsoft::WRL::ComPtr;
    constexpr int w=128;
    ComPtr<IDirect3DStateBlock9> state;
    ComPtr<IDirect3DSurface9> old,rt,read;
    assert(dev->CreateStateBlock(D3DSBT_ALL,&state)==S_OK);
    assert(dev->GetRenderTarget(0,&old)==S_OK);
    assert(dev->CreateRenderTarget(w,w,D3DFMT_X8R8G8B8,D3DMULTISAMPLE_NONE,0,FALSE,&rt,nullptr)==S_OK);
    assert(dev->SetRenderTarget(0,rt.Get())==S_OK);
    assert(dev->CreateOffscreenPlainSurface(w,w,D3DFMT_X8R8G8B8,D3DPOOL_SYSTEMMEM,&read,nullptr)==S_OK);
    ComPtr<IDirect3DTexture9> atlas;
    assert(dev->CreateTexture(128,128,8,0,D3DFMT_A8R8G8B8,D3DPOOL_MANAGED,&atlas,nullptr)==S_OK);
    for(int i=0;i<8;i++){
        D3DLOCKED_RECT lock{};
        assert(atlas->LockRect(i,&lock,nullptr,0)==S_OK);
        for(int y=0;y<(128>>i);y++)
            std::fill_n(reinterpret_cast<DWORD*>(static_cast<BYTE*>(lock.pBits)+lock.Pitch*y),
                        128>>i,i<3?0xff00ff00u:0xffffffffu);
        assert(atlas->UnlockRect(i)==S_OK);
    }
    assert(dev->SetTexture(0,atlas.Get())==S_OK);
    assert(dev->SetSamplerState(0,D3DSAMP_MIPFILTER,D3DTEXF_POINT)==S_OK);
    assert(dev->SetRenderState(D3DRS_CULLMODE,D3DCULL_NONE)==S_OK && dev->SetRenderState(D3DRS_ZENABLE,FALSE)==S_OK);
    assert(dev->SetFVF(D3DFVF_XYZRHW|D3DFVF_TEX6|D3DFVF_TEXCOORDSIZE4(5))==S_OK);
    std::vector<DWORD> code{0xffff0300,0x0200001f,0x80010005,0x900f0001,
        0x0200001f,0x80050005,0x900f0005,0x0200001f,0x90000000,0xa00f0800};
    const auto& sample=contour::atlas::direct;
    code.insert(code.end(),sample,sample+_countof(sample));
    code.insert(code.end(),{0x02000001,0x800f0800,0x80e40001,0xffff});
    DWORD guard[2048]{};
    assert(contour::atlas::gradient(code.data(),unsigned(code.size()),guard));
    unsigned white[2]{};
    for(int i=0;i<2;i++){
        ComPtr<IDirect3DPixelShader9> shader;
        assert(dev->CreatePixelShader(i?guard:code.data(),&shader)==S_OK && dev->SetPixelShader(shader.Get())==S_OK);
        for(int phase=0;phase<=8;phase++){
            struct Vertex{float x,y,z,rhw,uv[14];} vertices[4]{};
            for(int k=0;k<4;k++){
                auto& v=vertices[k];
                v.rhw=1;v.x=float(k%2*w)-.5f;v.y=float(k/2*w)-.5f;
                v.uv[2]=float(k%2)*(phase==8?32.f:2.f)+float(phase)/64;
                v.uv[3]=float(k/2)*.5f;
                v.uv[10]=v.uv[11]=.5f;
            }
            assert(dev->BeginScene()==S_OK);
            assert(dev->DrawPrimitiveUP(D3DPT_TRIANGLESTRIP,2,vertices,sizeof(Vertex))==S_OK);
            assert(dev->EndScene()==S_OK && dev->GetRenderTargetData(rt.Get(),read.Get())==S_OK);
            D3DLOCKED_RECT lock{};
            assert(read->LockRect(&lock,nullptr,D3DLOCK_READONLY)==S_OK);
            unsigned count=0;
            for(int y=0;y<w;y++){
                auto row=reinterpret_cast<DWORD*>(static_cast<BYTE*>(lock.pBits)+y*lock.Pitch);
                for(int x=0;x<w;x++){assert(row[x]&0xff00);count+=(row[x]&255)==255;}
            }
            assert(read->UnlockRect()==S_OK);
            if(phase<8)white[i]+=count;
            else assert(count==w*w);
        }
    }
    assert(white[0] && !white[1]);
    assert(dev->SetRenderTarget(0,old.Get())==S_OK && state->Apply()==S_OK);
    // Multi-site rewrite + r26..r28 liveness guard check.
    {
        std::vector<DWORD> dual{0xffff0300,0x0200001f,0x80010005,0x900f0001,
            0x0200001f,0x80050005,0x900f0005,0x0200001f,0x90000000,0xa00f0800};
        dual.insert(dual.end(),sample,sample+_countof(sample));
        dual.insert(dual.end(),sample,sample+_countof(sample));
        dual.insert(dual.end(),{0x02000001,0x800f0800,0x80e40001,0xffff});
        DWORD outDual[2048]{};
        const unsigned lenDual=contour::atlas::gradient(dual.data(),unsigned(dual.size()),outDual);
        assert(lenDual>dual.size());
        unsigned texlddCount=0;
        for(unsigned k=1;k<lenDual;k+=(outDual[k]==0xffffu)?1u:(1u+((outDual[k]>>24)&15u)))
            if(outDual[k]==0x0500005du)++texlddCount;
        assert(texlddCount==2);
        // Any shader already using r27 must be declined to prevent scratch clobber.
        std::vector<DWORD> busyReg{0xffff0300,0x0200001f,0x80010005,0x900f0001,
            0x0200001f,0x80050005,0x900f0005,0x0200001f,0x90000000,0xa00f0800,
            0x02000001,0x800f001b,0x90e40001};
        busyReg.insert(busyReg.end(),sample,sample+_countof(sample));
        busyReg.insert(busyReg.end(),{0x02000001,0x800f0800,0x80e40001,0xffff});
        assert(!contour::atlas::gradient(busyReg.data(),unsigned(busyReg.size()),outDual));
    }
    printf("PASS scrolling atlas false coarse pixels %u -> %u, required coarse mip preserved, dual-site + liveness guard\n",white[0],white[1]);
}
#ifdef OPENSCP_ASYNC_RETURN
#ifdef OPENSCP_SCENE84
// Model a delayed pool notification without touching the worker timeline.
// The consumer and a private GPU queue are the only possible gate openers.
static DWORD WINAPI completeTestInput(void* arg){
    Sleep(2);
    return DWORD(static_cast<ID3D12Fence*>(arg)->Signal(1));
}
static void checkRenderAssist(ID3D12CommandQueue* queue){
    Microsoft::WRL::ComPtr<ID3D12Device> gpu;
    Microsoft::WRL::ComPtr<ID3D12Fence> input;
    assert(queue->GetDevice(IID_PPV_ARGS(&gpu))==S_OK);
    assert(gpu->CreateFence(0,D3D12_FENCE_FLAG_NONE,IID_PPV_ARGS(&input))==S_OK);
    city_vk::Handoff h;
    assert(h.init(gpu.Get(),input.Get()) && h.arm(1,1000));
    SetThreadpoolWait(h.wait,nullptr,nullptr);
    WaitForThreadpoolWaitCallbacks(h.wait,TRUE);
    assert(!h.outputReady() && !h.claimed);
    assert(queue->Wait(h.gate.Get(),1)==S_OK);
    assert(queue->Signal(h.returned.Get(),1)==S_OK);
    city_vk::Handle producer;
    producer.value=CreateThread(nullptr,0,completeTestInput,input.Get(),0,nullptr);
    assert(producer.value);
    UINT64 confirmed=0;
    bool late=false;
    const bool result=h.settle(true,late,confirmed);
    assert(WaitForSingleObject(producer.value,5000)==WAIT_OBJECT_0);
    if(!result)h.assist();
    assert(result && !late && h.assisted && confirmed==1 && !h.pending);
    puts("PASS private fence: render wait releases real output with pool notification withheld");
}
#endif
// Compare exactly the same two- and three-plane submissions with a blocking
// return and the bounded queue handoff. No Present, game or frame capture.
static void compareReturns(IDirect3DDevice9* dev,city_vk::Resolve& owner,
                           IDirect3DSurface9* back,IDirect3DSurface9* read,IDirect3DSurface9* z){
    assert(owner.asyncReady);
    auto settle=[&](){
        assert(owner.handoff.settle(true,owner.late,owner.confirmed) && !owner.late);
    };
    settle();
#ifdef OPENSCP_SCENE84
    checkRenderAssist(owner.queue.Get());
#endif
    auto pixels=[&](){
        assert(dev->GetRenderTargetData(back,read)==S_OK);
        D3DLOCKED_RECT lock{};
        assert(read->LockRect(&lock,nullptr,D3DLOCK_READONLY)==S_OK);
        std::vector<DWORD> result;
        result.reserve(owner.width*owner.height);
        for(UINT y=0;y<owner.height;y++){
            auto row=reinterpret_cast<DWORD*>(static_cast<BYTE*>(lock.pBits)+y*lock.Pitch);
            result.insert(result.end(),row,row+owner.width);
        }
        assert(read->UnlockRect()==S_OK);
        return result;
    };
    D3DRECT scene={93,61,1111,649},hud={0,50,98,68};
    for(bool split:{false,true}){
        std::vector<DWORD> reference;
        for(bool async:{false,true}){
            owner.asyncReady=async;
            assert(dev->Clear(0,nullptr,D3DCLEAR_TARGET,0xff162453,1,0)==S_OK);
            assert(dev->Clear(1,&scene,D3DCLEAR_TARGET,0xffecd684,1,0)==S_OK);
            assert(city_vk::finish(dev,true,split,z,true));
            assert(owner.handoff.pending==async);
            assert(dev->Clear(1,&hud,D3DCLEAR_TARGET,0xff477653,1,0)==S_OK);
            auto out=pixels();
            settle();
            if(async)assert(out==reference);
            else reference=std::move(out);
        }
    }
    // Withhold exactly one wake in this isolated fixture. The game's queue
    // must be released on timeout without copying stale output or signaling
    // the worker's timeline, even if the previous output was valid.
    city_vk::Handle held;
    held.value=CreateEventW(nullptr,FALSE,FALSE,nullptr);
    assert(held.value);
    std::swap(held.value,owner.remote.wake.h);
    assert(dev->ColorFill(back,nullptr,0xff345678)==S_OK);
    auto before=pixels();
    assert(city_vk::finish(dev,true,false,z,true) && owner.handoff.pending);
    assert(pixels()==before);
    assert(owner.handoff.settle(true,owner.late,owner.confirmed) && owner.late && owner.busy());
    assert(!city_vk::finish(dev,true,false,z,true));
    std::swap(held.value,owner.remote.wake.h);
    assert(SetEvent(owner.remote.wake.h) && owner.waitUntil(owner.sequence,2000)==S_OK);
    assert(city_vk::finish(dev,true,false,z,true) && pixels()!=before);
    settle();
    printf("PASS %u-plane exact return, split, HUD, no stale copy on timeout, delayed resume\n",z?3:2);
    if(!GetEnvironmentVariableW(L"OPENSCP_TEST_RETURN_COST",nullptr,0))return;
    LARGE_INTEGER freq{};
    QueryPerformanceFrequency(&freq);
    auto ticks=[](){LARGE_INTEGER n{};QueryPerformanceCounter(&n);return n.QuadPart;};
    for(int us:{0,500}){
        std::vector<double> submit[2],total[2];
        constexpr int count=32;
        for(int batch=0;batch<=7;batch++)for(int i=0;i<2;i++){
            int mode=(i+batch)%2;
            owner.asyncReady=mode!=0;
            LONGLONG cost=0,start=ticks();
            for(int n=0;n<count;n++){
                assert(dev->ColorFill(back,nullptr,0xff374251u+n)==S_OK);
                auto a=ticks();
                assert(city_vk::finish(dev,true,false,z,true));
                auto b=ticks();
                cost+=b-a;
                assert(dev->Clear(1,&hud,D3DCLEAR_TARGET,0xff477653,1,0)==S_OK);
                // Fixed CPU budget for post-resolve work. Also test zero.
                while(ticks()-b<freq.QuadPart*us/1000000)YieldProcessor();
            }
            assert(dev->GetRenderTargetData(back,read)==S_OK);
            settle();
            if(!batch)continue;
            const double scale=1e6/double(freq.QuadPart)/count;
            total[mode].push_back(double(ticks()-start)*scale);
            submit[mode].push_back(double(cost)*scale);
        }
        auto median=[](std::vector<double>& a){std::sort(a.begin(),a.end());return a[a.size()/2];};
        printf("BENCH %ux%u %u planes CPU=%d us submit %.1f -> %.1f us drained %.1f -> %.1f us\n",
            owner.width,owner.height,z?3:2,us,median(submit[0]),median(submit[1]),median(total[0]),median(total[1]));
    }
    owner.asyncReady=true;
}
#endif
#ifdef OPENSCP_SCENE111
static void checkFacadeSides(IDirect3DDevice9* dev,IDirect3DPixelShader9* facade,
                             IDirect3DPixelShader9* normals){
    using Microsoft::WRL::ComPtr;
    auto mode=[&](){
        DWORD result=0;
        assert(dev->GetRenderState(D3DRS_CULLMODE,&result)==S_OK);
        return result;
    };
    const DWORD prior=mode();
    assert(dev->SetRenderState(D3DRS_CULLMODE,D3DCULL_CW)==S_OK);
    assert(dev->SetPixelShader(facade)==S_OK && mode()==D3DCULL_CW);
    assert(dev->BeginScene()==S_OK && mode()==D3DCULL_CW); // menu
    assert(dev->EndScene()==S_OK);
    city=true;frameReady=false;
    assert(dev->BeginScene()==S_OK && mode()==D3DCULL_NONE); // inherited program
    assert(dev->SetRenderState(D3DRS_CULLMODE,D3DCULL_CCW)==S_OK && mode()==D3DCULL_NONE);
    ComPtr<IDirect3DStateBlock9> all,part;
    assert(dev->CreateStateBlock(D3DSBT_ALL,&all)==S_OK && mode()==D3DCULL_NONE);
    assert(dev->SetPixelShader(nullptr)==S_OK && mode()==D3DCULL_CCW);
    assert(dev->SetRenderState(D3DRS_CULLMODE,D3DCULL_CW)==S_OK);
    assert(all->Apply()==S_OK && mode()==D3DCULL_NONE);
    assert(dev->SetPixelShader(nullptr)==S_OK && mode()==D3DCULL_CCW);
    assert(dev->SetPixelShader(normals)==S_OK && mode()==D3DCULL_NONE);
    assert(dev->BeginStateBlock()==S_OK);
    assert(dev->SetRenderState(D3DRS_CULLMODE,D3DCULL_CW)==S_OK);
    assert(dev->EndStateBlock(&part)==S_OK && mode()==D3DCULL_NONE);
    assert(part->Apply()==S_OK && mode()==D3DCULL_NONE);
    assert(dev->EndScene()==S_OK && mode()==D3DCULL_CW);
    assert(dev->SetPixelShader(nullptr)==S_OK);
    DWORD program[2048];UINT len=sizeof(program);
    assert(normals->GetFunction(program,&len)==S_OK && len>=56 &&
           program[len/4-14]==0x04000058 && program[len/4-12]==0x90aa0001);
    assert(dev->BeginScene()==S_OK);
    std::thread playback([&]{
        assert(dev->SetPixelShader(normals)==S_OK && mode()==D3DCULL_NONE);
        assert(dev->SetRenderState(D3DRS_CULLMODE,D3DCULL_CCW)==S_OK && mode()==D3DCULL_NONE);
    });
    playback.join();
    assert(dev->SetPixelShader(facade)==S_OK && mode()==D3DCULL_NONE);
    assert(dev->SetPixelShader(nullptr)==S_OK && mode()==D3DCULL_CCW);
    assert(dev->EndScene()==S_OK);
    assert(dev->SetRenderState(D3DRS_CULLMODE,prior)==S_OK);
    city=false;
    puts("PASS facade two-sided normal and color, inherited binding, late cull, capture, replay, menu and restoration");
}
static void checkFacadeFeedback(IDirect3DDevice9* dev){
    using Microsoft::WRL::ComPtr;
    namespace f=contour::facadeCompare;
    wchar_t path[MAX_PATH]{};
    assert(GetEnvironmentVariableW(L"OPENSCP_FACADE_FIXTURE",path,MAX_PATH));
    FILE* file=nullptr;
    assert(!_wfopen_s(&file,path,L"rb"));
    DWORD program[8192],bytes=0;
    ComPtr<IDirect3DPixelShader9> facade,normals;
    auto prior=selectedTier;
    selectedTier=3;
    while(fread(&bytes,4,1,file)==1){
        assert(bytes<=sizeof(program) && fread(program,1,bytes,file)==bytes);
        auto body=reinterpret_cast<const BYTE*>(program);
        const auto n=contour::facadeRelief::match(body);
        if(n==420 && !normals)assert(dev->CreatePixelShader(program,&normals)==S_OK);
        if(n==1107 && !facade)assert(dev->CreatePixelShader(program,&facade)==S_OK);
        if(facade && normals)break;
    }
    fclose(file);
    assert(facade && normals);
    checkFacadeSides(dev,facade.Get(),normals.Get());
    ComPtr<IDirect3DSurface9> back,read;
    D3DSURFACE_DESC desc{};
    assert(dev->GetBackBuffer(0,0,D3DBACKBUFFER_TYPE_MONO,&back)==S_OK);
    assert(back->GetDesc(&desc)==S_OK);
    assert(dev->CreateOffscreenPlainSurface(desc.Width,desc.Height,desc.Format,D3DPOOL_SYSTEMMEM,&read,nullptr)==S_OK);
    ComPtr<IDirect3DSurface9> offscreen;
    assert(dev->CreateRenderTarget(desc.Width,desc.Height,desc.Format,D3DMULTISAMPLE_NONE,
        0,FALSE,&offscreen,nullptr)==S_OK);
    // No worker. Include RT0 pointing away from BackBuffer at EndScene,
    // a late press, release, foreground loss and an unmodified F6.
    assert(!city_vk::active);
    city=true;frameReady=false;
    auto& key=testInput::down;
    for(unsigned pass:{0u,1u,2u,3u,0u,4u,5u,6u,7u,8u,0u}){
        key[VK_CONTROL]=pass!=0 && pass!=8;
        key[VK_F6]=pass!=0 && pass!=4 && pass!=5 && pass!=6;
        key[VK_SHIFT]=key[VK_F8]=pass==4;
        testInput::foreground=pass!=7;
        selectedTier=pass==1?4:3;
        const bool pressed=pass>=1 && pass<=5;
        const bool applied=pass==3 || pass==4;
        assert(dev->BeginScene()==S_OK);
        assert(f::held==(pressed && pass!=1 && pass!=5));
        assert(dev->Clear(0,nullptr,D3DCLEAR_TARGET,0xff305070,1.f,0)==S_OK);
        if(pass==5)key[VK_F6]=true;
        if(pass==6)key[VK_F8]=true;
        if(applied)assert(dev->SetPixelShader(facade.Get())==S_OK && f::feedback==f::Feedback::Applied);
        assert(dev->SetPixelShader(nullptr)==S_OK);
        if(applied)assert(dev->SetRenderTarget(0,offscreen.Get())==S_OK);
        assert(dev->EndScene()==S_OK && !f::held && f::feedback==f::Feedback::Off);
        if(applied){
            ComPtr<IDirect3DSurface9> current;
            assert(dev->GetRenderTarget(0,&current)==S_OK && current.Get()==offscreen.Get());
            assert(dev->SetRenderTarget(0,back.Get())==S_OK);
        }
        assert(dev->GetRenderTargetData(back.Get(),read.Get())==S_OK);
        D3DLOCKED_RECT area{};
        assert(read->LockRect(&area,nullptr,D3DLOCK_READONLY)==S_OK);
        auto rgb=[&](UINT row){
            return reinterpret_cast<const DWORD*>(static_cast<BYTE*>(area.pBits)+row*area.Pitch)[desc.Width/2]&0xffffff;
        };
        const UINT h=2+desc.Height/270;
        assert(rgb(h)==(pressed?0xffc329u:0x305070u));
        const DWORD expected=pass==1?0xff4040u:applied?0x38e887u:0x305070u;
        assert(rgb(2*h+2)==expected && rgb(4*h+4)==0x305070u);
        auto mid=reinterpret_cast<const DWORD*>(static_cast<BYTE*>(area.pBits)+(desc.Height/2)*area.Pitch);
        assert((mid[h]&0xffffff)==(pressed?0xffc329u:0x305070u));
        assert(read->UnlockRect()==S_OK);
    }
    selectedTier=prior;
    city=false;
    puts("PASS Ctrl+F6 and Ctrl+Shift+F8: offscreen RT0, late input, release, unavailable, foreground and Ctrl guards");
}
#endif
// Independent hardware exercise. Only this harness reads the result back.
static void sceneTrial(IDirect3DDevice9* dev){
    checkSelectionHints(dev);
#ifdef OPENSCP_SCENE111
    checkFacadeFeedback(dev);
#endif
    using Microsoft::WRL::ComPtr;
    FILE* stream=nullptr;
    wchar_t path[MAX_PATH]{};
    assert(GetEnvironmentVariableW(L"OPENSCP_MATERIAL_FIXTURE",path,MAX_PATH));
    assert(!_wfopen_s(&stream,path,L"rb"));
    ComPtr<IDirect3DPixelShader9> bloom;
    static DWORD code[65536],out[contour::SHADER_WORDS];
    DWORD size=0;
    while(fread(&size,4,1,stream)==1){
        assert(size<=sizeof(code) && fread(code,1,size,stream)==size);
        const DWORD* body=code+1;
        while((*body&65535)==65534)body+=1+((*body>>16)&32767);
        auto n=unsigned(code+size/4-body);
        if(contour::sdk_bloom_reference(body,n,out,contour::SHADER_WORDS)){
            assert(SUCCEEDED(dev->CreatePixelShader(code,&bloom)));break;
        }
    }
    fclose(stream);
    assert(bloom);
    movingSeam(dev);
    city=true;authored=false;frameReady=true;
    using namespace contour::composite;
    city_vk::vaHeadroomOverride=1;
    for(int i=0;i<2;++i)assert(dev->BeginScene()==S_OK && dev->EndScene()==S_OK);
    auto r=city_vk::active;
    assert(r && r->sceneStorage);
    waitWorker(*r);
    ComPtr<Surface> z,back,read;
    assert(dev->GetBackBuffer(0,0,D3DBACKBUFFER_TYPE_MONO,&back)==S_OK);
    D3DSURFACE_DESC desc{};
    assert(back->GetDesc(&desc)==S_OK);
    assert(dev->CreateDepthStencilSurface(desc.Width,desc.Height,D3DFMT_D24S8,D3DMULTISAMPLE_NONE,
        0,FALSE,&z,nullptr)==S_OK);
    assert(dev->CreateOffscreenPlainSurface(desc.Width,desc.Height,desc.Format,D3DPOOL_SYSTEMMEM,&read,nullptr)==S_OK);
    DWORD center[3]={};
    for(unsigned pass=0;pass<3;++pass){
        assert(dev->SetDepthStencilSurface(pass?z.Get():nullptr)==S_OK);
        assert(dev->BeginScene()==S_OK);
        assert(dev->SetRenderState(D3DRS_ZENABLE,pass?D3DZB_TRUE:D3DZB_FALSE)==S_OK);
        assert(dev->SetRenderState(D3DRS_ZWRITEENABLE,TRUE)==S_OK);
        const unsigned index=r->index;
        assert(dev->SetPixelShader(bloom.Get())==S_OK && frame.combine);
        const DWORD flags=D3DCLEAR_TARGET|(pass?D3DCLEAR_ZBUFFER:0);
        assert(dev->Clear(0,nullptr,flags,0xff202020,0.25f,0)==S_OK);
        D3DRECT corner={100,100,200,200};
        assert(dev->Clear(1,&corner,flags,0xffeeeeee,pass==2?0.9f:0.25f,0)==S_OK);
        assert(dev->SetPixelShader(nullptr)==S_OK);
        fprintf(stderr,"preUI %u mode=%u depth=%d index=%u delta=%u\n",
                pass,r->frameMode,int(frame.depth!=nullptr),unsigned(r->index),unsigned(r->index-index));
        assert(frame.done && r->index==index+1 && r->frameMode==(pass?4u:2u));
        D3DRECT ui={50,8,155,24};
        assert(dev->Clear(1,&ui,D3DCLEAR_TARGET,0xff57c184,1,0)==S_OK);
        assert(dev->EndScene()==S_OK && r->index==index+1 && !frame.depth);
        assert(dev->GetRenderTargetData(back.Get(),read.Get())==S_OK);
        D3DLOCKED_RECT rect{};
        assert(read->LockRect(&rect,nullptr,D3DLOCK_READONLY)==S_OK);
        auto rgb=[&](int x,int y){
            return reinterpret_cast<DWORD*>(static_cast<BYTE*>(rect.pBits)+y*rect.Pitch)[x]&0xffffff;
        };
        assert(rgb(1,1)==(pass?0xffffu:0xffbc42u) && rgb(70,12)==0x57c184u);
        center[pass]=rgb(100,100);
        assert(read->UnlockRect()==S_OK);
    }
    assert(center[0]==center[1] && center[1]!=center[2]);
    static constexpr DWORD kSimpleQuadFull[12]={
        0xffff0300u,
        0x0200001fu,0x80000005u,0x90230000u,
        0x0200001fu,0x90000000u,0xa00f0800u,
        0x03000042u,0x802f0800u,0x90e40000u,0xa0e40800u,
        0x0000ffffu
    };
    // Real packed streams can start with unaligned shader words and
    // multiple comment records. Only the exact blit can arm a resolve.
    alignas(4) BYTE packed[sizeof(kSimpleQuadFull)+16+3]{};
    const DWORD comments[]={0x0001fffe,0x12345678,0x0001fffe,0x87654321};
    for(unsigned offset=0;offset<4;++offset){
        BYTE* p=packed+offset;
        memcpy(p,kSimpleQuadFull,4);
        memcpy(p+4,comments,sizeof(comments));
        memcpy(p+20,kSimpleQuadFull+1,sizeof(kSimpleQuadFull)-4);
        auto program=reinterpret_cast<const DWORD*>(p);
        assert(contour::trySimpleQuad(program));
        p[20]^=1;
        assert(!contour::trySimpleQuad(program));
    }
    // Verify retail HDRColor -> offscreen ClearBloom -> selectionDepth switch -> BackBuffer simpleQuad boundary.
    {
        ComPtr<IDirect3DPixelShader9> simpleQuad;
        assert(SUCCEEDED(dev->CreatePixelShader(kSimpleQuadFull,&simpleQuad)));
        ComPtr<Surface> hdr,selZ;
        assert(SUCCEEDED(dev->CreateRenderTarget(desc.Width,desc.Height,D3DFMT_A16B16G16R16F,
            D3DMULTISAMPLE_NONE,0,FALSE,&hdr,nullptr)));
        assert(SUCCEEDED(dev->CreateDepthStencilSurface(desc.Width,desc.Height,D3DFMT_D24S8,
            D3DMULTISAMPLE_NONE,0,FALSE,&selZ,nullptr)));
        assert(dev->BeginScene()==S_OK);
        const unsigned baseIdx=r->index;
        // 1. Opaque scene pass on HDRColor + main depthSurface (z).
        assert(dev->SetRenderTarget(0,hdr.Get())==S_OK);
        assert(dev->SetDepthStencilSurface(z.Get())==S_OK);
        assert(dev->SetRenderState(D3DRS_ZENABLE,D3DZB_TRUE)==S_OK);
        assert(dev->SetRenderState(D3DRS_ZWRITEENABLE,TRUE)==S_OK);
        assert(dev->Clear(0,nullptr,D3DCLEAR_TARGET|D3DCLEAR_ZBUFFER,0xff202020,0.25f,0)==S_OK);
        // 2. Trailing transparent pass leaves ZWRITEENABLE=FALSE, then switches to selectionDepth.
        assert(dev->SetRenderState(D3DRS_ZWRITEENABLE,FALSE)==S_OK);
        assert(dev->SetDepthStencilSurface(selZ.Get())==S_OK);
        assert(frame.depth==z.Get());
        // 3. Offscreen applyBloom on HDRColor must NOT arm combine.
        assert(dev->SetPixelShader(bloom.Get())==S_OK && !frame.combine);
        assert(dev->SetRenderState(D3DRS_ZWRITEENABLE,TRUE)==S_OK);
        assert(dev->Clear(0,nullptr,D3DCLEAR_ZBUFFER,0,0.9f,0)==S_OK);
        // 4. Final simpleQuad blit to BackBuffer arms combine; next shader resolves once pre-UI.
        assert(dev->SetRenderTarget(0,back.Get())==S_OK);
        assert(dev->SetDepthStencilSurface(nullptr)==S_OK);
        assert(dev->SetPixelShader(simpleQuad.Get())==S_OK && frame.combine==simpleQuad.Get());
        assert(dev->Clear(0,nullptr,D3DCLEAR_TARGET,0xff202020,1.f,0)==S_OK);
        assert(dev->SetPixelShader(nullptr)==S_OK);
        assert(frame.done && r->index==baseIdx+1 && r->frameMode==4u && frame.depth==z.Get());
        D3DRECT ui={50,8,155,24};
        assert(dev->Clear(1,&ui,D3DCLEAR_TARGET,0xff57c184,1,0)==S_OK);
        assert(dev->EndScene()==S_OK && r->index==baseIdx+1 && !frame.depth);
        // 40212015 draws its HUD into the sampled LDRColor and then copies
        // it over BackBuffer. A resolve of the first back-buffer blit vanishes.
        ComPtr<IDirect3DTexture9> ldr;
        ComPtr<Surface> color;
        assert(dev->CreateTexture(desc.Width,desc.Height,1,D3DUSAGE_RENDERTARGET,
            D3DFMT_A8R8G8B8,D3DPOOL_DEFAULT,&ldr,nullptr)==S_OK);
        assert(ldr->GetSurfaceLevel(0,&color)==S_OK);
#ifdef OPENSCP_SCENE107
        for(unsigned tier:{3u,4u}){
            selectedTier=tier;
#endif
        for(bool textureFirst:{false,true}){
            const unsigned before=r->index;
            unsigned mode=4;
            assert(dev->SetDepthStencilSurface(selZ.Get())==S_OK);
            assert(dev->BeginScene()==S_OK);
            assert(dev->SetRenderState(D3DRS_ZENABLE,D3DZB_TRUE)==S_OK);
            assert(dev->SetRenderState(D3DRS_ZWRITEENABLE,TRUE)==S_OK);
            assert(dev->SetRenderTarget(0,hdr.Get())==S_OK);
            assert(dev->SetDepthStencilSurface(z.Get())==S_OK);
            assert(dev->SetRenderState(D3DRS_ZENABLE,D3DZB_TRUE)==S_OK);
#ifdef OPENSCP_SCENE107
            // A small depth step inside the region free of HUD elements.
            // The wall behind it must receive contact shadow, not sky.
            if(tier==3){
                mode=12;
                D3DRECT wall{0,0,49,64};
                assert(dev->Clear(0,nullptr,D3DCLEAR_ZBUFFER,0,.90f,0)==S_OK);
                assert(dev->Clear(1,&wall,D3DCLEAR_ZBUFFER,0,.89f,0)==S_OK);
            }
#endif
            assert(dev->SetRenderState(D3DRS_ZWRITEENABLE,FALSE)==S_OK);
            assert(dev->SetRenderTarget(0,color.Get())==S_OK);
            assert(dev->SetDepthStencilSurface(nullptr)==S_OK);
            assert(dev->Clear(0,nullptr,D3DCLEAR_TARGET,0xff202020,1.f,0)==S_OK);
#ifdef OPENSCP_SCENE107
            if(tier==3){
                D3DRECT lamp{0,24,49,38};
                assert(dev->Clear(1,&lamp,D3DCLEAR_TARGET,textureFirst?0xff2020ff:0xffff2020,1,0)==S_OK);
            }
#endif
            assert(dev->SetRenderTarget(0,back.Get())==S_OK);
            assert(dev->SetRenderState(D3DRS_ZENABLE,FALSE)==S_OK);
            if(textureFirst)assert(dev->SetTexture(0,ldr.Get())==S_OK && !frame.done);
            assert(dev->SetPixelShader(simpleQuad.Get())==S_OK);
            if(!textureFirst)assert(dev->SetTexture(0,ldr.Get())==S_OK);
            assert(frame.done && r->index==before+1 && r->frameMode==mode && frame.depth==z.Get());
            assert(dev->SetTexture(0,nullptr)==S_OK && dev->SetPixelShader(nullptr)==S_OK);
            assert(dev->SetRenderTarget(0,color.Get())==S_OK);
            assert(dev->Clear(1,&ui,D3DCLEAR_TARGET,0xff57c184,1,0)==S_OK);
            assert(dev->SetRenderTarget(0,back.Get())==S_OK);
            assert(dev->StretchRect(color.Get(),nullptr,back.Get(),nullptr,D3DTEXF_NONE)==S_OK);
            assert(dev->EndScene()==S_OK && r->index==before+1 && !frame.depth && !frame.sceneColor && !frame.back);
            assert(dev->GetRenderTargetData(back.Get(),read.Get())==S_OK);
            D3DLOCKED_RECT rect{};
            assert(read->LockRect(&rect,nullptr,D3DLOCK_READONLY)==S_OK);
            auto rgb=[&](int x,int y){
                return reinterpret_cast<DWORD*>(static_cast<BYTE*>(rect.pBits)+y*rect.Pitch)[x]&0xffffff;
            };
            assert(rgb(1,1)==0xffffu && rgb(70,12)==0x57c184u);
            if(mode==4)assert(rgb(55,55)>0x202020u);
            else {
                fprintf(stderr,"107 D24 contact %06lx flat %06lx bounce %06lx\n",rgb(49,45),rgb(96,45),rgb(50,31));
                assert((rgb(49,45)&255)+2<(rgb(96,45)&255));
                // Two pixels behind the edge, the 5-tap AA cross cannot
                // reach the emitter. Switching the emitter hue must
                // switch the reflected color, including the film response.
                const DWORD red=rgb(50,31)>>16,blue=rgb(50,31)&255;
                assert(textureFirst ? blue>red+10 : red>blue+10);
                assert(textureFirst ? red<=(rgb(96,45)>>16) : blue<=(rgb(96,45)&255));
            }
            assert(read->UnlockRect()==S_OK);
        }
#ifdef OPENSCP_SCENE107
        }
#endif
        puts("PASS LDRColor HUD re-blit, both binding orders, old camera and selection depth rejected");
        // 5. Busy worker during pre-UI must leave frame.done=false so EndScene fallback stays armed.
#ifdef OPENSCP_ASYNC_RETURN
        assert(r->asyncReady && r->handoff.settle(true,r->late,r->confirmed) && !r->late);
#endif
        assert(dev->BeginScene()==S_OK);
        assert(dev->SetRenderTarget(0,back.Get())==S_OK);
        assert(dev->SetPixelShader(simpleQuad.Get())==S_OK && frame.combine==simpleQuad.Get());
        const UINT64 savedSeq=r->sequence;
        ++r->sequence;
        r->late=true;
        assert(dev->SetPixelShader(nullptr)==S_OK && !frame.done);
        r->late=false;
        r->sequence=savedSeq;
        assert(dev->EndScene()==S_OK);
        puts("PASS retail HDRColor->simpleQuad pre-UI boundary, RT[12] depth preserved across selectionDepth, busy fallback intact");
    }
    assert(dev->SetDepthStencilSurface(nullptr)==S_OK);
#ifdef OPENSCP_ASYNC_RETURN
    compareReturns(dev,*r,back.Get(),read.Get(),z.Get());
#endif
    city=false;
    assert(dev->BeginScene()==S_OK && dev->EndScene()==S_OK && !city_vk::active);
#ifdef OPENSCP_SCENE77
#ifdef OPENSCP_SCENE107
    // Admit a fresh authored city at Ultra. Changing the tier on an existing
    // stock worker would mask a missing depth allocation on large maps.
    selectedTier=3;
    authored=city=true;
    ++testRenderEpoch;
    for(int i=0;i<2;++i)assert(dev->BeginScene()==S_OK && dev->EndScene()==S_OK);
    {
        auto map=city_vk::active;
        assert(map && map->sceneStorage);
        waitWorker(*map);
        ComPtr<IDirect3DPixelShader9> blit;
        memcpy(packed+3,kSimpleQuadFull,sizeof(kSimpleQuadFull));
        assert(dev->CreatePixelShader(reinterpret_cast<const DWORD*>(packed+3),&blit)==S_OK);
        ComPtr<IDirect3DTexture9> ldr;
        ComPtr<Surface> color;
        assert(dev->CreateTexture(desc.Width,desc.Height,1,D3DUSAGE_RENDERTARGET,
            D3DFMT_A8R8G8B8,D3DPOOL_DEFAULT,&ldr,nullptr)==S_OK);
        assert(ldr->GetSurfaceLevel(0,&color)==S_OK);
#ifdef OPENSCP_SCENE111
        ComPtr<Surface> sourceRead;
        assert(dev->CreateOffscreenPlainSurface(desc.Width,desc.Height,D3DFMT_A8R8G8B8,
            D3DPOOL_SYSTEMMEM,&sourceRead,nullptr)==S_OK);
#endif
        DWORD bounce=0;
        for(unsigned order:{0u,1u,2u,3u,4u,5u
#ifdef OPENSCP_SCENE111
            ,6u,7u,8u
#endif
        }){
#ifdef OPENSCP_SCENE111
            auto& key=testInput::down;
            const bool reference=order==1 || order==6;
            key[VK_CONTROL]=reference || order==7;
            key[VK_F6]=order==1;
            key[VK_SHIFT]=order==6;
            key[VK_F8]=order==6 || order==7;
            assert(dev->BeginScene()==S_OK && city_vk::illuminate==!reference);
#else
            const bool reference=order==1;
            assert(dev->BeginScene()==S_OK && city_vk::illuminate);
            if(reference){
                // Replay the held chord's scene state without sending OS input.
                city_vk::illuminate=false;
                contour::composite::begin(dev,true,false);
            }
#endif
            assert(dev->SetRenderTarget(0,color.Get())==S_OK);
            assert(dev->SetDepthStencilSurface(z.Get())==S_OK);
            assert(dev->SetRenderState(D3DRS_ZENABLE,D3DZB_TRUE)==S_OK);
            assert(dev->SetRenderState(D3DRS_ZWRITEENABLE,TRUE)==S_OK);
            assert(dev->Clear(0,nullptr,D3DCLEAR_TARGET|D3DCLEAR_ZBUFFER,0xff202020,.9f,0)==S_OK);
            D3DRECT wall{0,0,49,64},lamp{0,24,49,38};
            assert(dev->Clear(1,&wall,D3DCLEAR_ZBUFFER,0,.89f,0)==S_OK);
            assert(dev->Clear(1,&lamp,D3DCLEAR_TARGET,0xff2020ff,1,0)==S_OK);
            if(order==2 || order==5){
                alignas(4) BYTE constants[17]{};
                assert(dev->SetPixelShaderConstantF(5,reinterpret_cast<const float*>(constants+1),1)==S_OK);
                assert(!contour::draw::eligible(dev));
            }
            if(order==3 || order==5)
                assert(dev->SetPixelShader(blit.Get())==S_OK && !frame.done);
            assert(dev->SetRenderTarget(0,back.Get())==S_OK);
            if(order==4 || order==5)assert(dev->SetRenderTarget(0,back.Get())==S_OK);
            assert(dev->SetDepthStencilSurface(nullptr)==S_OK);
            if(order!=3 && order!=5)assert(dev->SetPixelShader(blit.Get())==S_OK);
            const unsigned before=map->index;
            assert(dev->SetTexture(0,ldr.Get())==S_OK && frame.done);
            assert(city_vk::active==map && map->frameMode==(reference?2u:12u));
            assert(dev->SetTexture(0,nullptr)==S_OK && dev->SetPixelShader(nullptr)==S_OK);
#ifdef OPENSCP_SCENE111
            // Inspect the source itself before any EndScene overlay. The
            // later HUD blit must carry the acknowledgement with it.
            assert(dev->GetRenderTargetData(color.Get(),sourceRead.Get())==S_OK);
            D3DLOCKED_RECT original{};
            assert(sourceRead->LockRect(&original,nullptr,D3DLOCK_READONLY)==S_OK);
            auto pixelAt=[&](UINT x,UINT y){
                return reinterpret_cast<DWORD*>(static_cast<BYTE*>(original.pBits)+y*original.Pitch)[x]&0xffffff;
            };
            assert((pixelAt(desc.Width/2,2+desc.Height/270)==0xffc329u)==reference);
            assert((pixelAt(desc.Width/2,desc.Height/2)==0xffbc42u)==(order==7));
            assert(sourceRead->UnlockRect()==S_OK);
#endif
            assert(dev->StretchRect(color.Get(),nullptr,back.Get(),nullptr,D3DTEXF_NONE)==S_OK);
            assert(dev->EndScene()==S_OK && map->index==before+1);
            assert(dev->GetRenderTargetData(back.Get(),read.Get())==S_OK);
            D3DLOCKED_RECT rect{};
            assert(read->LockRect(&rect,nullptr,D3DLOCK_READONLY)==S_OK);
            auto rgb=[&](int x,int y){
                return reinterpret_cast<DWORD*>(static_cast<BYTE*>(rect.pBits)+y*rect.Pitch)[x]&0xffffff;
            };
            const DWORD edge=rgb(49,45),flat=rgb(96,45),lit=rgb(50,31);
#ifdef OPENSCP_SCENE111
            if(order==7){
                assert(edge==flat && lit==flat && rgb(desc.Width/2,desc.Height/2)==0xffbc42u);
                assert(read->UnlockRect()==S_OK);
                continue;
            }
#endif
            if(reference)assert(edge==flat && lit==flat && lit!=bounce);
            else{
                assert((edge&255)+2<(flat&255) && (lit&255)>(flat&255)+10);
                assert(!bounce || lit==bounce);
                bounce=lit;
            }
            assert(read->UnlockRect()==S_OK);
        }
        puts("PASS authored Ultra D24 shadow and bounce, reference, packed constants, prebound blit and repeated target");
    }
    city=authored=false;
    assert(dev->BeginScene()==S_OK && dev->EndScene()==S_OK && !city_vk::active);
    selectedTier=4;
#endif
    // Exercise the actual two-plane large-map path. Move an isolated bright
    // sample by one pixel and verify symmetric coverage with no history.
    authored=city=true;
    ++testRenderEpoch;
    for(int i=0;i<2;++i)assert(dev->BeginScene()==S_OK && dev->EndScene()==S_OK);
    auto large=city_vk::active;
    assert(large && !large->sceneStorage);
    waitWorker(*large);
    DWORD priorPeak=0,priorSide=0;
    for(int x:{96,97}){
        assert(dev->BeginScene()==S_OK);
        const auto index=large->index;
        assert(dev->SetPixelShader(bloom.Get())==S_OK && frame.combine);
        assert(dev->Clear(0,nullptr,D3DCLEAR_TARGET,0xff000000,1.f,0)==S_OK);
        D3DRECT light={x,80,x+1,81};
        assert(dev->Clear(1,&light,D3DCLEAR_TARGET,0xffffffff,1.f,0)==S_OK);
        assert(dev->SetPixelShader(nullptr)==S_OK && frame.done);
        assert(!frame.depth && large->frameMode==2 && large->index==index+1);
        D3DRECT label={80,64,81,65};
        assert(dev->Clear(1,&label,D3DCLEAR_TARGET,0xffffffff,1.f,0)==S_OK);
        assert(dev->EndScene()==S_OK && large->index==index+1);
        assert(dev->GetRenderTargetData(back.Get(),read.Get())==S_OK);
        D3DLOCKED_RECT rect{};
        assert(read->LockRect(&rect,nullptr,D3DLOCK_READONLY)==S_OK);
        auto channel=[&](int col,int y){
            return reinterpret_cast<DWORD*>(static_cast<BYTE*>(rect.pBits)+y*rect.Pitch)[col]&255;
        };
        const auto peak=channel(x,80),side=channel(x-1,80);
        assert(peak>175 && peak<225 && side>0 && side<32);
        assert(channel(x+1,80)==side && channel(x,79)==side && channel(x,81)==side);
        assert(!channel(x-2,80) && channel(80,64)==255 && !channel(81,64));
        if(priorPeak)assert(peak==priorPeak && side==priorSide);
        priorPeak=peak;priorSide=side;
        assert(read->UnlockRect()==S_OK);
    }
    printf("PASS two-plane authored pre-HUD light step 255 -> %lu, no history, exact HUD\n",priorPeak-priorSide);
#ifdef OPENSCP_ASYNC_RETURN
    compareReturns(dev,*large,back.Get(),read.Get(),nullptr);
#ifdef OPENSCP_SKYLINE_UNIFIED
    // Leave the city with an outstanding copy and no output. Quitting the
    // worker must not be mistaken for permission to copy the previous frame.
    city_vk::Handle lost;
    lost.value=CreateEventW(nullptr,FALSE,FALSE,nullptr);
    assert(lost.value && dev->ColorFill(back.Get(),nullptr,0xff426184)==S_OK);
    std::swap(lost.value,large->remote.wake.h);
    assert(city_vk::finish(dev,true,false,nullptr,true) && large->handoff.pending);
    std::swap(lost.value,large->remote.wake.h);
    const auto timeline=large->sync;
    const auto output=large->sequence;
    city=authored=false;
    assert(!city_vk::finish(dev,false,false) && !city_vk::active);
    const auto deadline=GetTickCount64()+3000;
    while(city_vk::retiring && GetTickCount64()<deadline){
        city_vk::loading();
        Sleep(1);
    }
    assert(!city_vk::retiring && timeline->GetCompletedValue()==output-1);
    assert(dev->GetRenderTargetData(back.Get(),read.Get())==S_OK);
    D3DLOCKED_RECT data{};
    assert(read->LockRect(&data,nullptr,D3DLOCK_READONLY)==S_OK);
    assert((static_cast<DWORD*>(data.pBits)[1]&0xffffffu)==0x426184u);
    assert(read->UnlockRect()==S_OK);
    puts("PASS unresolved pre-HUD return on menu exit, no stale copy or invented worker signal");
#endif
#endif
    city=authored=false;
    assert(dev->BeginScene()==S_OK && dev->EndScene()==S_OK && !city_vk::active);
#endif
    printf("PASS pre-UI one dispatch, exact HUD, no-depth %06lx coplanar %06lx separated %06lx, release\n",
        center[0],center[1],center[2]);
}
