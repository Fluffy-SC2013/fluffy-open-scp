#pragma once
#ifdef OPENSCP_SCENE74
#include "sdk_tree_relief_test.h"
#endif
// Standalone device, length-prefixed original programs from all four tiers.
static void checkPhoto(IDirect3DDevice9* dev){
#ifdef OPENSCP_SCENE74
    checkTreeRelief(dev);
#endif
    wchar_t path[MAX_PATH]={};
    if(!GetEnvironmentVariableW(L"OPENSCP_PHOTO_FIXTURE",path,MAX_PATH))return;
    FILE* f=nullptr;
    assert(!_wfopen_s(&f,path,L"rb") && f);
    DWORD data[65536],output[2048],bytes=0;
    unsigned pixel=0,tree=0,untouched=0;
    while(fread(&bytes,4,1,f)==1){
        assert(bytes>=12 && bytes<=sizeof(data) && !(bytes%4) && fread(data,1,bytes,f)==bytes);
        const DWORD* body=data+1;
        while((*body&65535)==65534)body+=1+((*body>>16)&32767);
        if(*data==0xffff0300){
            for(bool compact:{false,true}){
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
            ++pixel;
        }else{
            DWORD copy[441];
            assert(*data==0xfffe0300);
            if(!contour::draw::treeProgram(data,copy)){++untouched;continue;}
            unsigned n=unsigned(data+bytes/4-body),changes=0;
            for(unsigned i=0;i<n;++i)if(body[i]!=copy[i+1]){
                assert(body[i]==0xb727c5acu && copy[i+1]==0);
                // Perspective scene with a facade at 1 km and two tree
                // cards. Verify the real old and new constants on both
                // sides of the facade, using a 1 m near and 8 km far plane.
                float bias=0,corrected=0;
                memcpy(&bias,body+i,4);
                memcpy(&corrected,copy+i+1,4);
                auto z=[](float meters){return (1.f-1.f/meters)*(8000.f/7999.f);};
                assert(z(1100)+12*bias<z(1000));
                assert(z(1100)+12*corrected>z(1000));
                assert(z(900)+12*corrected<z(1000));
                ++changes;
            }
            assert(changes==1);
            IDirect3DVertexShader9* vs=nullptr;
            assert(SUCCEEDED(dev->CreateVertexShader(data,&vs)) && vs);
            UINT length=sizeof(output);
            assert(SUCCEEDED(vs->GetFunction(output,&length)));
            assert(length==(n+1)*4 && !memcmp(output,copy,length));
            assert(SUCCEEDED(dev->SetVertexShader(vs)));
            assert(SUCCEEDED(dev->SetVertexShader(nullptr)));
            vs->Release();
            data[bytes/4-2]^=1;
            assert(!contour::draw::treeProgram(data,copy));
            ++tree;
        }
    }
    fclose(f);
    assert(pixel==8 && tree==11 && untouched==4);
    puts("PASS 4 sky and 4 plume shaders, 11 corrected tree vertices and 4 unrelated programs");
}
