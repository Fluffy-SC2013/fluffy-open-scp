// Independent Win32 harness. Read the selected PE as data only, never execute
// its code or call install(). Exercise the adapters using synthetic owners.
#define OPENSCP_INDEPENDENT_OWNER
#include "runtime.cpp"
#include <cassert>
#include <fstream>
static Byte state[128],stream[32];
static unsigned calls,pos,budget;
static Byte* phaseState(){return state;}
static void __fastcall dispatch(void*,void*,unsigned b){budget=b;}
static unsigned __fastcall inflateMock(Byte* self,void*,Byte* dst,unsigned n){
    ++calls;
    unsigned got=(std::min)(n,70000u-pos);
    for(unsigned i=0;i<got;i++)dst[i]=Byte(pos++);
    self[0x15]=pos==70000;
    return got;
}
static void sampleMock(const float*,float,float,float* a,float* b,int n){
    ++calls;
    for(int i=0;i<n;i++){a[i]=float(i);b[i]=float(i+10);}
}
static bool __fastcall openMock(Byte* self,void*,void*) {
    self[0x14]=1;self[0x15]=0;pos=0;
    return true;
}
static bool __fastcall closeMock(Byte* self,void*) {
    self[0x14]=0;return true;
}
static auto beginPtr=&openMock;
static auto endPtr=&closeMock;
static auto dispatchPtr=&dispatch;
static auto inflatePtr=&inflateMock;
static bool aliasFallback(const float*,const float*,const float*,int,float*,float*,unsigned*){
    ++calls;
    return false;
}
static void compareSegments(){
    unsigned seed=19;
    auto random=[&](){seed=seed*1664525u+1013904223u;return float(int(seed>>16)-32768)/1024.f;};
    float poly[8]={};
    for(unsigned i=0;i<65536;++i){
        for(float& x:poly)x=random();
        if(i%3==0)memcpy(poly+2,poly,8);
        if(i%7==0){poly[2]=poly[0]+1.f/256.f;poly[3]=poly[1];}
        float a[]={random(),random()},b[]={random(),random()};
        if(i%4==0)memcpy(a,poly,8);
        if(i%5==0)memcpy(b,poly+4,8);
        if(i%11==0)memcpy(b,a,8);
        float lo,hi,x,y;
        unsigned edge=99,z=99;
        const bool ref=retail::sdk_clip_xy(a,b,poly,4,&lo,&hi,&edge);
        assert(retail::clipQuad(a,b,poly,&x,&y,&z)==ref);
        assert(!memcmp(&lo,&x,4) && !memcmp(&hi,&y,4) && z==edge);
        edge=z=99;
        const bool tri=retail::sdk_clip_xy(a,b,poly,3,&lo,&hi,&edge);
        assert(retail::clipQuad(a,b,poly,&x,&y,&z,3)==tri);
        assert(!memcmp(&lo,&x,4) && !memcmp(&hi,&y,4) && z==edge);
    }
    float box[]={0,0,0,2,2,2,2,0};
    unsigned sums[2]={};
    auto run=[&](bool packed){
        auto start=std::chrono::steady_clock::now();
        for(unsigned i=0;i<1048576;++i){
            float a[]={-1.f,float(i%29)*0.1f},b[]={3.f,float(i%37)*0.1f},lo,hi;
            unsigned edge=99;
            bool hit=packed?retail::clipQuad(a,b,box,&lo,&hi,&edge):retail::sdk_clip_xy(a,b,box,4,&lo,&hi,&edge);
            sums[packed]+=unsigned(hit)+edge+unsigned(lo*100)+unsigned(hi*100);
        }
        return std::chrono::duration_cast<std::chrono::microseconds>(std::chrono::steady_clock::now()-start).count();
    };
    auto scalar=run(false),packed=run(true);
    assert(sums[0] && sums[0]==sums[1]);
    printf("PASS 65536 exact segment comparisons, 1048576 clips scalar=%lldus packed=%lldus\n",scalar,packed);
}
static void compareQuad(){
    compareSegments();
    unsigned seed=17;
    auto random=[&](){seed=seed*1664525u+1013904223u;return float(int(seed>>16)-32768)/1024.f;};
    float poly[8]={},point[2]={};
    for(unsigned i=0;i<65536;++i){
        for(auto& v:poly)v=random();
        if(i%3==0)poly[1]=poly[3];
        if(i%7==0)memcpy(poly+6,poly,8);
        point[0]=i%4?random():poly[0];
        point[1]=i%2?random():poly[1];
        assert(retail::insideQuad(poly,point)==retail::sdk_clip_xy(point,nullptr,poly,4,nullptr,nullptr,nullptr));
        assert(retail::insideQuad(poly,point,3)==retail::sdk_clip_xy(point,nullptr,poly,3,nullptr,nullptr,nullptr));
    }
    float box[]={0,0,0,2,2,2,2,0};
    unsigned sums[2]={};
    auto run=[&](bool packed){
        auto start=std::chrono::steady_clock::now();
        for(unsigned i=0;i<262144;++i){
            float p[]={float(i%37)*0.1f,float(i%29)*0.1f};
            sums[packed]+=packed?retail::inside(box,4,p):retail::sdk_clip_xy(p,nullptr,box,4,nullptr,nullptr,nullptr);
        }
        return std::chrono::duration_cast<std::chrono::microseconds>(std::chrono::steady_clock::now()-start).count();
    };
    auto scalar=run(false),packed=run(true);
    assert(sums[0] && sums[0]==sums[1]);
    printf("PASS 65536 boundary comparisons, 262144 quad queries scalar=%lldus packed=%lldus\n",scalar,packed);
}
static void tests(){
    memcpy(&retail::openStream,&beginPtr,sizeof(retail::openStream));
    memcpy(&retail::closeStream,&endPtr,sizeof(retail::closeStream));
    memcpy(&retail::readStream,&inflatePtr,sizeof(retail::readStream));
    Byte menu[4]={};
    assert(retail::begin(stream,nullptr,state));
    assert(retail::read(stream,nullptr,menu,4)==4 && pos==4);
    retail::ui=phaseState;
    memcpy(&retail::pump,&dispatchPtr,sizeof(retail::pump));
    state[0x78]=2;
    retail::complete(state,nullptr,5);
    assert(budget==5);
    InterlockedExchangePointer(&sdkTerrain,state);
    assert(retail::read(stream,nullptr,menu,4)==4 && pos==8);
    assert(retail::finish(stream,nullptr));
    calls=0;
    for(unsigned phase:{1u,2u,4u,6u}){
        state[0x78]=Byte(phase);
        retail::complete(state,nullptr,5);
        assert(budget==((phase==2||phase==6)?16u:5u));
        retail::complete(state,nullptr,0);
        assert(budget==0);
    }
    memcpy(&retail::readStream,&inflatePtr,sizeof(retail::readStream));
    assert(retail::begin(stream,nullptr,state));
    Byte out[70008]={};
    for(unsigned i=0;i<65532;i+=4){
        assert(retail::read(stream,nullptr,out+i,4)==4);
        if(i==0)assert(pos==4096);
        if(i==4096)assert(pos==69632);
    }
    assert(!stream[0x15] && calls==2);
    printf("COUNT decoded_reads %u %u\n",65532u/4,calls);
    assert(retail::read(stream,nullptr,out+65532,4476)==4468);
    assert(stream[0x15] && calls==3 && !retail::read(stream,nullptr,out,1));
    for(unsigned i=0;i<70000;i++)assert(out[i]==Byte(i));
    assert(retail::finish(stream,nullptr));
    calls=0;
    assert(retail::begin(stream,nullptr,state));
    assert(retail::read(stream,nullptr,out,4)==4);
    assert(retail::read(stream,nullptr,out+4,60000)==60000 && pos==60004);
    assert(calls==2);
    for(unsigned i=0;i<60004;i++)assert(out[i]==Byte(i));
    assert(retail::finish(stream,nullptr));
    calls=0;
    assert(retail::begin(stream,nullptr,state));
    for(unsigned at=0,k=0;at<70000;++k){
        unsigned n=1+k%16;
        unsigned expected=(std::min)(n,70000-at);
        unsigned actual=retail::read(stream,nullptr,out+at,n);
        if(actual!=expected){
            fprintf(stderr,"short read at %u requested %u returned %u\n",at,n,actual);
            exit(11);
        }
        at+=actual;
    }
    for(unsigned i=0;i<70000;i++)assert(out[i]==Byte(i));
    assert(stream[0x15] && !retail::read(stream,nullptr,out,1));
    assert(retail::finish(stream,nullptr));
    calls=0;
    retail::curve=sampleMock;
    float p[12]={},x[8]={},y[8]={};
    retail::sample(p,1,2,x,y,8);
    x[7]=y[7]=0;
    retail::sample(p,1,2,x,y,8);
    assert(calls==1 && x[7]==7 && y[7]==17);
    retail::sample(p,1,3,x,y,8);
    assert(calls==2);
    float poly[]={0,0,0,2,2,2,2,0},a[]={-1,1},b[]={3,1},lo=0,hi=0;
    unsigned edge=99;
    compareQuad();
    assert(!retail::inside(poly,4,a));
    assert(retail::clip(a,b,poly,4,&lo,&hi,&edge));
    assert(lo==.25f && hi==.75f && edge==1);
    retail::segment=aliasFallback;
    calls=0;
    assert(!retail::clip(a,b,poly,4,poly,&hi,&edge));
    assert(!retail::clip(a,b,poly,4,&lo,&lo,&edge) && calls==2);
    float center[]={1,1};
    assert(retail::clip(center,center,poly,4,&lo,&hi,&edge));
    assert(lo==0 && hi==0 && edge==1 && calls==2);
    assert(retail::begin(stream,nullptr,state));
    assert(retail::read(stream,nullptr,menu,4)==4 && pos==4096);
    InterlockedExchangePointer(&sdkTerrain,nullptr);
    assert(retail::read(stream,nullptr,menu,4)==4 && menu[0]==4);
    assert(retail::finish(stream,nullptr));
    // Pre-terrainInit city load (ui78 != 0) binds read-ahead; pure menu (ui78 == 0) stays unbuffered.
    state[0x78]=7;
    assert(retail::begin(stream,nullptr,state));
    assert(retail::read(stream,nullptr,menu,4)==4 && pos==4);
    assert(retail::finish(stream,nullptr));
    retail::eaLoading=true;
    assert(retail::begin(stream,nullptr,state));
    assert(retail::read(stream,nullptr,menu,4)==4 && pos==4096);
    assert(retail::finish(stream,nullptr));
    state[0x78]=0;
    state[0x76]=1;
    load42::enabled=true;
    load42::phase(0,true,false);
    assert(retail::begin(stream,nullptr,state));
    assert(retail::read(stream,nullptr,menu,4)==4 && pos==4096);
    assert(retail::finish(stream,nullptr));
    assert(load42::extra[load42::Early]==1 && load42::words[29]==4096);
    retail::contains=[](const float*,int,const float*){return false;};
    float triangle[]={0,0,0,2,2,0},point[]={0.5f,0.5f};
    assert(retail::inside(triangle,3,point) && retail::inside(poly,4,point));
    assert(retail::clip(a,b,triangle,3,&lo,&hi,&edge) && lo==0.25f && hi==0.5f && edge==1);
    assert(retail::clip(a,b,poly,4,&lo,&hi,&edge) && lo==0.25f && hi==0.75f && edge==1);
    load42::retire();load42::enabled=false;
    assert(!retail::inside(triangle,3,point) && !retail::clip(a,b,poly,4,&lo,&hi,&edge));
    puts("PASS pre-terrain triangle/quad and menu fallback, 65536 triangle segment and point comparisons");
    state[0x76]=0;
    assert(retail::begin(stream,nullptr,state));
    assert(retail::read(stream,nullptr,menu,4)==4 && pos==4);
    assert(retail::finish(stream,nullptr));
}
static Byte fakeManager[0x150];
static unsigned pumped,drained;
static bool locked,stopOnPump,inputQueued;
static unsigned interruptAt=UINT_MAX,expectedBudget=8;
static bool inputMock(){
    assert(!locked);
    return inputQueued || drained==interruptAt;
}
static unsigned fakeTime,lockFailure;
static bool leaveCityOnLock;
static unsigned delayedLock(){return locked?fakeTime+160:fakeTime;}
static float graphicsSeconds;
static Byte* managerMock(){return fakeManager;}
static unsigned __fastcall enterMock(Byte* lock,void*,const void* wait){
    assert(wait==&retail::noWait && word(wait)==0);
    assert(!locked && lock==fakeManager+0x38);
    if(lockFailure)return lockFailure;
    if(leaveCityOnLock)InterlockedExchangePointer(&sdkTerrain,nullptr);
    locked=true;return 1;
}
static unsigned __fastcall leaveMock(Byte* lock,void*){
    assert(locked && lock==fakeManager+0x38);
    locked=false;return 0;
}
static void __fastcall graphicMock(void*,void*,float dt,float seconds){
    assert(dt==0.125f);
    graphicsSeconds=seconds;
}
static void __fastcall pumpMock(void*,void*,unsigned ms){
    assert(!locked && ms==expectedBudget);
    ++pumped;
    if(stopOnPump)state[0x78]=0;
}
static void __fastcall drainMock(Byte* r,void*){
    assert(locked && r==fakeManager+0xdc);
    ++drained;
    unsigned head=word(r+0x4c)+4;
    memcpy(r+0x4c,&head,4);
}
// Independent dependency chain. Each completed batch makes the next
// available after the native pass returns. This is a structural test,
// not a prediction of the number of frames saved by a city.
static unsigned readyBatches,jobCalls,lastJobBudget;
static unsigned unblockAt;
static void __fastcall blockedDrain(Byte* r,void*){
    assert(locked && r==fakeManager+0xdc);
    ++drained;
    if(jobCalls>=unblockAt)memset(r+4,0,8);
}
static bool chainTextures;
static unsigned char __fastcall jobsMock(void*,void*,unsigned ms){
    assert(!locked && (ms==8 || ms==2 || (ms>0 && ms<=125)));
    lastJobBudget=ms;
    ++jobCalls;
    if(stopOnPump)state[0x78]=0;
    if(!readyBatches)return 0;
    if(chainTextures){
        auto tail=fakeManager+0xdc+0x5c;
        assert(word(tail)==word(tail-16));
        unsigned next=word(tail)+4;
        memcpy(tail,&next,4);
    }
    --readyBatches;
    return 1;
}
static unsigned steppingClockValue;
static unsigned steppingClock(){return steppingClockValue;}
static unsigned char __fastcall jobsMockClock(void*,void*,unsigned ms){
    assert(!locked && ms>0 && ms<=125);
    lastJobBudget=ms;
    ++jobCalls;
    steppingClockValue+=2;
    if(!readyBatches)return 0;
    --readyBatches;
    return 1;
}
static Byte statusManager[64];
static unsigned statusVisits;
static bool statusHeld,statusContended;
static unsigned __fastcall statusLock(Byte* m,void*,const void* wait){
    assert(m==statusManager+8 && wait==&retail::noWait && !statusHeld);
    ++statusVisits;
    statusHeld=!statusContended;
    return statusHeld?1u:UINT_MAX;
}
static unsigned __fastcall statusUnlock(Byte* m,void*){
    assert(m==statusManager+8 && statusHeld);
    statusHeld=false;return 0;
}
static void statusTests(){
    auto acquire=retail::enterTextures;
    auto release=retail::leaveTextures;
    auto take=&statusLock;
    auto give=&statusUnlock;
    memcpy(&retail::enterTextures,&take,sizeof(take));
    memcpy(&retail::leaveTextures,&give,sizeof(give));
    Byte jobsData[4][48]={};
    retail::Pending p={};
    for(unsigned i=0;i<4;++i){
        p.slots[i]=i+1;p.jobs[i]=unsigned(jobsData[i]);
        sim16::put(jobsData[i]+0x28,statusManager);
    }
    for(unsigned i=0;i<10000;++i){
        unsigned v=i;
        bool waiting=true;
        for(auto& job:jobsData){
            auto s=v%10;v/=10;
            sim16::put(job+0x14,s);
            if(s==7 || s==8)waiting=false;
        }
        assert(retail::stillWorking(p)==waiting && !statusHeld);
    }
    assert(statusVisits==10000);
    statusContended=true;
    assert(!retail::stillWorking(p) && !statusHeld);
    statusContended=false;
    p.extra=1;assert(!retail::stillWorking(p));p.extra=0;
    sim16::put(jobsData[1]+0x28,statusManager+4);
    assert(!retail::stillWorking(p));
    p.jobs[1]=0;assert(!retail::stillWorking(p) && statusVisits==10001);
    retail::enterTextures=acquire;retail::leaveTextures=release;
    puts("PASS 10000 four-job states with one lock per snapshot, completion, mixed owners and contention");
}
static void dispatchTests(){
    statusTests();
    static load42::Mailbox box={};
    auto run=&jobsMock;
    memcpy(&retail::jobPump,&run,sizeof(run));
    load42::enabled=true;
    load42::phase(6,true,false);
    load42::attach(&box);
    auto frame=[&](unsigned cap,unsigned b=2){
        box.plan=LONG((unsigned(box.sequence)<<3)|cap);
        jobCalls=0;
        retail::publishFrame(state,6,b);
        return jobCalls;
    };
    unsigned rounds[2]={};
    for(unsigned i=0;i<2;++i){
        readyBatches=24;
        while(readyBatches && rounds[i]<25){
            frame(i?2:0);
            ++rounds[i];
        }
    }
    assert(rounds[0]==24 && rounds[1]==8);
    assert(load42::lotData[41]==16 && load42::lotData[42]==16 && load42::lotData[44]==8);
    // Regression for EA49 loading-screen budget (0x1007E056 = 125 ms > 16 ms cap):
    // shortened follow-up slices must execute within the remaining burst window
    // instead of stopping 100% before the first follow-up.
    auto timedRun=&jobsMockClock;
    memcpy(&retail::jobPump,&timedRun,sizeof(timedRun));
    retail::loadTime=steppingClock;
    steppingClockValue=100;
    readyBatches=10;
    assert(frame(6,125)==7 && lastJobBudget==4);
    assert(load42::lotData[41]==22 && load42::lotData[42]==22);
    // Custom OPENSCP_LOAD_BURST_MS (>16 ms) must also apply to follow-ups.
    retail::burstOverride=32;
    steppingClockValue=200;
    readyBatches=10;
    assert(frame(6,125)==7 && lastJobBudget==20);
    // Simulate a bounded 125 ms load frame. Each job costs 2 ms. Compare
    // identical native queues with explicit 16 ms and automatic budgets.
    auto ring=fakeManager+0xdc;
    const auto configured=retail::configuredBurst;
    retail::configuredBurst=false;
    unsigned passes[2]={};
    for(unsigned i=0;i<2;++i){
        retail::burstOverride=i?UINT_MAX:16;
        readyBatches=24;drained=0;
        sim16::put(ring+0x5c,24u*4);
        while(drained<24 && passes[i]<24){frame(0,125);++passes[i];}
        assert(drained==24 && !locked && readyBatches==0);
        memset(ring,0,sizeof(fakeManager)-0xdc);
    }
    assert(passes[0]==4 && passes[1]==1);
    sim16::put(ring+0x5c,512u*4);
    readyBatches=512;drained=0;
    unsigned started=steppingClockValue;
    assert(frame(0,125)==63 && steppingClockValue-started==126 && lastJobBudget==1);
    memset(ring,0,sizeof(fakeManager)-0xdc);
    retail::configuredBurst=configured;
    drained=0;
    puts("PASS moving queue 24 textures in 4 vs 1 outer frames, 125ms ceiling, explicit limit");
    retail::burstOverride=16;
    retail::loadTime=[](){return 0u;};
    memcpy(&retail::jobPump,&run,sizeof(run));
    readyBatches=0;
    assert(frame(6)==1); // empty primary
    readyBatches=1;
    assert(frame(6)==2 && load42::lotData[41]==29 && load42::lotData[42]==28);
    readyBatches=10;
    stopOnPump=true;assert(frame(6)==1);stopOnPump=false;state[0x78]=6;
    assert(frame(7)==1); // invalid reply
    box.plan=LONG((unsigned(box.sequence)<<3)|6);
    load42::publish();jobCalls=0;
    retail::publishFrame(state,6,2);
    assert(jobCalls==1 && !locked && !drained);
    chainTextures=true;
    for(unsigned grant:{0u,6u}){
        auto exits=load42::extra[load42::Empty];
        readyBatches=24;
        unsigned frames=0;
        while(readyBatches && frames<24){frame(grant,125);++frames;}
        assert(frames==(grant?4u:24u) && drained==24 && !readyBatches && !locked);
        assert(load42::extra[load42::Empty]-exits==frames);
        drained=0;
    }
    auto inputs=load42::extra[load42::InputExit];
    readyBatches=10;interruptAt=1;
    assert(frame(6,125)==1 && drained==1 && readyBatches==9 && !locked);
    assert(load42::extra[load42::InputExit]==inputs+1);
    interruptAt=UINT_MAX;
    assert(frame(0,125)==1 && drained==2 && readyBatches==8 && !locked);
    chainTextures=false;
    memset(fakeManager+0xdc,0,sizeof(fakeManager)-0xdc);
    drained=0;
    // The last job makes the slot publishable. An idle pump still backs
    // off, while productive passes need only one lock visit per batch.
    auto blocked=&blockedDrain;
    memcpy(&retail::drainTextures,&blocked,sizeof(blocked));
    auto slot=fakeManager+0xdc+4;
    *slot=1;
    auto pending=retail::pending(fakeManager+0xdc);
    slot[4]=1;
    auto replaced=retail::pending(fakeManager+0xdc);
    assert(memcmp(&pending,&replaced,sizeof(pending)));
    auto waits=load42::extra[load42::WaitCount];
    readyBatches=unblockAt=24;
    assert(frame(0,125)==24 && !readyBatches && drained==24 && !locked && !*slot);
    assert(load42::extra[load42::WaitCount]==waits);
    *slot=1;drained=0;readyBatches=0;unblockAt=2;
    assert(frame(0)==2 && drained==17 && !*slot && !locked);
    *slot=1;drained=0;unblockAt=12;
    assert(frame(0)==12 && drained==162 && !*slot && !locked);
    *slot=1;drained=0;readyBatches=1024;unblockAt=1025;
    assert(frame(6)==512 && drained==512 && !locked && *slot);
    *slot=1;drained=0;readyBatches=24;interruptAt=1;
    assert(frame(6)==1 && drained==1 && readyBatches==23 && !locked);
    // Automatic load window with an outstanding decode. Never hold the
    // manager while yielding or consume the next pump after input arrives.
    retail::burstOverride=UINT_MAX;
    retail::configuredBurst=false;
    assert(!retail::decodeDelay(0,312) && retail::decodeDelay(1,312)==19 &&
           retail::decodeDelay(16,312)==312 && retail::decodeDelay(159,312)==312);
    readyBatches=0;drained=0;unblockAt=5;interruptAt=19;
    assert(frame(0,125)==2 && drained==19 && !locked && *slot);
    interruptAt=UINT_MAX;
    drained=0;unblockAt=3;
    assert(frame(0,125)==3 && drained==33 && !locked && !*slot);
    retail::configuredBurst=configured;
    retail::burstOverride=16;
    puts("PASS paced decode, interrupted after 19 checks and resumed at native completion");
    *slot=0;drained=0;
    auto normal=&drainMock;
    memcpy(&retail::drainTextures,&normal,sizeof(normal));
    puts("PASS dependent slot 24 jobs in 24 drains with zero idle waits, idle backoff and input");
    puts("PASS alternating 24 jobs and 24 textures, 24 vs 4 frames at +6, single exit and input");
    load42::detach(&box);
    assert(frame(6)==1);
    retail::jobPump=nullptr;
    load42::retire();load42::enabled=false;
    puts("PASS EA45 synthetic chain 24 batches, 24 vs 8 frames at +2, 125ms loading budget follow-ups, stale/empty/phase/detach");
}
static void frameTests(){
    // This queue belongs to the standalone test process. Posted messages
    // must interrupt the optional wait without removal or dispatch.
    MSG msg{};
    PeekMessageW(&msg,nullptr,0,0,PM_NOREMOVE);
    for(UINT id:{WM_COMMAND,WM_LBUTTONDOWN,WM_MOUSEMOVE,WM_LBUTTONUP,WM_KEYDOWN,
                 WM_KILLFOCUS,WM_SETFOCUS}){
        assert(PostThreadMessageW(GetCurrentThreadId(),id,0x77,0x88));
        assert(retail::pendingInput() && retail::inputWait(1));
        assert(PeekMessageW(&msg,HWND(-1),id,id,PM_REMOVE) && msg.message==id &&
               msg.wParam==0x77 && msg.lParam==0x88);
    }
    assert(retail::frameSlice(6,2,0)==8 && retail::frameSlice(6,2,13)==3 &&
           retail::frameSlice(6,2,16)==2 && retail::frameSlice(6,25,0)==25 &&
           retail::frameSlice(4,2,0)==2);
    puts("PASS menu, drag, pause key, focus loss and return queued intact, optional budget 8/16ms");
    retail::burstOverride=160;
    assert(retail::effectiveBurstMs(2)==160 && retail::effectiveBurstMs(4)==16);
    assert(retail::frameSlice(6,2,150)==8);
    retail::eaLoading=false;
    assert(retail::effectiveBurstMs(6)==16);
    retail::eaLoading=true;
    retail::burstOverride=16;
    retail::yieldToInput=inputMock;
    retail::loadTime=[](){return 0u;};
    retail::burstTimeout=&retail::noWait;
    auto enter=&enterMock;
    auto leave=&leaveMock;
    auto run=&pumpMock;
    auto drain=&drainMock;
    auto update=&graphicMock;
    memcpy(&retail::enterTextures,&enter,sizeof(enter));
    memcpy(&retail::leaveTextures,&leave,sizeof(leave));
    memcpy(&retail::drainTextures,&drain,sizeof(drain));
    memcpy(&retail::pump,&run,sizeof(run));
    memcpy(&retail::graphicsUpdate,&update,sizeof(update));
    retail::textureManager=managerMock;
    retail::textureVtable=123;
    memcpy(fakeManager,&retail::textureVtable,4);
    InterlockedExchangePointer(&sdkTerrain,state);
    state[0x78]=6;
    retail::graphics(state,nullptr,0.125f,0.002f);
    assert(graphicsSeconds==0.002f);
    retail::frameThread=true;
    retail::graphics(state,nullptr,0.125f,0.002f);
    assert(graphicsSeconds==0.008f);
    state[0x78]=4;
    retail::graphics(state,nullptr,0.125f,0.002f);
    assert(graphicsSeconds==0.002f);
    state[0x78]=6;
    retail::publishFrame(state,6,2);
    assert(pumped==1 && !drained && !locked);
    dispatchTests();
    unsigned tail=20;
    memcpy(fakeManager+0xdc+0x5c,&tail,4);
    pumped=0;
    load42::enabled=true;
    load42::phase(6,true,false);
    {load42::Segment frame(load42::Completion);retail::publishFrame(state,6,2);}
    assert(pumped==5 && drained==5 && !locked);
    assert(load42::extra[load42::Changed]==5 && load42::extra[load42::FrameCalls]==1);
    load42::phase(4,true,false);
    load42::retire();load42::enabled=false;
    printf("CASE publication %u %u\n",pumped,drained);
    tail+=4;
    memcpy(fakeManager+0xdc+0x5c,&tail,4);
    stopOnPump=true;
    retail::publishFrame(state,6,2);
    assert(pumped==6 && drained==5 && !locked && !retail::publishing);
    stopOnPump=false;state[0x78]=6;
    inputQueued=true;expectedBudget=2;
    retail::graphics(state,nullptr,0.125f,0.002f);
    assert(graphicsSeconds==0.002f);
    retail::publishFrame(state,6,2);
    assert(pumped==7 && drained==5 && !locked && !retail::publishing);
    inputQueued=false;expectedBudget=8;interruptAt=6;
    tail+=4;memcpy(fakeManager+0xdc+0x5c,&tail,4);
    retail::publishFrame(state,6,2);
    assert(pumped==8 && drained==6 && !locked && !retail::publishing);
    interruptAt=UINT_MAX;
    retail::publishFrame(state,6,2);
    assert(pumped==9 && drained==7 && !locked && !retail::publishing);
    retail::loadTime=delayedLock;
    fakeTime=UINT_MAX-80;
    retail::publishFrame(state,6,2);
    assert(pumped==10 && drained==7 && !locked && !retail::publishing);
    retail::loadTime=retail::loadMillis;
    for(unsigned failure:{UINT_MAX,UINT_MAX-1}){
        lockFailure=failure;
        retail::publishFrame(state,6,2);
        assert(!locked && !retail::publishing && drained==7);
    }
    lockFailure=0;leaveCityOnLock=true;
    retail::publishFrame(state,6,2);
    assert(!locked && !retail::publishing && drained==7 && !inSdkCity());
    leaveCityOnLock=false;
    puts("PASS SDK32 failed lock and terrain exit never drain the texture queue");
    puts("PASS SDK30 texture lock consumed burst, timer rollover, no extra drain");
    puts("PASS SDK29 input before boost, between rounds and resume");
    for(unsigned phase:{2u,4u,6u}){
        assert(retail::sdk_load_budget(phase,2)==(phase==4?2u:250u));
        assert(retail::sdk_load_budget(phase,300)==300);
        assert(retail::sdk_load_round(phase,511,159,1)==1);
        assert(!retail::sdk_load_round(phase,0,160,0) && !retail::sdk_load_round(phase,512,0,0));
    }
    InterlockedExchangePointer(&sdkTerrain,nullptr);
}

