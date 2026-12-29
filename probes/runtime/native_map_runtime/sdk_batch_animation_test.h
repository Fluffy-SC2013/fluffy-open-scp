#pragma once
// Standalone 9On12 regression. OPENSCP_ANIMATION_FIXTURE holds the eight
// length-prefixed retail VS programs in batchAnimation::programs order.
static void checkBatchAnimation(IDirect3DDevice9* dev){
    using Microsoft::WRL::ComPtr;
    namespace anim=contour::draw::batchAnimation;
    wchar_t path[MAX_PATH]={};
    const auto length=GetEnvironmentVariableW(L"OPENSCP_ANIMATION_FIXTURE",path,MAX_PATH);
    if(!length)return;
    assert(length<MAX_PATH);
    FILE* f=nullptr;
    assert(!_wfopen_s(&f,path,L"rb") && f);
    ComPtr<IDirect3DStateBlock9> state;
    ComPtr<IDirect3DSurface9> original,rt,copy;
    assert(dev->CreateStateBlock(D3DSBT_ALL,&state)==D3D_OK);
    assert(dev->GetRenderTarget(0,&original)==D3D_OK);
    assert(dev->CreateRenderTarget(256,64,D3DFMT_A8R8G8B8,D3DMULTISAMPLE_NONE,0,FALSE,&rt,nullptr)==D3D_OK);
    assert(dev->CreateOffscreenPlainSurface(256,64,D3DFMT_A8R8G8B8,D3DPOOL_SYSTEMMEM,&copy,nullptr)==D3D_OK);
    assert(dev->SetRenderTarget(0,rt.Get())==D3D_OK);
    assert(dev->SetRenderState(D3DRS_ZENABLE,FALSE)==D3D_OK);
    // ps_3_0, constant white. The only observed value is point position.
    const DWORD white[]={0xffff0300,0x05000051,0xa00f0000,0x3f800000,0x3f800000,
        0x3f800000,0x3f800000,0x02000001,0x800f0800,0xa0e40000,0xffff};
    ComPtr<IDirect3DPixelShader9> ps;
    assert(dev->CreatePixelShader(white,&ps)==D3D_OK && dev->SetPixelShader(ps.Get())==D3D_OK);
    struct Vertex {float xyz[3];DWORD normal,tangent,color;float uv[4];DWORD axis;short morph[4];DWORD slot;};
    static_assert(sizeof(Vertex)==56);
    Vertex points[48]={};
    float c[223][4]={};
    for(int i=0;i<3;i++)c[193+i][i]=c[196+i][i]=1;
    c[192][2]=1.f/43;c[192][3]=.25f;
    c[199][0]=2.f/256;c[199][3]=-1;
    c[200][1]=-2.f/64;c[200][2]=-8.f/64;c[200][3]=1;
    c[201][3]=.5f;c[202][3]=1;
    memcpy(c+219,c+199,64);
    unsigned index=0;
    for(auto program:anim::programs){
        DWORD data[4096],bytes=0,expected[anim::capacity],actual[anim::capacity];
        assert(fread(&bytes,4,1,f)==1 && bytes>8 && bytes<=sizeof(data) && !(bytes%4));
        assert(fread(data,1,bytes,f)==bytes && anim::rewrite(data,expected));
        ComPtr<IDirect3DVertexShader9> vs;
        assert(dev->CreateVertexShader(data,&vs)==D3D_OK);
        UINT size=sizeof(actual);
        assert(vs->GetFunction(actual,&size)==D3D_OK && size==4*(program.words+17));
        assert(!memcmp(expected,actual,size));
        data[bytes/4-2]^=1;
        assert(!anim::rewrite(data,expected));
        D3DVERTEXELEMENT9 elements[]={{0,0,2,0,0,0},{0,12,5,0,3,0},{0,16,5,0,6,0},
            {0,20,4,0,10,0},{0,24,3,0,5,0},{0,40,5,0,5,1},{0,44,7,0,5,2},
            {0,52,5,0,2,0},D3DDECL_END()};
        if(index==0 || (index>=2 && index<=4)){
            elements[5].Usage=D3DDECLUSAGE_BINORMAL;elements[5].UsageIndex=0;
            elements[6].Usage=D3DDECLUSAGE_BLENDWEIGHT;elements[6].UsageIndex=0;
        }
        ++index;
        ComPtr<IDirect3DVertexDeclaration9> decl;
        assert(dev->CreateVertexDeclaration(elements,&decl)==D3D_OK);
        assert(dev->SetVertexDeclaration(decl.Get())==D3D_OK && dev->SetVertexShader(vs.Get())==D3D_OK);
        for(unsigned frame=0;frame<8;++frame){
            unsigned row[48];
            for(unsigned i=0;i<48;++i){
                const unsigned slot=(23*i+5*frame)%48,channel=(i+frame)%4;
                auto& v=points[i];
                v.xyz[1]=8;v.xyz[2]=12;v.normal=0xfe7f7f;v.tangent=0x7f7ffe;
                v.axis=0x7f7f7f|(channel<<24);v.morph[2]=-512;v.slot=slot;
                c[48+slot*3][0]=float(4+i*5);c[48+slot*3][3]=1;c[49+slot*3][3]=1;
                auto timeline=c[50+slot*3];
                const DWORD unused=frame<4?0x3f000000u:(frame&1)?0x7fc00000u:0x7f800000u;
                for(int k=0;k<4;++k)memcpy(timeline+k,&unused,4);
                unsigned step=(slot+frame)%9;
                timeline[channel]=float(step)/8;
                row[i]=8+4*(12-step);
            }
            assert(dev->Clear(0,nullptr,D3DCLEAR_TARGET,0,1,0)==D3D_OK);
            assert(dev->BeginScene()==D3D_OK);
            assert(dev->SetVertexShaderConstantF(0,c[0],223)==D3D_OK);
            assert(dev->DrawPrimitiveUP(D3DPT_POINTLIST,48,points,sizeof(Vertex))==D3D_OK);
            assert(dev->EndScene()==D3D_OK && dev->GetRenderTargetData(rt.Get(),copy.Get())==D3D_OK);
            D3DLOCKED_RECT lock{};
            assert(copy->LockRect(&lock,nullptr,D3DLOCK_READONLY)==D3D_OK);
            for(unsigned i=0;i<48;++i){
                auto pixels=reinterpret_cast<DWORD*>(static_cast<BYTE*>(lock.pBits)+row[i]*lock.Pitch);
                assert(pixels[4+i*5]==0xffffffff);
            }
            assert(copy->UnlockRect()==D3D_OK);
        }
    }
    assert(fgetc(f)==EOF);
    fclose(f);
    assert(dev->SetRenderTarget(0,original.Get())==D3D_OK && state->Apply()==D3D_OK);
    puts("PASS 8 animated building shaders, 48 recycled slots, independent finite/NaN/Inf channels, tamper rejection");
}
