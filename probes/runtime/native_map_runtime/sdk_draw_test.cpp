#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <cassert>
#include <initializer_list>
#include <cstdio>
#include <cstring>
#include "contour_device.h"

static bool city;
extern "C" bool sdkMaterialsEnabled(){return true;}
// Every retail instruction must survive in order, including alpha, light,
// interior, sampler declarations and all output writes. Only the full
// water profile can add texture reads (four depth taps, one HDR sample).
static void verifyInsertions(const DWORD* src,const DWORD* end,const DWORD* dst,unsigned refine){
    assert(*src++==0xffff0300 && *dst==0xffff0300);
    while((*src&65535)==65534)src+=1+((*src>>16)&32767);
    unsigned depth=0,hdr=0,reads=0,defs=0,loops=0,repeat=1;
    auto words=unsigned(end-src);
    for(unsigned j=1;j<2048;){
        DWORD token=dst[j];
        if(token==65535){
            assert(src+1==end && *src==65535);
            assert(repeat==1);
            assert(words==688?(defs==2 && loops==2 && depth==15+refine && hdr==1 && reads==4):(!reads && !defs && !loops));
            return;
        }
        unsigned n=1+((token>>24)&15);
        assert(j+n<2048);
        if(unsigned(end-src)>=n && !memcmp(src,dst+j,n*4))src+=n;
        else {
            unsigned op=token&65535;
            // PR 42 marches 14 steps, refines four times, then verifies depth.
            if(op==48){
                assert(words==688 && n==6 && defs<2);
                assert(dst[j+1]==0xf00f0001u+defs && dst[j+2]==(defs?refine:14u));
                ++defs;
            }else if(op==38){
                assert(n==2 && repeat==1 && loops<defs && dst[j+1]==0xf0e40001u+loops);
                repeat=loops?refine:14;
                ++loops;
            }else if(op==39){
                assert(n==1 && repeat>1);
                repeat=1;
            }else {
                assert(n>1 && op!=31);
                if(op==81)assert((dst[j+1]&2047)>=218 && (dst[j+1]&2047)<=223);
                else assert((dst[j+1]&0x70001800)==0);
            }
            if(op==66){
                ++reads;
                auto sampler=dst[j+3]&2047;
                if(sampler==15)depth+=repeat;
                if(sampler==12)hdr+=repeat;
            }
        }
        j+=n;
    }
    assert(false);
}
static void checkMaterials(IDirect3DDevice9* dev){
    wchar_t path[MAX_PATH]={};
    if(!GetEnvironmentVariableW(L"OPENSCP_MATERIAL_FIXTURE",path,MAX_PATH))return;
    FILE* file=nullptr;
    assert(!_wfopen_s(&file,path,L"rb") && file);
    DWORD data[65536],output[2048],bytes=0;
    unsigned count=0;
    while(fread(&bytes,4,1,file)==1){
        assert(bytes<=sizeof(data) && fread(data,1,bytes,file)==bytes);
        const DWORD* body=data+1;
        while((*body&65535)==65534)body+=1+((*body>>16)&32767);
        unsigned n=unsigned(data+bytes/4-body);
        assert(contour::sdk_material_candidate(n));
        DWORD baseline[2048]={};
        unsigned size=contour::sdk_material(body,n,baseline,2048);
        assert(size && size<=2048);
        for(bool compact:{false,true}){
            for(unsigned mb:{512u,512u,64u}){
                assert(contour::sdk_material_cached(body,n,output,compact,mb)==size);
                if(!compact || n!=688)assert(!memcmp(output,baseline,size*4));
            }
            assert(contour::tryMaterial(data,output,compact));
            verifyInsertions(data,data+bytes/4,output,compact?2:4);
            IDirect3DPixelShader9* ps=nullptr;
            assert(SUCCEEDED(dev->CreatePixelShader(output,&ps)) && ps);
            assert(SUCCEEDED(dev->SetPixelShader(ps)));
            assert(SUCCEEDED(dev->SetPixelShader(nullptr)));
            ps->Release();
            data[bytes/4-2]^=1;
            assert(!contour::tryMaterial(data,output,compact));
            data[bytes/4-2]^=1;
        }
        ++count;
    }
    fclose(file);
    assert(count==75);
    puts("PASS PR42 water SSR, facade, walls, shadows, light, clouds, air, bloom, film, 75 variants x 2 profiles, cold/warm/low memory and mismatch");
}
extern "C" bool authoredMapActive(){return false;}
extern "C" bool sdkCityActive(){return city;}
extern "C" void mapDiagnostic(const char*){}
static unsigned calls;
static DWORD submitted;
static HRESULT send(DWORD x){
    ++calls;submitted=x;
    return D3D_OK;
}
int main(){
    namespace g=contour::draw;
    auto factory=Direct3DCreate9(D3D_SDK_VERSION);
    assert(factory);
    D3DPRESENT_PARAMETERS pp{};
    pp.Windowed=TRUE;
    pp.BackBufferWidth=pp.BackBufferHeight=1;
    pp.SwapEffect=D3DSWAPEFFECT_DISCARD;
    pp.hDeviceWindow=GetDesktopWindow();
    IDirect3DDevice9* dev=nullptr;
    assert(SUCCEEDED(factory->CreateDevice(0,D3DDEVTYPE_HAL,pp.hDeviceWindow,
        D3DCREATE_HARDWARE_VERTEXPROCESSING|D3DCREATE_MULTITHREADED,&pp,&dev)));
    assert(!contour::sdk_material_candidate(1) && !contour::sdk_material_candidate(2048));
    checkMaterials(dev);
    g::install(dev);
    assert(SUCCEEDED(dev->BeginScene()) && !g::eligible(dev));
    assert(SUCCEEDED(dev->EndScene()));
    city=true;
    assert(!g::disabled && SUCCEEDED(dev->BeginScene()) && g::eligible(dev));
    for(unsigned i=0;i<800000;i++){
        DWORD value=i/8;
        g::scalar(dev,200,value,[&](){return send(value);});
        assert(submitted==value);
    }
    assert(calls==100000);
    for(unsigned i=0;i<8;i++){
        DWORD read=0;
        assert(SUCCEEDED(dev->SetTextureStageState(i,D3DTSS_CONSTANT,0xff123400+i)));
        assert(SUCCEEDED(dev->GetTextureStageState(i,D3DTSS_CONSTANT,&read)) && read==0xff123400+i);
    }
    for(auto kind:{D3DRS_FILLMODE,D3DRS_SHADEMODE,D3DRS_DITHERENABLE,D3DRS_LASTPIXEL,
                    D3DRS_CLIPPING,D3DRS_CLIPPLANEENABLE,D3DRS_MULTISAMPLEMASK,
                    D3DRS_MULTISAMPLEANTIALIAS,D3DRS_DIFFUSEMATERIALSOURCE,
                    D3DRS_SPECULARMATERIALSOURCE,D3DRS_AMBIENTMATERIALSOURCE,
                    D3DRS_EMISSIVEMATERIALSOURCE,D3DRS_LOCALVIEWER,D3DRS_ANTIALIASEDLINEENABLE}){
        DWORD oldValue=0,actual=0;
        assert(SUCCEEDED(dev->GetRenderState(kind,&oldValue)));
        for(auto v:{oldValue,oldValue}){
            assert(SUCCEEDED(dev->SetRenderState(kind,v)));
            assert(g::sdk_draw_scalar(&g::state,unsigned(kind),v,false));
            assert(SUCCEEDED(dev->GetRenderState(kind,&actual)) && actual==v);
        }
    }
    puts("PASS 14 additional state keys cached with D3D9 readback");
    for(auto kind:{D3DRS_FOGCOLOR,D3DRS_TEXTUREFACTOR,D3DRS_AMBIENT,D3DRS_STENCILMASK,D3DRS_STENCILWRITEMASK,D3DRS_COLORWRITEENABLE1,
                   D3DRS_BLENDFACTOR,D3DRS_DEPTHBIAS,D3DRS_SLOPESCALEDEPTHBIAS}){
        for(DWORD dataWord:{0u,1u,1u,0u}){
            DWORD back=0;
            assert(SUCCEEDED(dev->SetRenderState(kind,dataWord)));
            assert(SUCCEEDED(dev->GetRenderState(kind,&back)) && back==dataWord);
        }
    }
    assert(SUCCEEDED(dev->SetRenderState(D3DRS_ZWRITEENABLE,TRUE)));
    assert(SUCCEEDED(dev->SetSamplerState(0,D3DSAMP_ADDRESSU,D3DTADDRESS_CLAMP)));
    assert(SUCCEEDED(dev->SetTextureStageState(0,D3DTSS_COLOROP,D3DTOP_MODULATE)));
    float data[12]={1,2,3,4,5,6,7,8,9,10,11,12},out[12]={};
    for(unsigned i=0;i<2;++i){
        assert(SUCCEEDED(dev->SetPixelShaderConstantF(0,data,3)));
        assert(SUCCEEDED(dev->SetVertexShaderConstantF(0,data,3)));
        assert(SUCCEEDED(dev->SetVertexShaderConstantF(1,data,1)));
        assert(SUCCEEDED(dev->GetVertexShaderConstantF(0,out,3)));
        assert(!memcmp(out+4,data,16) && !memcmp(out+8,data+8,16));
        assert(SUCCEEDED(dev->GetPixelShaderConstantF(0,out,3)) && !memcmp(data,out,48));
    }
    float big[384]={},readback[384]={};
    for(unsigned k=0;k<96;k++){
        big[k*4]=float(k+1);
        assert(SUCCEEDED(dev->SetVertexShaderConstantF(0,big,96)));
        assert(SUCCEEDED(dev->GetVertexShaderConstantF(0,readback,96)));
        assert(!memcmp(readback,big,sizeof(big)));
    }
    for(unsigned k=0;k<32;k++){
        big[k*4+1]=float(100+k);
        big[(95-k)*4+2]=float(200+k);
        assert(SUCCEEDED(dev->SetVertexShaderConstantF(0,big,96)));
        assert(SUCCEEDED(dev->GetVertexShaderConstantF(0,readback,96)));
        assert(!memcmp(readback,big,sizeof(big)));
    }
    puts("PASS SDK15 sparse two-ended constant updates");
    int ints[16]={1,2,3,4,5,6,7,8},got[16]={};
    BOOL flags[4]={TRUE,FALSE,TRUE,FALSE};
    for(unsigned i=0;i<3;i++){
        assert(SUCCEEDED(dev->SetVertexShaderConstantI(0,ints,4)));
        assert(SUCCEEDED(dev->SetPixelShaderConstantI(0,ints+4,2)));
        assert(SUCCEEDED(dev->SetVertexShaderConstantB(0,flags,4)));
        assert(SUCCEEDED(dev->SetPixelShaderConstantB(0,flags+1,2)));
        assert(SUCCEEDED(dev->GetVertexShaderConstantI(0,got,4)) && !memcmp(got,ints,64));
        assert(SUCCEEDED(dev->GetPixelShaderConstantI(0,got,2)) && !memcmp(got,ints+4,32));
        assert(SUCCEEDED(dev->GetVertexShaderConstantB(0,got,4)) && !memcmp(got,flags,16));
        assert(SUCCEEDED(dev->GetPixelShaderConstantB(0,got,2)) && !memcmp(got,flags+1,8));
    }
    D3DMATRIX identity={},shift={},gotMatrix={};
    identity._11=identity._22=identity._33=identity._44=1.f;
    shift=identity;shift._41=42.f;
    for(auto kind:{D3DTS_WORLD,D3DTS_VIEW,D3DTS_PROJECTION,D3DTS_TEXTURE7}){
        assert(SUCCEEDED(dev->SetTransform(kind,&identity)));
        assert(SUCCEEDED(dev->SetTransform(kind,&identity)));
        assert(SUCCEEDED(dev->MultiplyTransform(kind,&shift)));
        assert(SUCCEEDED(dev->GetTransform(kind,&gotMatrix)) && gotMatrix._41==42.f);
        assert(SUCCEEDED(dev->SetTransform(kind,&identity)));
        assert(SUCCEEDED(dev->GetTransform(kind,&gotMatrix)) && gotMatrix._41==0.f);
    }
    D3DMATERIAL9 mat={},gotMaterial={};mat.Diffuse.r=0.5f;mat.Power=4.f;
    assert(SUCCEEDED(dev->SetMaterial(&mat)) && SUCCEEDED(dev->SetMaterial(&mat)));
    assert(SUCCEEDED(dev->GetMaterial(&gotMaterial)) && !memcmp(&mat,&gotMaterial,sizeof(mat)));
    puts("PASS SDK18 fixed transforms, relative multiply and material");
    D3DVIEWPORT9 vp={0,0,1,1,0.f,1.f},actualVp={};
    RECT rect={0,0,1,1},actualRect={};
    IDirect3DSurface9 *original=nullptr,*other=nullptr;
    assert(SUCCEEDED(dev->GetRenderTarget(0,&original)));
    assert(SUCCEEDED(dev->CreateRenderTarget(4,4,D3DFMT_A8R8G8B8,D3DMULTISAMPLE_NONE,0,FALSE,&other,nullptr)));
    for(unsigned round=0;round<2;round++){
        for(unsigned k=0;k<2;k++){
            assert(SUCCEEDED(dev->SetViewport(&vp)));
            assert(SUCCEEDED(dev->SetScissorRect(&rect)));
        }
        assert(SUCCEEDED(dev->GetViewport(&actualVp)) && !memcmp(&vp,&actualVp,sizeof(vp)));
        assert(SUCCEEDED(dev->GetScissorRect(&actualRect)) && EqualRect(&rect,&actualRect));
        if(!round){
            assert(SUCCEEDED(dev->SetRenderTarget(0,other)));
            assert(SUCCEEDED(dev->GetViewport(&actualVp)) && actualVp.Width==4);
        }
    }
    assert(SUCCEEDED(dev->SetRenderTarget(0,original)));
    other->Release();original->Release();
    puts("PASS SDK19 viewport, scissor, render target reset");
    IDirect3DStateBlock9* block=nullptr;
    assert(SUCCEEDED(dev->CreateStateBlock(D3DSBT_ALL,&block)));
    assert(SUCCEEDED(dev->SetRenderState(D3DRS_ZWRITEENABLE,FALSE)));
    assert(SUCCEEDED(dev->SetVertexShaderConstantI(0,ints+4,1)));
    assert(SUCCEEDED(block->Apply()));
    assert(SUCCEEDED(dev->SetVertexShaderConstantI(0,ints+4,1)));
    assert(SUCCEEDED(dev->GetVertexShaderConstantI(0,got,1)) && !memcmp(got,ints+4,16));
    DWORD value;
    assert(SUCCEEDED(dev->GetRenderState(D3DRS_ZWRITEENABLE,&value)) && value==TRUE);
    assert(SUCCEEDED(dev->SetRenderState(D3DRS_ZWRITEENABLE,FALSE)));
    assert(SUCCEEDED(dev->GetRenderState(D3DRS_ZWRITEENABLE,&value)) && value==FALSE);
    block->Release();
    assert(SUCCEEDED(dev->EndScene()) && SUCCEEDED(dev->BeginScene()));
    assert(SUCCEEDED(dev->SetRenderState(D3DRS_ZWRITEENABLE,TRUE)));
    assert(SUCCEEDED(dev->BeginStateBlock()));
    assert(SUCCEEDED(dev->SetRenderState(D3DRS_ZWRITEENABLE,TRUE)));
    assert(SUCCEEDED(dev->EndStateBlock(&block)));
    assert(!g::recording && g::eligible(dev));
    assert(SUCCEEDED(dev->SetRenderState(D3DRS_ZWRITEENABLE,FALSE)));
    assert(SUCCEEDED(block->Apply()));
    assert(SUCCEEDED(dev->GetRenderState(D3DRS_ZWRITEENABLE,&value)) && value==TRUE);
    block->Release();
    assert(SUCCEEDED(dev->EndScene()));
    for(int cycle=0;cycle<3;cycle++){
        assert(SUCCEEDED(dev->Reset(&pp)));
        assert(SUCCEEDED(dev->BeginScene()) && g::eligible(dev));
        assert(SUCCEEDED(dev->BeginStateBlock()));
        assert(SUCCEEDED(dev->SetRenderState(D3DRS_FOGCOLOR,42)));
        assert(SUCCEEDED(dev->EndStateBlock(&block)) && g::eligible(dev));
        assert(SUCCEEDED(dev->SetRenderState(D3DRS_FOGCOLOR,1)));
        assert(SUCCEEDED(block->Apply()) && g::eligible(dev));
        assert(SUCCEEDED(dev->GetRenderState(D3DRS_FOGCOLOR,&value)) && value==42);
        block->Release();
        assert(SUCCEEDED(dev->EndScene()));
    }
    assert(SUCCEEDED(dev->Reset(&pp)));
    assert(SUCCEEDED(dev->BeginScene()) && g::eligible(dev));
    assert(SUCCEEDED(dev->SetRenderState(D3DRS_FOGCOLOR,1)));
    assert(SUCCEEDED(dev->GetRenderState(D3DRS_FOGCOLOR,&value)) && value==1);
    assert(SUCCEEDED(dev->EndScene()));
    puts("PASS SDK28 device reset, fog, lighting and stage constants");
    dev->Release();factory->Release();
    puts("PASS D3D9 device: scalar synthetic 800000 -> 100000, constants, captured and recorded blocks");
}