#include "sdk_load_tests.h"
#include "sdk_load_accel_test.h"
#include "sdk_rain_test.h"
#include "sdk_mxcsr_test.h"
#include "sdk_city_test.h"
#include "sdk_transport_pose_test.h"
#include "sdk_traffic_frame_test.h"
#include "sdk_outline_test.h"
#include "sdk_volume_visibility_test.h"
#include "sdk_terrain_band_test.h"
#include "sdk_swarm_test.h"
#include "sdk_post_commands_test.h"
#include "sdk_scene_test.h"
#include "sdk_vertex_growth_test.h"
#include "sdk_save_view_test.h"
#include "sdk_save_bench_test.h"
#include "sdk_web_composition_test.h"
#include "sdk_road_edit_test.h"
#include "sdk_simulation_test.h"
#include "sdk_sim_rules_test.h"
#include "sdk_relax_test.h"
#include "sdk_pools_test.h"
#include "sdk_destinations_test.h"
#include "sdk_scan_test.h"
#include "sdk_vehicle_test.h"
#include "sdk_vehicle_turns_test.h"
#include "traffic64_replay.h"
#include "traffic64_handoff_test.h"
#ifdef OPENSCP_TRAFFIC64
#include "sdk_pedestrian_commute_test.h"
#include "sdk_traffic64_test.h"
#endif
// Exercise the same file-open -> geometry binding path with two existing
// save files. Read metadata only. All generated meshes stay in test storage.
static void bindSave(const wchar_t* name,unsigned share=1){
    Byte file[0x22c]={};
    assert(wcslen(name)<260);
    wcscpy_s(reinterpret_cast<wchar_t*>(file+8),260,name);
    sim16::put(file+4,UINT_MAX);
    sim16::put(file+0x214,1u);
    static HANDLE handle;
    handle=CreateFileW(name,FILE_READ_ATTRIBUTES,FILE_SHARE_READ|FILE_SHARE_WRITE|FILE_SHARE_DELETE,
                       nullptr,OPEN_EXISTING,FILE_ATTRIBUTE_NORMAL,nullptr);
    assert(handle!=INVALID_HANDLE_VALUE);
    struct Adapter {
        static bool __fastcall opened(Byte* f,void*,unsigned,unsigned,unsigned,unsigned){
            sim16::put(f+4,unsigned(handle));
            return true;
        }
    };
    loadtest::mock(files::open,Adapter::opened);
    assert(files::begin(file,nullptr,1,0,share,0));
    assert(bool(files::find(file))==!(share&2));
    files::detach(file);
    CloseHandle(handle);
}
static void saveSwitch(const wchar_t* a,const wchar_t* b,bool mixed){
    if(mixed)saveViewTest::mixed(a,b);
    else saveViewTest::check(a,b);
    bindSave(a);
    auto first=mesh::binding();
    bindSave(a);
    assert(first==mesh::binding() && (first>>32));
    Byte key[]={1,2,3},v[56]={},i[2]={},group[88]={};
    mesh::Geometry io={first,7,0,{key,3},{{v,56},{i,2},{group,88}}};
    v[4]=91;
    assert(mesh::sdk_mesh_reload(&io,true));
    ++io.epoch;
    assert(mesh::sdk_mesh_reload(&io,false));
    assert(mesh::sdk_mesh_bound(&io,true,88));
    bindSave(b,3);
    assert(first!=mesh::binding() && !mesh::sdk_mesh_reload(&io,true));
    auto unbound=mesh::binding();
    bindSave(b);
    assert(unbound!=mesh::binding());
    puts("PASS P0 native-only save read retires previous geometry binding");
    assert(first!=mesh::binding());
    assert(!mesh::sdk_mesh_reload(&io,true) && !mesh::sdk_mesh_bound(&io,true,88));
    io.epoch=mesh::binding()+1;
    v[4]=17;
    assert(!mesh::sdk_mesh_bound(&io,false,88) && !mesh::sdk_mesh_reload(&io,false) && v[4]==17);
    bindSave(a);
    io.epoch=mesh::binding()+2;
    assert(mesh::sdk_mesh_reload(&io,false) && v[4]==91);
    puts("PASS SDK32 A-B-A save isolation, late store rejection and disk readback");
}
static unsigned verifySunMotion(Byte* data,bool enabled){
    assert(sunMotion::matches(data));
    for(unsigned at:{0x282769u,0x282783u,0x282798u,0x2827b2u,0x2827ebu,0x2827efu,
                     0x282811u,0x28281fu,0x282864u,0x9248c8u,0x985198u,0x984cdcu}){
        data[at]^=1;
        assert(!sunMotion::matches(data));
        data[at]^=1;
    }
    unsigned count=0;
    for(const auto& p:patches)if(p.site==data+sunMotion::scaleOperand){
        ++count;
        assert(p.before==Bytes(p.site,p.site+4) && p.after.size()==4);
        auto factor=[&](const Bytes& operand){
            unsigned address=word(operand.data());
            assert(address==0xd85198 || address==0xd84cdc);
            float value;
            memcpy(&value,data+(address-0x400000),4);
            return value;
        };
        const float oldScale=factor(p.before),scale=factor(p.after);
        assert(oldScale==20.f && scale==1.f);
        auto sky=[](float h,float multiplier){
            const float whole=float(unsigned(h));
            return whole+(std::min)(1.f,(h-whole)*multiplier);
        };
        assert(sky(12.25f,oldScale)==13.f && sky(12.75f,oldScale)==13.f);
        // Sample each game second. Equal times (pause), larger strides
        // (fast forward) and midnight must not depend on frame history.
        for(unsigned step:{1u,8u,60u}){
            float last=-1.f;
            for(unsigned t=0;t<86400;t+=step){
                float hour=(float(t)/86400.f)*24.f;
                float value=sky(hour,scale);
                assert(value==hour && value>last);
                if(t==45000)assert(sky(hour,scale)==value && value==12.5f);
                last=value;
            }
            assert(sky(0.f,scale)==0.f && last<24.f);
        }
        puts("PASS EA solar clock: 24h, second/minute strides, midnight and EA operands");
    }
    assert(sunMotion::smoothMatches(data));
    for(unsigned at:{sunMotion::updateEntry,sunMotion::setSunDirRva,sunMotion::getDaySkyRva+10}){
        data[at]^=1;
        assert(!sunMotion::smoothMatches(data));
        data[at]^=1;
    }
    for(const auto& p:patches)if(p.site==data+sunMotion::updateEntry){
        assert(p.after.size()>=5 && p.after[0]==0xe9);
        assert(unsigned(p.site)+5+word(p.after.data()+1)==unsigned(&sunMotion::updateSunSky));
        ++count;
    }
    // Verify continuous 24h slerp across all 86,400 sim-seconds: zero hourly lurches,
    // strict z < 0 throughout below-horizon flip hours (04:00..05:00 & 22:00..23:00),
    // and mod-safety schedule gate.
    {
        float prev[3]{},cur[3]{};
        sunMotion::sampleRetailSun(0.f,prev);
        double maxDayStepDeg=0.0;
        auto chordDeg=[](const float a[3],const float b[3]){
            const double dx=double(a[0])-double(b[0]);
            const double dy=double(a[1])-double(b[1]);
            const double dz=double(a[2])-double(b[2]);
            const double half=(std::min)(1.0,0.5*std::sqrt(dx*dx+dy*dy+dz*dz));
            return 2.0*std::asin(half)*57.29577951308232;
        };
        for(unsigned sec=1;sec<86400;++sec){
            const float t=float(sec)/86400.f;
            const unsigned hr=sec/3600u;
            sunMotion::sampleRetailSun(t,cur);
            const float len=std::sqrt(cur[0]*cur[0]+cur[1]*cur[1]+cur[2]*cur[2]);
            assert(std::abs(len-1.f)<1e-4f);
            if(hr==4 || hr==22)assert(cur[2]<0.f);
            const double deg=chordDeg(prev,cur);
            if((hr>=6 && hr<=20) || hr<=2){
                if(deg>maxDayStepDeg)maxDayStepDeg=deg;
            }
            memcpy(prev,cur,sizeof(prev));
        }
        assert(maxDayStepDeg<0.006);
        // Check exact integer hour continuity (k/24 - eps vs k/24 + eps).
        for(unsigned hr=1;hr<24;++hr){
            float a[3]{},b[3]{};
            const float t0=float(hr)/24.f;
            sunMotion::sampleRetailSun(t0-1e-5f,a);
            sunMotion::sampleRetailSun(t0+1e-5f,b);
            assert(chordDeg(a,b)<0.08);
        }
        // Mod-safety check: accepts retail schedule, rejects opposite-hemisphere custom sun.
        float noon[3]{},anti[3]{};
        sunMotion::sampleRetailSun(0.5f,noon);
        anti[0]=-noon[0];anti[1]=-noon[1];anti[2]=-noon[2];
        assert(sunMotion::retailScheduleMatch(sunMotion::retailSun[12],noon,0.5f,false,noon));
        assert(!sunMotion::retailScheduleMatch(anti,noon,0.5f,false,noon));
        puts("PASS continuous 24h slerp sun: <0.006 deg/s, zero hourly jumps, below-horizon flips masked, mod-safe");
    }
    assert(count==(enabled?2u:0u));
    return count;
}

