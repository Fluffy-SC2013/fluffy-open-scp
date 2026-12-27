#pragma once
// EA37: a bounded, anonymous value mailbox. No game address crosses the boundary.
// Included at file scope by runtime.cpp, only in paired EA builds.
#include <bcrypt.h>
#include <memory>
// A retail bundle can ship its own worker beside earlier, hash-pinned pairs.
// The filename is independent of the shared-memory protocol version.
#ifndef OPENSCP_TRAFFIC64_IMAGE
#define OPENSCP_TRAFFIC64_IMAGE L"Traffic64-49.exe"
#endif
namespace traffic37 {
using U=unsigned;
struct Slot {
    volatile LONG state;
    U epoch,key,count,tag,tick,aux,reserved;
};
struct Upload {Slot h;U links[512][2];};
struct Page {Slot h;U edges[16][4];};
struct Pending {Slot h;U values[24];U result[2][12];U tail[8];};
struct Gaps {Slot h;U values[148];float result[4];};
// EA39 extends the EA37 prefix. The worker only writes used/depth/out.
struct Side39 {float key;int rank;float g,rhs,travel;U demand,policy;};
struct Road39 {U id;float penalty;Side39 side[2];};
struct Star39 {U junction,mode,edges[4];};
struct Result39 {float key;int rank;float g,rhs;};
struct Batch39 {
    Slot h;
    Road39 road[1024];
    Star39 star[512];
    U used,depth;
    Result39 out[2048];
};
static_assert(sizeof(Batch39)==4*(8+16*1024+6*512+2+8*1024));
// EA46. One whole pool transaction at a time. Numeric columns only.
constexpr U ownerRoads=65536,ownerHeads=2*ownerRoads;
constexpr U links48=16384,cars48=32768,inputs48=18*links48+4*cars48;
struct Vehicles48 {
    volatile LONG state;
    U seq,epoch,ftz,dt,links,cars,words,reset,parallel;
    unsigned long long started,synced,finished;
    U input[inputs48],output[cars48][8];
    unsigned long long stages[4];
};
static_assert(sizeof(Vehicles48)==4*(24+inputs48+8*cars48));
struct Shared {
    volatile LONG ready,stop;
    U owner,sessionLo,sessionHi,replay;
    struct Ledger {
        U ordinal,active;
        unsigned long long local,opaque,calls;
        U state;
        volatile LONG sequence;
    } ledger;
    Upload uploads[4];
    Page pages[32];
    Pending pending[128];
    Gaps lanes[32];
    Batch39 batches[16];
    U arena[4+20*ownerRoads+2*ownerHeads];
    Vehicles48 motion;
    unsigned long long speed[4][32],vehicle[4][40],walking[4][16],velocity[4][12];
    unsigned long long turn[12];
    load42::Mailbox load;
    // EA40 transport envelope. Previous ownership is transferred with the
    // next request. The worker may only read it after acquiring queued.
    struct Stamp { U lo,hi,prior; } stamps[212];
};
static_assert(offsetof(Shared,stamps)==offsetof(Shared,load)+sizeof(load42::Mailbox));
static_assert(offsetof(Shared,batches)==(16+4*1032+32*72+128*64+32*160)*4);
static_assert(offsetof(Shared,ledger)==24 && sizeof(Shared::Ledger)==40);
#include "sdk_route_settlement.h"
static constexpr LONG readyCode=0x49365452;
struct Handle {
    HANDLE value=nullptr;
    Handle()=default;
    Handle(const Handle&)=delete;
    ~Handle(){if(value && value!=INVALID_HANDLE_VALUE)CloseHandle(value);}
};
static bool verify(HANDLE file){
    if(file==INVALID_HANDLE_VALUE)return false;
    DWORD n=GetFileSize(file,nullptr),got=0;
    if(!n || n>4*1024*1024)return false;
    std::unique_ptr<Byte[]> bytes(new(std::nothrow) Byte[n]);
    if(!bytes || !ReadFile(file,bytes.get(),n,&got,nullptr) || n!=got)return false;
    BCRYPT_ALG_HANDLE alg=nullptr;
    Byte digest[32]={};
    if(BCryptOpenAlgorithmProvider(&alg,BCRYPT_SHA256_ALGORITHM,nullptr,0)<0)return false;
    auto rc=BCryptHash(alg,nullptr,0,bytes.get(),n,digest,sizeof(digest));
    BCryptCloseAlgorithmProvider(alg,0);
    if(rc<0)return false;
    char hex[65]={};
    for(unsigned i=0;i<32;i++)sprintf_s(hex+i*2,3,"%02x",unsigned(digest[i]));
    return strcmp(hex,OPENSCP_TRAFFIC64)==0;
}
struct Session {
    Handle mapping,wake,process,done;
    Shared* memory=nullptr;
    DWORD started=0,checked=0;
    U uploaded=0,total=0,version=0;
    bool failed=false;
    U ownerGeneration=0,ownerN=0,ownerM=0,ownerEpoch=0;
    const void* ownerReverseMgr=nullptr;
    U ownerReverseCount=0,ownerReverseEpoch=0,ownerReversePass=0;
    DWORD ownerRetry=0;
    DWORD pageTick=0,laneTick=0;
    unsigned pagesLeft=0,lanesLeft=0;
    static bool permit(DWORD& tick,unsigned& left){
        DWORD now=GetTickCount();
        if(now!=tick){tick=now;left=16;}
        if(!left)return false;
        --left;
        return true;
    }
    ~Session(){
        if(memory){
            load42::detach(&memory->load);
            settlement::detach(memory,failed);
            InterlockedExchange(&memory->stop,1);
            if(wake.value)SetEvent(wake.value);
            UnmapViewOfFile(memory);
        }
    }
    bool launch(const wchar_t* path,U ordinal=0){
        Handle file,parent;
        file.value=CreateFileW(path,GENERIC_READ,FILE_SHARE_READ,nullptr,OPEN_EXISTING,FILE_ATTRIBUTE_NORMAL,nullptr);
        if(!verify(file.value))return false;
        SECURITY_ATTRIBUTES sa={sizeof(sa),nullptr,TRUE};
        mapping.value=CreateFileMappingW(INVALID_HANDLE_VALUE,&sa,PAGE_READWRITE,0,sizeof(Shared),nullptr);
        wake.value=CreateEventW(&sa,FALSE,FALSE,nullptr);
        done.value=CreateEventW(&sa,FALSE,FALSE,nullptr);
        if(!mapping.value || !wake.value || !done.value || !DuplicateHandle(GetCurrentProcess(),GetCurrentProcess(),
            GetCurrentProcess(),&parent.value,SYNCHRONIZE,TRUE,0))return false;
        memory=static_cast<Shared*>(MapViewOfFile(mapping.value,FILE_MAP_WRITE,0,0,sizeof(Shared)));
        if(!memory)return false;
        static const LARGE_INTEGER session=[](){LARGE_INTEGER t={};QueryPerformanceCounter(&t);return t;}();
        memory->ledger.ordinal=ordinal;
        memory->owner=GetCurrentProcessId();
        memory->sessionLo=session.LowPart;
        memory->sessionHi=U(session.HighPart);
#ifdef OPENSCP_INDEPENDENT_OWNER
        memory->replay=1;
#endif
        // EA40 waits on the inherited parent process and stop event. Let it
        // close its own ledger after either signal, without waiting here.
        STARTUPINFOEXW si={};si.StartupInfo.cb=sizeof(si);
        SIZE_T size=0;
        InitializeProcThreadAttributeList(nullptr,1,0,&size);
        std::unique_ptr<Byte[]> attrs(new(std::nothrow) Byte[size]);
        if(!attrs)return false;
        si.lpAttributeList=reinterpret_cast<LPPROC_THREAD_ATTRIBUTE_LIST>(attrs.get());
        if(!InitializeProcThreadAttributeList(si.lpAttributeList,1,0,&size))return false;
        HANDLE handles[]={mapping.value,parent.value,wake.value,done.value};
        wchar_t line[180]={};
        swprintf_s(line,OPENSCP_TRAFFIC64_IMAGE L" --ea49 %u %u %u %u",U(handles[0]),U(handles[1]),U(handles[2]),U(handles[3]));
        PROCESS_INFORMATION pi={};
        bool ok=UpdateProcThreadAttribute(si.lpAttributeList,0,PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
            handles,sizeof(handles),nullptr,nullptr) && CreateProcessW(path,line,nullptr,nullptr,TRUE,
            CREATE_NO_WINDOW|EXTENDED_STARTUPINFO_PRESENT,nullptr,nullptr,&si.StartupInfo,&pi);
        DeleteProcThreadAttributeList(si.lpAttributeList);
        SetHandleInformation(handles[0],HANDLE_FLAG_INHERIT,0);
        SetHandleInformation(handles[2],HANDLE_FLAG_INHERIT,0);
        SetHandleInformation(handles[3],HANDLE_FLAG_INHERIT,0);
        if(!ok)return false;
        CloseHandle(pi.hThread);
        process.value=pi.hProcess;

        started=checked=GetTickCount();
        return true;
    }
    bool healthy(){
        if(failed || !process.value)return false;
        auto now=GetTickCount();
        if(now-checked>=64){
            checked=now;
            if(WaitForSingleObject(process.value,0)!=WAIT_TIMEOUT){failed=true;return false;}
        }
        if(ReadAcquire(&memory->ready)==readyCode)return true;
        if(now-started>5000)failed=true;
        return false;
    }
    LONG status(Slot& h){
        LONG value=ReadAcquire(&h.state);
        if(value==1 && GetTickCount()-h.tick>2000)failed=true;
        // An explicit one-shot receipt is idle for scheduling purposes.
        return value==4?0:value;
    }
    void post(Slot& h,U epoch,U key,U count,U tag=0,bool signal=true){
        h.epoch=epoch;h.key=key;h.count=count;h.tag=tag;h.tick=GetTickCount();
        const auto offset=uintptr_t(&h)-uintptr_t(memory);
        const size_t index=offset<offsetof(Shared,pages) ? (offset-offsetof(Shared,uploads))/sizeof(Upload) :
            offset<offsetof(Shared,pending) ? 4+(offset-offsetof(Shared,pages))/sizeof(Page) :
            offset<offsetof(Shared,lanes) ? 36+(offset-offsetof(Shared,pending))/sizeof(Pending) :
            offset<offsetof(Shared,batches) ? 164+(offset-offsetof(Shared,lanes))/sizeof(Gaps) :
            196+(offset-offsetof(Shared,batches))/sizeof(Batch39);
        LARGE_INTEGER time={};
        QueryPerformanceCounter(&time);
        memory->stamps[index]={time.LowPart,U(time.HighPart),U(ReadAcquire(&h.state))};
        InterlockedExchange(&h.state,1);
        if(signal && !SetEvent(wake.value))failed=true;
    }
};
static SRWLOCK lock=SRWLOCK_INIT;
static Session* activeSession;
static LONG generation;
static volatile LONG enabled;
static bool localGraph(){return !ReadAcquire(&enabled);}
struct Access {
    Session* s=nullptr;
    bool locked=false;
    Access(){
        if(ReadAcquire(&enabled) && TryAcquireSRWLockExclusive(&lock)){
            locked=true;
            if(activeSession && activeSession->healthy())s=activeSession;
        }
    }
    ~Access(){
        if(!locked)return;
        Session* dead=nullptr;
        if(activeSession && activeSession->failed){
            dead=activeSession;activeSession=nullptr;
            InterlockedExchange(&enabled,0);
        }
        ReleaseSRWLockExclusive(&lock);
        delete dead;
    }
};
static void retire(){
    InterlockedExchange(&enabled,0);
    AcquireSRWLockExclusive(&lock);
    ++generation;
    auto was=activeSession;activeSession=nullptr;
    ReleaseSRWLockExclusive(&lock);
    delete was;
}
struct Start {HMODULE module;LONG version;U ordinal;wchar_t path[1024];};
static void CALLBACK boot(PTP_CALLBACK_INSTANCE instance,void* arg){
    std::unique_ptr<Start> req(static_cast<Start*>(arg));
    FreeLibraryWhenCallbackReturns(instance,req->module);
    std::unique_ptr<Session> s(new(std::nothrow) Session);
    if(!s || !s->launch(req->path,req->ordinal))return;
    AcquireSRWLockExclusive(&lock);
    if(req->version==generation && !activeSession){
        settlement::attach(s->memory);
        load42::attach(&s->memory->load,s->wake.value);
        activeSession=s.release();InterlockedExchange(&enabled,1);
    }
    ReleaseSRWLockExclusive(&lock);
}
static void begin(HMODULE module){
    retire();
    const auto ordinal=settlement::start();
    std::unique_ptr<Start> req(new(std::nothrow) Start{});
    if(!req)return;
    req->ordinal=ordinal;
    DWORD n=GetModuleFileNameW(module,req->path,_countof(req->path));
    if(!n || n>=_countof(req->path))return;
    auto slash=wcsrchr(req->path,L'\\');
    if(!slash || slash-req->path>970)return;
    wcscpy_s(slash+1,_countof(req->path)-(slash+1-req->path),L"..\\" OPENSCP_TRAFFIC64_IMAGE);
    AcquireSRWLockShared(&lock);req->version=generation;ReleaseSRWLockShared(&lock);
    if(!GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,reinterpret_cast<LPCWSTR>(boot),&req->module))return;
    auto raw=req.release();
    if(!TrySubmitThreadpoolCallback(boot,raw,nullptr)){
        FreeLibrary(raw->module);
        delete raw;
    }
}
}
