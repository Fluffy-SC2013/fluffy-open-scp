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
#ifdef OPENSCP_FACADE_COMPARE
    unsigned compared=0;
#endif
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
#ifdef OPENSCP_OCEAN_PHASE
            // Exercise actual device creation with each explicit tier, then
            // return to legacy. A missing/disabled tier must bypass relief.
            for(unsigned tier:{0u,1u,2u,3u}){
                selectedTier=tier;
                selectedMaterials=tier?8:0;
                IDirect3DPixelShader9* shader=nullptr;
                assert(SUCCEEDED(device->CreatePixelShader(data,&shader)) && shader);
                UINT length=sizeof(packed);
                assert(SUCCEEDED(shader->GetFunction(packed,&length)));
                shader->Release();
                const bool traced=packed[1]==0x05000051 && packed[2]==0xa00f00d2;
                assert(traced==(tier>=2));
                if(traced){
                    assert(packed[5]==(tier==2?0x3caaaaabu:0x3c2aaaabu));
                    assert(packed[11]==(tier==2?0x43000000u:0x43800000u));
                }
                if(size && tier){
                    DWORD stage[2048];
                    auto used=contour::facadeLighting(data,stage,tier);
                    assert(used && (used!=size || memcmp(stage,lit,used*4)));
                    if(tier>=2)used=relief::build(data,stage,used,result,tier==2);
                    assert(used && length==used*4 && !memcmp(packed,tier>=2?result:stage,length));
                }
            }
            selectedMaterials=0;
#ifdef OPENSCP_FACADE_COMPARE
            if(n>=1107){
                selectedTier=3;
                DWORD stage[2048];
                const auto used=contour::facadeLighting(data,stage,3,true);
                assert(used);
                const auto reference=relief::build(data,stage,used,result);
                assert(reference);
                // These programs can have identical lengths. Validate both
                // byte streams, including the restored binding after trim.
                const auto active=contour::facadeLighting(data,stage,3);
                assert(active && active<=1800);
                const auto expected=relief::build(data,stage,active,lit);
                assert(expected && (expected!=reference || memcmp(lit,result,expected*4)));
                // Check all instructions from the loop-count declarations
                // through the final outside-tile test. Skip lighting defs.
                assert(active+180==expected && used+180==reference);
                assert(!memcmp(lit,result,19*4));
                auto march=[](const DWORD* code,unsigned len,unsigned& start){
                    start=0;
                    for(unsigned i=1;i+2<len;i+=1+((code[i]>>24)&15)){
                        if(code[i]==0x05000030 && code[i+1]==0xf00f0000)start=i;
                        if(code[i]==0x02000001 && code[i+1]==0x80180011 && start)return i-start;
                    }
                    return 0u;
                };
                unsigned first=0,other=0;
                const auto words=march(lit,expected,first);
                assert(words>300 && march(result,reference,other)==words);
                assert(!memcmp(lit+first,result+other,words*4));
                IDirect3DPixelShader9* current=nullptr;
                assert(SUCCEEDED(device->CreatePixelShader(data,&current)) && current);
                for(int pass=0;pass<5;++pass){
                    if(pass==3)contour::trimCompiled(device,0);
                    contour::facadeCompare::held=(pass&1)!=0;
                    assert(SUCCEEDED(device->SetPixelShader(current)));
                    IDirect3DPixelShader9* bound=nullptr;
                    assert(SUCCEEDED(device->GetPixelShader(&bound)) && bound);
                    UINT length=sizeof(packed);
                    assert(SUCCEEDED(bound->GetFunction(packed,&length)));
                    if(pass&1){
                        assert(bound!=current && length==reference*4 && !memcmp(packed,result,length));
                    }else{
                        assert(bound==current && length==expected*4 && !memcmp(packed,lit,length));
                    }
                    bound->Release();
                }
                assert(SUCCEEDED(device->SetPixelShader(nullptr)));
                current->Release();
                ++compared;
            }
#endif
            selectedTier=4;
#endif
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
#ifdef OPENSCP_OCEAN_PHASE
            for(unsigned tier:{1u,2u,3u}){
                DWORD stage[2048];
                const auto used=contour::facadeLighting(data,stage,tier);
                assert(used);
                if(tier==1)memcpy(result,stage,used*4);
                compile(tier==1?used:relief::build(data,stage,used,result,tier==2));
                if(n==1107)checkBuildingPixels(device,data,result,tier==3);
            }
#endif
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
#ifdef OPENSCP_OCEAN_PHASE
        assert(!contour::facadeLighting(data,result,3));
#endif
        assert(!relief::build(data,lit,size,result));
    }
    fclose(file);
    if(viaDevice){
#ifdef OPENSCP_FACADE_COMPARE
        assert(compared==16);
        for(const auto& slot:contour::facadeCompare::entries)assert(!slot.key && !slot.compiled);
        puts("PASS 16 reflective facades: 109 -> 108 -> 109, trim, rebind and release");
#endif
        assert(count==total);
        printf("PASS facade device: %u retail programs, repeated creation\n",count);
        return;
    }
    assert(count==total && lightCount==24);
    printf("PASS facade relief: %u retail, %u lit, 4 alignments, mismatch and room lighting\n",
           count,lightCount);
}
