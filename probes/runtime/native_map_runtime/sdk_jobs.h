#pragma once
// Expand only through native initialization. An already running pool stays intact.
namespace jobs {
static bool (__thiscall *initStock)(Byte*,unsigned,unsigned);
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
    if(cores<=5)return 3;
    return (std::min)(6u,cores-2u);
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
    }
    perf::recordJobInit(mask);
    return initStock(self,mask,arg2);
}
}