static unsigned verifyShadowTune(Byte* data,bool enabled){
    namespace st=city12::shadowTune;
    assert(st::matches(data));
    for(unsigned at:{st::cascadeCountCall,st::detailLayerCall,st::beginRenderEntry,st::meshFrustumCall}){
        data[at]^=1;
        assert(!st::matches(data));
        data[at]^=1;
    }
    unsigned count=0;
    for(const auto& p:patches){
        if(p.site==data+st::cascadeCountCall){
            assert(p.after.size()==5 && p.after[0]==0xe8 &&
                   unsigned(p.site)+5+word(p.after.data()+1)==unsigned(&st::cascadeCount));
            ++count;
        }else if(p.site==data+st::detailLayerCall){
            assert(p.after.size()==5 && p.after[0]==0xe8 &&
                   unsigned(p.site)+5+word(p.after.data()+1)==unsigned(&st::enableDetailShadow));
            ++count;
        }else if(p.site==data+st::meshFrustumCall){
            assert(p.after.size()==5 && p.after[0]==0xe8 &&
                   unsigned(p.site)+5+word(p.after.data()+1)==unsigned(&st::meshFrustumKeep));
            ++count;
        }else if(p.site==data+st::beginRenderEntry){
            assert(p.after.size()>=5 && p.after[0]==0xe9 &&
                   unsigned(p.site)+5+word(p.after.data()+1)==unsigned(&st::beginRender));
            ++count;
        }
    }
    const auto b0=st::biasForRadius(128.f),b1=st::biasForRadius(256.f),
               b2=st::biasForRadius(512.f),b3=st::biasForRadius(2048.f);
    assert(b0.depthBias<b1.depthBias && b1.depthBias<b2.depthBias && b2.depthBias<b3.depthBias);
    assert(b0.slopeBias<b1.slopeBias && b1.slopeBias<b2.slopeBias && b2.slopeBias<b3.slopeBias);
    assert(b0.depthBias<=0.0003f && b3.depthBias<0.001f);
    const float cam[3]={0.f,0.f,0.f},nearCaster[3]={-40.f,20.f,0.f},farCaster[3]={600.f,0.f,0.f};
    assert(st::keepShadowCaster(cam,nearCaster,15.f));
    assert(!st::keepShadowCaster(cam,farCaster,15.f));
    assert(st::keepShadowCaster(cam,farCaster,100.f));
    assert(count==(enabled?4u:0u));
    puts("PASS shadowTune: 4-cascade Ultra, C1 detail layer, per-cascade bias table, 512 m shadow caster keep");
    return count;
}

