#pragma once
// Draw the full stock and patched grass color programs on a small
// offscreen target. Constant textures isolate coverage, palette and light.
static void checkGrassPixels(IDirect3DDevice9* d,const DWORD* stock,const DWORD* updated,unsigned words){
    using Microsoft::WRL::ComPtr;
    ComPtr<IDirect3DStateBlock9> state;
    ComPtr<IDirect3DSurface9> prior,target,copy;
    ComPtr<IDirect3DPixelShader9> native,blades;
    assert(SUCCEEDED(d->CreateStateBlock(D3DSBT_ALL,&state)));
    assert(SUCCEEDED(d->GetRenderTarget(0,&prior)));
    constexpr D3DFORMAT format=D3DFMT_A8R8G8B8;
    assert(SUCCEEDED(d->CreateRenderTarget(4,4,format,D3DMULTISAMPLE_NONE,0,FALSE,&target,nullptr)));
    assert(SUCCEEDED(d->CreateOffscreenPlainSurface(4,4,format,D3DPOOL_SYSTEMMEM,&copy,nullptr)));
    assert(SUCCEEDED(d->SetRenderTarget(0,target.Get())));
    assert(SUCCEEDED(d->SetRenderState(D3DRS_ZENABLE,FALSE)));
    assert(SUCCEEDED(d->SetRenderState(D3DRS_CULLMODE,D3DCULL_NONE)));
    assert(SUCCEEDED(d->SetFVF(D3DFVF_XYZRHW|D3DFVF_TEX5|D3DFVF_TEXCOORDSIZE4(0)|
        D3DFVF_TEXCOORDSIZE4(1)|D3DFVF_TEXCOORDSIZE4(2)|D3DFVF_TEXCOORDSIZE4(3))));
    assert(SUCCEEDED(d->CreatePixelShader(stock,&native)));
    assert(SUCCEEDED(d->CreatePixelShader(updated,&blades)));
    auto bindTex=[&](unsigned slot,DWORD pixel){
        ComPtr<IDirect3DTexture9> tex;
        assert(SUCCEEDED(d->CreateTexture(1,1,1,0,format,D3DPOOL_MANAGED,&tex,nullptr)));
        D3DLOCKED_RECT lock{};
        assert(SUCCEEDED(tex->LockRect(0,&lock,nullptr,0)));
        *static_cast<DWORD*>(lock.pBits)=pixel;
        assert(SUCCEEDED(tex->UnlockRect(0)));
        assert(SUCCEEDED(d->SetTexture(slot,tex.Get())));
    };
    bindTex(0,0x00ffffff);bindTex(1,0xff8080ff);bindTex(2,0x80808080);
    bindTex(3,0xff50b539);bindTex(4,0);bindTex(5,0xff808080);bindTex(6,0);
    bindTex(11,0);bindTex(12,0);bindTex(13,0xffff0000);bindTex(14,0xff8080ff);
    float c[26][4]{};
    c[0][2]=c[0][3]=.25f;
    c[6][0]=c[6][1]=.33f;
    c[7][0]=.6f;c[7][2]=.8f;
    c[9][0]=c[9][1]=c[9][2]=3.5f;
    c[15][0]=1;
    c[20][0]=.40f;c[20][1]=.55f;c[20][2]=.23f;
    for(int j=0;j<3;++j)c[24][j]=c[25][j]=1;
    assert(SUCCEEDED(d->SetPixelShaderConstantF(0,c[0],26)));
    constexpr DWORD clear=0x22010203;
    auto draw=[&](IDirect3DPixelShader9* ps,float v,float distance=10.f){
        assert(SUCCEEDED(d->SetPixelShader(ps)));
        float vertices[4][22]{};
        for(int i=0;i<4;++i){
            float* a=vertices[i];
            a[0]=float(i%2)*4-.5f;a[1]=float(i/2)*4-.5f;a[3]=1;
            a[4]=.12f;a[5]=v;a[6]=a[7]=a[8]=a[9]=.5f;
            a[10]=20;a[13]=1;a[14]=-1;a[19]=distance;a[20]=.25f;
        }
        assert(SUCCEEDED(d->BeginScene()));
        assert(SUCCEEDED(d->Clear(0,nullptr,D3DCLEAR_TARGET,clear,0,0)));
        assert(SUCCEEDED(d->DrawPrimitiveUP(D3DPT_TRIANGLESTRIP,2,vertices,sizeof(vertices[0]))));
        assert(SUCCEEDED(d->EndScene()));
        assert(SUCCEEDED(d->GetRenderTargetData(target.Get(),copy.Get())));
        D3DLOCKED_RECT lock{};
        assert(SUCCEEDED(copy->LockRect(&lock,nullptr,D3DLOCK_READONLY)));
        const DWORD pixel=static_cast<DWORD*>(lock.pBits)[1];
        assert(SUCCEEDED(copy->UnlockRect()));
        return pixel;
    };
    auto green=[](DWORD p){return (p>>8)&255;};
    const auto old=draw(native.Get(),.24f);
    assert(old==draw(native.Get(),.12f));
    const auto root=draw(blades.Get(),.24f),tip=draw(blades.Get(),.12f);
    const auto farTip=draw(blades.Get(),.12f,400);
    printf("Grass PS %u ARGB original=%08lx root=%08lx tip=%08lx distant=%08lx\n",words,old,root,tip,farTip);
    fflush(stdout);
    assert((root>>24)==255 && (tip>>24)==255 && green(root)<green(old));
    assert(green(old)<green(farTip) && green(farTip)<green(tip));
    assert(draw(blades.Get(),.37f)==tip);
    bindTex(3,0xffb99027);
    assert(draw(blades.Get(),.12f)!=tip && draw(native.Get(),.12f)==old);
    bindTex(3,0x0050b539);
    assert(green(draw(blades.Get(),.12f))<green(tip));
    bindTex(3,0xff50b539);
    bindTex(6,0x80000000);
    assert(green(draw(blades.Get(),.12f))<green(tip));
    bindTex(6,0);
    bindTex(4,0xff000000);
    assert(draw(native.Get(),.12f)==clear && draw(blades.Get(),.12f)==clear);
    bindTex(4,0);
    bindTex(2,0x00808080);
    assert(draw(native.Get(),.12f)==clear && draw(blades.Get(),.12f)==clear);
    bindTex(2,0x80808080);
    assert(draw(blades.Get(),.12f,800)==clear);
    assert(SUCCEEDED(d->SetPixelShaderConstantF(9,c[8],1)));
    assert(draw(blades.Get(),.12f)==0xff000000);
    assert(SUCCEEDED(d->SetRenderTarget(0,prior.Get())));
    assert(SUCCEEDED(state->Apply()));
}
