#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <cassert>
#include <thread>
#include <initializer_list>
#include <cstdio>
#include <cstring>
#include <algorithm>
#ifdef OPENSCP_SCENE111
// Only the standalone renderer supplies keyboard state. Exercise the real
// chord and foreground checks without sending shortcuts to other programs.
namespace testInput {
static bool down[256],foreground=true;
static SHORT keyState(int key){return down[key]?SHORT(-32768):0;}
static DWORD windowThread(HWND,DWORD* pid){
    *pid=foreground?GetCurrentProcessId():0;
    return GetCurrentThreadId();
}
}
#define GetAsyncKeyState testInput::keyState
#define GetWindowThreadProcessId testInput::windowThread
#endif
#include "contour_device.h"
#ifdef OPENSCP_SCENE111
#undef GetWindowThreadProcessId
#undef GetAsyncKeyState
#endif
#include "sdk_vertex_pool.h"

static void checkImpostorUpload(IDirect3DDevice9* dev){
    // Reproduce the original two-triangle order and the counts passed to
    // SP::Draw. Every mapping has its own lifetime. No lock crosses a draw.
    constexpr unsigned total=12279;
    for(unsigned capacity:{2046u,4092u}){
        IDirect3DIndexBuffer9* indices=nullptr;
        assert(SUCCEEDED(dev->CreateIndexBuffer(capacity*12,D3DUSAGE_WRITEONLY,
            D3DFMT_INDEX16,D3DPOOL_DEFAULT,&indices,nullptr)));
        void* dst=nullptr;
        assert(SUCCEEDED(indices->Lock(0,0,&dst,0)));
        auto out=static_cast<unsigned short*>(dst);
        for(unsigned v=0;v<4*capacity;v+=4)
            for(unsigned k:{0u,1u,2u,0u,2u,3u})*out++=static_cast<unsigned short>(v+k);
        assert(out==static_cast<unsigned short*>(dst)+6*capacity);
        assert(SUCCEEDED(indices->Unlock()));
        unsigned locks=0,bytes=0;
        for(unsigned i=0;i<total;i+=capacity){
            IDirect3DVertexBuffer9* vb=nullptr;
            unsigned n=(total-i<capacity?total-i:capacity)*144;
            assert(SUCCEEDED(dev->CreateVertexBuffer(n,D3DUSAGE_WRITEONLY,0,D3DPOOL_DEFAULT,&vb,nullptr)));
            assert(SUCCEEDED(vb->Lock(0,n,&dst,0)));
            memset(dst,0,n);
            assert(SUCCEEDED(vb->Unlock()));
            vb->Release();bytes+=n;++locks;
        }
        indices->Release();
        assert(bytes==total*144 && locks==(capacity==2046?7u:4u));
        printf("PASS D3D9 impostor %u quads per lock, %u locks, %u bytes\n",capacity,locks,bytes);
    }
}
static void checkDynamicUpload(IDirect3DDevice9* dev){
    checkImpostorUpload(dev);
    // Reproduce the two EA ring lock modes using real DEFAULT buffers.
    IDirect3DVertexBuffer9 *largerBuffer=nullptr,*smallerBuffer=nullptr;
    constexpr DWORD usage=D3DUSAGE_DYNAMIC|D3DUSAGE_WRITEONLY;
    assert(SUCCEEDED(dev->CreateVertexBuffer(8192,usage,0,D3DPOOL_DEFAULT,&largerBuffer,nullptr)));
    assert(SUCCEEDED(dev->CreateVertexBuffer(4096,usage,0,D3DPOOL_DEFAULT,&smallerBuffer,nullptr)));
    vertexPool::Entry low{smallerBuffer,4096,0,nullptr,nullptr};
    vertexPool::Entry high{largerBuffer,8192,0,nullptr,&low};
    unsigned bytes=0,locks=0;
    for(unsigned i=0;i<32;i++){
        low.busy=i&1;
        const unsigned n=vertexPool::request(&high,3600);
        assert(n==(low.busy?8192u:4096u));
        auto vb=n==8192?largerBuffer:smallerBuffer;
        for(unsigned offset:{0u,2160u}){
            unsigned length=offset?1440:2160;
            void* dst=nullptr;
            assert(SUCCEEDED(vb->Lock(offset,length,&dst,offset?D3DLOCK_NOOVERWRITE:D3DLOCK_DISCARD)));
            memset(dst,int(i),length);
            assert(SUCCEEDED(vb->Unlock()));
            bytes+=length;++locks;
        }
    }
    assert(bytes==115200 && locks==64);
    smallerBuffer->Release();largerBuffer->Release();
    puts("PASS D3D9 dynamic ring 32 selections, 64 locks, 115200 bytes");
}

