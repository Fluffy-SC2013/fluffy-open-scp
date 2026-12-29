#pragma once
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
// Independent hardware exercise. Only this harness reads the result back.
static void sceneTrial(IDirect3DDevice9* dev){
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
    // Verify retail HDRColor -> offscreen ClearBloom -> selectionDepth switch -> BackBuffer simpleQuad boundary.
    {
        static constexpr DWORD kSimpleQuadFull[12]={
            0xffff0300u,
            0x0200001fu,0x80000005u,0x90230000u,
            0x0200001fu,0x90000000u,0xa00f0800u,
            0x03000042u,0x802f0800u,0x90e40000u,0xa0e40800u,
            0x0000ffffu
        };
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
        for(bool textureFirst:{false,true}){
            const unsigned before=r->index;
            assert(dev->SetDepthStencilSurface(selZ.Get())==S_OK);
            assert(dev->BeginScene()==S_OK);
            assert(dev->SetRenderState(D3DRS_ZENABLE,D3DZB_TRUE)==S_OK);
            assert(dev->SetRenderState(D3DRS_ZWRITEENABLE,TRUE)==S_OK);
            assert(dev->SetRenderTarget(0,hdr.Get())==S_OK);
            assert(dev->SetDepthStencilSurface(z.Get())==S_OK);
            assert(dev->SetRenderState(D3DRS_ZENABLE,D3DZB_TRUE)==S_OK);
            assert(dev->SetRenderState(D3DRS_ZWRITEENABLE,FALSE)==S_OK);
            assert(dev->SetRenderTarget(0,color.Get())==S_OK);
            assert(dev->SetDepthStencilSurface(nullptr)==S_OK);
            assert(dev->Clear(0,nullptr,D3DCLEAR_TARGET,0xff202020,1.f,0)==S_OK);
            assert(dev->SetRenderTarget(0,back.Get())==S_OK);
            assert(dev->SetRenderState(D3DRS_ZENABLE,FALSE)==S_OK);
            if(textureFirst)assert(dev->SetTexture(0,ldr.Get())==S_OK && !frame.done);
            assert(dev->SetPixelShader(simpleQuad.Get())==S_OK);
            if(!textureFirst)assert(dev->SetTexture(0,ldr.Get())==S_OK);
            assert(frame.done && r->index==before+1 && r->frameMode==4u && frame.depth==z.Get());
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
            assert(rgb(1,1)==0xffffu && rgb(70,12)==0x57c184u && rgb(55,55)>0x202020u);
            assert(read->UnlockRect()==S_OK);
        }
        puts("PASS LDRColor HUD re-blit, both binding orders, old camera and selection depth rejected");
        // 5. Busy worker during pre-UI must leave frame.done=false so EndScene fallback stays armed.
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
    city=false;
    assert(dev->BeginScene()==S_OK && dev->EndScene()==S_OK && !city_vk::active);
#ifdef OPENSCP_SCENE77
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
    city=authored=false;
    assert(dev->BeginScene()==S_OK && dev->EndScene()==S_OK && !city_vk::active);
#endif
    printf("PASS pre-UI one dispatch, exact HUD, no-depth %06lx coplanar %06lx separated %06lx, release\n",
        center[0],center[1],center[2]);
}
