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
    printf("PASS scrolling atlas false coarse pixels %u -> %u, required coarse mip preserved\n",white[0],white[1]);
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
    assert(dev->SetDepthStencilSurface(nullptr)==S_OK);
    city=false;
    assert(dev->BeginScene()==S_OK && dev->EndScene()==S_OK && !city_vk::active);
    printf("PASS pre-UI one dispatch, exact HUD, no-depth %06lx coplanar %06lx separated %06lx, release\n",
        center[0],center[1],center[2]);
}
