#pragma once
// Detached device only. Draw the actual retail +X ground sample over an
// oblique quad. A foreign face is red, an erroneously coarse mip is blue.
// Green confirms the intended sample survived, including the draw itself.
#include <algorithm>
#include <vector>
static void checkTerrainTiles(IDirect3DDevice9* dev,const DWORD* raw,const DWORD* patched,unsigned n,
                              bool lot=false){
    using Microsoft::WRL::ComPtr;
    constexpr UINT w=512;
    ComPtr<IDirect3DStateBlock9> saved;
    ComPtr<IDirect3DSurface9> original,rt,copy;
    assert(SUCCEEDED(dev->CreateStateBlock(D3DSBT_ALL,&saved)));
    assert(SUCCEEDED(dev->GetRenderTarget(0,&original)));
    assert(SUCCEEDED(dev->CreateRenderTarget(w,w,D3DFMT_X8R8G8B8,D3DMULTISAMPLE_NONE,0,FALSE,&rt,nullptr)));
    assert(SUCCEEDED(dev->CreateOffscreenPlainSurface(w,w,D3DFMT_X8R8G8B8,D3DPOOL_SYSTEMMEM,&copy,nullptr)));
    assert(SUCCEEDED(dev->SetRenderTarget(0,rt.Get())));
    ComPtr<IDirect3DCubeTexture9> cube;
    assert(SUCCEEDED(dev->CreateCubeTexture(256,9,0,D3DFMT_A8R8G8B8,D3DPOOL_MANAGED,&cube,nullptr)));
    for(unsigned face=0;face<6;++face)for(UINT level=0;level<9;++level){
        auto dir=static_cast<D3DCUBEMAP_FACES>(face);
        D3DLOCKED_RECT m{};
        assert(SUCCEEDED(cube->LockRect(dir,level,&m,nullptr,0)));
        for(int y=0;y<(256>>level);++y){
            auto row=reinterpret_cast<DWORD*>(static_cast<BYTE*>(m.pBits)+y*m.Pitch);
            std::fill_n(row,256>>level,0xff000000u|(face?0xff0000u:0x00ff00u)|(level>=7?255u:0u));
        }
        assert(SUCCEEDED(cube->UnlockRect(dir,level)));
    }
    assert(SUCCEEDED(dev->SetTexture(4,cube.Get())));
    for(auto s:{D3DSAMP_MAGFILTER,D3DSAMP_MINFILTER,D3DSAMP_MIPFILTER})
        assert(SUCCEEDED(dev->SetSamplerState(4,s,D3DTEXF_LINEAR)));
    assert(SUCCEEDED(dev->SetRenderState(D3DRS_CULLMODE,D3DCULL_NONE)));
    assert(SUCCEEDED(dev->SetRenderState(D3DRS_ZENABLE,FALSE)));
    assert(SUCCEEDED(dev->SetFVF(D3DFVF_XYZRHW|D3DFVF_TEX2|D3DFVF_TEXCOORDSIZE4(1))));
    const float inset[]={255.f/256,1,1,1},scale[]={1,1,1,1};
    assert(SUCCEEDED(dev->SetPixelShaderConstantF(27,scale,1)));
    assert(SUCCEEDED(dev->SetPixelShaderConstantF(18,inset,1)));
    auto locate=[&](unsigned pos,unsigned size){
        auto it=std::search(patched,patched+n,raw+pos,raw+pos+size);
        assert(it!=patched+n);
        return it;
    };
    for(bool guarded:{false,true}){
        std::vector<DWORD> code{0xffff0300};
        auto emit=[&](unsigned i,unsigned end){code.insert(code.end(),raw+i,raw+end);};
        if(guarded){
            assert(patched[1]==0x05000051 && patched[2]==0xa00f00de);
            code.insert(code.end(),patched+1,patched+7); // c222
        }
        if(lot){
            // T0 lot 479 uses a different scale pair and has no c18 inset.
            assert(SUCCEEDED(dev->SetPixelShaderConstantF(29,scale,1)));
            assert(SUCCEEDED(dev->SetPixelShaderConstantF(30,scale,1)));
            emit(0,66);emit(75,78);emit(111,114);
            code.insert(code.end(),{0x02000001,0x80070003,0x90e40003}); // mov r3.xyz,v3
            if(guarded)code.insert(code.end(),locate(624,8),locate(648,7)+7);
            else emit(624,655);
            emit(655,659);
            code.insert(code.end(),{0x02000001,0x800f0800,0x80e4000b,65535});
        }else{
            emit(0,72);emit(75,78);emit(90,93); // constants, texcoord1, s4
            if(guarded)code.insert(code.end(),locate(657,8),locate(677,10)+10);
            else emit(657,687);
            emit(712,716);
            code.insert(code.end(),{0x02000001,0x800f0800,0x80e40009,65535}); // mov oC0,r9
        }
        ComPtr<IDirect3DPixelShader9> ps;
        assert(SUCCEEDED(dev->CreatePixelShader(code.data(),&ps)));
        assert(SUCCEEDED(dev->SetPixelShader(ps.Get())));
        for(float tile:{72.f,30.f,17.f,8.f,4.f}){
            struct V {float x,y,z,w,a,b,u,v,k,l;} vertices[4];
            for(int i=0;i<4;++i){
                float x=(i&1)*float(w)-.5f,y=(i/2)*float(w)-.5f;
                vertices[i]={x,y,.5f,1,0,0,(x+.21f*y+.4f)/tile,(y-.21f*x+.4f)/tile,0,0};
            }
            assert(SUCCEEDED(dev->BeginScene()));
            assert(SUCCEEDED(dev->Clear(0,nullptr,D3DCLEAR_TARGET,0,0,0)));
            assert(SUCCEEDED(dev->DrawPrimitiveUP(D3DPT_TRIANGLESTRIP,2,vertices,sizeof(V))));
            assert(SUCCEEDED(dev->EndScene()));
            assert(SUCCEEDED(dev->GetRenderTargetData(rt.Get(),copy.Get())));
            D3DLOCKED_RECT m{};
            assert(SUCCEEDED(copy->LockRect(&m,nullptr,D3DLOCK_READONLY)));
            unsigned foreign=0,coarse=0,valid=0;
            for(UINT y=0;y<w;++y){
                auto row=reinterpret_cast<const DWORD*>(static_cast<const BYTE*>(m.pBits)+y*m.Pitch);
                for(UINT x=0;x<w;++x){
                    foreign+=(row[x]&0xff0000)!=0;
                    coarse+=(row[x]&255)!=0;
                    valid+=(row[x]&0xffffff)==0x00ff00;
                }
            }
            assert(SUCCEEDED(copy->UnlockRect()));
            printf("s4 guarded=%d scale=%.0f foreign=%u coarse=%u green=%u\n",int(guarded),tile,foreign,coarse,valid);
            if(guarded)assert(!foreign && !coarse && valid==w*w);
        }
    }
    assert(SUCCEEDED(dev->SetRenderTarget(0,original.Get())));
    assert(SUCCEEDED(saved->Apply()));
}
#ifdef OPENSCP_SCENE74
// Length-prefixed retail PS, in lotAtlas::layouts order.
static void checkLotTiles(IDirect3DDevice9* dev){
    wchar_t path[MAX_PATH]={};
    if(!GetEnvironmentVariableW(L"OPENSCP_LOT_FIXTURE",path,MAX_PATH))return;
    FILE* f=nullptr;
    assert(!_wfopen_s(&f,path,L"rb") && f);
    for(const auto& entry:contour::lotAtlas::layouts){
        DWORD bytes=0,code[65536],patched[2048],actual[2048];
        assert(fread(&bytes,4,1,f)==1 && bytes<=sizeof(code) && bytes>=12 && !(bytes&3));
        assert(fread(code,1,bytes,f)==bytes);
        const DWORD* body=code+1;
        while((*body&65535)==65534)body+=1+((*body>>16)&32767);
        assert(body+entry.words==code+bytes/4);
        const unsigned n=contour::tryMaterial(code,patched);
        assert(n>entry.words && n<=2048 && patched[n-1]==65535);
        Microsoft::WRL::ComPtr<IDirect3DPixelShader9> ps;
        assert(SUCCEEDED(dev->CreatePixelShader(code,&ps)));
        UINT size=sizeof(actual);
        assert(SUCCEEDED(ps->GetFunction(actual,&size)) && size==4*n && !memcmp(actual,patched,size));
        if(entry.hash==0xe902d1e2)checkTerrainTiles(dev,body,patched,n,true);
        code[bytes/4-2]^=1;
        assert(!contour::tryMaterial(code,patched));
    }
    assert(fgetc(f)==EOF);
    fclose(f);
    puts("PASS 21 retail lot terrain cube programs and mismatched sources");
}
#endif
