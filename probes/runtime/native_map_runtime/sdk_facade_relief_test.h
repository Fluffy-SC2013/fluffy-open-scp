#pragma once
// Same length-prefixed shader format as OPENSCP_MATERIAL_FIXTURE, including
// comments. Use all 28 unique relief programs from 0469A3F7:40212004 T2/T3.
static void checkFacadeRelief(IDirect3DDevice9* device,bool viaDevice=false){
    namespace relief=contour::facadeRelief;
    wchar_t path[MAX_PATH]{};
    if(!GetEnvironmentVariableW(L"OPENSCP_FACADE_FIXTURE",path,MAX_PATH))return;
    FILE* file=nullptr;
    assert(!_wfopen_s(&file,path,L"rb") && file);
    constexpr unsigned total=sizeof(relief::profiles)/sizeof(relief::profiles[0]);
    bool seen[total]{};
    DWORD data[8192],lit[2048],result[2048],packed[8193],bytes=0;
    unsigned count=0,lightCount=0;
    while(fread(&bytes,4,1,file)==1){
        assert(bytes>=8 && bytes<=sizeof(data) && bytes%4==0);
        assert(fread(data,1,bytes,file)==bytes);
        auto body=reinterpret_cast<const BYTE*>(data);
        const unsigned n=relief::match(body);
        assert(n && body+n*4==reinterpret_cast<const BYTE*>(data)+bytes);
        unsigned long long hash=14695981039346656037ULL;
        for(unsigned i=0;i<n*4;i++)hash=(hash^body[i])*1099511628211ULL;
        unsigned index=0;
        while(index<total && relief::profiles[index].hash!=hash)++index;
        assert(index<total && !seen[index]);
        seen[index]=true;
        ++count;
        const auto size=contour::tryMaterial(data,lit,false);
        if(viaDevice){
            // Verify both the initial creation and a possible warm lookup.
            // A different material pass may otherwise take priority.
            for(int i=0;i<2;++i){
                IDirect3DPixelShader9* shader=nullptr;
                assert(SUCCEEDED(device->CreatePixelShader(data,&shader)) && shader);
                UINT length=sizeof(result);
                assert(SUCCEEDED(shader->GetFunction(result,&length)));
                assert(length>=52 && result[0]==0xffff0300 && result[1]==0x05000051 &&
                       result[2]==0xa00f00d2 && result[8]==0xa00f00d3);
                shader->Release();
            }
            continue;
        }
        auto compile=[&](unsigned words){
            assert(words>n && words<=2048 && result[words-1]==0xffff);
            IDirect3DPixelShader9* shader=nullptr;
            assert(SUCCEEDED(device->CreatePixelShader(result,&shader)) && shader);
            shader->Release();
        };
        if(size){
            ++lightCount;
            compile(relief::build(data,lit,size,result));
            if(n==1107)checkBuildingPixels(device,data,result);
        }
        compile(relief::build(data,nullptr,0,result));
        for(unsigned offset=1;offset<=3;++offset){
            auto p=reinterpret_cast<BYTE*>(packed)+offset;
            memcpy(p,data,bytes);
            DWORD other[2048];
            const auto len=relief::build(reinterpret_cast<const DWORD*>(p),nullptr,0,other);
            assert(len && len<=2048 && !memcmp(result,other,len*4));
        }
        data[bytes/4-2]^=1;
        assert(!relief::build(data,lit,size,result));
    }
    fclose(file);
    if(viaDevice){
        assert(count==total);
        printf("PASS facade device: %u retail programs, repeated creation\n",count);
        return;
    }
    assert(count==total && lightCount==24);
    printf("PASS facade relief: %u retail, %u lit, 4 alignments, mismatch and room lighting\n",
           count,lightCount);
}