static bool city;
static unsigned selectedMaterials,selectedSwell,selectedTier=4;
extern "C" unsigned sdkFacadeTier(){return selectedMaterials && !(selectedMaterials&8)?0:selectedTier;}
extern "C" bool sdkMaterialsEnabled(){return !selectedMaterials;}
extern "C" unsigned sdkSelectedMaterials(){return selectedMaterials;}
extern "C" unsigned sdkSwellPercent(){return selectedSwell;}
// Only the two known WaterNormalMap programs replace their five fixed
// sampling instructions. All other retail instructions, including alpha, light,
// interior, sampler declarations and output writes must survive in order. The full
// water profile can add SSR reads. Only grass additionally samples the blade colors at s3.
// The optional shadow profile adds
// exactly eight projected comparisons on the existing shadow sampler.
static void verifyInsertions(const DWORD* src,const DWORD* end,const DWORD* dst,unsigned refine,
                             bool ground=false){
    assert(*src++==0xffff0300 && *dst==0xffff0300);
    while((*src&65535)==65534)src+=1+((*src>>16)&32767);
    unsigned depth=0,hdr=0,reads=0,defs=0,loops=0,repeat=1;
    auto words=unsigned(end-src);
#ifdef OPENSCP_SKYLINE_PHOTO
    const bool blades=ground && (words==583 || words==609);
#else
    const bool blades=false;
#endif
    unsigned atlasDeclarations=0,atlasReads=0;
#ifdef OPENSCP_SKYLINE_PHOTO
    unsigned waterConstants=0,waterSamples=0;
    const DWORD* fixedUV=nullptr;
    if(words==353 && src[60]==0x03000005 && src[62]==0xa0500000)fixedUV=src+60;
    if(words==190 && src[137]==0x03000005 && src[139]==0xa0500002)fixedUV=src+137;
    if(fixedUV){
        assert(fixedUV[3]==0x90440000 && fixedUV[4]==0x03000042 && fixedUV[7]==0xa0e40801);
        assert(fixedUV[8]==0x03000042 && fixedUV[11]==0xa0e40801);
        assert(fixedUV[12]==0x04000004 && fixedUV[17]==0x04000004 && fixedUV[22]==0x04000004);
    }
#endif
    for(unsigned j=1;j<2048;){
#ifdef OPENSCP_SKYLINE_PHOTO
        if(src==fixedUV)src+=22;
#endif
        DWORD token=dst[j];
        if(token==65535){
            assert(src+1==end && *src==65535);
            assert(repeat==1);
#ifdef OPENSCP_SKYLINE_PHOTO
            if(words==688)assert(waterConstants==8);
            if(fixedUV)assert(waterSamples==8);
#endif
            if(ground){
                assert(atlasDeclarations==unsigned(blades) && atlasReads==unsigned(blades));
                assert(reads==1+atlasReads && !defs && !loops && !depth && !hdr);
                return;
            }
#ifdef OPENSCP_SKYLINE_SHADOWS
            if(words==121){
#ifdef OPENSCP_SKYLINE_CONTACT
                assert(reads==16 && depth==8 && !defs && !loops && !hdr);
#else
                assert(reads==8 && !defs && !loops && !depth && !hdr);
#endif
                return;
            }
#endif
            assert(words==688?(defs==2 && loops==2 && depth==15+refine && hdr==1 && reads==4):(!reads && !defs && !loops));
            return;
        }
        unsigned n=1+((token>>24)&15);
        assert(j+n<2048);
        if(unsigned(end-src)>=n && !memcmp(src,dst+j,n*4))src+=n;
        else {
            unsigned op=token&65535;
            // PR 42 marches 14 steps, refines four times, then verifies depth.
            if(op==31){
                assert(blades && token==0x0200001f && n==3 && dst[j+1]==0x90000000 &&
                       dst[j+2]==0xa00f0803 && !atlasDeclarations);
                ++atlasDeclarations;
            }else if(op==48){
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
                if(op==81){
#ifdef OPENSCP_SKYLINE_PHOTO
                    if(words==688){
                        assert(n==6 && waterConstants<8 && dst[j+1]==0xa00f0000u+216+waterConstants);
                        ++waterConstants;
                    }else
#endif
#ifdef OPENSCP_SKYLINE_FOCUS
                    if(words==84 || words==257)assert((dst[j+1]&2047)>=217 && (dst[j+1]&2047)<=219);
                    else
#endif
                    assert((dst[j+1]&2047)>=218 && (dst[j+1]&2047)<=223);
                }
                else assert((dst[j+1]&0x70001800)==0);
            }
#ifdef OPENSCP_SKYLINE_PHOTO
            if(op==93){
                assert(fixedUV && src==fixedUV+22 && token==0x0500005d && n==6);
                assert(dst[j+3]==0xa0e40801 && dst[j+4]==0x80e40015 && dst[j+5]==0x80ee0015);
                ++waterSamples;
            }
#endif
            if(op==66){
                ++reads;
                auto sampler=dst[j+3]&2047;
                if(ground){
                    assert(token==0x03000042 && n==4);
                    if(sampler==3){
                        assert(blades && atlasDeclarations && dst[j+2]==0x80e40001);
                        ++atlasReads;
                    }else assert(sampler==5);
                }
#ifdef OPENSCP_SKYLINE_SHADOWS
                if(words==121){
#ifdef OPENSCP_SKYLINE_CONTACT
                    if(sampler==15)assert(token==0x03000042 && n==4);
                    else
#endif
                    assert(token==0x03010042 && n==4 && sampler==13);
                }
#endif
                if(sampler==15)depth+=repeat;
                if(sampler==12)hdr+=repeat;
            }
        }
        j+=n;
    }
    assert(false);
}
#ifdef OPENSCP_SKYLINE_VULKAN
#include "sdk_terrain_tiles_test.h"
#endif
#ifdef OPENSCP_SKYLINE_PHOTO
#include "sdk_photo_test.h"
#include "sdk_grass_test.h"
#include "sdk_building_test.h"
#endif
#ifdef OPENSCP_SCENE74
#include "sdk_facade_relief_test.h"
#endif
static void checkMaterials(IDirect3DDevice9* dev,bool nature=false){
    wchar_t path[MAX_PATH]={};
    if(!GetEnvironmentVariableW(nature?L"OPENSCP_NATURE_FIXTURE":L"OPENSCP_MATERIAL_FIXTURE",path,MAX_PATH))return;
    FILE* file=nullptr;
    assert(!_wfopen_s(&file,path,L"rb") && file);
    DWORD data[65536],output[2048],bytes=0;
    unsigned count=0;
#ifdef OPENSCP_SKYLINE_VULKAN
    unsigned testedTiles=0;
#ifdef OPENSCP_SCENE74
    unsigned stable=0;
#endif
#endif
    while(fread(&bytes,4,1,file)==1){
        assert(bytes<=sizeof(data) && fread(data,1,bytes,file)==bytes);
        const DWORD* body=data+1;
        while((*body&65535)==65534)body+=1+((*body>>16)&32767);
        unsigned n=unsigned(data+bytes/4-body);
        assert(contour::sdk_material_candidate(n));
        DWORD baseline[2048]={};
        unsigned size=contour::sdk_material(body,n,baseline,2048);
        assert(size && size<=2048);
#ifdef OPENSCP_SKYLINE_PHOTO
        if(!nature && n==1107)checkBuildingPixels(dev,data,baseline);
#if defined(OPENSCP_SCENE111) && defined(OPENSCP_OCEAN_PHASE)
        if(!nature && n==121){
            const auto tier=selectedTier;
            selectedTier=3;
            alignas(4) BYTE packed[4*122+1];
            memcpy(packed+1,data,4);
            memcpy(packed+5,body,4*n);
            contour::Alternatives alt{};
            assert(contour::tryMaterial(reinterpret_cast<const DWORD*>(packed+1),output,false,512,&alt)==size);
            assert(!memcmp(output,baseline,size*4));
            selectedTier=tier;
        }
#endif
        if(nature && (n==583 || n==609)){
            assert(size<n+128);
            checkGrassPixels(dev,data,baseline,n);
        }
#endif
#ifdef OPENSCP_SKYLINE_VULKAN
        if(nature && n==974){
            checkTerrainTiles(dev,body,baseline,size);
            ++testedTiles;
        }
#endif
#ifdef OPENSCP_SCENE74
        DWORD corrected[2048]{};
        if(auto words=contour::atlas::gradient(baseline,size,corrected)){
            assert(!nature && words<=2048 && words>size && corrected[words-1]==0xffff);
            IDirect3DPixelShader9* compiled=nullptr;
            const HRESULT hr=dev->CreatePixelShader(corrected,&compiled);
            if(FAILED(hr))fprintf(stderr,"gradient failure %u, %lx\n",n,hr);
            assert(hr==S_OK && compiled);
            compiled->Release();
            ++stable;
        }
#endif
        for(bool compact:{false,true}){
            for(unsigned mb:{512u,512u,64u}){
                assert(contour::sdk_material_cached(body,n,output,compact,mb)==size);
                if(!compact || n!=688)assert(!memcmp(output,baseline,size*4));
            }
            assert(contour::tryMaterial(data,output,compact));
            // Nature fixture: eight crowns, then seven ground programs.
            verifyInsertions(data,data+bytes/4,output,compact?2:4,nature && count>=8);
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
    if(nature){
#ifdef OPENSCP_SKYLINE_VULKAN
        assert(testedTiles==1);
#endif
        assert(count==15);
        puts("PASS 8 foliage and 7 terrain variants, both profiles, original outputs and sampler budgets");
        return;
    }
    assert(count==75);
#ifdef OPENSCP_SCENE74
    assert(stable==16);
    puts("PASS 16 retail wrapped building programs compiled with explicit gradients");
#endif
    puts("PASS PR42 water SSR, facade, walls, shadows, light, clouds, air, bloom, film, 75 variants x 2 profiles, cold/warm/low memory and mismatch");
}
static void checkResidency(IDirect3DDevice9* dev){
    namespace cache=contour::resident;
    wchar_t path[MAX_PATH]={};
    if(!GetEnvironmentVariableW(L"OPENSCP_MATERIAL_FIXTURE",path,MAX_PATH))return;
    FILE* file=nullptr;
    assert(!_wfopen_s(&file,path,L"rb") && file);
    assert(SUCCEEDED(dev->BeginScene()));
    DWORD data[65536],body[2048],bytes=0;
    unsigned entries=0,evictions=0;
    while(fread(&bytes,4,1,file)==1){
        assert(bytes<=sizeof(data) && fread(data,1,bytes,file)==bytes);
        // Use the same source key as createShader. In a comparison
        // build the presence of alternatives selects different programs
        // (including the stock road/fog body paired with a weather pass).
#ifdef OPENSCP_SKYLINE_COMPARE
        contour::Alternatives alt{};
        auto count=contour::tryMaterial(data,body,contour::compactWater(),contour::availableMB(),&alt);
#else
        auto count=contour::tryMaterial(data,body);
#endif
#ifdef OPENSCP_SCENE74
        count=contour::treeRelief::protect(data,body,count);
#endif
        assert(count && count<=2048);
        auto existing=cache::lookup(dev,body,count,512);
        if(existing)existing->Release();
        else if(cache::store && cache::store->live==16)++evictions;
        IDirect3DPixelShader9 *a=nullptr,*b=nullptr;
        assert(dev->CreatePixelShader(data,&a)==D3D_OK && a);
        assert(dev->CreatePixelShader(data,&b)==D3D_OK && a==b);
        a->Release();b->Release();
        auto hit=cache::lookup(dev,body,count,512);
        assert(hit && hit==a);hit->Release();
        body[count-2]^=1;
        assert(!cache::lookup(dev,body,count,512));body[count-2]^=1;
        assert(cache::store && cache::store->live<=16);
        ++entries;
    }
    fclose(file);
    assert(entries==75 && cache::store && cache::store->live==16);
    assert(evictions>0 && evictions<=59);
    printf("PASS paired shader creations: peak %u evictions %u\n",cache::store->live,evictions);
    cache::trim(cache::budget(192));assert(cache::store->live==4);
    cache::trim(cache::budget(64));assert(!cache::store);
    IDirect3DPixelShader9* last=nullptr;
    assert(dev->CreatePixelShader(data,&last)==D3D_OK && cache::store);
    sceneDevice::lost();
    assert(!cache::lookup(dev,body,1,512) && !cache::store);
    sceneDevice::restored();last->Release();
    assert(dev->CreatePixelShader(data,&last)==D3D_OK && cache::store);
    assert(SUCCEEDED(dev->EndScene()) && !cache::store);
    assert(SUCCEEDED(dev->SetPixelShader(last)));
    assert(SUCCEEDED(dev->SetPixelShader(nullptr)));
    last->Release();
    puts("PASS nonterrain shader residency 75 paired creations, exact revision, cap 16/4/0, lost and scene release");
}
static bool authored;
extern "C" bool authoredMapActive(){return authored;}
#ifdef OPENSCP_SKYLINE_COMPARE
#ifdef OPENSCP_SKYLINE_FOCUS
static void checkPreboundFocus(IDirect3DDevice9* dev,IDirect3DPixelShader9* ps,
                               const DWORD* input,unsigned n,const DWORD* clear,unsigned size){
    DWORD focus[contour::SHADER_WORDS],actual[contour::SHADER_WORDS];
    auto len=contour::sdk_focus_variant(input,n,focus,contour::SHADER_WORDS,false);
    assert(len>size);
    auto expect=[&](bool optical){
        IDirect3DPixelShader9* bound=nullptr;
        assert(dev->GetPixelShader(&bound)==D3D_OK && bound);
        UINT bytes=sizeof(actual);
        assert(bound->GetFunction(actual,&bytes)==D3D_OK);
        assert(bytes==4*(optical?len:size) && !memcmp(actual,optical?focus:clear,bytes));
        assert((bound==ps)==optical);
        bound->Release();
    };
    for(bool active:{true,false,true}){
        city=active;
        // The device keeps a prebound pixel shader across BeginScene.
        assert(dev->SetPixelShader(ps)==D3D_OK);
        assert(dev->BeginScene()==D3D_OK);
        expect(active);
        assert(dev->EndScene()==D3D_OK);
        assert(dev->SetPixelShader(nullptr)==D3D_OK);
    }
    assert(!contour::focusToggle.update(true));
    assert(dev->SetPixelShader(ps)==D3D_OK);
    expect(false);
    assert(dev->SetPixelShader(nullptr)==D3D_OK);
    assert(!contour::focusToggle.update(false));
    assert(contour::focusToggle.update(true) && contour::focusToggle.update(false));
}
#endif
static void checkLightComparison(IDirect3DDevice9* dev){
    wchar_t path[MAX_PATH]={};
    if(!GetEnvironmentVariableW(L"OPENSCP_MATERIAL_FIXTURE",path,MAX_PATH))return;
    FILE* file=nullptr;
    assert(!_wfopen_s(&file,path,L"rb") && file);
    static DWORD data[65536];
    DWORD bytes=0,reference[contour::SHADER_WORDS],enhanced[2048],actual[2048];
    unsigned shortPrograms=0,longPrograms=0;
    authored=true;
    while(fread(&bytes,4,1,file)==1){
        assert(bytes<=sizeof(data) && fread(data,1,bytes,file)==bytes);
        const DWORD* body=data+1;
        while((*body&65535)==65534)body+=1+((*body>>16)&32767);
        unsigned n=unsigned(data+bytes/4-body);
        auto ref=contour::sdk_bloom_reference(body,n,reference,contour::SHADER_WORDS);
        if(!ref)continue;
        assert(n==40 || n==184);
        auto size=contour::tryMaterial(data,enhanced);
        assert(size>ref);
        // Put the first reference in the last slot and its siblings across
        // the wrap. Exercise worst-case lookups and validate mode priority.
        if(!shortPrograms && !longPrograms)contour::nextVariant=63;
        IDirect3DPixelShader9* ps=nullptr;
        assert(dev->CreatePixelShader(data,&ps)==D3D_OK && ps);
#ifdef OPENSCP_SKYLINE_FOCUS
        checkPreboundFocus(dev,ps,body,n,enhanced,size);
#endif
        assert(dev->BeginScene()==D3D_OK);
#ifdef OPENSCP_SKYLINE_FOCUS
        assert(contour::cityFocus());
        contour::focusToggle.enabled=false;
#endif
        for(unsigned i=0;i<5;++i){
            bool held=(i&1)!=0;
            if(i==3)contour::trimCompiled(dev,0);
            authored=i<3;
            contour::showReference=held;
            assert(dev->SetPixelShader(ps)==D3D_OK);
            assert(dev->SetPixelShader(ps)==D3D_OK); // exercise repeats even without timing
            if(i==1 && !shortPrograms && !longPrograms && GetEnvironmentVariableW(L"OPENSCP_TEST_RESOLVE_COST",nullptr,0)){
                // Same public entry point for each call, including variant selection.
                LARGE_INTEGER hz{},start{},stop{};
                assert(QueryPerformanceFrequency(&hz));
                constexpr unsigned repeats=100000;
                double samples[11]={};
                for(auto& sample:samples){
                    assert(QueryPerformanceCounter(&start));
                    for(unsigned j=0;j<repeats;++j)assert(dev->SetPixelShader(ps)==D3D_OK);
                    assert(QueryPerformanceCounter(&stop));
                    sample=(stop.QuadPart-start.QuadPart)*1e9/hz.QuadPart/repeats;
                }
                std::sort(samples,samples+11);
                printf("BENCH repeated SetPixelShader median %.2f ns\n",samples[5]);
            }
            IDirect3DPixelShader9* bound=nullptr;
            assert(dev->GetPixelShader(&bound)==D3D_OK && bound);
            UINT len=sizeof(actual);
            assert(bound->GetFunction(actual,&len)==D3D_OK);
            assert(len==4*(held?ref:size) && !memcmp(actual,held?reference:enhanced,len));
            bound->Release();
        }
#ifdef OPENSCP_SKYLINE_FOCUS
        for(unsigned i=0;i<8;++i){
            authored=i<4;
            const bool optical=(i&2)==0;
            contour::focusToggle.enabled=optical;
            contour::showReference=(i&1)!=0;
            if(i==4)contour::trimCompiled(dev,0);
            DWORD focus[contour::SHADER_WORDS];
            auto len=contour::sdk_focus_variant(body,n,focus,contour::SHADER_WORDS,contour::showReference);
            assert(len>size && len<=contour::SHADER_WORDS);
            auto expected=optical?focus:contour::showReference?reference:enhanced;
            auto words=optical?len:contour::showReference?ref:size;
            assert(dev->SetPixelShader(ps)==D3D_OK);
            IDirect3DPixelShader9* bound=nullptr;
            assert(dev->GetPixelShader(&bound)==D3D_OK && bound);
            UINT bytesOut=sizeof(actual);
            assert(bound->GetFunction(actual,&bytesOut)==D3D_OK);
            assert(bytesOut==words*4 && !memcmp(expected,actual,bytesOut));
            bound->Release();
        }
        contour::focusToggle.enabled=true;
#endif
        assert(dev->SetPixelShader(nullptr)==D3D_OK && dev->EndScene()==D3D_OK);
        assert(!contour::showReference);
        ps->Release();
#ifdef OPENSCP_SCENE107
        // Test real device binding on authored and stock scenes, including
        // unaligned package records and switching back to 106 in-place.
        selectedTier=3;
        for(unsigned offset=0;offset<4;offset++){
            static DWORD packed[65537];
            auto p=reinterpret_cast<BYTE*>(packed)+offset;
            memcpy(p,data,bytes);
            assert(dev->CreatePixelShader(reinterpret_cast<DWORD*>(p),&ps)==D3D_OK && ps);
            authored=(offset&1)!=0;
            assert(dev->BeginScene()==D3D_OK && city_vk::illuminate);
            for(bool focus:{false,true}){
                contour::focusToggle.enabled=focus;
                for(bool on:{true,false,true}){
                    city_vk::illuminate=on;
                    DWORD expected[contour::SHADER_WORDS]{};
                    unsigned words=size;
                    if(on)words=contour::sdk_city_bloom(body,n,expected,contour::SHADER_WORDS,focus);
                    else if(focus)words=contour::sdk_focus_variant(body,n,expected,contour::SHADER_WORDS,false);
                    else memcpy(expected,enhanced,size*4);
                    assert(words && words<=contour::SHADER_WORDS);
                    assert(!memcmp(expected+words-9,body+n-9,9*4));
                    assert(dev->SetPixelShader(ps)==D3D_OK);
                    IDirect3DPixelShader9* bound=nullptr;
                    assert(dev->GetPixelShader(&bound)==D3D_OK && bound);
                    UINT length=sizeof(actual);
                    assert(bound->GetFunction(actual,&length)==D3D_OK);
                    assert(length==words*4 && !memcmp(expected,actual,length));
                    bound->Release();
                    if(!on)contour::trimCompiled(dev,0);
                }
            }
            assert(dev->SetPixelShader(nullptr)==D3D_OK && dev->EndScene()==D3D_OK);
            assert(!city_vk::illuminate);
            ps->Release();
        }
        selectedTier=4;
#endif
        data[bytes/4-2]^=1;
#ifdef OPENSCP_SCENE107
        assert(!contour::sdk_city_bloom(body,n,reference,contour::SHADER_WORDS,true));
#endif
        assert(!contour::sdk_bloom_reference(body,n,reference,contour::SHADER_WORDS));
        if(n==40)++shortPrograms;
        else ++longPrograms;
    }
    fclose(file);
    authored=false;
    // The 75 retail fixtures contain three uses of the short combiner.
    assert(shortPrograms==3 && longPrograms==1);
    puts("PASS two bloom combiners, enhanced/reference/release, lazy recreation, mismatch");
#ifdef OPENSCP_SCENE107
    puts("PASS 107 city light: both combiners, 4 alignments, focus on/off, 106 comparison and trim");
#endif
}
#ifdef OPENSCP_SKYLINE_FOCUS
static void checkDepthFocus(IDirect3DDevice9* dev){
    contour::FocusToggle keys;
    assert(keys.update(false) && !keys.update(true) && !keys.update(true));
    assert(!keys.update(false) && keys.update(true));
    wchar_t path[MAX_PATH]={};
    assert(GetEnvironmentVariableW(L"OPENSCP_FOCUS_FIXTURE",path,MAX_PATH));
    FILE* f=nullptr;
    assert(!_wfopen_s(&f,path,L"rb") && f);
    static DWORD data[65536];
    DWORD bytes=0,focus[contour::SHADER_WORDS],actual[contour::SHADER_WORDS];
    unsigned adaptive=0,levels=0;
    while(fread(&bytes,4,1,f)==1){
        assert(bytes<=sizeof(data) && fread(data,1,bytes,f)==bytes);
        const DWORD* body=data+1;
        while((*body&65535)==65534)body+=1+((*body>>16)&32767);
        unsigned n=unsigned(data+bytes/4-body);
        assert(n==84 || n==257);
        if(n==84)++adaptive;else ++levels;
        auto count=contour::sdk_focus_variant(body,n,focus,contour::SHADER_WORDS,false);
        assert(count>n && count<=contour::SHADER_WORDS);
        verifyInsertions(data,data+bytes/4,focus,4);
        IDirect3DPixelShader9* ps=nullptr;
        assert(dev->CreatePixelShader(data,&ps)==D3D_OK && ps);
        for(unsigned i=0;i<4;++i){
            city=i!=0;
            authored=i==3;
            assert(dev->BeginScene()==D3D_OK && contour::cityFocus()==city);
            contour::focusToggle.enabled=i!=2;
            contour::showReference=i==3;
            assert(dev->SetPixelShader(ps)==D3D_OK);
            IDirect3DPixelShader9* bound=nullptr;
            assert(dev->GetPixelShader(&bound)==D3D_OK && bound);
            UINT len=sizeof(actual);
            assert(bound->GetFunction(actual,&len)==D3D_OK);
            if(city && i!=2)assert(len==count*4 && !memcmp(focus,actual,len));
            else assert(len==(n+1)*4 && !memcmp(body,actual+1,n*4));
            bound->Release();
            assert(dev->SetPixelShader(nullptr)==D3D_OK && dev->EndScene()==D3D_OK);
            contour::focusToggle.enabled=true;
        }
        ps->Release();
        data[bytes/4-2]^=1;
        assert(!contour::sdk_focus_variant(body,n,focus,contour::SHADER_WORDS,false));
    }
    fclose(f);
    authored=false;
    assert(adaptive==4 && levels==4);
    puts("PASS prebound and direct city focus, bloom toggles, 8 depth passes, menu, authored and stock, mismatch");
}
#endif
#endif
static unsigned bindings;
static HRESULT WINAPI countBinding(IDirect3DDevice9* d,IDirect3DPixelShader9* ps){
    ++bindings;
    return contour::originalSet.get(d)(d,ps);
}
static HRESULT WINAPI rejectBinding(IDirect3DDevice9*,IDirect3DPixelShader9*){
    return D3DERR_INVALIDCALL;
}
static void checkTerrain(IDirect3DDevice9* dev,D3DPRESENT_PARAMETERS& pp){
    namespace g=contour::draw;
    wchar_t path[MAX_PATH]={};
    if(!GetEnvironmentVariableW(L"OPENSCP_CONTOUR_FIXTURE",path,MAX_PATH))return;
    FILE* file=nullptr;
    assert(!_wfopen_s(&file,path,L"rb") && file);
    IDirect3DPixelShader9* retained[16]={};
    DWORD lengths[2],before[8192],after[contour::SHADER_WORDS];
    unsigned count=0;
    assert(contour::twinBudget(127)==0 && contour::twinBudget(128)==8);
    assert(contour::twinBudget(255)==8 && contour::twinBudget(256)==64);
    authored=true;
    while(fread(lengths,4,2,file)==2){
        assert(lengths[0]<=8192 && lengths[1]<=contour::SHADER_WORDS);
        assert(fread(before,4,lengths[0],file)==lengths[0]);
        assert(fread(after,4,lengths[1],file)==lengths[1]);
        assert(!contour::warmVariant(dev,after,127));
        IDirect3DPixelShader9* ps=nullptr;
        assert(SUCCEEDED(dev->CreatePixelShader(before,&ps)) && ps);
        auto twin=[&]()->IDirect3DPixelShader9*{
            for(auto& v:contour::variants)if(v.key==ps && v.device==dev)return v.compiled;
            return nullptr;
        };
        if(contour::availableMB()>=256)assert(twin());
        if(!count){
            assert(SUCCEEDED(dev->Reset(&pp)) && !twin());
        }
        assert(SUCCEEDED(dev->BeginScene()) && g::eligible(dev));
        for(bool active:{true,true,false,false,true}){
            authored=active;
            assert(SUCCEEDED(dev->SetPixelShader(ps)));
            IDirect3DPixelShader9* actual=nullptr;
            assert(SUCCEEDED(dev->GetPixelShader(&actual)) && actual && actual==(active?twin():ps));
            DWORD code[8192];UINT bytes=sizeof(code);
            assert(SUCCEEDED(actual->GetFunction(code,&bytes)) && bytes==lengths[active]*4);
            assert(!memcmp(code,active?after:before,bytes));
            actual->Release();
        }
        if(!count){
            const auto source=reinterpret_cast<uintptr_t>(ps);
            assert(dev->SetPixelShader(ps)==D3D_OK && g::repeated(dev,g::boundPixel.request));
            const auto request=g::boundPixel.request;
            assert(request.source==source);
            for(unsigned bit:{1u,2u,4u})assert(!g::repeated(dev,{source,request.mode^bit}));
            assert(dev->SetPixelShader(ps)==D3D_OK);
            // Same source, different mapping, no scene or device switch.
            contour::remember(ps,nullptr);
            assert(!g::repeated(dev,request));
            assert(dev->SetPixelShader(ps)==D3D_OK && g::alreadyBound(dev,ps));
            assert(dev->SetPixelShader(ps)==D3D_OK && g::repeated(dev,request));
            contour::remember(ps,after);
            assert(!g::repeated(dev,request));
            assert(dev->SetPixelShader(ps)==D3D_OK && twin() && g::alreadyBound(dev,twin()));
            puts("PASS repeated shader selection, three mode bits and same-key replacement");
        }
        assert(SUCCEEDED(dev->SetPixelShader(nullptr)));
        bindings=0;
        for(unsigned i=0;i<256;++i)assert(g::submitShader(dev,ps,countBinding)==D3D_OK);
        assert(bindings==1 && g::alreadyBound(dev,ps) && !g::alreadyBound(dev,nullptr));
        assert(FAILED(g::submitShader(dev,nullptr,rejectBinding)));
        assert(!g::alreadyBound(dev,ps));
        assert(g::submitShader(dev,ps,countBinding)==D3D_OK && bindings==2);
        IDirect3DStateBlock9* block=nullptr;
        assert(SUCCEEDED(dev->BeginStateBlock()));
        assert(SUCCEEDED(dev->SetPixelShader(nullptr)));
        assert(SUCCEEDED(dev->EndStateBlock(&block)) && block);
        assert(!g::alreadyBound(dev,ps));
        assert(g::submitShader(dev,ps,countBinding)==D3D_OK && bindings==3);
        assert(SUCCEEDED(block->Apply()));
        assert(g::submitShader(dev,ps,countBinding)==D3D_OK && bindings==4);
        block->Release();
        assert(SUCCEEDED(dev->SetPixelShader(nullptr)) && SUCCEEDED(dev->EndScene()));
        if(count<16)retained[count]=ps;
        else ps->Release();
        ++count;
    }
    fclose(file);
    assert(count>=16);
    auto resident=[&](){
        unsigned total=0;
        for(auto& v:contour::variants)if(v.device==dev && v.compiled)++total;
        return total;
    };
    assert(resident()==16);
    contour::trimCompiled(dev,contour::twinBudget(200));
    assert(resident()==8);
    contour::trimCompiled(dev,contour::twinBudget(96));
    assert(!resident());
    for(auto ps:retained){
        assert(SUCCEEDED(dev->SetPixelShader(ps)) && resident()==1);
        assert(SUCCEEDED(dev->SetPixelShader(nullptr)));
        ps->Release();
        assert(!resident());
    }
    puts("PASS device-local terrain residency 16 to 8 to 0, lazy rebuild and final release");
    authored=false;
    printf("PASS %u terrain shader pairs, warm/reset/release, 256 identical bindings to 1, failure and state blocks\n",count);
}
extern "C" bool sdkCityActive(){return city;}
extern "C" bool sdkCloudCity(){return city;}
extern "C" void mapDiagnostic(const char*){}
static unsigned calls;
static DWORD submitted;
static HRESULT send(DWORD x){
    ++calls;submitted=x;
    return D3D_OK;
}
#ifdef OPENSCP_SKYLINE_MEMORY
extern "C" bool sdkConsumePendingEvict(){return false;}
#endif
#ifdef OPENSCP_SKYLINE_VULKAN
#ifdef OPENSCP_SKYLINE_UNIFIED
static LONG testRenderEpoch=1;
extern "C" LONG sdkCityRenderEpoch(){return testRenderEpoch;}
#endif
static bool frameReady;
static unsigned trimCalls;
extern "C" bool sdkCityFrameReady(){return frameReady;}
extern "C" void sdkTrimLoadCaches(){++trimCalls;}
#ifdef OPENSCP_SCENE84
static void checkSectionReadback(IDirect3DDevice9* dev);
#endif
#include "sdk_vulkan_test.h"
#endif
#if defined(OPENSCP_SKYLINE_VULKAN) && defined(OPENSCP_SKYLINE_UNIFIED)
#ifdef OPENSCP_OCEAN_PHASE
// Draw the actual depth atmosphere pass, including its native depth
// unpack, solar direction and final alpha. A split solar upload must
// still raise dawn mist, and the first 20 metres must stay clear.
static void checkFogPixels(IDirect3DDevice9* d,IDirect3DPixelShader9* ps){
    using Microsoft::WRL::ComPtr;
    ComPtr<IDirect3DStateBlock9> state;
    ComPtr<IDirect3DSurface9> prior,target,copy,depth;
    ComPtr<IDirect3DTexture9> tex;
    assert(SUCCEEDED(d->CreateStateBlock(D3DSBT_ALL,&state)));
    assert(SUCCEEDED(d->GetRenderTarget(0,&prior)));
    constexpr D3DFORMAT format=D3DFMT_A8R8G8B8;
    assert(SUCCEEDED(d->CreateRenderTarget(4,4,format,D3DMULTISAMPLE_NONE,0,FALSE,&target,nullptr)));
    assert(SUCCEEDED(d->CreateOffscreenPlainSurface(4,4,format,D3DPOOL_SYSTEMMEM,&copy,nullptr)));
    assert(SUCCEEDED(d->CreateTexture(4,4,1,D3DUSAGE_RENDERTARGET,format,D3DPOOL_DEFAULT,&tex,nullptr)));
    assert(SUCCEEDED(tex->GetSurfaceLevel(0,&depth)));
    assert(SUCCEEDED(d->ColorFill(depth.Get(),nullptr,0xff800000)));
    assert(SUCCEEDED(d->SetRenderTarget(0,target.Get())));
    assert(SUCCEEDED(d->SetRenderState(D3DRS_ZENABLE,FALSE)));
    assert(SUCCEEDED(d->SetRenderState(D3DRS_CULLMODE,D3DCULL_NONE)));
    assert(SUCCEEDED(d->SetVertexShader(nullptr)));
    assert(SUCCEEDED(d->SetFVF(D3DFVF_XYZRHW|D3DFVF_TEX1|D3DFVF_TEXCOORDSIZE3(0))));
    assert(SUCCEEDED(d->SetTexture(15,tex.Get())));
    assert(SUCCEEDED(d->SetTexture(11,tex.Get())));
    // Use SimCity 2013's real world-Z sea-level datum (-870 m; city ground ~ -856 m).
    float worldX=0,worldY=0,altitude=-850,energy=1,horizontal=0,invExp=0;
    bool replaySky=false;
    auto draw=[&](float east,float elevation,float farPlane,float rain,float flash){
        rainSky::latest.store({unsigned(testRenderEpoch),sceneDevice::current(),{rain,rain,rain,0,flash}});
        assert(SUCCEEDED(d->BeginScene()));
        if(replaySky){
            // Apply does not call the adapter's SetPixelShader again.
            ComPtr<IDirect3DStateBlock9> block;
            assert(SUCCEEDED(d->BeginStateBlock()));
            assert(SUCCEEDED(d->SetPixelShader(ps)));
            assert(SUCCEEDED(d->EndStateBlock(&block)));
            assert(SUCCEEDED(block->Apply()));
        }else assert(SUCCEEDED(d->SetPixelShader(ps)));
        const float info[]={4,4,.25f,.25f, worldX,worldY,altitude,0};
        const float sun[]={east,0,elevation,0};
        const float expVec[]={0,0,0,invExp};
        const float light[]={energy,energy,energy,0};
        assert(SUCCEEDED(d->SetPixelShaderConstantF(14,expVec,1)));
        assert(SUCCEEDED(d->SetPixelShaderConstantF(15,light,1)));
        // Neutralize far extinction for the sky-only comparison. Retail c17.z otherwise changes with ray length.
        const float air[]={0,2,horizontal?0.f:2.5f,.001f};
        assert(SUCCEEDED(d->SetPixelShaderConstantF(0,info,2)));
        assert(SUCCEEDED(d->SetPixelShaderConstantF(13,sun,1)));
        assert(SUCCEEDED(d->SetPixelShaderConstantF(17,air,1)));
        const float v[][7]={{-1,-1,0,1,horizontal,0,-farPlane},{10,-1,0,1,horizontal,0,-farPlane},{-1,10,0,1,horizontal,0,-farPlane}};
        assert(SUCCEEDED(d->DrawPrimitiveUP(D3DPT_TRIANGLELIST,1,v,sizeof(v[0]))));
        assert(SUCCEEDED(d->SetPixelShader(nullptr)));
        assert(SUCCEEDED(d->EndScene()));
        assert(SUCCEEDED(d->GetRenderTargetData(target.Get(),copy.Get())));
        D3DLOCKED_RECT locked{};
        assert(SUCCEEDED(copy->LockRect(&locked,nullptr,D3DLOCK_READONLY)));
        const DWORD value=static_cast<DWORD*>(locked.pBits)[1];
        assert(SUCCEEDED(copy->UnlockRect()));
        return value;
    };
    const DWORD day=draw(0,1,800,0,0),dusk=draw(-1,0,800,0,0);
    const DWORD dawn=draw(1,0,800,0,0),nearby=draw(1,0,20,0,0);
    const DWORD rain=draw(0,1,800,1,0),flash=draw(0,1,800,1,1);
    printf("Atmosphere ARGB day=%08lx dusk=%08lx dawn=%08lx near=%08lx rain=%08lx flash=%08lx\n",
           day,dusk,dawn,nearby,rain,flash);
    fflush(stdout);
    assert((day>>24)>250 && (dusk>>24)>250 && (nearby>>24)>250);
    assert((dawn>>24)<160 && (rain>>24)<160 && (rain>>24)==(flash>>24));
    assert((flash&255)>(rain&255)+50);
    // A 50% depth texel sees the two layers when looking up 400 m,
    // but not through a rooftop at 150 m. Compare identical geometry.
    unsigned thick=255,thin=0,bright=0,rainier=0;
    for(unsigned i=0;i<16;++i){
        worldX=137.f*i;
        worldY=53.f*i;
        const auto clear=draw(0,1,-800,0,0),dark=draw(0,1,-800,1,0);
        const auto alpha=clear>>24;
        if(alpha<thick)thick=alpha;
        if(alpha>thin)thin=alpha;
        if((dark>>24)<alpha)++rainier;
        assert((dark>>24)<=alpha);
        assert((draw(0,1,-300,0,0)>>24)>250);
        if(alpha<200){
            energy=0;
            const auto night=draw(0,1,-800,0,0);
            energy=1;
            assert((night>>24)==alpha && (clear&255)>(night&255)+10);
            ++bright;
        }
    }
    // An individual sample can stay in clear sky for the full interval.
    // Freeze the wind before comparing frames, then translate the deck.
    cityWind::publish(unsigned(testRenderEpoch),sceneDevice::current(),5,0,false);
    unsigned shifted=0;
    for(unsigned i=0;i<16;++i){
        worldX=137.f*i;
        worldY=53.f*i;
        cityWind::motion.driftX=0;
        const auto still=draw(0,1,-800,0,0);
        cityWind::motion.driftX=120;
        const auto drifting=draw(0,1,-800,0,0);
        if(still!=drifting)++shifted;
        assert(drifting==draw(0,1,-800,0,0));
    }
    printf("Cloud drift: %u of 16 samples changed, repeat stable\n",shifted);
    assert(shifted>=6);
    worldX=worldY=0;
    frameReady=false;
    assert((draw(0,1,-800,1,0)>>24)==255);
    frameReady=true;
    altitude=-320; // +550 m AGL (straddles lower 380 m deck)
    const auto aerial=draw(0,1,1100,0,0);
    printf("Cloud transmittance %u..%u, sunlit %u, thicker in rain %u, aerial %lu\n",
           thick,thin,bright,rainier,aerial>>24);
    fflush(stdout);
    assert(thick<145 && thin>200 && bright>=3 && rainier>=5 && (aerial>>24)>=210);
    // The same low sky direction ends below the cloud deck at short
    // clip distances. Only the far-depth sentinel should see past that limit.
    altitude=-846; // +24 m AGL
    assert(SUCCEEDED(d->ColorFill(depth.Get(),nullptr,0xffff0000)));
    unsigned direct=0,replayed=0,withoutLedger=0,menu=0;
    const float clearPhase[4]={};
    assert(SUCCEEDED(d->SetPixelShaderConstantF(215,clearPhase,1)));
    horizontal=600;
    // The Ultra sky contributes 66% radiance even where both cloud
    // layers are clear. Measure cloud coverage against the residual.
    const unsigned clearAlpha=selectedTier==3?87u:255u;
    for(unsigned i=0;i<32;++i){
        worldX=float(i)*150;
        const auto sample=draw(0,1,-48,0,0);
        if((sample>>24)*255<165*clearAlpha)++direct;
        replaySky=true;
        if(draw(0,1,-48,0,0)==sample)++replayed;
        replaySky=false;
        frameReady=false;
        if((draw(0,1,-48,1,1)>>24)*255<165*clearAlpha)++withoutLedger;
        city=false;
        if((draw(0,1,-48,1,1)>>24)<255)++menu;
        city=frameReady=true;
    }
    printf("Sky: %u cloudy, %u/32 identical after replay, %u cloudy without load ledger, %u menu\n",
           direct,replayed,withoutLedger,menu);
    fflush(stdout);
    assert(direct>=6 && replayed==32 && withoutLedger>=6 && !menu);
    unsigned covered=0,holes=0;
    for(unsigned i=0;i<32;++i){
        worldX=float(i)*150;
        horizontal=600;
        auto close=draw(0,1,-48,0,0);
        horizontal=4800;
        auto distant=draw(0,1,-384,0,0);
        assert(std::abs(int(close>>24)-int(distant>>24))<=2);
        if((close>>24)*255<165*clearAlpha)++covered;
        if((close>>24)*255>215*clearAlpha)++holes;
    }
    printf("PASS low sky at 600/4800 m: %u cloudy, %u clear samples\n",covered,holes);
    assert(covered>=6 && holes>=2);
    assert(SUCCEEDED(d->ColorFill(depth.Get(),nullptr,0xff800000)));
    horizontal=600;
    assert((draw(0,1,-48,0,0)>>24)==255);
    assert((draw(0,1,48,0,0)>>24)==255);
#ifdef OPENSCP_SCENE111
    if(selectedTier==3){
        // Same downward ray. A distant surface gets aerial perspective,
        // while the street and the no-weather fallback remain clear.
        assert((draw(0,1,48,0,0)>>24)==255);
        horizontal=4800;
        const auto distant=draw(0,1,48,0,0);
        assert((distant>>24)<245 && (distant>>24)>200);
        frameReady=false;
        assert((draw(0,1,48,0,0)>>24)==255);
        frameReady=true;
        horizontal=600;
        // Near the horizon, below both cloud gates, with zero native fog.
        // Sky direction is measured relative to the sun, not screen X.
        assert(SUCCEEDED(d->ColorFill(depth.Get(),nullptr,0xffff0000)));
        const auto noon=draw(0,1,-1,0,0),away=draw(-1,0,-1,0,0);
        horizontal=-600;
        const auto sunset=draw(-1,0,-1,0,0);
        energy=0;
        const auto night=draw(-1,0,-1,0,0);
        energy=1;
        testInput::down[VK_CONTROL]=testInput::down[VK_F9]=true;
        const auto reference=draw(-1,0,-1,0,0);
        testInput::down[VK_CONTROL]=testInput::down[VK_F9]=false;
        const auto release=draw(-1,0,-1,0,0);
        printf("Directional sky noon %08lx sunset %08lx away %08lx night %08lx reference %08lx\n",
               noon,sunset,away,night,reference);
        auto red=[](DWORD px){return int(px>>16 & 255);};
        assert(red(sunset)>red(away)+45 && int(noon&255)>red(noon)+20);
        assert((night>>24)==255 && night==reference && release==sunset);
        // Retail P038 ApplyBloom hard-clips HDRColor at c7.w = 1/exposure (~0.3333).
        // Passing c14.w = 1/3 must keep linear sky and cloud outputs strictly below clip
        // and keep night overcast clouds dark instead of lifting to a milky veil.
        invExp=1.f/3.f;
        const auto sunsetHdr=draw(-1,0,-1,0,0);
        const auto noonHdr=draw(0,1,-1,0,0);
        auto maxChan=[](DWORD px){
            return (std::max)({int((px>>16)&255),int((px>>8)&255),int(px&255)});
        };
        assert(maxChan(sunsetHdr)<=95 && maxChan(noonHdr)<=95);
        assert(red(sunsetHdr)>int(sunsetHdr&255)+15);
        energy=0;
        horizontal=600;
        unsigned nightCloudSamples=0;
        for(unsigned i=0;i<16;++i){
            worldX=float(i)*150;
            const auto nightCloud=draw(0,1,-48,1,0);
            if((nightCloud>>24)<200){
                assert(maxChan(nightCloud)<=8);
                ++nightCloudSamples;
            }
        }
        assert(nightCloudSamples>=4);
        energy=1;invExp=0;worldX=0;
        puts("PASS HDR 1/exposure scaling: daylight below ApplyBloom c7.w clip, dark nocturnal clouds");

        // Cross-thread RCQ playback regression (RC-1): BeginScene on Main Thread,
        // SetPixelShader / SetPixelShaderConstantF / DrawPrimitive / EndScene on Render Worker.
        assert(SUCCEEDED(d->ColorFill(depth.Get(),nullptr,0xffff0000)));
        rainSky::latest.store({unsigned(testRenderEpoch),sceneDevice::current(),{0.5f,0.5f,0.5f,0,0}});
        float clearC215[4]={0.f,0.f,0.f,0.f};
        assert(SUCCEEDED(d->SetPixelShaderConstantF(215,clearC215,1)));
        const float rcqSky[]={-1,0,0,.99995703f, .25f,.3f,1,.5f, 1,1,1,2,
                              .8f,1.6f,0,0, .15f,2,2.5f,.001f};
        DWORD rcqSunset=0;
        float workerC215[4]{},workerSun[12]{};
        assert(SUCCEEDED(d->BeginScene()));
        std::thread rcqWorker([&](){
            assert(SUCCEEDED(d->SetPixelShader(ps)));
            assert(SUCCEEDED(d->GetPixelShaderConstantF(215,workerC215,1)));
            assert(SUCCEEDED(d->SetPixelShaderConstantF(12,rcqSky,3)));
            assert(SUCCEEDED(d->GetPixelShaderConstantF(12,workerSun,3)));
            const float info[]={4,4,.25f,.25f, 0,0,-846.f,0};
            const float sun[]={-1,0,0,0};
            const float expVec[]={0,0,0,0};
            const float light[]={1,1,1,0};
            const float air[]={0,2,0,.001f};
            assert(SUCCEEDED(d->SetPixelShaderConstantF(0,info,2)));
            assert(SUCCEEDED(d->SetPixelShaderConstantF(13,sun,1)));
            assert(SUCCEEDED(d->SetPixelShaderConstantF(14,expVec,1)));
            assert(SUCCEEDED(d->SetPixelShaderConstantF(15,light,1)));
            assert(SUCCEEDED(d->SetPixelShaderConstantF(17,air,1)));
            const float v[][7]={{-1,-1,0,1,-600,0,1},{10,-1,0,1,-600,0,1},{-1,10,0,1,-600,0,1}};
            assert(SUCCEEDED(d->DrawPrimitiveUP(D3DPT_TRIANGLELIST,1,v,sizeof(v[0]))));
            assert(SUCCEEDED(d->SetPixelShader(nullptr)));
            assert(SUCCEEDED(d->EndScene()));
        });
        rcqWorker.join();
        assert(workerC215[3]>=1.4f && workerC215[3]<=1.6f);
        assert(workerSun[8]<rcqSky[8] && workerSun[10]<rcqSky[10]); // rainSky::adjust ran on worker!
        float afterC215[4]{};
        assert(SUCCEEDED(d->GetPixelShaderConstantF(215,afterC215,1)));
        assert(!memcmp(afterC215,clearC215,sizeof(afterC215)));
        assert(SUCCEEDED(d->GetRenderTargetData(target.Get(),copy.Get())));
        D3DLOCKED_RECT rcqLock{};
        assert(SUCCEEDED(copy->LockRect(&rcqLock,nullptr,D3DLOCK_READONLY)));
        rcqSunset=static_cast<DWORD*>(rcqLock.pBits)[1];
        assert(SUCCEEDED(copy->UnlockRect()));
        assert(red(rcqSunset)>int(rcqSunset&255)+20);

        // Ctrl+F9 held during BeginScene on Main Thread must disable directional sky on Worker Thread.
        testInput::down[VK_CONTROL]=testInput::down[VK_F9]=true;
        assert(SUCCEEDED(d->BeginScene()));
        float refC215[4]{};
        std::thread rcqRefWorker([&](){
            assert(SUCCEEDED(d->SetPixelShader(ps)));
            assert(SUCCEEDED(d->GetPixelShaderConstantF(215,refC215,1)));
            assert(SUCCEEDED(d->SetPixelShader(nullptr)));
            assert(SUCCEEDED(d->EndScene()));
        });
        rcqRefWorker.join();
        testInput::down[VK_CONTROL]=testInput::down[VK_F9]=false;
        assert(refC215[3]==0.f);
        puts("PASS cross-thread RCQ sky: c215 upload, rainSky::adjust, Ctrl+F9 reference and EndScene restore");

        // Shadow-pass two-sided culling (Fix B3): D3DRS_DEPTHBIAS suspends D3DCULL_CW
        // (balcony/eave casters) while preserving D3DCULL_CCW (terrain) and restoring on 0.
        assert(SUCCEEDED(d->BeginScene()));
        DWORD cullRead=0;
        const float shadowBiasF=0.00025f;
        DWORD shadowBiasBits=0;
        memcpy(&shadowBiasBits,&shadowBiasF,4);
        assert(SUCCEEDED(d->SetRenderState(D3DRS_CULLMODE,D3DCULL_CW)));
        assert(SUCCEEDED(d->SetRenderState(D3DRS_DEPTHBIAS,shadowBiasBits)));
        assert(SUCCEEDED(d->GetRenderState(D3DRS_CULLMODE,&cullRead)) && cullRead==D3DCULL_NONE);
        assert(SUCCEEDED(d->SetRenderState(D3DRS_CULLMODE,D3DCULL_CCW)));
        assert(SUCCEEDED(d->GetRenderState(D3DRS_CULLMODE,&cullRead)) && cullRead==D3DCULL_CCW);
        assert(SUCCEEDED(d->SetRenderState(D3DRS_CULLMODE,D3DCULL_CW)));
        assert(SUCCEEDED(d->GetRenderState(D3DRS_CULLMODE,&cullRead)) && cullRead==D3DCULL_NONE);
        assert(SUCCEEDED(d->SetRenderState(D3DRS_DEPTHBIAS,0)));
        assert(SUCCEEDED(d->GetRenderState(D3DRS_CULLMODE,&cullRead)) && cullRead==D3DCULL_CW);
        assert(SUCCEEDED(d->EndScene()));
        puts("PASS shadow-pass two-sided culling: CW->NONE under DEPTHBIAS, CCW terrain preserved, restored on 0");
    }
#endif
    assert(SUCCEEDED(d->SetRenderTarget(0,prior.Get())));
    assert(SUCCEEDED(state->Apply()));
}
// Length-prefixed SM3 bodies from the stock road, tree and atmosphere collections.
static void checkWeatherPrograms(IDirect3DDevice9* dev){
    wchar_t path[MAX_PATH]={};
    if(!GetEnvironmentVariableW(L"OPENSCP_WEATHER_FIXTURE",path,MAX_PATH))return;
    namespace wm=contour::weatherMaterial;
    namespace wave=contour::ocean;
    const unsigned epoch=unsigned(testRenderEpoch),device=sceneDevice::current();
    cityWind::Field east{epoch,device,5,0,true};
    cityWind::Motion wind{};
    wind.step(east,1);wind.step(east,1.25);
    float bend[4],waves[4]={};
    wind.trees(bend);wind.waves(waves);
    assert(bend[0]>0 && !bend[1] && waves[0]>0 && waves[1]>waves[0] && waves[2]>.99f);
    east.moving=false;wind.step(east,1.5);
    assert(wind.clock==.25);
    const auto drift=wind.driftX;
    wind.step(east,3);
    assert(drift>0 && wind.driftX==drift && wind.clock==.25);
    cityWind::motion=wind;
    cityWind::publish(epoch,device,5,0,true);
    rainSky::latest.store({epoch,device,{1,1,1,0}});
    city=frameReady=true;
    const float sentinel[]={.1f,.2f,.3f,.4f};
    float original[4],vsOriginal[4],got[4];
    assert(SUCCEEDED(dev->GetPixelShaderConstantF(215,original,1)));
    assert(SUCCEEDED(dev->GetVertexShaderConstantF(255,vsOriginal,1)));
    assert(SUCCEEDED(dev->SetPixelShaderConstantF(215,sentinel,1)));
    assert(SUCCEEDED(dev->SetVertexShaderConstantF(255,sentinel,1)));
    assert(SUCCEEDED(dev->BeginScene()));
    // Advance the same scene clock to avoid a zero-only first-frame test.
    auto& motion=cityWind::motion;
    motion.step({epoch,device,5,0,true},motion.last+.25);
    contour::draw::restoreWind(dev);
    contour::draw::bindWind(dev);
    assert(SUCCEEDED(dev->GetVertexShaderConstantF(255,got,1)) && got[0]>.05f && !got[1]);
    const float bank[]={0,0,0,0, .4f,.3f,.2f,.1f};
    assert(SUCCEEDED(dev->SetVertexShaderConstantF(254,bank,2)));
    assert(SUCCEEDED(dev->GetVertexShaderConstantF(255,got,1)) && got[0]>.05f && !got[1]);
    FILE* file=nullptr;
    assert(!_wfopen_s(&file,path,L"rb") && file);
    DWORD code[1024],bytes=0,out[2048];
    unsigned roads=0,trees=0,fog=0;
    IDirect3DPixelShader9* atmosphere=nullptr;
#ifdef OPENSCP_SCENE111
    DWORD skyInput[324]{},skyCode[2048]{};
#endif
    while(fread(&bytes,4,1,file)==1){
        assert(bytes<=sizeof(code) && bytes>=8 && fread(code,1,bytes,file)==bytes);
        const unsigned n=bytes/4-1;
        if(code[0]==0xffff0300){
            if(wm::fog(code+1,n,out)){
                IDirect3DPixelShader9* ps=nullptr;
                assert(SUCCEEDED(dev->CreatePixelShader(code,&ps)) && wave::kind(ps)==3);
                assert(SUCCEEDED(dev->SetPixelShader(ps)));
                assert(SUCCEEDED(dev->GetPixelShaderConstantF(215,got,1)));
                assert(got[3]>1.9f && got[3]<=2);
                assert(SUCCEEDED(dev->SetPixelShader(nullptr)));
                assert(SUCCEEDED(dev->GetPixelShaderConstantF(215,got,1)) && !memcmp(got,sentinel,16));
                // DBPF stores PS3 bytecode with and without DWORD alignment.
                // Include a comment token, as in the packaged CTAB + DBUG header.
                alignas(4) BYTE packed[4+3*4+323*4]{};
                const DWORD header[]={0xffff0300,0x0001fffe,0x42415443};
                unsigned matched=0;
                for(unsigned shift=0;shift<4;++shift){
                    auto bytesAt=packed+shift;
                    memcpy(bytesAt,header,sizeof(header));
                    memcpy(bytesAt+sizeof(header),code+1,323*4);
                    auto ptr=reinterpret_cast<const DWORD*>(bytesAt);
                    contour::Alternatives alt{};
                    DWORD target[2048];
                    if(contour::tryMaterial(ptr,target,false,512,&alt)==324 && alt.fog &&
                       !memcmp(target,code,324*4))++matched;
                    selectedMaterials=1;
                    assert(!contour::tryMaterial(ptr,target,false,512,&alt));
                    selectedMaterials=4;
                    assert(contour::tryMaterial(ptr,target,false,512,&alt)==324 && alt.fog);
                    selectedMaterials=0;
                    bytesAt[sizeof(header)+40]^=1;
                    assert(!contour::tryMaterial(ptr,target,false,512,&alt));
                }
                printf("Sky: %u/4 packed offsets accepted\n",matched);
                assert(matched==4);
#ifdef OPENSCP_SCENE111
                memcpy(skyInput,code,sizeof(skyInput));
                const unsigned tier=selectedTier;
                selectedTier=3;
                assert(wm::fog(code+1,n,skyCode) && memcmp(out,skyCode,sizeof(skyInput)));
                for(unsigned shift=0;shift<4;++shift){
                    memcpy(packed+shift,code,sizeof(skyInput));
                    auto ptr=reinterpret_cast<const DWORD*>(packed+shift);
                    contour::Alternatives alt{};
                    DWORD target[2048];
                    assert(contour::tryMaterial(ptr,target,false,512,&alt)==324 && alt.fog);
                    assert(!memcmp(alt.ocean,skyCode,sizeof(skyCode)));
                    selectedMaterials=4;
                    assert(contour::tryMaterial(ptr,target,false,512,&alt)==324 && alt.fog);
                    assert(!memcmp(alt.ocean,out,sizeof(skyInput)));
                    selectedMaterials=0;
                }
                selectedTier=tier;
#endif
                atmosphere=ps;
                code[n-1]^=1;
                assert(!wm::fog(code+1,n,out));
                ++fog;
                continue;
            }
            auto words=wm::road(code+1,n,out);
            assert(words>n && out[words-1]==0xffff);
            IDirect3DPixelShader9* ps=nullptr;
            assert(SUCCEEDED(dev->CreatePixelShader(code,&ps)) && wave::kind(ps)==2);
            assert(SUCCEEDED(dev->SetPixelShader(ps)));
            assert(SUCCEEDED(dev->GetPixelShaderConstantF(215,got,1)));
            assert(got[0]<0 && got[1]>0 && got[2]>0);
            assert(SUCCEEDED(dev->SetPixelShaderConstantF(214,bank,2)));
            assert(SUCCEEDED(dev->GetPixelShaderConstantF(215,got,1)) && got[0]<0);
            assert(SUCCEEDED(dev->SetPixelShader(nullptr)));
            assert(SUCCEEDED(dev->GetPixelShaderConstantF(215,got,1)) && !memcmp(got,bank+4,16));
            assert(SUCCEEDED(dev->SetPixelShaderConstantF(215,sentinel,1)));
            ps->Release();
            code[n-1]^=1;
            assert(!wm::road(code+1,n,out));
            ++roads;
        }else{
            auto words=wm::forest(code,out);
            assert(words==n+17 && out[words-1]==0xffff);
            IDirect3DVertexShader9* vs=nullptr;
            assert(SUCCEEDED(dev->CreateVertexShader(code,&vs)) && vs);
            UINT length=sizeof(code);
            assert(SUCCEEDED(vs->GetFunction(code,&length)) && length==4*words);
            assert(!memcmp(code,out,length));
            vs->Release();
            assert(!wm::forest(code,out));
            ++trees;
        }
    }
    fclose(file);
    assert(roads==12 && trees==11 && fog==1);
    assert(SUCCEEDED(dev->EndScene()));
    assert(SUCCEEDED(dev->GetVertexShaderConstantF(255,got,1)) && !memcmp(got,bank+4,16));
    assert(SUCCEEDED(dev->SetPixelShaderConstantF(215,original,1)));
    assert(SUCCEEDED(dev->SetVertexShaderConstantF(255,vsOriginal,1)));
    cityWind::publish(unsigned(testRenderEpoch),sceneDevice::current(),5,0,false);
    cityWind::motion={};
    checkFogPixels(dev,atmosphere);
    atmosphere->Release();
#ifdef OPENSCP_SCENE111
    const unsigned previousTier=selectedTier;
    selectedTier=3;
    assert(dev->CreatePixelShader(skyInput,&atmosphere)==S_OK && wave::kind(atmosphere)==3);
    DWORD actual[2048]{};
    UINT length=sizeof(actual);
    assert(atmosphere->GetFunction(actual,&length)==S_OK && !memcmp(actual,skyCode,sizeof(actual)));
    checkFogPixels(dev,atmosphere);
    atmosphere->Release();
    selectedTier=previousTier;
#endif
    city=frameReady=false;
    cityWind::field.store({});
    rainSky::latest.store({});
    puts("PASS D3D9 weather: 12 road programs, 11 tree programs, depth atmosphere, lamp, wind, wave and register guards");
}
#endif
static void checkRainSky(IDirect3DDevice9* dev){
    const float sky[]={0,0,1,.99995703f, .25f,.3f,1,.5f, 2,2,2,2,
                       .8f,1.6f,0,0, .15f,2,2.5f,.001f};
    rainSky::Envelope clouds{};
    const unsigned epoch=unsigned(testRenderEpoch),device=sceneDevice::current();
    for(unsigned i=0;i<10;++i)clouds.advance(epoch,device,i,i+1,1,.5f);
    auto scene=[&](bool active,bool ready,bool rainy){
        city=active;
        frameReady=ready;
        assert(SUCCEEDED(dev->BeginScene()));
        for(int repeat=0;repeat<2;++repeat){
            assert(SUCCEEDED(dev->SetPixelShaderConstantF(12,sky,5)));
            assert(SUCCEEDED(dev->SetVertexShaderConstantF(12,sky,5)));
            float ps[20],vs[20];
            assert(SUCCEEDED(dev->GetPixelShaderConstantF(12,ps,5)));
            assert(SUCCEEDED(dev->GetVertexShaderConstantF(12,vs,5)));
            assert(!memcmp(ps,vs,sizeof(ps)));
            if(rainy){
                assert(ps[8]<sky[8] && ps[12]<sky[12] && ps[16]>sky[16]);
                assert(ps[11]==sky[11] && ps[19]==sky[19]);
            }else assert(!memcmp(ps,sky,sizeof(ps)));
        }
        assert(SUCCEEDED(dev->EndScene()));
    };
    scene(false,true,false);
    scene(true,false,false);
    scene(true,true,true);
    ++testRenderEpoch;
    scene(true,true,false);
    --testRenderEpoch;
    rainSky::latest.store({});
    scene(true,true,false);
#ifdef OPENSCP_SCENE111
    const unsigned priorTier=selectedTier;
    selectedTier=3;
    auto warm=[&](float east,float elevation,float intensity,unsigned count){
        float bank[20],pixel[20],vertex[20];
        memcpy(bank,sky,sizeof(bank));
        bank[0]=east;bank[2]=elevation;
        bank[8]=bank[9]=bank[10]=intensity;
        assert(dev->BeginScene()==S_OK);
        assert(dev->SetPixelShaderConstantF(12,bank,count)==S_OK);
        assert(dev->SetVertexShaderConstantF(12,bank,count)==S_OK);
        assert(dev->GetPixelShaderConstantF(12,pixel,count)==S_OK);
        assert(dev->GetVertexShaderConstantF(12,vertex,count)==S_OK);
        assert(dev->EndScene()==S_OK && !memcmp(pixel,vertex,count*16));
        assert(!memcmp(pixel,bank,8*4) && pixel[11]==bank[11]);
        if(pixel[8]>intensity)assert(pixel[10]<intensity);
        return pixel[8];
    };
    const auto morning=warm(1,0,1,3),evening=warm(-1,0,1,5);
    assert(morning>1 && evening>morning && evening==warm(-1,0,1,3));
    assert(warm(.8660254f,.5f,1,3)==1 && warm(1,0,.04f,3)==.04f);
    testInput::down[VK_CONTROL]=testInput::down[VK_F9]=true;
    assert(warm(-1,0,1,3)==1);
    testInput::down[VK_CONTROL]=testInput::down[VK_F9]=false;
    selectedTier=priorTier;
    assert(warm(-1,0,1,3)==1);
    puts("PASS low sun: dawn, dusk, noon, moon, comparison, split uploads and tier isolation");
#endif
    city=frameReady=false;
    puts("PASS D3D9 rain light and fog: menu, loading, wet, cached, city switch, dry, vertex + pixel");
}
#endif
static void checkVariantIndex(){
    // Identity tokens only. Neither key is dereferenced.
    static contour::Variant slots[64]{};
    const auto a=reinterpret_cast<IDirect3DPixelShader9*>(uintptr_t(0x10100));
    const auto b=reinterpret_cast<IDirect3DPixelShader9*>(uintptr_t(0x11100));
    assert(contour::bucket(a)%256==contour::bucket(b)%256);
    contour::VariantIndex index;
    slots[63].key=slots[0].key=a;
    slots[31].key=b;
    index.rebuild(slots);
    assert(index.first(a)==1 && index.next[0]==32 && index.next[31]==64 && !index.next[63]);
    slots[0].key=nullptr;
    index.rebuild(slots);
    assert(index.first(b)==32 && index.next[31]==64);
    slots[31].key=slots[63].key=nullptr;
    index.rebuild(slots);
    assert(!index.first(a) && !index.first(b));
    puts("PASS variant index collision, ordered siblings, removal and eviction");
}

#ifdef OPENSCP_SCENE73
#include "sdk_live_scene_test.h"
#elif defined(OPENSCP_SCENE74)
#include "sdk_scene_composite_test.h"
#endif
#if defined(OPENSCP_SKYLINE_MEMORY) && defined(OPENSCP_SKYLINE_VULKAN)
#include "sdk_managed_pages_test.h"
#ifdef OPENSCP_SCENE84
static void checkSectionReadback(IDirect3DDevice9* dev){
    namespace pages=contour::draw::managed;
    auto prior=sdk_va::streaming;
    sdk_va::streaming={true,UINT64_MAX};
    UINT imported=0;
    for(unsigned pass=0;pass<2;++pass){
        Microsoft::WRL::ComPtr<IDirect3DTexture9> t;
        assert(dev->CreateTexture(2048,2048,12,0,D3DFMT_A8R8G8B8,D3DPOOL_MANAGED,&t,nullptr)==S_OK);
        auto page=pages::asPage(t.Get());
        assert(page);
        const DWORD color=0x88312110u+pass*0x00203040u;
        for(UINT i=0;i<12;++i){
            D3DLOCKED_RECT lock{};
            assert(t->LockRect(i,&lock,nullptr,0)==S_OK);
            std::fill_n(static_cast<DWORD*>(lock.pBits),(2048>>i)*(2048>>i),color+i);
            assert(t->UnlockRect(i)==S_OK && !page->dirty);
        }
        if(page->reader.id)++imported;
        checkPagedPixels(dev,t.Get(),color);
        // Each mip was rendered and read back before the next EndScene.
        // A completed import must retire even for a long-lived texture
        // with no subsequent upload, relock, destruction or device reset.
        if(page->reader.id){
            pages::Guard guard(pages::transferLock);
            assert(!pages::flight);
        }
        assert(dev->SetTexture(0,nullptr)==S_OK);
        D3DLOCKED_RECT again{};
        assert(t->LockRect(0,&again,nullptr,0)==S_OK && !page->reader.id);
        assert(*static_cast<DWORD*>(again.pBits)==color);
        assert(t->UnlockRect(0)==S_OK);
        checkPagedPixels(dev,t.Get(),color);
        assert(dev->SetTexture(0,nullptr)==S_OK);
    }
    pages::nextRaster.drop();
    pages::collectUpload();
    sdk_va::streaming=prior;
    printf("PASS section uploads %u/2 direct, 12 CPU/GPU levels, EndScene retirement, relock and bound fallback\n",imported);
}
#endif
#endif
#if defined(OPENSCP_SKYLINE_PHOTO) && defined(OPENSCP_SKYLINE_UNIFIED)
#include "sdk_batch_animation_test.h"
#endif
#ifdef OPENSCP_OCEAN_PHASE
// Run before the legacy render stack is installed. Exercise the actual
// selective adapter on a plain device, including restoration of c215.
static void checkSelectedMaterials(IDirect3DDevice9* dev){
    wchar_t path[MAX_PATH]{};
    if(!GetEnvironmentVariableW(L"OPENSCP_MATERIAL_FIXTURE",path,MAX_PATH))return;
    FILE* f=nullptr;
    assert(!_wfopen_s(&f,path,L"rb") && f);
    DWORD code[65536],bytes=0,rewrite[2048];
    unsigned matched=0;
    float sentinel[4]={3,4,5,6},prior[4],value[4];
    assert(SUCCEEDED(dev->GetPixelShaderConstantF(215,prior,1)));
    assert(SUCCEEDED(dev->SetPixelShaderConstantF(215,sentinel,1)));
    while(fread(&bytes,4,1,f)==1){
        assert(bytes<=sizeof(code) && fread(code,1,bytes,f)==bytes);
        const DWORD* body=code+1;
        while((*body&65535)==65534)body+=1+((*body>>16)&32767);
        const unsigned n=unsigned(code+bytes/4-body);
        const bool water=n==688 || n==353,glass=n==653;
        for(unsigned mask:{1u,2u,3u}){
            selectedMaterials=mask;
            const bool enabled=(water && (mask&1)) || (glass && (mask&2));
            contour::Alternatives alt{};
            const unsigned size=contour::tryMaterial(code,rewrite,false,512,&alt);
            assert(bool(size)==enabled);
            if(!enabled)continue;
            assert((alt.ocean[0]==0xffff0300)==water);
            if(water)assert(!contour::ocean::sdk_swell_variant(body,n,rewrite,64,false));
            IDirect3DPixelShader9* shader=nullptr;
            assert(SUCCEEDED(dev->CreatePixelShader(code,&shader)) && shader);
            assert(contour::ocean::matches(shader)==water);
            for(unsigned gain:{0u,100u,150u}){
                selectedSwell=gain;
                assert(SUCCEEDED(dev->SetPixelShader(shader)));
                assert(SUCCEEDED(dev->GetPixelShaderConstantF(215,value,1)));
                if(water)assert(std::abs(value[3]-gain*.01f)<.0001f);
                else assert(!memcmp(value,sentinel,16));
                assert(SUCCEEDED(dev->SetPixelShader(nullptr)));
                assert(SUCCEEDED(dev->GetPixelShaderConstantF(215,value,1)) && !memcmp(value,sentinel,16));
            }
            shader->Release();
            code[bytes/4-2]^=1;
            assert(!contour::tryMaterial(code,rewrite));
            code[bytes/4-2]^=1;
            matched|=n==688?1:n==353?2:4;
        }
    }
    fclose(f);
    selectedMaterials=selectedSwell=0;
    assert(matched==7 && SUCCEEDED(dev->SetPixelShaderConstantF(215,prior,1)));
    puts("PASS V2 water and glass alone/together, unrelated passes untouched, gain and phase isolation");
    if(!GetEnvironmentVariableW(L"OPENSCP_WEATHER_FIXTURE",path,MAX_PATH))return;
    assert(SUCCEEDED(dev->SetPixelShaderConstantF(215,sentinel,1)));
    assert(!_wfopen_s(&f,path,L"rb") && f);
    unsigned layers=0;
    while(fread(&bytes,4,1,f)==1){
        assert(bytes<=sizeof(code) && fread(code,1,bytes,f)==bytes);
        for(unsigned mask=1;mask<=7;++mask){
            selectedMaterials=mask;
            const bool enabled=bytes==324*4 && (mask&4);
            contour::Alternatives alt{};
            assert(bool(contour::tryMaterial(code,rewrite,false,512,&alt))==enabled);
            assert(alt.fog==enabled);
            if(!enabled)continue;
            IDirect3DPixelShader9* ps=nullptr;
            assert(SUCCEEDED(dev->CreatePixelShader(code,&ps)) && contour::ocean::kind(ps)==3);
            for(bool active:{false,true,false}){
                city=active;
                assert(SUCCEEDED(dev->SetPixelShader(ps)));
                assert(SUCCEEDED(dev->GetPixelShaderConstantF(215,value,1)));
                assert(value[2]==0 && value[3]==(active?-1.f:0.f));
                assert(SUCCEEDED(dev->SetPixelShader(nullptr)));
                assert(SUCCEEDED(dev->GetPixelShaderConstantF(215,value,1)) && !memcmp(value,sentinel,16));
            }
            ps->Release();
            ++layers;
        }
    }
    fclose(f);
    assert(layers==4);
    puts("PASS isolated clouds: city, menu, no fog/flash, no road/forest and c215 restored");
    selectedMaterials=selectedSwell=0;
    assert(SUCCEEDED(dev->SetPixelShaderConstantF(215,prior,1)));
}
static void checkOcean(IDirect3DDevice9* dev){
    wchar_t path[MAX_PATH]{};
    if(!GetEnvironmentVariableW(L"OPENSCP_MATERIAL_FIXTURE",path,MAX_PATH))return;
    FILE* file=nullptr;
    assert(!_wfopen_s(&file,path,L"rb") && file);
    DWORD data[65536],bytes=0,variant[1600];
    bool found=false;
    while(fread(&bytes,4,1,file)==1){
        assert(bytes<=sizeof(data) && fread(data,1,bytes,file)==bytes);
        const DWORD* body=data+1;
        while((*body&65535)==65534)body+=1+((*body>>16)&32767);
        if(data+bytes/4-body!=688)continue;
        namespace wave=contour::ocean;
        if(!wave::sdk_ocean_variant(body,688,variant,1600,false))continue;
        for(bool compact:{false,true}){
            const unsigned n=wave::sdk_ocean_variant(body,688,variant,1600,compact);
            assert(n && variant[n-1]==0xffff && !wave::sdk_ocean_variant(body,688,variant,64,compact));
            assert(wave::sdk_ocean_variant(body,688,variant,1600,compact)==n);
            IDirect3DPixelShader9* compiled=nullptr;
            assert(SUCCEEDED(dev->CreatePixelShader(variant,&compiled)) && compiled);
            compiled->Release();
        }
        data[bytes/4-2]^=1;
        assert(!wave::sdk_ocean_variant(body,688,variant,1600,false));
        data[bytes/4-2]^=1;
        IDirect3DPixelShader9* shader=nullptr;
        assert(SUCCEEDED(dev->CreatePixelShader(data,&shader)) && wave::matches(shader));
        float before[4]{},during[4]{},after[4]{},sentinel[4]={4,5,6,7};
        assert(SUCCEEDED(dev->GetPixelShaderConstantF(215,before,1)));
        assert(SUCCEEDED(dev->SetPixelShaderConstantF(215,sentinel,1)));
        city=true;
        assert(SUCCEEDED(dev->BeginScene()));
        assert(SUCCEEDED(dev->SetPixelShader(shader)));
        assert(SUCCEEDED(dev->GetPixelShaderConstantF(215,during,1)));
        for(unsigned j=0;j<3;++j)assert(during[j]>=0 && during[j]<1);
        assert(SUCCEEDED(dev->SetPixelShader(nullptr)));
        assert(SUCCEEDED(dev->GetPixelShaderConstantF(215,after,1)));
        assert(!memcmp(after,sentinel,sizeof(after)));
        city=false;
        assert(SUCCEEDED(dev->EndScene()));
        assert(SUCCEEDED(dev->SetPixelShaderConstantF(215,before,1)));
        shader->Release();
        assert(!wave::matches(shader));
        found=true;break;
    }
    fclose(file);
    assert(found);
    puts("PASS ocean animated profiles, exact token guard, phase isolation and release");
}
#endif
int main(){
    checkVariantIndex();
    namespace g=contour::draw;
#ifdef OPENSCP_SKYLINE_VULKAN
    D3D9ON12_ARGS args{};
    args.Enable9On12=TRUE;
#ifdef OPENSCP_SKYLINE_ISOLATE
    auto factory=city_vk::stockOptIn()?Direct3DCreate9On12(32,&args,1):Direct3DCreate9(D3D_SDK_VERSION);
#else
    auto factory=Direct3DCreate9On12(32,&args,1);
#endif
#else
    auto factory=Direct3DCreate9(D3D_SDK_VERSION);
#endif
    assert(factory);
    D3DPRESENT_PARAMETERS pp{};
    pp.Windowed=TRUE;
    pp.BackBufferWidth=pp.BackBufferHeight=1;
#ifdef OPENSCP_SCENE74
    const bool trial=GetEnvironmentVariableW(L"OPENSCP_TEST_COMPOSITE",nullptr,0)!=0;
    if(trial){pp.BackBufferWidth=1282;pp.BackBufferHeight=721;}
#ifdef OPENSCP_ASYNC_RETURN
    if(trial && GetEnvironmentVariableW(L"OPENSCP_TEST_RETURN_COST",nullptr,0)){
        pp.BackBufferWidth=1920;pp.BackBufferHeight=1080;
    }
#endif
#endif
#ifdef OPENSCP_SCENE73
    wchar_t poses[MAX_PATH]{};
    const DWORD count=GetEnvironmentVariableW(L"OPENSCP_TEST_CITY_POSES",poses,MAX_PATH);
    assert(count<MAX_PATH);
    if(count){pp.BackBufferWidth=1920;pp.BackBufferHeight=1080;}
#endif
    pp.SwapEffect=D3DSWAPEFFECT_DISCARD;
    pp.hDeviceWindow=GetDesktopWindow();
    IDirect3DDevice9* dev=nullptr;
    assert(SUCCEEDED(factory->CreateDevice(0,D3DDEVTYPE_HAL,pp.hDeviceWindow,
        D3DCREATE_HARDWARE_VERTEXPROCESSING|D3DCREATE_MULTITHREADED,&pp,&dev)));
    assert(!contour::sdk_material_candidate(1) && !contour::sdk_material_candidate(2048));
    checkMaterials(dev);
    checkMaterials(dev,true);
#ifdef OPENSCP_SCENE74
    checkFacadeRelief(dev);
#endif
    contour::bind(dev,106,contour::createShader,contour::originalShader);
    contour::bind(dev,107,contour::setShader,contour::originalSet);
#ifdef OPENSCP_SCENE74
    checkFacadeRelief(dev,true);
#endif
#ifdef OPENSCP_OCEAN_PHASE
    checkSelectedMaterials(dev);
#endif
    // Match the launcher for the entire device lifetime, including Reset.
    g::cubeLodBiasOverride=1;
    g::cubeLodBiasOverrideBits=0xc0000000u;
    g::install(dev);
#ifdef OPENSCP_OCEAN_PHASE
    checkOcean(dev);
#endif
#if defined(OPENSCP_SKYLINE_VULKAN) && defined(OPENSCP_SKYLINE_UNIFIED)
    checkRainSky(dev);
#ifdef OPENSCP_OCEAN_PHASE
    checkWeatherPrograms(dev);
#endif
#ifdef OPENSCP_SCENE107
    if(GetEnvironmentVariableW(L"OPENSCP_TEST_CITY_LIGHT",nullptr,0)){
        city=true;
        checkLightComparison(dev);
        checkDepthFocus(dev);
        city=false;
        if(trial)sceneTrial(dev);
        dev->Release();factory->Release();
        return 0;
    }
#endif
    if(GetEnvironmentVariableW(L"OPENSCP_TEST_RAIN_ONLY",nullptr,0)){
        dev->Release();factory->Release();
        return 0;
    }
#endif
#ifdef OPENSCP_SCENE74
    checkLotTiles(dev);
#endif
#ifdef OPENSCP_SCENE73
    if(count){liveTrial(dev,poses);dev->Release();factory->Release();return 0;}
#elif defined(OPENSCP_SCENE74)
    if(trial){sceneTrial(dev);dev->Release();factory->Release();return 0;}
#endif
#ifdef OPENSCP_SKYLINE_PHOTO
    checkPhoto(dev);
#ifdef OPENSCP_SKYLINE_UNIFIED
    checkBatchAnimation(dev);
#endif
#endif
    assert(SUCCEEDED(dev->BeginScene()) && !g::eligible(dev));
    assert(SUCCEEDED(dev->EndScene()));
    city=true;
#ifdef OPENSCP_SKYLINE_COMPARE
    checkLightComparison(dev);
#ifdef OPENSCP_SKYLINE_FOCUS
    checkDepthFocus(dev);
#endif
#endif
    checkTerrain(dev,pp);
    checkResidency(dev);
    assert(!g::disabled && SUCCEEDED(dev->BeginScene()) && g::eligible(dev));
    D3DCAPS9 caps{};
    assert(SUCCEEDED(dev->GetDeviceCaps(&caps)));
    for(unsigned stage:{0u,1u,15u}){
        for(auto key:{D3DSAMP_MINFILTER,D3DSAMP_MAGFILTER,D3DSAMP_MIPFILTER,D3DSAMP_MAXANISOTROPY}){
            DWORD saved=0,read=0;
            assert(SUCCEEDED(dev->GetSamplerState(stage,key,&saved)));
            DWORD high=key==D3DSAMP_MAXANISOTROPY?caps.MaxAnisotropy:DWORD(D3DTEXF_LINEAR);
            for(DWORD v:{1ul,high,high,saved}){
                assert(SUCCEEDED(dev->SetSamplerState(stage,key,v)));
                assert(SUCCEEDED(dev->GetSamplerState(stage,key,&read)) && read==v);
            }
        }
    }
    printf("PASS primary/secondary/depth filter readback incl AF %lu\n",caps.MaxAnisotropy);
    // Stage-6 cubemap LOD bias policy must target ONLY D3DRTYPE_CUBETEXTURE on stage 6
    // and never touch 2D textures or other stages.
    {
        IDirect3DCubeTexture9* cube=nullptr;
        IDirect3DTexture9* tex2d=nullptr;
        assert(SUCCEEDED(dev->CreateCubeTexture(8,4,0,D3DFMT_A8R8G8B8,D3DPOOL_MANAGED,&cube,nullptr)));
        assert(SUCCEEDED(dev->CreateTexture(8,8,4,0,D3DFMT_A8R8G8B8,D3DPOOL_MANAGED,&tex2d,nullptr)));
        const float biasVal=-2.0f;
        DWORD biasBits=0,read=0;
        memcpy(&biasBits,&biasVal,4);
        assert(g::eligible(dev));
        assert((*reinterpret_cast<void***>(dev))[65]==reinterpret_cast<void*>(g::setTexture));
        assert(SUCCEEDED(dev->SetTexture(6,cube)));
        assert(SUCCEEDED(dev->SetSamplerState(6,D3DSAMP_MIPMAPLODBIAS,0)));
        assert(SUCCEEDED(dev->GetSamplerState(6,D3DSAMP_MIPMAPLODBIAS,&read)) && read==biasBits);
        assert(SUCCEEDED(dev->SetTexture(6,tex2d)));
        assert(SUCCEEDED(dev->GetSamplerState(6,D3DSAMP_MIPMAPLODBIAS,&read)) && read==0);
        // Two requests that map to the same reflection bias still have
        // different original values. Restore the latest, including on null.
        const DWORD normal=0x3f000000u;
        assert(SUCCEEDED(dev->SetTexture(6,cube)));
        assert(SUCCEEDED(dev->SetSamplerState(6,D3DSAMP_MIPMAPLODBIAS,0)));
        assert(SUCCEEDED(dev->SetSamplerState(6,D3DSAMP_MIPMAPLODBIAS,normal)));
        assert(SUCCEEDED(dev->GetSamplerState(6,D3DSAMP_MIPMAPLODBIAS,&read)) && read==biasBits);
        IDirect3DStateBlock9* saved=nullptr;
        assert(SUCCEEDED(dev->CreateStateBlock(D3DSBT_PIXELSTATE,&saved)));
        assert(SUCCEEDED(dev->GetSamplerState(6,D3DSAMP_MIPMAPLODBIAS,&read)) && read==biasBits);
        assert(SUCCEEDED(dev->SetTexture(6,nullptr)));
        assert(SUCCEEDED(dev->GetSamplerState(6,D3DSAMP_MIPMAPLODBIAS,&read)) && read==normal);
        assert(SUCCEEDED(dev->SetSamplerState(6,D3DSAMP_MIPMAPLODBIAS,0)));
        assert(SUCCEEDED(saved->Apply()));
        assert(SUCCEEDED(dev->GetSamplerState(6,D3DSAMP_MIPMAPLODBIAS,&read)) && read==normal);
        saved->Release();
        assert(SUCCEEDED(dev->SetTexture(6,tex2d)));
        assert(SUCCEEDED(dev->SetSamplerState(6,D3DSAMP_MIPMAPLODBIAS,0)));
        assert(SUCCEEDED(dev->GetSamplerState(6,D3DSAMP_MIPMAPLODBIAS,&read)) && read==0);
        assert(SUCCEEDED(dev->SetTexture(0,cube)));
        assert(SUCCEEDED(dev->SetSamplerState(0,D3DSAMP_MIPMAPLODBIAS,0)));
        assert(SUCCEEDED(dev->GetSamplerState(0,D3DSAMP_MIPMAPLODBIAS,&read)) && read==0);
        assert(SUCCEEDED(dev->SetTexture(6,cube)));
        assert(SUCCEEDED(dev->SetSamplerState(6,D3DSAMP_MIPMAPLODBIAS,normal)));
        assert(SUCCEEDED(dev->BeginStateBlock()));
        assert(SUCCEEDED(dev->SetSamplerState(6,D3DSAMP_MIPMAPLODBIAS,0)));
        assert(SUCCEEDED(dev->EndStateBlock(&saved)));
        assert(SUCCEEDED(saved->Apply()));
        saved->Release();
        assert(SUCCEEDED(dev->GetSamplerState(6,D3DSAMP_MIPMAPLODBIAS,&read)) && read==0);
        assert(SUCCEEDED(dev->SetSamplerState(6,D3DSAMP_MIPMAPLODBIAS,normal)));
        assert(SUCCEEDED(dev->GetSamplerState(6,D3DSAMP_MIPMAPLODBIAS,&read)) && read==biasBits);
        assert(SUCCEEDED(dev->EndScene()));
        assert(SUCCEEDED(dev->GetSamplerState(6,D3DSAMP_MIPMAPLODBIAS,&read)) && read==normal);
        assert(SUCCEEDED(dev->BeginScene()) && g::eligible(dev));
        g::cubeLodBiasOverride=0;
        assert(SUCCEEDED(dev->SetTexture(6,cube)));
        assert(SUCCEEDED(dev->SetSamplerState(6,D3DSAMP_MIPMAPLODBIAS,0)));
        assert(SUCCEEDED(dev->GetSamplerState(6,D3DSAMP_MIPMAPLODBIAS,&read)) && read==0);
        g::cubeLodBiasOverride=-1;
        assert(SUCCEEDED(dev->SetTexture(6,nullptr)));
        assert(SUCCEEDED(dev->SetTexture(0,nullptr)));
        cube->Release();tex2d->Release();
        puts("PASS stage-6 cubemap MIPMAPLODBIAS policy isolates cubemaps from 2D/other stages, unbind, state blocks and EndScene");
    }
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
    // Failed nested BeginStateBlock and stray EndStateBlock must not leak g::recording.
    assert(SUCCEEDED(dev->BeginStateBlock()));
    assert(FAILED(dev->BeginStateBlock()));
    assert(g::recording==1);
    IDirect3DStateBlock9* nested=nullptr;
    assert(SUCCEEDED(dev->EndStateBlock(&nested)) && nested);
    nested->Release();
    assert(!g::recording && g::eligible(dev));
    assert(FAILED(dev->EndStateBlock(&nested)));
    assert(!g::recording && g::eligible(dev));
    assert(SUCCEEDED(dev->SetRenderState(D3DRS_ZWRITEENABLE,FALSE)));
    assert(SUCCEEDED(block->Apply()));
    assert(SUCCEEDED(dev->GetRenderState(D3DRS_ZWRITEENABLE,&value)) && value==TRUE);
    block->Release();
    assert(SUCCEEDED(dev->EndScene()));
    for(int cycle=0;cycle<3;cycle++){
        checkDynamicUpload(dev);
        unsigned version=sceneDevice::current();
        assert(!(version&1) && SUCCEEDED(dev->Reset(&pp)));
        assert(sceneDevice::current()==version+2);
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
#ifdef OPENSCP_SKYLINE_VULKAN
#ifdef OPENSCP_SKYLINE_MEMORY
    // Hardware verification of D3D9On12 paced PreLoad + EventQuery flush on large MANAGED textures.
    {
        sdk_va::Headroom before{},peak{},after{};
        assert(sdk_va::queryHeadroom(&before));
        const LONG flushesBefore=g::pacedFlushes;
        std::vector<Microsoft::WRL::ComPtr<IDirect3DTexture9>> bigTex;
        for(unsigned k=0;k<8;++k){
            Microsoft::WRL::ComPtr<IDirect3DTexture9> t;
            assert(SUCCEEDED(dev->CreateTexture(1024,1024,11,0,D3DFMT_A8R8G8B8,D3DPOOL_MANAGED,&t,nullptr)));
            for(UINT m=0;m<11;++m){
                D3DLOCKED_RECT lr{};
                assert(SUCCEEDED(t->LockRect(m,&lr,nullptr,0)));
                memset(lr.pBits,int(0x20+k),size_t(lr.Pitch)*(1024u>>m));
                assert(SUCCEEDED(t->UnlockRect(m)));
            }
            bigTex.push_back(t);
        }
        assert(sdk_va::queryHeadroom(&peak));
        bigTex.clear();
        dev->EvictManagedResources();
        assert(sdk_va::queryHeadroom(&after));
        assert(g::pacedFlushes-flushesBefore>=8);
        printf("PASS 9On12 paced large-texture PreLoad: flushes=%ld VA free %u -> %u -> %u MiB\n",
               g::pacedFlushes-flushesBefore,before.availVirtualMiB,peak.availVirtualMiB,after.availVirtualMiB);
    }
    if(!sdk_va::envFlag("OPENSCP_DISABLE_9ON12_PAGES"))checkPagedTextures(dev,pp);
#endif
    checkVulkan(dev,pp);
#endif
    dev->Release();factory->Release();
    puts("PASS D3D9 device: scalar synthetic 800000 -> 100000, constants, captured and recorded blocks");
}
