// Standalone harness: maps a read-only capture into this test process, never SimCity.
#include "runtime.cpp"
#include <cstdio>
#include <fstream>

static unsigned clears,constructs,destructs,terrainCalls,endCalls;
static void __fastcall clearBucket(void*,void*) {clears++;}
static void __fastcall constructBucket(void* p,void*) {memset(p,0,36);constructs++;}
static void __fastcall destroyBucket(void*,void*) {destructs++;}
static void __fastcall mockTerrain(void*,void*,void*,void*,void*,unsigned,unsigned,unsigned){terrainCalls++;}
static void __fastcall mockEnd(void*,void*){endCalls++;}
static void check(bool value,const char* label) {if(!value)throw std::runtime_error(label);}
static bool __fastcall mockTraffic(void* self,void*,int sink,int capacity,Byte* info,Byte* pool,int index) {
    check(self==pool && sink==42 && index==3,"traffic argument forwarding changed");
    if(capacity>0){info[0]=7;return true;}return false;
}
int main(int argc,char** argv) {
    try {
        if(argc!=2)throw std::runtime_error("expected synthetic captured-image path");
        auto base=reinterpret_cast<Byte*>(VirtualAlloc(reinterpret_cast<void*>(0x10000000),0x1000000,MEM_COMMIT|MEM_RESERVE,PAGE_EXECUTE_READWRITE));
        check(base!=nullptr,"capture mapping unavailable");
        std::ifstream input(argv[1],std::ios::binary|std::ios::ate);
        auto length=input.tellg();check(length>0&&length<=0x1000000,"capture fixture unavailable");
        input.seekg(0);input.read(reinterpret_cast<char*>(base),length);check(input.good(),"truncated capture fixture");
        Byte nonGame[4096]={};
        check(!probeSimCityImage(nonGame,sizeof(nonGame)),"non-PE buffer misclassified as SimCity");
        check(probeSimCityImage(base,static_cast<unsigned>(length))==probeSimCityImageRaw(base,static_cast<unsigned>(length)),
              "SEH SimCity probe diverged");
        prepare(base);
        auto faceSite=faceArguments();
        Byte* paired[]={heightArgument(),normalArgument()};
        auto roadSite = roadFallbackSite();
        const auto stockVector = word(roadSite+1);
        check(patches.size()==23,"expected complete hook transaction");
        void* realTraffic=trafficOriginal;
        trafficOriginal=reinterpret_cast<void*>(mockTraffic);
        Byte sinkInfo[24]={},pool[136]={};
        for(LONG enabled: {0L,1L})for(int capacity: {0,9}) {
            active=enabled;memset(sinkInfo,0,sizeof(sinkInfo));
            check(observeTraffic(pool,nullptr,42,capacity,sinkInfo,pool,3)==(capacity>0),"traffic result changed");
            check(sinkInfo[0]==(capacity>0?7:0),"traffic output changed");
        }
        check(trafficObservations==2,"stock traffic unexpectedly observed");
        trafficOriginal=realTraffic;active=0;trafficObservations=0;
        for(float value: {-5000.f,-4096.f,0.f,4096.f,5000.f}) {
            float coordinate[2]={value,value};int x,y;
            originalHeightCoordinates(coordinate,&x,&y);
            check(x>=0&&x<1024&&y>=0&&y<=4092,"height sampler exceeded F0 bounds");
            check(y*256+x==x*1024+x,"height row stride is inconsistent");
        }
        check(heightPixel(-4096)==0&&heightPixel(0)==512&&heightPixel(4096)==1023,"height pixel endpoints incorrect");
        // Replace the native bucket clearing target inside the synthetic image only.
        Byte* clearSite=target(constructor-0xb0+0x56);
        Bytes mock;branch(mock,clearSite,reinterpret_cast<Byte*>(clearBucket));memcpy(clearSite,mock.data(),mock.size());
        bucketConstruct=reinterpret_cast<void*>(constructBucket);bucketDestroy=reinterpret_cast<void*>(destroyBucket);
        terrainOriginal=reinterpret_cast<void*>(mockTerrain);endOriginal=reinterpret_cast<void*>(mockEnd);
        // A changed target between prepare and install must leave every other
        // hook untouched. This exercises the transaction's failure path.
        patches.back().site[0]^=1;
        check(!install(),"changed preimage was not rejected");
        for(size_t i=0;i+1<patches.size();i++)check(!memcmp(patches[i].site,patches[i].before.data(),patches[i].before.size()),"partial hook installation on failure");
        patches.back().site[0]^=1;
        check(install(),"mock process hook transaction failed");
        // Execute the patched argument setup, returning the actual first
        // argument instead of invoking the captured game allocator.
        Byte mockReturn[]={0x58,0x83,0xc4,0x04,0x5f,0xc3};
        memcpy(faceSite+7,mockReturn,sizeof(mockReturn));
        auto entry=base+0xf00100;
        Bytes enter={0x57,0x8b,0xf9}; // preserve edi, pass ground from ecx
        branch(enter,entry,faceSite);
        memcpy(entry,enter.data(),enter.size());
        auto face=reinterpret_cast<unsigned(__fastcall*)(Byte*)>(entry);
        Bytes gfx(0x27a24);
        Byte ground[0x48]={};
        terrain=gfx.data();
        environment=0xd818b3a4;
        memcpy(gfx.data()+0x27a20,&environment,4);
        memcpy(ground+0x38,&terrain,4);
        for (LONG enabled : {0L,1L,0L}) {
            active=enabled;
            check(face(ground)==(enabled ? 512u : 256u),"wrong terrain face");
            gfx[0x27a20]^=1;
            check(face(ground)==256,"foreign environment resized");
            gfx[0x27a20]^=1;
            ground[0x38]^=1;
            check(face(ground)==256,"foreign ground resized");
            ground[0x38]^=1;
        }
        Byte surface[0x70]={};
        memcpy(surface+0x28,&terrain,4);
        for (auto site : paired) {
            // Return the actual size pushed by the patched site instead of
            // passing a fake texture key into the captured renderer.
            Byte finish[]={0x58,0x5e,0xc3};
            memcpy(site+5,finish,sizeof(finish));
            auto invokeSite=base+(site==paired[0] ? 0xf00200 : 0xf00300);
            Bytes start={0x56,0x8b,0xf1};
            branch(start,invokeSite,site);
            memcpy(invokeSite,start.data(),start.size());
            FlushInstructionCache(GetCurrentProcess(),nullptr,0);
            auto side=reinterpret_cast<unsigned(__fastcall*)(Byte*)>(invokeSite);
            for (LONG enabled : {0L,1L,0L,1L,0L}) {
                active=enabled;
                check(side(surface)==(enabled ? 1024u : 256u),"height/normal side mismatch");
                gfx[0x27a20]^=1;
                check(side(surface)==256,"foreign environment texture resized");
                gfx[0x27a20]^=1;
                surface[0x28]^=1;
                check(side(surface)==256,"foreign surface texture resized");
                surface[0x28]^=1;
            }
        }
        terrain=nullptr;
        // Return directly after the fallback MOV in the synthetic image.
        const Byte saved = roadSite[5];
        roadSite[5] = 0xc3;
        // Move the fastcall argument into EAX and execute the installed branch.
        Bytes invoke = {0x8b,0xc1};
        auto stub = base+0xf00000;
        branch(invoke,stub,roadSite-4);
        memcpy(stub,invoke.data(),invoke.size());
        auto fallback = reinterpret_cast<uint32_t(__fastcall*)(const float*)>(stub);
        for (LONG enabled : {0L, 1L, 0L}) {
            active = enabled;
            check(fallback(nullptr)==(enabled ? uint32_t(roadVectors[0]) : stockVector),
                  "default road scale leaked across maps");
            for (const auto& row : roadVectors) {
                float vectorArg[] = {row[0],0.f,1.f/2048.f,0.5f};
                check(fallback(vectorArg)==(enabled ? uint32_t(row) : uint32_t(vectorArg)),
                      "explicit road scale mismatch");
                check(vectorArg[2]==1.f/2048.f && fallback(row)==uint32_t(row),"road vectorArg modified twice");
                vectorArg[3]=0.25f;
                check(fallback(vectorArg)==uint32_t(vectorArg),"custom mapping modified");
            }
        }
        roadSite[5] = saved;
        unsigned char nativeGrid[0x720]={};void* terrainObject=reinterpret_cast<void*>(0x123400);
        void* terrainGame[7]={};terrainGame[6]=terrainObject;environment=0xd818b3a4;
        mapEnvironments={0xd818b3a4,0xe11f2425,0xf3ee9272};
        terrainInit(terrainObject,nullptr,nullptr,nullptr,nullptr,1,512,0xd818b3a4);
        check(active==1&&terrainCalls==1,"authored map did not activate");
        zoningInit(nativeGrid,nullptr,-4096,-4096,4096,4096,256);
        check(owner==nativeGrid&&clears==1010&&constructs==962,"8K initialization did not cover stock and private buckets");
        check(word(grid+0x708+32832)==0xc5800000,"private minimum bound incorrect");
        check(grid[0x71c+32832]==1,"private grid not active");
        // Populate one native-shaped slot at the far corner. Original 7x7
        // routing cannot find this bucket; call the patched ORIGINAL entry.
        uint32_t record[10]={42,0,0xffffffff,0xffffffff,0xffffffff,0xffffffff,0xffffffff,0xffffffff,0xffffffff,0xffffffff};
        uint32_t* corner=reinterpret_cast<uint32_t*>(grid+960*36);
        corner[4]=1;corner[5]=uint32_t(record);
        float point[2]={4090,4090};int hits[4]={};
        auto query=reinterpret_cast<int(__thiscall*)(void*,float*,int,int*)>(constructor+entry_point);
        check(query(nativeGrid,point,4,hits)==1&&hits[0]==42,"far-corner native query did not use expanded owner grid");
        corner[4]=0;corner[5]=0;
        terrainEnd(terrainGame,nullptr);
        check(active==0&&terrain==nullptr&&endCalls==1,"map end did not deactivate");
        zoningShutdown(nativeGrid,nullptr);
        check(owner==nullptr&&destructs==962,"private grid not released exactly once");
        zoningShutdown(nativeGrid,nullptr);
        check(destructs==962,"double shutdown destroyed private grid twice");
        terrainInit(terrainObject,nullptr,nullptr,nullptr,nullptr,1,128,0x12345678);
        zoningInit(nativeGrid,nullptr,-1024,-1024,1024,1024,256);
        check(active==0&&owner==nullptr&&constructs==962,"stock map incorrectly routed");
        point[0]=point[1]=0;
        check(query(nativeGrid,point,4,hits)==0,"stock point query did not use original grid");
        terrainInit(terrainObject,nullptr,nullptr,nullptr,nullptr,1,512,0x12345678);
        check(!active,"unregistered 512 grid activated");
        terrainInit(terrainObject,nullptr,nullptr,nullptr,nullptr,1,512,0xf3ee9272);
        check(active&&environment==0xf3ee9272,"Las Vegas inactive");
        terrainInit(terrainObject,nullptr,nullptr,nullptr,nullptr,1,512,0xe11f2425);
        check(active&&environment==0xe11f2425,"San Francisco inactive");
        zoningInit(nativeGrid,nullptr,-4096,-4096,4096,4096,256);
        check(owner==nativeGrid&&constructs==1924,"second 8K city did not initialize");
        // Use a mock stock destructor: the contract here is private ownership.
        destroyOriginal=reinterpret_cast<void*>(mockEnd);
        zoningDestroy(nativeGrid,nullptr);
        check(owner==nullptr&&destructs==1924,"destructor path did not release private storage");
        puts("PASS: native hooks, 961-bucket init, far-corner query, stock/8K switching, shutdown/destructor cleanup");
        return 0;
    } catch(const std::exception& error){fprintf(stderr,"FAIL: %s\n",error.what());return 1;}
}
