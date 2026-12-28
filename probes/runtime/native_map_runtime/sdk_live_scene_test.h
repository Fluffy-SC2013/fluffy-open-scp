#pragma once
// Independent device only. File contains two projection matrices followed
// by 4096 cSPTransform rows reconstructed from the 1031 save.
static void liveTrial(IDirect3DDevice9* dev,const wchar_t* poseFile){
    using Microsoft::WRL::ComPtr;
    FILE* stream=nullptr;
    assert(!_wfopen_s(&stream,poseFile,L"rb"));
    static float m[2][16],slots[4096][14];
    assert(fread(m,sizeof(m),1,stream)==1 && fread(slots,sizeof(slots),1,stream)==1);
    fclose(stream);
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
    city=true;authored=false;frameReady=true;
    live73::begin(dev,true,true,testRenderEpoch);
    auto live=live73::active;
    assert(live);
    auto f=live->frame;
    auto wait=[&](LONG state){
        auto until=GetTickCount64()+90000;
        while(ReadAcquire(&f->state)!=state && live->alive() && GetTickCount64()<until)Sleep(1);
        assert(ReadAcquire(&f->state)==state);
    };
    wait(1);
    ComPtr<IDirect3DSurface9> back,copy;
    assert(SUCCEEDED(dev->GetBackBuffer(0,0,D3DBACKBUFFER_TYPE_MONO,&back)));
    D3DSURFACE_DESC image{};
    assert(SUCCEEDED(back->GetDesc(&image)));
    assert(SUCCEEDED(dev->CreateOffscreenPlainSurface(image.Width,image.Height,image.Format,D3DPOOL_SYSTEMMEM,&copy,nullptr)));
    DWORD last=0;
    for(int pass=0;pass<2;++pass){
        for(unsigned attempt=0;attempt<4;++attempt){
            live73::publish(m[pass],reinterpret_cast<const BYTE*>(slots),4096);
            wait(3);
            assert(SUCCEEDED(dev->BeginScene()));
            assert(SUCCEEDED(dev->SetPixelShader(bloom.Get())));
            if(live->bound)break;
            fprintf(stderr,"No binding: state %d eligible %d shader %d texture %d active %d time %u index %u\n",
                int(f->state),int(contour::draw::eligible(dev)),int(live->shader.Get()!=nullptr),int(live->texture.Get()!=nullptr),
                int(live73::active==live),unsigned(GetTickCount64()-live73::submitted),unsigned(contour::variantIndex.first(bloom.Get())));
            assert(SUCCEEDED(dev->EndScene()));
        }
        assert(live->bound);
        struct V{float x,y,z,w;};
        const float w=float(image.Width)-.5f,h=float(image.Height)-.5f;
        V vertices[]={{-.5f,-.5f,0,1},{w,-.5f,0,1},{-.5f,h,0,1},{w,h,0,1}};
        assert(SUCCEEDED(dev->SetFVF(D3DFVF_XYZRHW)));
        assert(SUCCEEDED(dev->SetRenderState(D3DRS_CULLMODE,D3DCULL_NONE)));
        assert(SUCCEEDED(dev->SetRenderState(D3DRS_ZENABLE,FALSE)));
        assert(SUCCEEDED(dev->DrawPrimitiveUP(D3DPT_TRIANGLESTRIP,2,vertices,sizeof(V))));
        assert(SUCCEEDED(dev->SetPixelShader(nullptr)) && !live->bound);
        ComPtr<IDirect3DBaseTexture9> texture;
        assert(SUCCEEDED(dev->GetTexture(15,&texture)) && !texture);
        D3DRECT rect={50,8,150,25};
        assert(SUCCEEDED(dev->Clear(1,&rect,D3DCLEAR_TARGET,0xff57c184,1,0)));
        assert(SUCCEEDED(dev->EndScene()));
        assert(SUCCEEDED(dev->GetRenderTargetData(back.Get(),copy.Get())));
        D3DLOCKED_RECT lock{};
        assert(SUCCEEDED(copy->LockRect(&lock,nullptr,D3DLOCK_READONLY)));
        auto pixels=[&](int y){return reinterpret_cast<const DWORD*>(static_cast<BYTE*>(lock.pBits)+y*lock.Pitch);};
        assert((pixels(1)[2]&0xffffff)==0xffff && (pixels(12)[70]&0xffffff)==0x57c184);
        DWORD hash=0;
        for(int y=32;y<int(image.Height);y+=13){
            for(UINT x=0;x<image.Width;++x)
                assert((pixels(y)[x]&0xffffff)==(reinterpret_cast<const DWORD*>(f+1)[y*image.Width+x]&0xffffff));
            for(UINT x=0;x<image.Width;x+=11)hash=(hash^pixels(y)[x])*16777619;
        }
        assert(SUCCEEDED(copy->UnlockRect()) && hash!=last);last=hash;
        printf("PASS live scene camera %d %08x, HUD and sampler release\n",pass,hash);
    }
    memset(slots,0,sizeof(slots));
    live73::publish(m[0],reinterpret_cast<const BYTE*>(slots),4096);
    wait(-1);
    live73::begin(dev,true,false,testRenderEpoch);
    assert(!live73::active && !live73::input);
    puts("PASS wrong city rejected, renderer retired");
}
