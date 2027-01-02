#pragma once
// Real building4CombinePS (1107 words), with constant texels. Keep room
// opacity separate from artist AO. Exercise both retail quality variants.
static void checkBuildingPixels(IDirect3DDevice9* d,const DWORD* stock,const DWORD* updated,
                                bool splitLight=false){
    using Microsoft::WRL::ComPtr;
    ComPtr<IDirect3DStateBlock9> state;
    ComPtr<IDirect3DSurface9> prior,target,copy;
    ComPtr<IDirect3DPixelShader9> native,wall;
    assert(SUCCEEDED(d->CreateStateBlock(D3DSBT_ALL,&state)));
    assert(SUCCEEDED(d->GetRenderTarget(0,&prior)));
    constexpr D3DFORMAT format=D3DFMT_A8R8G8B8;
    assert(SUCCEEDED(d->CreateRenderTarget(4,4,format,D3DMULTISAMPLE_NONE,0,FALSE,&target,nullptr)));
    assert(SUCCEEDED(d->CreateOffscreenPlainSurface(4,4,format,D3DPOOL_SYSTEMMEM,&copy,nullptr)));
    assert(SUCCEEDED(d->SetRenderTarget(0,target.Get())));
    assert(SUCCEEDED(d->SetRenderState(D3DRS_ZENABLE,FALSE)));
    assert(SUCCEEDED(d->SetRenderState(D3DRS_CULLMODE,D3DCULL_NONE)));
    assert(SUCCEEDED(d->SetFVF(D3DFVF_XYZRHW|D3DFVF_DIFFUSE|D3DFVF_TEX6|
        D3DFVF_TEXCOORDSIZE4(0)|D3DFVF_TEXCOORDSIZE4(1)|D3DFVF_TEXCOORDSIZE4(2)|
        D3DFVF_TEXCOORDSIZE4(3)|D3DFVF_TEXCOORDSIZE4(4)|D3DFVF_TEXCOORDSIZE4(5))));
    assert(SUCCEEDED(d->CreatePixelShader(stock,&native)));
    assert(SUCCEEDED(d->CreatePixelShader(updated,&wall)));
    auto bindTex=[&](unsigned slot,DWORD pixel){
        ComPtr<IDirect3DTexture9> tex;
        assert(SUCCEEDED(d->CreateTexture(1,1,1,0,format,D3DPOOL_MANAGED,&tex,nullptr)));
        D3DLOCKED_RECT lock{};
        assert(SUCCEEDED(tex->LockRect(0,&lock,nullptr,0)));
        *static_cast<DWORD*>(lock.pBits)=pixel;
        assert(SUCCEEDED(tex->UnlockRect(0)));
        assert(SUCCEEDED(d->SetTexture(slot,tex.Get())));
    };
    bindTex(0,0xff808080);bindTex(2,0xff000000);bindTex(3,0x00807060);
    bindTex(4,0x00103050);bindTex(11,0);bindTex(12,0);bindTex(14,0xff8080ff);
    assert(SUCCEEDED(d->SetTexture(6,nullptr))); // zero gloss, no cubemap contribution
    float c[19][4]{};
    for(int i=0;i<4;++i)c[i][2]=-1;
    c[4][2]=c[4][3]=.25f;
    c[10][0]=.31f;c[10][1]=.33f;c[10][2]=.35f; // sky xyY
    c[11][0]=.6f;c[11][2]=.8f;
    for(int i=0;i<3;++i)c[13][i]=.6f;
    struct Vertex {float pos[4];DWORD color;float uv[6][4];};
    Vertex vertices[4]{};
    for(int i=0;i<4;++i){
        auto& v=vertices[i];
        v.pos[0]=float(i%2)*4-.5f;v.pos[1]=float(i/2)*4-.5f;v.pos[3]=1;
        v.uv[0][0]=.2f+.02f*(i%2);v.uv[0][1]=.2f+.02f*(i/2);
        for(int j=1;j<6;++j)v.uv[j][0]=v.uv[j][1]=1;
    }
    auto draw=[&](IDirect3DPixelShader9* ps,DWORD ao,DWORD visibility){
        bindTex(1,(ao<<24)|0x8080ff);
        bindTex(13,visibility); // red = direct sun, green = ambient
        assert(SUCCEEDED(d->SetPixelShaderConstantF(0,c[0],19)));
        assert(SUCCEEDED(d->SetPixelShader(ps)));
        assert(SUCCEEDED(d->BeginScene()));
        assert(SUCCEEDED(d->Clear(0,nullptr,D3DCLEAR_TARGET,0x22010203,0,0)));
        assert(SUCCEEDED(d->DrawPrimitiveUP(D3DPT_TRIANGLESTRIP,2,vertices,sizeof(vertices[0]))));
        assert(SUCCEEDED(d->EndScene()));
        assert(SUCCEEDED(d->GetRenderTargetData(target.Get(),copy.Get())));
        D3DLOCKED_RECT lock{};
        assert(SUCCEEDED(copy->LockRect(&lock,nullptr,D3DLOCK_READONLY)));
        const DWORD pixel=static_cast<DWORD*>(lock.pBits)[1];
        assert(SUCCEEDED(copy->UnlockRect()));
        return pixel;
    };
    const auto original=draw(native.Get(),0,0);
    const auto shaded=draw(wall.Get(),0,0);
    const auto partial=draw(wall.Get(),0,0x8000);
    const auto clear=draw(wall.Get(),0,0xff00);
    const auto sun=draw(wall.Get(),0,0xff0000);
    const auto full=draw(wall.Get(),255,0xffff00);
    // Vary baked visibility independently. Only the screen-space factor
    // should remain, and the direct sun increment must not depend on it.
    assert(shaded==draw(wall.Get(),255,0) && partial==draw(wall.Get(),255,0x8000));
    assert(clear==draw(wall.Get(),255,0xff00));
    assert((shaded>>24)==255 && (shaded&255)>(original&255)+10);
    for(unsigned shift:{0u,8u,16u}){
        auto value=[shift](DWORD pixel){return int((pixel>>shift)&255);};
        const int low=value(shaded),mid=value(partial),high=value(clear);
        assert(low<mid && mid<high && abs(low*5-high*3)<=4 && abs(mid*5-high*4)<=4);
        assert(value(sun)>low+10 && abs((value(sun)-low)-(value(full)-high))<=1);
    }
    auto red=[](DWORD px){return int((px>>16)&255);};
    auto blue=[](DWORD px){return int(px&255);};
    if(splitLight){
        // Same wall and sky, independently change sunlight and visibility.
        // The sky-lit wall must cool and the sunlit side must warm up.
        assert(blue(clear)>red(clear)+4 && red(sun)>blue(sun)+16);
        for(int i=0;i<3;++i)c[13][i]=0;
        const auto sky=draw(wall.Get(),0,0xff00);
        assert(red(sky)>red(clear)+4 && blue(sky)<blue(clear)-2);
        assert(sky==draw(wall.Get(),0,0xffff00));
    }
    c[10][2]=0; // no sky or direct light
    assert(draw(wall.Get(),0,0)==0xff000000);
    bindTex(2,0); // fully transparent wall, show interior
    const auto off=draw(wall.Get(),0,0);
    bindTex(4,0x08103050);
    const auto lit=draw(wall.Get(),0,0);
    assert((lit&255)>(off&255)+10 && lit==draw(wall.Get(),255,0xff00));
    if(splitLight){
        // A dark room with zero authored specular still reflects skylight.
        // Only the transparent texels get the daylight floor. No cube,
        // sky, direct visibility or local lights are bound in this case.
        bindTex(4,0);
        const auto night=draw(wall.Get(),0,0);
        for(int i=0;i<3;++i)c[13][i]=1;
        const auto glass=draw(wall.Get(),0,0);
        assert((glass&255)>(night&255)+12 && (glass>>24)==(night>>24));
        bindTex(2,0xff000000);
        assert(draw(wall.Get(),0,0)==0xff000000);
        // With no sky texture or direct visibility only a down-facing
        // exterior should pick up ground light. Keep the s13.y response.
        bindTex(14,0xff808000);
        const auto underside=draw(wall.Get(),0,0);
        const auto open=draw(wall.Get(),0,0xff00);
        assert(red(underside)>8 && red(open)>red(underside) && blue(open)>blue(underside));
        for(int i=0;i<3;++i)c[13][i]=0;
        assert(draw(wall.Get(),0,0xff00)==0xff000000);
        bindTex(14,0xffff8080);
        for(int i=0;i<3;++i)c[13][i]=1;
        assert(red(draw(wall.Get(),0,0xff00))<=1);
        printf("PASS daylight underside %08lx open %08lx, vertical and night guarded\n",underside,open);
    }
    printf("Building ARGB stock=%08lx shaded=%08lx mid=%08lx clear=%08lx sun=%08lx room=%08lx/%08lx\n",
           original,shaded,partial,clear,sun,off,lit);
    assert(SUCCEEDED(d->SetRenderTarget(0,prior.Get())));
    assert(SUCCEEDED(state->Apply()));
}