template<class Check>
static void verifyRouteEntries(Check entry){
    entry(0x1621e0,0x49f2ec,city14::enqueue);
    entry(0x162110,0x49f4b7,city12::pop);
    entry(0x162150,0x49f2cd,city12::remove);
    entry(0x162190,0x49f2ba,city12::change);
    entry(0x20a2a0,0x49f0d5,city12::neighbors);
    entry(0x49ffb0,0x926b5c,city12::road_edit::resize);
    entry(0x49ee20,0x926b54,routes18::choice);
    entry(0x49ee80,0x49f85e,routes18::fill);
    entry(0x49eea0,0x49f877,routes18::construct);
    entry(0x49f300,0x926b50,routes18::pairUpdate);
    entry(0x49f410,0x32429a,routes18::demandUpdate);
    entry(0x49f480,0x926b44,routes18::frontier);
    entry(0x49f5e0,0x926b48,routes18::junctionUpdate);
    entry(0x49eed0,0x926b58,routes18::filter);
    entry(0x49f020,0x49f325,routes18::relax);
}
// Inspect the detached plan as data. A matching total alone cannot tell
// whether the intended dispatch targets were selected.
static void verifyP0Entries(Byte* base,bool enabled){
#ifdef OPENSCP_TRAFFIC64
    assert(routes18::owner46::setLayout(base));
#endif
    auto entry=[&](unsigned rva,unsigned source,auto handler,bool selected=true){
        // Check the incoming EA call or vtable slot before the adapter jump.
        // The detached fixture uses the preferred image base for table slots.
        if(source<9363456){
            assert(base[source]==0xe8 && target(base+source)==base+rva);
        }else assert(word(base+source)==0x400000+rva);
        unsigned matches=0;
        for(const auto& p:patches)if(p.site==base+rva){
            assert(p.after.size()>=5 && p.after[0]==0xe9);
            assert(unsigned(p.site)+5+word(p.after.data()+1)==unsigned(handler));
            ++matches;
        }
        assert(matches==unsigned(enabled && selected));
    };
    entry(0x1e9b90,0x9208d8,sim16::beginFrame);
    entry(0x1e54d0,0x1e9c7c,sim16::update);
    const bool originalEnabled=enabled;
    enabled=enabled && !trafficMode::bypass;
    verifyRouteEntries(entry);
    entry(0x43b630,0x43e654,pools32::regular);
    entry(0x3203a0,0x926b98,pools32::all);
    entry(0x3240a0,0x926c2c,city12::road_edit::refresh);
    entry(0x31ec00,0x926c28,pools32::capacityDelta);
    entry(0x3275a0,0x3291cc,destinations35::current);
    entry(0x36fcd0,0x324329,city14::findAgent);
    entry(0x43b6b0,0x324243,city14::share);
    entry(0x320a60,0x32e570,vehicles30::nextLane,vehicles30::enabled());
    entry(0x334b80,0x33604c,vehicles30::prepass,vehicles30::enabled());
    enabled=originalEnabled;
    entry(0x4076d0,0x92a8bc,mesh::road);
    entry(0x409bb0,0x92a8ec,mesh::junction);
    entry(0x5bf60,0x8fdae4,retail::graphics);
    entry(0x16cd0,0x8f9800,retail::complete);
    entry(0xfb0f0,0xfb52e,textures::drain);
    entry(0xfa260,0x9058e8,textures::hasPending);
    entry(0xfa7a0,0xfab21,textures::cancelAll);
    entry(0xfa730,0xfa92e,textures::destroy);
    entry(0xfbf80,0xfc3db,textures::force);
    entry(0x4e9260,0x92f464,files::begin);
    entry(0x4e93a0,0x92f430,files::end);
    entry(0x4e9630,0x92f448,files::consume);
    entry(0x4e9510,0x92f43c,files::position);
    entry(0x4e95a0,0x92f440,files::reposition);
    entry(0x103910,0x905c44,retail::begin);
    entry(0x103a10,0x905c30,retail::read);
    entry(0x103ac0,0x905c18,retail::finish);
    entry(0x4b8720,0x4b95fc,retail::sample);
    entry(0x11e550,0x11f217,retail::inside);
    entry(0x11f1d0,0x11f3c5,retail::clip);
    if(enabled){
        assert(unsigned(sim16::totals)==unsigned(base+0x1de850));
        assert(unsigned(sim16::setClock)==unsigned(base+0x1d0110));
        assert(retail::frameReturn==base+0x1b695);
        assert(retail::burstTimeout==&retail::noWait && word(retail::burstTimeout)==0);
        assert(word(retail::lockTimeout)==UINT_MAX);
    }
    puts("PASS P0 45 EA callers or table slots, adapter destinations and fallback selection");
}
// Detached owner only. Exercise the actual file window as the boundary
// advances. No game process or package mutation is needed.
static void replayIntervals(const wchar_t* path){
    saveViewTest::bindReader();
    static load42::Mailbox box={};
    load42::enabled=true;
    for(unsigned rounds:{241u,291u,1025u}){
        Byte f[0x22c]={};
        sim16::put(f+4,UINT_MAX);sim16::put(f+0x214,1u);
        assert(!wcscpy_s(reinterpret_cast<wchar_t*>(f+8),260,path));
        assert(files::begin(f,nullptr,1,0,1,0));
        std::ifstream raw(path,std::ios::binary);
        Byte expected[4096],out[4096];
        load42::phase(0,true,false);
        load42::world();
        load42::phase(6,true,false);
        for(unsigned i=0;i<rounds;++i){
            if(i==12)load42::attach(&box);
            {load42::Segment dispatch(load42::Completion);}
            {load42::Segment lots(load42::Lot);}
            assert(raw.read(reinterpret_cast<char*>(expected),sizeof(expected)));
            assert(files::consume(f,nullptr,out,sizeof(out))==sizeof(out));
            assert(!memcmp(expected,out,sizeof(out)));
            if(i%2)load42::add(load42::UiSkipped);
            load42::phase(6,true,false);
        }
        load42::phase(0,false,true);
        auto d=box.words+192;
        assert(d[32]==(std::min)(rounds,1024u) && d[33]==rounds-d[32]);
        assert(d[8] && d[8]==d[24] && d[9]>=rounds*sizeof(out) && !d[37] && d[36]);
        load42::Tick elapsed=0;
        for(unsigned i=0;i<d[32];++i){
            auto g=box.rows[i];
            assert((g.flags&3)==(i+1==rounds?3u:1u));
            assert(bool(g.flags&16)==bool(i%2) && g.skip<=g.elapsed);
            elapsed+=g.elapsed;
        }
        assert(elapsed<=box.words[101] && (d[33] || elapsed==box.words[101]));
        printf("PASS EA44 %u gaps, %llu refills, %llu coalesced, overflow %llu\n",
               rounds,d[8],d[36],d[33]);
        load42::retire();
        assert(files::end(f,nullptr));
    }
    load42::enabled=false;
}
// Like the legacy replay, use a non-executable PE copy only. The two
// terrain entries on stock maps are the lifetime guard for the route heap.
static int verifyNativeProfile(Byte* data,const wchar_t* mode){
    bool stock=mode[0]==L's';
    if(!stock && mode[0]!=L'm')return 13;
    if(stock)mapEnvironments.clear();
    // Two hex digits distinguish sky bit 0x10 from the damage suffix 'd'.
    unsigned mask=0;
    for(int i=0;i<2;++i){
        const auto c=*++mode;
        if(c>=L'0' && c<=L'9')mask=mask*16+c-L'0';
        else if(c>=L'a' && c<=L'f')mask=mask*16+c-L'a'+10;
        else return 14;
    }
    --mode;
    if(mask>63)return 14;
    const bool sky=(mask&16)!=0;
    const bool routes=(mask&1)!=0,solar=(mask&2)!=0;
    bool damagedSun=false;
    if(mode[2]==L'r')data[0x49f020]^=1; // final route entry
    else if(mode[2]==L'd'){damagedSun=true;data[0x2827ef]^=1;}
    else if(mode[2] && mode[2]!=L'p' && mode[2]!=L'q')return 15;
    const unsigned tier=mode[2]==L'q'?unsigned(wcstoul(mode+3,nullptr,10)):2u;
    const unsigned gain=mode[2]==L'p'?unsigned(wcstoul(mode+3,nullptr,10)):100u;
    nativeProfile::configure(L"OpenSCP-map-runtime.ini");
    assert(!nativeProfile::legacy() && !trafficMode::assisted);
    prepare(data);
    assert(!sdkMaterialsEnabled() && !sdkCityActive() && needsContour()==(!stock || (mask&60)!=0));
    assert(nativeProfile::accepted==((mask&3)*4+((mask&12)>>2)*64+(sky?1u<<18:0)+((mask&32)?1u<<20:0)));
    assert(sdkSelectedMaterials()==(mask>>2));
    assert(sdkFacadeTier()==((mask&32)?tier:0u));
    assert(sdkSwellPercent()==((mask&4)?gain:0u));
    assert(!load42::enabled && !city12::road_edit::transport);
#ifdef OPENSCP_TRAFFIC64
    assert(!traffic37::activeSession && !ReadAcquire(&traffic37::enabled));
#endif
    unsigned matched=0;
    verifyRouteEntries([&](unsigned rva,unsigned,auto handler){
        unsigned found=0;
        for(auto& p:patches)if(p.site==data+rva){
            assert(p.after.size()>=5 && p.after[0]==0xe9);
            assert(unsigned(p.site)+5+word(p.after.data()+1)==unsigned(handler));
            ++found;
        }
        assert(found==unsigned(routes));
        matched+=found;
    });
    assert(matched==(routes?15u:0u));
    unsigned solarSites=0;
    if(damagedSun){assert(!solar && !sunMotion::matches(data));}
    else solarSites=verifySunMotion(data,solar);
    const unsigned base=stock?((routes || sky)?2u:0u):21u;
    assert(patches.size()==base+matched+solarSites);
    if(stock && !routes && !sky)assert(!codeUsed);
    for(size_t i=0;i<patches.size();++i){
        const auto& p=patches[i];
        for(size_t j=0;j<i;++j)assert(retail::separate(p.site,p.before.size(),patches[j].site,patches[j].before.size()));
        if(i<base)printf("baseline %x %u\n",unsigned(p.site-data),unsigned(p.before.size()));
    }
    if(routes)verify18::check();
    printf("PASS native profile maps=%u routing=%u solar=%u materials=%u swell=%u prepared=%u\n",
        unsigned(mapEnvironments.size()),matched,unsigned(solar),sdkSelectedMaterials(),sdkSwellPercent(),unsigned(patches.size()));
    return 0;
}

