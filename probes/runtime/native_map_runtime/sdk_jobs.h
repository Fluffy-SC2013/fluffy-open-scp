#pragma once
// Expand SimCity's 3-worker background cJobManager pool (mask 0x7) on multi-core
// CPUs via both InitWorkers (0x46f1c0) and one-shot live CreateWorkerThread
// (0x470200) on App+0x3c when InitWorkers ran before d3d9.dll attached.
namespace jobs {
static bool (__thiscall *initStock)(Byte*,unsigned,unsigned);
static Byte* (__thiscall *createWorker)(Byte*,unsigned,unsigned,int);
static unsigned (__thiscall *enterLock)(Byte*,const void*);
static unsigned (__thiscall *leaveLock)(Byte*);
static const void* infiniteWait;
static unsigned managerVtable;
static unsigned appVtables[2];
static SRWLOCK expandLock=SRWLOCK_INIT;
static Byte* expandedManager;
static unsigned configuredOverride=UINT_MAX;

static unsigned targetWorkers(){
    if(configuredOverride!=UINT_MAX)return configuredOverride;
    char buf[16]={};
    DWORD n=GetEnvironmentVariableA("OPENSCP_JOB_WORKERS",buf,sizeof(buf));
    if(n>0 && n<sizeof(buf)){
        char* end=nullptr;
        unsigned long v=strtoul(buf,&end,10);
        if(end!=buf && *end=='\0'){
            if(v==0)return 0;
            return unsigned((std::min)(12ul,(std::max)(3ul,v)));
        }
    }
    SYSTEM_INFO si={};
    GetSystemInfo(&si);
    unsigned cores=si.dwNumberOfProcessors;
    if(cores<=4)return 4;
    return (std::min)(12u,(std::max)(4u,cores-2u));
}

static bool matches(const Byte* base){
    static const Byte initPfx[]={0x8b,0x44,0x24,0x08,0x56,0x8b,0xf1,0x57};
    static const Byte initLoop[]={0x8b,0x16,0x8b,0x42,0x18,0x57,0x6a,0x01,0x68,0x00,0x00,0x00,0x80,0x8b,0xce,0xff,0xd0};
    static const Byte createPfx[]={0x83,0xec,0x18,0x53,0x55,0x56,0x33,0xed,0x55,0x55,0x55,0x55,0x8b,0xd9,0x55,0x6a};
    static const Byte createList[]={0xe8,0x96,0xde,0x47,0x00,0x80,0x7c,0x24,0x30,0x00,0x8b,0x8b,0x94,0x01,0x00,0x00,
                                    0x8d,0xbb,0x90,0x01,0x00,0x00,0x89,0x4e,0x04,0x89,0x3e,0x89,0x77,0x04,0x8b,0x56,0x04,0x89,0x32};
    static const Byte appLoad[]={0x8b,0x4e,0x3c,0x8b,0x11,0x8b,0x52,0x20};
    return word(base+0x9023e0)==0x46f1c0u &&
           word(base+0x9023f8)==0x470200u &&
           word(base+0x8f9800)==0x416cd0u &&
           word(base+0x9023dc)==UINT_MAX &&
           !memcmp(base+0x6f1c0,initPfx,sizeof(initPfx)) &&
           !memcmp(base+0x6f204,initLoop,sizeof(initLoop)) &&
           !memcmp(base+0x70200,createPfx,sizeof(createPfx)) &&
           !memcmp(base+0x70275,createList,sizeof(createList)) &&
           !memcmp(base+0x16cf3,appLoad,sizeof(appLoad));
}

static bool __fastcall initWorkers(Byte* self,void*,unsigned mask,unsigned arg2){
    unsigned want=targetWorkers();
    if(mask==0x7u && want>3u && want<=12u){
        mask=(1u<<want)-1u;
        AcquireSRWLockExclusive(&expandLock);
        expandedManager=self;
        ReleaseSRWLockExclusive(&expandLock);
    }
    return initStock(self,mask,arg2);
}

static void ensureExpanded(Byte* app){
    if(!createWorker || !enterLock || !leaveLock || !infiniteWait || !app)return;
    unsigned avt=word(app);
    if(avt!=appVtables[0] && avt!=appVtables[1])return;
    Byte* mgr=reinterpret_cast<Byte*>(word(app+0x3c));
    if(!mgr || word(mgr)!=managerVtable)return;
    if(ReadPointerAcquire(reinterpret_cast<PVOID*>(&expandedManager))==mgr)return;
    unsigned want=targetWorkers();
    if(want<=3u || want>12u){
        AcquireSRWLockExclusive(&expandLock);
        expandedManager=mgr;
        ReleaseSRWLockExclusive(&expandLock);
        return;
    }
    AcquireSRWLockExclusive(&expandLock);
    if(expandedManager==mgr){
        ReleaseSRWLockExclusive(&expandLock);
        return;
    }
    unsigned existing=0;
    bool validList=false;
    if(int(enterLock(mgr+8,infiniteWait))>0){
        Byte* sentinel=mgr+0x190;
        Byte* cur=reinterpret_cast<Byte*>(word(sentinel));
        unsigned steps=0;
        validList=true;
        while(cur && cur!=sentinel && steps<64){
            if(word(cur+0x28)!=0 && word(cur+0x30)==0x80000000u)++existing;
            cur=reinterpret_cast<Byte*>(word(cur));
            ++steps;
        }
        if(cur!=sentinel)validList=false;
        leaveLock(mgr+8);
    }
    expandedManager=mgr;
    ReleaseSRWLockExclusive(&expandLock);
    if(validList && existing==3u){
        for(unsigned idx=3u;idx<want;++idx)
            createWorker(mgr,0x80000000u,1u,int(idx));
    }
}
}
