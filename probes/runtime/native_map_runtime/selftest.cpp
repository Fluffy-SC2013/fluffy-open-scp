// Standalone harness: maps a read-only capture into this test process, never SimCity.
#include "runtime.cpp"
#include <cstdio>
#include <fstream>
#include <cmath>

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
// EAWebKit clock fix on synthetic SimCity and EAWebKit images. The callback and currentTime are
// assembled from the verified layouts, so the x87 behaviour under 24-bit precision is real.
static ULONGLONG fakeTicks;  // FILETIME units since 1601
static void WINAPI fakeSystemTime(FILETIME* time) {
    time->dwLowDateTime=DWORD(fakeTicks);time->dwHighDateTime=DWORD(fakeTicks>>32);
}
static long long __cdecl fakeTime64(long long*) {return 0;}
static ULONGLONG ticksAt(double seconds) {return 116444736000000000ull+ULONGLONG(seconds*1e7);}
static Byte *clockHost,*clockWebkit;
static const Byte* testHost() {return clockHost;}
static const Byte* testWebkit() {return clockWebkit;}
static Byte* syntheticImage(std::initializer_list<DWORD> sections) {
    const unsigned size=unsigned(sections.size()+1)*0x1000;
    auto mapped=static_cast<Byte*>(VirtualAlloc(nullptr,size,MEM_COMMIT|MEM_RESERVE,PAGE_EXECUTE_READWRITE));
    check(mapped!=nullptr,"synthetic clock image unavailable");
    memset(mapped,0,size);
    auto dos=reinterpret_cast<IMAGE_DOS_HEADER*>(mapped);dos->e_magic=IMAGE_DOS_SIGNATURE;dos->e_lfanew=0x80;
    auto nt=reinterpret_cast<IMAGE_NT_HEADERS32*>(mapped+0x80);
    nt->Signature=IMAGE_NT_SIGNATURE;nt->FileHeader.Machine=IMAGE_FILE_MACHINE_I386;
    nt->FileHeader.NumberOfSections=WORD(sections.size());
    nt->FileHeader.SizeOfOptionalHeader=sizeof(IMAGE_OPTIONAL_HEADER32);
    nt->OptionalHeader.Magic=IMAGE_NT_OPTIONAL_HDR32_MAGIC;nt->OptionalHeader.SizeOfImage=size;
    auto row=IMAGE_FIRST_SECTION(nt);unsigned i=0;
    for(DWORD flags:sections) {
        row[i].VirtualAddress=(i+1)*0x1000;row[i].Misc.VirtualSize=0x1000;row[i].Characteristics=flags;
        if(flags&IMAGE_SCN_MEM_EXECUTE)memset(mapped+row[i].VirtualAddress,0xcc,0x1000);
        i++;
    }
    return mapped;
}
static void assemble(Byte* at,const char* layout,std::initializer_list<std::pair<unsigned,uint32_t>> operands) {
    auto parsed=webkit_clock::parse(layout);
    for(unsigned i=0;i<parsed.size;i++)at[i]=Byte(parsed.byte[i]<0?0:parsed.byte[i]);
    for(auto operand:operands)memcpy(at+operand.first,&operand.second,4);
    FlushInstructionCache(GetCurrentProcess(),nullptr,0);
}
static uint32_t address(const volatile void* p) {return uint32_t(uintptr_t(p));}
static void webkitClockChecks() {
    namespace wc=webkit_clock;
    const DWORD code=IMAGE_SCN_CNT_CODE|IMAGE_SCN_MEM_EXECUTE|IMAGE_SCN_MEM_READ;
    const DWORD rdata=IMAGE_SCN_CNT_INITIALIZED_DATA|IMAGE_SCN_MEM_READ,data=rdata|IMAGE_SCN_MEM_WRITE;
    clockHost=syntheticImage({code,rdata});clockWebkit=syntheticImage({code,rdata,data});
    Byte *host=clockHost,*webkit=clockWebkit;
    wc::findHost=testHost;wc::findWebkit=testWebkit;
    // Host .rdata: _controlfp_s and GetSystemTimeAsFileTime import slots, then the two constants.
    const uint32_t controlSlot=address(host+0x2000),timeSlot=address(host+0x2004);
    const uint32_t scale=address(host+0x2010),epoch=address(host+0x2018);
    *reinterpret_cast<uint32_t*>(host+0x2000)=address(reinterpret_cast<void*>(&_controlfp_s));
    *reinterpret_cast<uint32_t*>(host+0x2004)=address(reinterpret_cast<void*>(&fakeSystemTime));
    *reinterpret_cast<double*>(host+0x2010)=1e-7;*reinterpret_cast<double*>(host+0x2018)=11644473600.0;
    Byte* stock=host+0x1010;
    assemble(stock,wc::stockLayout,{{6,controlSlot},{42,timeSlot},{86,scale},{92,epoch}});
    // EAWebKit: currentTime in .text, _time64 slot in .rdata, callback slot and lastTime in .data.
    *reinterpret_cast<uint32_t*>(webkit+0x2000)=address(reinterpret_cast<void*>(&fakeTime64));
    auto slot=reinterpret_cast<volatile LONG*>(webkit+0x3000);
    auto last=reinterpret_cast<volatile double*>(webkit+0x3008);
    Byte* currentTimeCode=webkit+0x1040;
    assemble(currentTimeCode,wc::currentTimeLayout,{{5,address(slot)},{14,address(slot)},{24,address(webkit+0x2000)},
                                                    {45,address(last)},{68,address(last)}});
    auto currentTime=reinterpret_cast<double(__cdecl*)()>(currentTimeCode);
    auto stockTime=reinterpret_cast<double(__cdecl*)()>(stock);
    auto reset=[]{
        wc::state=wc::waiting;wc::reason="";wc::boundImage=nullptr;wc::page=0;wc::stockCallback=0;wc::resets=0;
    };
    // Every refusal leaves both images, the slot and lastTime byte-identical, and allocates no page.
    auto refusedWithoutWrites=[&](const char* label) {
        reset();
        std::vector<Byte> hostBefore(host,host+0x3000),webkitBefore(webkit,webkit+0x4000);
        check(wc::pass()==wc::refused&&wc::state==wc::refused&&wc::page==0,label);
        check(!memcmp(hostBefore.data(),host,0x3000)&&!memcmp(webkitBefore.data(),webkit,0x4000),label);
    };
    unsigned saved=0;_controlfp_s(&saved,0,0);_controlfp_s(nullptr,_PC_24,_MCW_PC);

    // 1. Root cause: at 24-bit precision the stock callback rounds into the future and the
    //    unchanged currentTime latches it.
    *slot=LONG(address(stock));
    const double real=floor(wc::now());
    double ahead=0,worst=real;
    for(double t=real;t<real+1100;t+=0.5) {
        fakeTicks=ticksAt(t);const double error=stockTime()-t;
        if(error>ahead){ahead=error;worst=t;}
    }
    check(ahead>100,"24-bit precision did not reproduce the future rounding");
    unsigned control=0;_controlfp_s(&control,0,0);check((control&_MCW_PC)==_PC_24,"stock callback changed precision");
    *last=0;fakeTicks=ticksAt(worst);const double latched=currentTime();
    fakeTicks=ticksAt(worst+30);check(currentTime()==latched&&latched>worst+100,"stock clock did not stall");

    // 2. Fail closed: unknown layouts, operands and pointers are refused with zero writes.
    *last=wc::now()+172;
    reset();check(wc::step(host,nullptr)==wc::waiting&&wc::page==0,"missing EAWebKit not treated as waiting");
    stock[0x30]^=1;refusedWithoutWrites("changed callback layout accepted");stock[0x30]^=1;
    *reinterpret_cast<double*>(host+0x2010)=2e-7;refusedWithoutWrites("changed time scale accepted");
    *reinterpret_cast<double*>(host+0x2010)=1e-7;
    const uint32_t misaligned=controlSlot+2;
    memcpy(stock+6,&misaligned,4);refusedWithoutWrites("misaligned import slot accepted");memcpy(stock+6,&controlSlot,4);
    const uint32_t outside=address(webkit+0x2000);
    memcpy(stock+42,&outside,4);refusedWithoutWrites("import slot outside host accepted");memcpy(stock+42,&timeSlot,4);
    currentTimeCode[0x33]^=1;refusedWithoutWrites("changed currentTime layout accepted");currentTimeCode[0x33]^=1;
    memcpy(webkit+0x1100,currentTimeCode,0x4c);refusedWithoutWrites("ambiguous currentTime accepted");
    memset(webkit+0x1100,0xcc,0x4c);
    *slot=LONG(address(host+0x2010));refusedWithoutWrites("unknown callback pointer accepted");
    *slot=LONG(address(stock+1));refusedWithoutWrites("shifted callback pointer accepted");
    const double pending=*last;
    *slot=0;reset();check(wc::pass()==wc::waiting&&*last==pending&&wc::page==0,"unregistered callback not treated as waiting");

    // 3. Exact layout: install the copy and unlatch a clock 172 s ahead.
    std::vector<Byte> stockBefore(stock,stock+100);
    *slot=LONG(address(stock));*last=wc::now()+172;reset();
    check(wc::pass()==wc::applied&&wc::state==wc::applied,"verified callback not fixed");
    check(*slot==wc::page&&wc::stockCallback==LONG(address(stock))&&!memcmp(stockBefore.data(),stock,100),
          "callback pointer swap incorrect or stock code written");
    check(wc::resets==1&&fabs(*last-wc::now())<2,"latched clock not reset to real time");
    uint32_t operands[4]={controlSlot,timeSlot,scale,epoch};Byte expected[128];
    const unsigned fixedSize=wc::build(operands,expected);
    check(fixedSize==92&&!memcmp(reinterpret_cast<void*>(uintptr_t(wc::page)),expected,fixedSize),"corrected copy differs");

    // 4. Under 24-bit precision the corrected clock follows real time through a full 1024 s cycle.
    double previous=currentTime();
    const double sweep=floor(*last)+2;
    for(double t=sweep;t<sweep+1100;t+=0.5) {
        fakeTicks=ticksAt(t);const double value=currentTime();
        check(value>=previous&&fabs(value-t)<1e-5,"corrected clock latched or moved backwards");
        previous=value;
    }
    _controlfp_s(&control,0,0);check((control&_MCW_PC)==_PC_24,"corrected callback did not restore caller precision");

    // 5. Idempotent: a second pass writes nothing and allocates nothing.
    const LONG installed=wc::page;
    *last=wc::now();  // the fake-time sweep above ran lastTime ahead of the real clock
    check(wc::pass()==wc::applied&&wc::page==installed&&*slot==installed&&wc::resets==1,"second pass changed state");

    // 6. Restore puts the stock pointer back once; a later pass re-applies the same page.
    check(wc::restore()&&*slot==LONG(address(stock)),"stock callback not restored");
    check(!wc::restore()&&*slot==LONG(address(stock)),"second restore wrote");
    check(wc::pass()==wc::applied&&*slot==installed&&wc::page==installed,"re-apply allocated or failed");
    check(wc::restore(),"stock callback not restored after re-apply");

    // 7. Another tool's identical copy (Simoder sc13-webkit-clock-fix v0.4) is adopted, not touched.
    //    On SimCity 10.3.6.0 the copy built here is byte-identical to the one that mod installs.
    const uint32_t retail[4]={0xcee4a8,0xcee15c,0xd65738,0xd65730};
    const char* simoder="83ec14568b35a8e4ce006a008d4424086a0050ffd668000003006a006a00ffd683c4188d4c240851ff155ce1ce00"
                        "8b4c2404df6c2408dc0d3857d600dc253057d600dd5c24086800000300516a00ffd6dd44241483c40c5e83c414c3";
    Byte retailCopy[128];wc::build(retail,retailCopy);
    for(unsigned i=0;i<92;i++) {
        char token[3]={simoder[2*i],simoder[2*i+1],0};
        check(retailCopy[i]==Byte(strtoul(token,nullptr,16)),"copy differs from the Simoder v0.4 page");
    }
    auto foreign=static_cast<Byte*>(VirtualAlloc(nullptr,4096,MEM_COMMIT|MEM_RESERVE,PAGE_EXECUTE_READWRITE));
    check(foreign!=nullptr,"foreign page unavailable");memcpy(foreign,expected,fixedSize);
    *slot=LONG(address(foreign));*last=wc::now()+300;const double foreignLast=*last;reset();
    std::vector<Byte> webkitBefore(webkit,webkit+0x4000);
    check(wc::pass()==wc::adopted&&wc::page==0&&*slot==LONG(address(foreign))&&*last==foreignLast
          &&!memcmp(webkitBefore.data(),webkit,0x4000),"another tool's fix was not left alone");
    check(!wc::restore()&&*slot==LONG(address(foreign)),"restore touched another tool's fix");

    // 8. Worker lifecycle: starts once, applies, and on stop restores the stock pointer.
    *slot=LONG(address(stock));*last=wc::now();reset();wc::state=wc::off;
    check(wc::start()&&wc::start()&&wc::running==1,"worker did not start once");
    for(int i=0;i<100&&wc::state!=wc::applied;i++)Sleep(50);
    check(wc::state==wc::applied&&*slot==wc::page,"worker did not apply");
    wc::stop();
    for(int i=0;i<100&&wc::running;i++)Sleep(50);
    check(!wc::running&&wc::state==wc::stopped&&*slot==LONG(address(stock)),"worker stop did not restore");
    _controlfp_s(nullptr,saved,_MCW_PC);
    printf("PASS: webkit clock: 24-bit latch reproduced (+%.0f s), fail-closed refusals with zero writes, "
           "+172 s unlatch, monotonic under _PC_24, idempotent, restore, adopted Simoder copy, worker stop\n",ahead);
}
int main(int argc,char** argv) {
    try {
        if(argc==2&&!strcmp(argv[1],"--webkit-clock")){webkitClockChecks();return 0;}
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
        webkitClockChecks();
        return 0;
    } catch(const std::exception& error){fprintf(stderr,"FAIL: %s\n",error.what());return 1;}
}