static int replayImage(int argc,wchar_t** argv);
int wmain(int argc,wchar_t** argv){
    _set_error_mode(_OUT_TO_STDERR);
#ifdef OPENSCP_SCENE111
    if(argc==2 && !wcscmp(argv[1],L"--fixed-ultra")){
        assert(sdkFacadeTier()==3);
        nativeProfile::configure(L"OpenSCP-map-runtime.ini");
        assert(nativeProfile::legacy() && sdkFacadeTier()==3 && !sdkSelectedMaterials());
        puts("PASS fixed EA Ultra before and after bootstrap");
        return 0;
    }
#endif
    if(argc==4 && !wcsncmp(argv[3],L"native-",7))return replayImage(argc,argv);
    if(argc==3 && !wcscmp(argv[1],L"--ea44-gaps")){replayIntervals(argv[2]);return 0;}
#ifdef OPENSCP_TRAFFIC64
    if(argc==3 && !wcscmp(argv[1],L"--ea41-study"))return test37::run(argv[2],true);
    if(argc==3 && !wcscmp(argv[1],L"--ea54-test"))return test37::run(argv[2],false,true);
    if(argc==3 && !wcscmp(argv[1],L"--ea61-test"))return test37::runEa61(argv[2]);
    if(argc==3 && !wcscmp(argv[1],L"--traffic-scale"))return test37::scale::run(argv[2]);
    if(argc==3 && !wcscmp(argv[1],L"--traffic-growth"))return test37::scale::runGrowth(argv[2]);
    if(argc==3 && !wcscmp(argv[1],L"--traffic-fleet"))return test37::fleet::run(argv[2]);
    if(argc==2 && !wcscmp(argv[1],L"--traffic-queues"))return test37::fleet::queues();
    if(argc==2 && !wcscmp(argv[1],L"--traffic-sharing"))return test37::sharing::run();
    if(argc==2 && !wcscmp(argv[1],L"--traffic-pools"))return test37::sharing::run(true);
    if(argc==2 && !wcscmp(argv[1],L"--traffic-heap"))return test37::sharing::queues();
    if(argc==3 && (!wcscmp(argv[1],L"--ea37-test") || !wcscmp(argv[1],L"--ea39-test")))return test37::run(argv[2]);
#endif
    if(argc==3 && !wcscmp(argv[1],L"--save-bench"))return saveBench::run(argv[2]);
    if(argc==2 && !wcscmp(argv[1],L"--traffic64-handoff"))return handoff64::run();
    if(argc==2 && !wcscmp(argv[1],L"--traffic64-replay"))return runTraffic64Replay();
    if(argc==2 && !wcscmp(argv[1],L"--traffic-bench")){verifyScan36::run(true);return 0;}
    if(argc==3 && !wcscmp(argv[1],L"--rain-test"))return rainTest::replay(argv[2]);
    if(argc==3 && !wcscmp(argv[1],L"--package-replay")){
        loadtest::packageReplay(argv[2]);
        loadAccelTest::replayRefpack(argv[2]);
        return 0;
    }
#ifdef OPENSCP_SKYLINE_MEMORY
    if(argc==4 && !wcscmp(argv[1],L"--ea62-switch")){
        load42::enabled=true;
        files::releaseIdle(true);
        load42::phase(0,true,false);
        saveViewTest::mixed(argv[2],argv[3]);
        assert(load42::extra[load42::LargeAttempts]==8);
        assert(load42::extra[load42::SnapshotLarge]==0);
        assert(load42::extra[load42::SnapshotMemory]==8);
        assert(load42::words[load42::Views]==8);
        assert(load42::extra[load42::SnapshotReused]==7);
        printf("PASS EA62 switched saves: 8 large native + 8 cached, largest %llu bytes\n",
               load42::extra[load42::MaxDecodedSeen]);
        return 0;
    }
#endif
    if(argc==4 && !wcscmp(argv[1],L"--ea43-saves")){
        load42::enabled=true;
        load42::phase(0,true,false);
        saveViewTest::mixed(argv[2],argv[3],true);
        assert(load42::words[load42::Views]==16);
        assert(load42::extra[load42::SnapshotLarge]==8);
        assert(load42::extra[load42::SnapshotReused]==14);
        printf("PASS EA43 large + normal EGB, decoded peak %llu, 16 snapshots, 14 reused\n",
               load42::extra[load42::MaxDecodedSeen]);
        return 0;
    }
    if(argc==4 && (!wcscmp(argv[1],L"--save-switch") || !wcscmp(argv[1],L"--mixed-switch"))){
        wchar_t root[MAX_PATH]={};
        const auto len=GetEnvironmentVariableW(L"OPENSCP_MESH_TEST_ROOT",root,MAX_PATH);
        if(!len || len>=MAX_PATH || !SetEnvironmentVariableW(L"LOCALAPPDATA",root))return 10;
        saveSwitch(argv[2],argv[3],!wcscmp(argv[1],L"--mixed-switch"));
        return 0;
    }
    if(argc==3 && !wcscmp(argv[1],L"--mesh-test")){
        const wchar_t name[]=LR"(Games\abcd\1\1026\state_file_36553_1797867742090.egb)";
        unsigned info[]={1,2,3,4,5,6};
        sdk_mesh_source(name,_countof(name)-1,info);
        Byte key[]={7,8,9},v[56]={},i[2]={};
        mesh::Geometry io={mesh::binding(),0,0,{key,3},{{v,56},{i,2},{}}};
        if(!wcscmp(argv[2],L"write")){
            v[4]=88;
            assert(mesh::sdk_mesh_reload(&io,true));
        }else{
            assert(mesh::sdk_mesh_reload(&io,false) && v[4]==88);
            assert(mesh::sdk_mesh_reload(&io,true));
            auto old=io.epoch;
            ++info[1];sdk_mesh_source(name,_countof(name)-1,info);
            assert(!mesh::sdk_mesh_reload(&io,true));
            io.epoch=mesh::binding()+1;
            assert((io.epoch>>32)!=(old>>32));
            assert(!mesh::sdk_mesh_reload(&io,false));
        }
        return 0;
    }
    // Synthetic request sweep, with isolated, idle 4/8 KiB buffers.
    // Counts exact-size misses, without issuing any graphics commands.
    vertexPool::Entry big{state,8192,0,nullptr,nullptr};
    vertexPool::Entry smallerBuffer{state,4096,0,nullptr,&big};
    unsigned misses=0,remaining=0;
    for(unsigned bytes=256;bytes<=12288;bytes+=256){
        auto match=[](unsigned n){return n==4096 || n==8192;};
        misses+=!match(bytes);
        remaining+=!match(vertexPool::request(&smallerBuffer,bytes));
    }
    assert(misses==46 && remaining==16);
    printf("COUNT vertex_misses %u %u\n",misses,remaining);
    printf("COUNT quad_batches %u %u\n",(16383u/quadUpload::span)+1,(16383u/quadUpload::capacity)+1);
    // Verify generic particle direction binary search for >16 bins without OOB reads.
    {
        for(unsigned bins:{15u,32u,64u}){
            std::vector<float> thr(bins);
            for(unsigned k=0;k<bins;++k)thr[k]=-2.f+4.f*float(k+1)/float(bins+1);
            float axis[3]={1.f,0.f,0.f};
            city12::Job j{};
            j.axis=axis;j.bins=bins;j.thresholds=thr.data();
            for(int s=-20;s<=20;++s){
                axis[0]=s<0?-0.25f:0.25f;axis[1]=float(s)*0.1f;
                const float x=axis[0],y=axis[1];
                float t=y/(y*y+x*x+0.00001f)+1.f;
                if(x<0)t=-t;
                unsigned exp=0;
                while(exp<bins && t>thr[exp])++exp;
                const float want=exp==bins?0.f:float(exp);
                assert(city12::direction(j,0)==want);
            }
        }
        puts("PASS particle direction generic binary search (15, 32, 64 bins, exact lower_bound)");
    }
    tests();
    frameTests();
    loadTests();
    loadAccelTest::check();
    fpTest::checkMxcsrPolicy();
    compositionTest::check();
    sceneTest::check();
    poseTest::check();
    trafficTest::check();
    outlineTest::check();
    volumeTest::check();
    bandTest::check();
    swarmTest::check();
    postTest::check();
    verify12::check();
    verify13::check();
    verify16::check();
    verifySimRules::check();
    verify18::check();
    verifyPools::check();
    verifyDestinations::check();
    verifyScan36::run(false);
    verifyVehicles::run();
    verifyTurns::check();
#ifdef OPENSCP_TRAFFIC64
    verifyCommute::run();
#endif
    puts("PASS x86 stream, dispatch, locked texture rounds, phase exit, road and clipping");
    if(argc==1)return 0;
    return replayImage(argc,argv);
}
static int replayImage(int argc,wchar_t** argv){
    if(argc>4)return 9;
    try {
        std::wstring dir=std::wstring(argv[1])+L"\\";
        discoverMaps(dir+L"SimCityData\\");
        if(mapEnvironments.empty())throw std::runtime_error("missing map");
        std::ifstream f((dir+L"SimCity\\SimCity.exe").c_str(),std::ios::binary);
        const bool ea=argc>=3;
        const unsigned size=ea?0xc6e000:0xc6d000;
        auto data=static_cast<Byte*>(VirtualAlloc(nullptr,size,MEM_RESERVE|MEM_COMMIT,PAGE_READWRITE));
        if(!data || !f.read(reinterpret_cast<char*>(data),4096))return 2;
        auto dos=reinterpret_cast<IMAGE_DOS_HEADER*>(data);
        if(dos->e_magic!=IMAGE_DOS_SIGNATURE || unsigned(dos->e_lfanew)>3000)return 3;
        auto nt=reinterpret_cast<IMAGE_NT_HEADERS32*>(data+dos->e_lfanew);
        auto sec=IMAGE_FIRST_SECTION(nt);
        if(nt->Signature!=IMAGE_NT_SIGNATURE || nt->OptionalHeader.SizeOfImage!=size ||
           reinterpret_cast<Byte*>(sec+nt->FileHeader.NumberOfSections)>data+4096)return 4;
        if(ea){
            // Use only the offline reference code and constants as data.
            std::ifstream fixture(argv[2],std::ios::binary);
            fixture.seekg(0x9e5680);
            if(!fixture.read(reinterpret_cast<char*>(data+0x9e5680),16))return 8;
            fixture.seekg(0x9e7be8);
            if(!fixture.read(reinterpret_cast<char*>(data+0x9e7be8),24))return 8;
            fixture.seekg(0x9f751c);
            if(!fixture.read(reinterpret_cast<char*>(data+0x9f751c),4))return 8;
            fixture.seekg(0xa00254);
            if(!fixture.read(reinterpret_cast<char*>(data+0xa00254),12))return 8;
            for(unsigned i=0;i<2;++i){
                const unsigned start=i?9363456:4096, length=i?973891:9355511;
                fixture.seekg(start);
                if(!fixture.read(reinterpret_cast<char*>(data+start),length))return 8;
            }
        }else for(unsigned i=0;i<nt->FileHeader.NumberOfSections;++i,++sec){
            if(sec->VirtualAddress>=size || sec->SizeOfRawData>size-sec->VirtualAddress)return 5;
            f.seekg(sec->PointerToRawData);
            if(!f.read(reinterpret_cast<char*>(data+sec->VirtualAddress),sec->SizeOfRawData))return 6;
        }
        // Only the six absolute constant operands dereferenced by map
        // preparation need rebasing in the non-executable PE copy.
        const unsigned projection=ea?0x2824e3u:0x280c23u, stamp=ea?0x80a68au:0x803d3au;
        for(unsigned at:{projection+2,projection+32,stamp+4,
                         stamp+0x157,stamp+0x18c,ea?0x7f2d98u:0x7ec2a8u}){
            unsigned rva=word(data+at)-0x400000;
            if(rva>size-4)return 7;
            Byte* address=data+rva;
            memcpy(data+at,&address,4);
        }
        if(argc==4 && !wcsncmp(argv[3],L"native-",7))return verifyNativeProfile(data,argv[3]+7);
        const bool stock=argc==4 && !wcscmp(argv[3],L"stock");
        if(stock)mapEnvironments.clear();
        const bool mismatch=argc==4 && !stock;
        if(mismatch)data[0x1e54d0]^=1; // Last SDK entry, private test buffer only.
        sim17::ruleClockCompatible=false;
        city12::road_edit::transport=nullptr;
        trafficMode::configure(L"OpenSCP-map-runtime.ini");
        prepare(data);
        if(ea)verifyP0Entries(data,!mismatch);
        if(ea)poseTest::verify(data,!mismatch && !trafficMode::bypass);
        if(ea)trafficTest::verify(data,!mismatch && !trafficMode::bypass);
        if(ea)verifyTurns::verify(data,!mismatch && trafficMode::assisted);
        if(ea)outlineTest::verify(data,!mismatch);
        if(ea)volumeTest::verify(data,!mismatch);
        if(ea)bandTest::verify(data,!mismatch);
        if(ea)swarmTest::verify(data,!mismatch);
        if(ea)postTest::verify(data,!mismatch);
        if(ea)sceneTest::verify(data,!mismatch);
        if(ea)vertexTest::verify(data,!mismatch);
        if(ea)verify12::quadSites(data,!mismatch);
        if(ea)compositionTest::verify(data,!mismatch);
        if(ea)loadAccelTest::verify(data,!mismatch);
        if(ea && !mismatch){
            assert(city12::shadowLayout(data));
            for(unsigned at:{0x39e3b0u,0x3ad60u,0x38540u}){
                data[at]^=1;assert(!city12::shadowLayout(data));data[at]^=1;
            }
            for(unsigned at:{0x39f41du,0x380e0u,0x37d80u,0x392b0u}){
                data[at]^=1;assert(!city12::shadowLayout(data));data[at]^=1;
            }
            assert(sim17::ruleClockCompatible && bool(city12::road_edit::transport)==!trafficMode::bypass);
            assert(pools32::capacityLayout(data));
            for(unsigned at:{0x31ec30u,0x926c2cu,0x324282u}){
                data[at]^=1;
                assert(!pools32::capacityLayout(data));
                data[at]^=1;
            }
#ifdef OPENSCP_TRAFFIC64
            assert(sim16::split47 && sim16::dispatchMatches47(data));
            data[0x1e9c56]^=1;
            assert(!sim16::dispatchMatches47(data));
            data[0x1e9c56]^=1;
            assert(word(data+0x926e6c)==0x73d7e0 && word(data+0x926c3c)==pools32::vehicleNext);
            puts("PASS EA47 offline dispatcher and distinct pedestrian/vehicle pool layouts");
#endif
            assert(destinations35::matches(data));
            for(unsigned at:{0x3275b2u,0x32924du,0x333980u,0x1e4a87u,0x920a78u}){
                data[at]^=1;
                assert(!destinations35::matches(data));
                data[at]^=1;
            }
            for(unsigned at:{0x43b688u,0x320461u}){
                data[at]^=1;
                assert(!pools32::matches(data));
                data[at]^=1;
            }
            data[0x1d0160]^=1;
            assert(!sim17::matchesRuleClock(data));
            data[0x1d0160]^=1;
            data[0x324243]^=1;
            assert(!city12::road_edit::compatibleTransport(data));
            data[0x324243]^=1;
            puts("PASS SDK30 offline EA clock and transport selection, altered bodies rejected");
        }
        assert(sdkReady==!mismatch);
        const unsigned laneEntry=ea && !mismatch && !trafficMode::bypass && vehicles30::enabled()?2u:0u;
        unsigned movement=0,commuteSlot=0;
#ifdef OPENSCP_TRAFFIC64
        if(ea){
            assert(commute::matches(data));
            for(unsigned at:{0x926dd8u,0x926e38u,0x43b820u,0x43d2a2u}){
                data[at]^=1;assert(!commute::matches(data));data[at]^=1;
            }
            for(const auto& p:patches)if(p.site==data+0x926dd8){
                assert(p.after.size()==4 && word(p.after.data())==unsigned(commute::deliver));
                ++commuteSlot;
            }
            assert(commuteSlot==unsigned(!mismatch && !stock && !trafficMode::bypass && commute::enabled()));
        }
        if(ea && !mismatch && !trafficMode::bypass){
            assert(pedestrian49::matches(data));
            for(unsigned offset:{0x34686fu,0x344a4fu,0x342950u,0x337320u,0x340680u}){
                data[offset]^=1;assert(!pedestrian49::matches(data));data[offset]^=1;
            }
            for(unsigned offset:{0x34686fu,0x344a4fu}){
                bool found=false;
                for(const auto& p:patches)if(p.site==data+offset)found=p.after.size()==5 && p.after[0]==0xe8;
                assert(found);
            }
            movement+=2;
        }
        if(laneEntry){
            assert(vehicles30::motion48::speedMatches(data));
            for(unsigned at:{0x31db30u,0x333adau,0x333b2eu,0x335b19u}){
                data[at]^=1;assert(!vehicles30::motion48::speedMatches(data));data[at]^=1;
            }
            movement+=4;
            namespace s55=vehicles30::motion48::substep55;
            assert(s55::matches(data));
            for(unsigned at:{0x926c1cu,0x33609du,0x43ee20u,0x3264f0u,0x31dce8u,
                             0x325a20u,0x32af70u,0x224b10u}){
                data[at]^=1;assert(!s55::matches(data));data[at]^=1;
            }
            for(const auto& p:patches){
                if(p.site==data+0x33609b){
                    assert(p.after.size()==12 && p.after[0]==0x8b && p.after[1]==0xce &&
                        p.after[2]==0xe8 && unsigned(p.site)+7+word(p.after.data()+3)==unsigned(&s55::sortVehicles));
                    ++movement;
                }
                if(p.site==data+0x32af70){
                    assert(p.after.size()==5 && p.after[0]==0xe8 &&
                        unsigned(p.site)+5+word(p.after.data()+1)==unsigned(&s55::roadSpline));
                    ++movement;
                }
            }
            assert(movement==(trafficMode::bypass?6u:8u));
            for(unsigned offset:{0x336942u,0x33452cu,0x33454fu,0x333adau}){
                bool found=false;
                for(const auto& p:patches)if(p.site==data+offset){
                    found=p.after.size()==5 && p.after[0]==0xe8;
                    if(found && offset==0x333ada)
                        assert(unsigned(p.site)+5+word(p.after.data()+1)==unsigned(&vehicles30::motion48::integrateRetail));
                }
                assert(found);
            }
        }
#endif
        const unsigned solarSites=ea?verifySunMotion(data,!mismatch):0;
        const unsigned shadowTuneSites=ea?verifyShadowTune(data,!mismatch):0;
        unsigned camera=0;
#ifdef OPENSCP_SKYLINE_PHOTO
        if(ea){
            assert(photoCamera::matches(data));
            for(unsigned at:{photoCamera::call,0x288c80u,0x288c9eu,0x288cbbu,0x288ce4u,0x289228u}){
                data[at]^=1;
                assert(!photoCamera::matches(data));
                data[at]^=1;
            }
            for(const auto& p:patches)if(p.site==data+photoCamera::call){
                assert(p.before==Bytes(p.site,p.site+5) && p.after==Bytes(5,0x90));
                ++camera;
            }
            assert(camera==(mismatch?0u:1u));
        }
#endif
        const unsigned ruleSites=ea?verifySimRules::verify(data,!mismatch):0;
        unsigned growthSites=0,captureSites=0;
#ifdef OPENSCP_SKYLINE_MEMORY
        if(ea){
            assert(screenshot::matches(data));
            for(unsigned addr:{0x370c85u,0x3925abu,0x3925f1u,0x3926ebu,0xba20u,0x86430u,0x36880u}){
                data[addr]^=1;
                assert(!screenshot::matches(data));
                data[addr]^=1;
            }
            for(auto site:screenshot::sites)for(const auto& p:patches)if(p.site==data+site.at){
                assert(p.before==Bytes(p.site,p.site+5) && p.after.size()==5 && p.after[0]==0xe8);
                assert(unsigned(p.site)+5+word(p.after.data()+1)==unsigned(site.target));
                ++captureSites;
            }
            assert(captureSites==(!mismatch && !sdk_va::envFlag("OPENSCP_DISABLE_SCREENSHOT_READBACK")?4u:0u));
#ifdef OPENSCP_CAPTURE86
            assert(frame_export::matches(data));
            unsigned keys=0;
            for(auto site:frame_export::keys){
                data[site.at]^=1;
                assert(!frame_export::matches(data));
                data[site.at]^=1;
                for(const auto& p:patches)if(p.site==data+site.at){
                    assert(p.before==Bytes(p.site,p.site+5) && p.after.size()==5 && p.after[0]==0xe8);
                    assert(unsigned(p.site)+5+word(p.after.data()+1)==unsigned(site.target));
                    ++keys;
                }
            }
            assert(keys==(captureSites && !sdk_va::envFlag("OPENSCP_DISABLE_EXTERNAL_CAPTURE")?3u:0u));
            captureSites+=keys;
            // Verify capture wire slot saturation, positive token wraparound, and
            // fail-closed movieKey() (never silently falling back to 32-bit retail AVI).
            {
                using namespace frame_export;
                const LONG prevAvail=InterlockedExchange(&available,1);
                const LONG prevRec=InterlockedExchange(&recording,0);
                const LONG prevTok=InterlockedExchange(&nextSession,0x3ffffffdL);
                const LONG prevHud=InterlockedExchange(&photoHud,0);
                const LONG prevScene=InterlockedExchange(&photoScene,0);
                assert(photo(false) && photo(false) && photo(false) && photo(false));
                assert(!photo(false)); // 5th slot rejected cleanly instead of silent drop
                assert(ReadAcquire(&photoHud)==4);
                InterlockedExchange(&photoHud,0);
                assert(toggle(false) && ReadAcquire(&recording)==0x3ffffffeL);
                assert(toggle(false) && ReadAcquire(&recording)==0);
                assert(toggle(false) && ReadAcquire(&recording)==1); // wrapped cleanly to 1
                assert(toggle(false) && ReadAcquire(&recording)==0);
                assert(toggle(true) && ReadAcquire(&recording)==-2);
                assert(toggle(true) && ReadAcquire(&recording)==0);
                // When external capture is unavailable, resolveMovieKey must NOT fall back to
                // 32-bit retail AVI for a fresh recording, while still allowing an active native
                // movie to stop cleanly.
                InterlockedExchange(&available,0);
                int fakeNative=1;
                assert(resolveMovieKey(&fakeNative,false,false)==nullptr);
                assert(resolveMovieKey(&fakeNative,true,false)==&fakeNative);
                InterlockedExchange(&available,prevAvail);
                InterlockedExchange(&recording,prevRec);
                InterlockedExchange(&nextSession,prevTok);
                InterlockedExchange(&photoHud,prevHud);
                InterlockedExchange(&photoScene,prevScene);
                puts("PASS capture wire: 4-slot CAS saturation, token wraparound, fail-closed AVI guard");
            }
#endif
            puts("PASS EA frame capture call sites and whole-function mismatch guards");
        }
        for(const auto& p:patches)if(p.site==data+0x4e6144 || p.site==data+0x52b274){
            const bool record=p.site==data+0x52b274;
            assert(p.after.size()==(record?6u:5u) && p.after[0]==0xe8 && (!record || p.after[5]==0x90));
            assert(unsigned(p.site)+5+word(p.after.data()+1)==
                   (record?unsigned(&heapGrowth::compressed):unsigned(&heapGrowth::grow)));
            ++growthSites;
        }
        assert(growthSites==(ea && !mismatch && !sdk_va::envFlag("OPENSCP_DISABLE_HEAP_GC") &&
                            !sdk_va::envFlag("OPENSCP_DISABLE_HEAP_GROWTH")?2u:0u));
#endif
        const unsigned terrainSites=ea && !mismatch?8u:0u;
        // 22 route and capacity bindings, two pose and eight traffic frame sites.
        const unsigned omitted=ea && !mismatch && trafficMode::bypass?32u:0u;
        const unsigned assistedSites=ea && !mismatch && trafficMode::assisted?5u:0u;
        assert(patches.size()==(stock?102u:(mismatch?21u:(ea?121u:41u)))+laneEntry+movement+camera+commuteSlot+growthSites+captureSites+ruleSites+terrainSites+assistedSites+solarSites+shadowTuneSites-omitted);
        for(size_t i=0;i<patches.size();++i)
            for(size_t j=0;j<i;++j)
                assert(retail::separate(patches[i].site,patches[i].before.size(),
                                        patches[j].site,patches[j].before.size()));
        printf("Offline maps=%u prepared=%u\n",unsigned(mapEnvironments.size()),unsigned(patches.size()));
    }catch(const std::exception& e){puts(e.what());return 1;}
    return 0;
}
