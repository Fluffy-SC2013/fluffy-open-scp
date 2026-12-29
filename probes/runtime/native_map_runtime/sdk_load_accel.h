#pragma once
// Loading-phase acceleration hooks:
//   1. cCityView::UpdateLots (0x681ac0): trigger full lot RW4 queuing on frame 1 of load.
//   2. cSCUIManager::Update (0xa3ee00): throttle hidden HUD UI ticks during pure C++ asset
//      drain (ui78 == 2 or 6 only; never during JS handshake odd phases or phase 4 reveal).
//   3. cTextureManager::Update (0x4fb4a0): suspend texture TTL eviction during ui78 == 2 or 6.
//   4. cTextureManager::SaveToDB (0x4f90b0): skip writing 3D volume textures (flags & 0x2000)
//      that stock 0x500780 truncates to 1/16 slices in GraphicsCache.package.
namespace loadAccel {

namespace lots {
static void (__thiscall *stock)(Byte*,float,float);
static thread_local bool inProgress;
static Byte* primedView;
static Byte* primedUi;

static bool matches(const Byte* base){
    static const Byte pfx[]={0x83,0xec,0x4c,0x53,0x55,0x56,0x8b,0xf1};
    static const Byte flagCheck[]={0x80,0xbe,0x3c,0x08,0x00,0x00,0x00};
    return base[0x28c28d]==0xe8 &&
           target(const_cast<Byte*>(base)+0x28c28d)==base+0x281ac0 &&
           !memcmp(base+0x281ac0,pfx,sizeof(pfx)) &&
           !memcmp(base+0x281e06,flagCheck,sizeof(flagCheck)) &&
           base[0x281f46]==0xc2 && base[0x281f47]==0x08 && base[0x281f48]==0x00;
}

static void __fastcall update(Byte* self,void*,float a,float b){
    if(inProgress || !self || !retail::frameThread)return stock(self,a,b);
    Byte* uiState=retail::ui?retail::ui():nullptr;
    unsigned phase=uiState?word(uiState+0x78):0;
    if(!inSdkCity() || !phase || phase>7){
        primedView=nullptr;
        primedUi=nullptr;
        return stock(self,a,b);
    }
    load42::Segment lotSegment(load42::Lot);
    load42::Scope lotWork(load42::Lots);
#ifdef OPENSCP_SKYLINE_MEMORY
    // A forced first update in phase 7 can flood the phase 6 queue.
    // Leave the native flag intact throughout a tracked load.
    if(authoredMapActive() || ReadAcquire(&load42::generation)){
        primedView=nullptr;
        primedUi=nullptr;
        return stock(self,a,b);
    }
#endif
    if(primedView!=self || primedUi!=uiState){
        primedView=self;
        primedUi=uiState;
        const Byte saved=self[0x83c];
        self[0x83c]=1;
        inProgress=true;
        struct Guard {
            Byte* obj; Byte val;
            ~Guard(){obj[0x83c]=val;inProgress=false;}
        } guard{self,saved};
        return stock(self,a,b);
    }
    stock(self,a,b);
}
}

namespace uiThrottle {
static void (__thiscall *stock)(Byte*,unsigned);
static void (__thiscall *setPaused)(Byte*,bool);
static constexpr unsigned turtle=0x0adea19fu;
static bool pauseMatches(const Byte* base){
    auto matchesRange=[base](unsigned start,unsigned size,unsigned expected){
        unsigned hash=2166136261u;
        for(unsigned i=0;i<size;++i)hash=(hash^base[start+i])*16777619u;
        return hash==expected;
    };
    return word(base+0x9278fc)==0x76b420 && word(base+0x927a08)==0x76d5a0 &&
           matchesRange(0x36b420,0x20f,0xccb3011a) && // cGameUI::SetGamePaused
           matchesRange(0x37608d,0x1e,0x409ca329) && // finalize pauses under the loading screen
           matchesRange(0x36ec83,0x24,0x8e16d9b5);   // screen dismissal restores turtle
}
static void pauseOnEntry(Byte* ui,unsigned mask,bool visible){
    using namespace load42;
    const LONG entry=ReadAcquire(&saveEntry);
    if(entry==Idle || !setPaused)return;
    if(visible || mask){
        if(entry==Reading && visible && mask && mask<=7 && inSdkCity())
            InterlockedCompareExchange(&saveEntry,Loading,Reading);
        return;
    }
    // Consume before calling the UI. Its notifications can re-enter, and a
    // second pause would overwrite the speed used by the resume shortcut.
    if(InterlockedExchange(&saveEntry,Idle)!=Loading || !inSdkCity())return;
    if(word(ui)==0xd278b4 && word(ui+0x18) && word(ui+0x1c) && !ui[0x20] &&
       !word(ui+0x24) && word(ui+0x294)==turtle)
        setPaused(ui,true);
}
static unsigned lastPhase;
static unsigned ticksInPhase;
static unsigned lastTickMs;
static unsigned accumMs;
static unsigned intervalOverride=UINT_MAX;

static unsigned configuredIntervalMs(){
    if(intervalOverride!=UINT_MAX)return intervalOverride;
    static unsigned cached=UINT_MAX;
    if(cached!=UINT_MAX)return cached;
    char buf[16]={};
    DWORD n=GetEnvironmentVariableA("OPENSCP_LOAD_UI_MS",buf,sizeof(buf));
    if(n>0 && n<sizeof(buf)){
        char* end=nullptr;
        unsigned long v=strtoul(buf,&end,10);
        if(end!=buf && *end=='\0'){
            cached=v==0?0u:unsigned((std::min)(1000ul,(std::max)(16ul,v)));
            return cached;
        }
    }
    cached=250u;
    return cached;
}

static bool matches(const Byte* base){
    static const Byte pfx[]={0x81,0xec,0x80,0x00,0x00,0x00,0x53,0x55};
    static const Byte delLoad[]={0x8b,0x7d,0x70};
    static const Byte viewSub[]={0x2b,0x5d,0x30};
    return word(base+0x965360)==0xa3ee00u &&
           !memcmp(base+0x63ee00,pfx,sizeof(pfx)) &&
           !memcmp(base+0x63ee1e,delLoad,sizeof(delLoad)) &&
           !memcmp(base+0x63ee53,viewSub,sizeof(viewSub)) &&
           base[0x63f3af]==0xc2 && base[0x63f3b0]==0x04 && base[0x63f3b1]==0x00;
}

static bool hasLiveMainTexture(const Byte* mgr){
    const unsigned vb=word(mgr+0x30),ve=word(mgr+0x34);
    if(!vb || ve<=vb || ((ve-vb)&3)!=0 || ve-vb>128)return false;
    const Byte* mainView=reinterpret_cast<const Byte*>(word(reinterpret_cast<const Byte*>(vb)));
    if(!mainView)return false;
    return word(mainView+0x18)!=0 || word(mainView+0x14)!=0;
}

static void __fastcall update(Byte* self,void*,unsigned dtMs){
    // Only the existing UI operation can acknowledge the return from a
    // normal unthrottled update. Re-resolve the UI after the callback.
    auto record=[self](bool returned){
        if(!self || !retail::ui || (!load42::enabled && !ReadAcquire(&load42::saveEntry)))return;
        auto current=retail::ui();
        if(!current)return;
        const unsigned mask=word(current+0x78);
        const bool visible=current[0x76]!=0;
        pauseOnEntry(current,mask,visible);
        if(!load42::phase(mask,visible,returned))return;
#ifdef OPENSCP_SKYLINE_MEMORY
        // The load can finish long after terrain creation, including on D3D9.
        files::releaseIdle(false);
        files::releaseHistory();
        heapGc::run();
        // Road generation only consumes these copies while loading.
        // Retire the source revision under the bridge's writer lock:
        // stale stores fail, disk records remain available on next open.
        if(inSdkCity() && !ReadAcquire(&load42::generation))
            sdk_mesh_source(nullptr,0,nullptr);
#endif
    };
    auto run=[&](unsigned dt){
        {load42::Segment segment(load42::Ui);stock(self,dt);}
        record(true);
    };
    record(false);
    const unsigned interval=configuredIntervalMs();
    if(!interval || !self || !inSdkCity()){
        lastPhase=0;ticksInPhase=0;accumMs=0;
        return run(dtMs);
    }
    const unsigned phase=retail::loadPhase();
    // Strictly throttle only pure C++ asset streaming (ui78 == 2 or 6).
    // Never throttle gameplay (0), JS handshake odd phases (1/3/5/7), or HUD reveal (4).
    if(phase!=2 && phase!=6){
        lastPhase=phase;ticksInPhase=0;accumMs=0;
        return run(dtMs);
    }
    if(lastPhase!=phase){
        lastPhase=phase;ticksInPhase=0;lastTickMs=0;accumMs=0;
    }
    const unsigned now=retail::loadTime();
    const bool delegatesEmpty=word(self+0x70)==word(self+0x74);
    if(ticksInPhase>=2 && delegatesEmpty && hasLiveMainTexture(self) &&
       !retail::yieldToInput() && (now-lastTickMs)<interval){
        if(phase==6)load42::add(load42::UiSkipped);
        if(dtMs<1000)accumMs=(std::min)(250u,accumMs+dtMs);
        return;
    }
    unsigned effectiveDt=dtMs;
    if(accumMs){
        effectiveDt=(std::min)(250u,accumMs+(dtMs<1000?dtMs:0u));
        accumMs=0;
    }
    lastTickMs=now;
    ++ticksInPhase;
    run(effectiveDt);
}
}

namespace texTtl {
static void (__thiscall *stock)(Byte*);
static unsigned* scanPerFrame;
#ifdef OPENSCP_SKYLINE_MEMORY
// The native clock ages one entry per visit, not per frame. On return
// to the menu give the previous city 64-256 faster scans, depending
// on actual list wraps. Stop on a new load even before terrainInit.
// The engine still owns the mutex, reference test, TTL and destruction.
static volatile LONG remainingScans;
static void retire(){InterlockedExchange(&remainingScans,64);}
#endif
static unsigned vaFloorOverride=UINT_MAX; // test hook: UINT_MAX=512 MiB live check

static bool lowVirtualHeadroom(){
    const unsigned floorMb=vaFloorOverride!=UINT_MAX?vaFloorOverride:512u;
    if(!floorMb)return false;
    MEMORYSTATUSEX st={};
    st.dwLength=sizeof(st);
    return GlobalMemoryStatusEx(&st) && unsigned(st.ullAvailVirtual>>20)<floorMb;
}

static bool matches(const Byte* base){
    static const Byte pfx[]={0x55,0x8b,0xec,0x83,0xe4,0xf8};
    static const Byte loadScan[]={0x8b,0x0d,0x14,0xa6,0xde,0x00};
#ifdef OPENSCP_SKYLINE_MEMORY
    unsigned hash=2166136261u;
    for(unsigned i=0xfb533;i<0xfb5fb;++i)hash=(hash^base[i])*16777619u;
    if(hash!=0xd40156f4u || word(base+0xfb4dc)!=0xd0)return false;
#endif
    return word(base+0x9058dc)==0x4fb4a0u &&
           !memcmp(base+0x0fb4a0,pfx,sizeof(pfx)) &&
           !memcmp(base+0x0fb579,loadScan,sizeof(loadScan)) &&
           base[0x0fb74c]==0xc3;
}

static void __fastcall update(Byte* self,void*){
    if(!scanPerFrame || !retail::frameThread)return stock(self);
#ifdef OPENSCP_SKYLINE_MEMORY
    if(ReadAcquire(&remainingScans)>0){
        if(inSdkCity() || ReadAcquire(&load42::generation))InterlockedExchange(&remainingScans,0);
        else {
            auto& sweep=textures::expiry;
            if(sweep.manager)return stock(self);
            const LONG left=InterlockedDecrement(&remainingScans);
            if(left==63)sweep={};
            if(left>=0 && *scanPerFrame==256){
                struct Reset {
                    unsigned* p;
                    ~Reset(){*p=256;textures::expiry.manager=nullptr;}
                } restore{scanPerFrame};
                sweep.manager=self;
                ++sweep.frames;
                *scanPerFrame=2048;
                stock(self);
                if(!left && sweep.incomplete() && !inSdkCity() && !ReadAcquire(&load42::generation))
                    InterlockedCompareExchange(&remainingScans,1,0);
                return;
            }
        }
    }
#endif
    if(!inSdkCity())return stock(self);
    const unsigned phase=retail::loadPhase();
    if(phase!=2 && phase!=6)return stock(self);
#ifdef OPENSCP_SKYLINE_MEMORY
    // Keep native expiry moving during both kinds of city load. In
    // particular, stock phase 6 can allocate more than 800 MiB before UI.
    if(authoredMapActive() || ReadAcquire(&load42::generation)){
        if(phase==6 && *scanPerFrame==256 && sdk_va::streaming.tight()){
            struct Restore {unsigned* p;~Restore(){*p=256;}} restore{scanPerFrame};
            *scanPerFrame=1024;
            return stock(self);
        }
        return stock(self);
    }
#endif
    // Never suppress texture TTL eviction when x86 virtual address headroom is tight.
    if(lowVirtualHeadroom())return stock(self);
    const unsigned saved=*scanPerFrame;
    *scanPerFrame=0;
    struct Restore {
        unsigned* p; unsigned v;
        ~Restore(){*p=v;}
    } guard{scanPerFrame,saved};
    stock(self);
}
}

namespace aoCacheGuard {
static bool (__thiscall *stock)(Byte*,Byte*,void*,unsigned);

static bool matches(const Byte* base){
    static const Byte pfx[]={0x8b,0x44,0x24,0x04,0x83,0xec,0x0c};
    static const Byte checkFlags[]={0xf6,0x46,0x0c,0x08,0x75,0x09,0xb0,0x01,0x5e,0x83,0xc4,0x0c,0xc2,0x0c,0x00};
    return word(base+0x90590c)==0x4f90b0u &&
           !memcmp(base+0x0f90b0,pfx,sizeof(pfx)) &&
           !memcmp(base+0x0f90c3,checkFlags,sizeof(checkFlags));
}

static bool __fastcall saveToDb(Byte* self,void*,Byte* texture,void* arg2,unsigned arg3){
    if(texture){
        const Byte* entry=texture-8;
        // Skip 3D volume textures (flags & 0x2000): stock cRasterV2::WriteResource (0x500780)
        // omits volume depth and writes only 1/16 slices, causing OOB reads on reload.
        if((word(entry+0x0c)&0x2000u)!=0u)return true;
    }
    return stock(self,texture,arg2,arg3);
}
}

}
