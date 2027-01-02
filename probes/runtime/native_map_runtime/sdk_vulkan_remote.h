#pragma once
#include "sdk_vulkan_wire.h"
#include <bcrypt.h>
#include <memory>
#include <new>
#include <cstdio>
#include <cwchar>
#include <cstring>
#ifndef OPENSCP_SKYLINE_FENCE
#error Skyline64 needs bounded completion and deferred retirement
#endif

namespace city_vk {
// Opt-in build only. Pin the worker image and leave the file open without
// write/delete sharing through CreateProcess. Never search PATH or the CWD.
struct Remote {
    struct Owner {
        HANDLE h=nullptr;
        Owner()=default;
        Owner(const Owner&)=delete;
        Owner& operator=(const Owner&)=delete;
        ~Owner(){if(h && h!=INVALID_HANDLE_VALUE)CloseHandle(h);}
    };
    Owner process,wake;
    Wire* wire=nullptr;
    ULONGLONG started=0;

    static bool verified(HANDLE file,const char* expected){
        if(file==INVALID_HANDLE_VALUE || !expected)return false;
        LARGE_INTEGER size{};
        if(!GetFileSizeEx(file,&size) || size.QuadPart<=0 || size.QuadPart>16*1024*1024)return false;
        BCRYPT_ALG_HANDLE alg=nullptr;
        BCRYPT_HASH_HANDLE hash=nullptr;
        BYTE digest[32]{},buffer[8192];
        if(BCryptOpenAlgorithmProvider(&alg,BCRYPT_SHA256_ALGORITHM,nullptr,0)<0)return false;
        bool ok=BCryptCreateHash(alg,&hash,nullptr,0,nullptr,0,0)>=0;
        DWORD bytes=0,read=0;
        while(ok && bytes<size.LowPart){
            ok=ReadFile(file,buffer,sizeof(buffer),&read,nullptr) && read &&
               BCryptHashData(hash,buffer,read,0)>=0;
            if(ok)bytes+=read;
        }
        ok=ok && bytes==size.LowPart && BCryptFinishHash(hash,digest,sizeof(digest),0)>=0;
        if(hash)BCryptDestroyHash(hash);
        BCryptCloseAlgorithmProvider(alg,0);
        if(!ok)return false;
        char hex[65]{};
        for(unsigned i=0;i<32;++i)sprintf_s(hex+i*2,3,"%02x",unsigned(digest[i]));
        return strcmp(hex,expected)==0;
    }

    bool launch(UINT64 adapter,HANDLE heap,HANDLE fence,UINT64 bytes,
                UINT w,UINT h,UINT pitch,float white,float peak,bool scene=false){
        wchar_t path[1024]{};
        const DWORD n=GetModuleFileNameW(nullptr,path,_countof(path));
        if(!n || n>=_countof(path))return false;
        auto slash=wcsrchr(path,L'\\');
        if(!slash || slash-path>990)return false;
#ifdef OPENSCP_SCENE116
        constexpr auto worker=L"Skyline116.exe";
#elif defined(OPENSCP_SCENE109)
        constexpr auto worker=L"Skyline109.exe";
#elif defined(OPENSCP_SCENE107)
        constexpr auto worker=L"Skyline107.exe";
#elif defined(OPENSCP_SCENE84)
        constexpr auto worker=L"Skyline84.exe";
#elif defined(OPENSCP_SCENE83)
        constexpr auto worker=L"Skyline83.exe";
#elif defined(OPENSCP_SCENE82)
        constexpr auto worker=L"Skyline82.exe";
#elif defined(OPENSCP_SCENE81)
        constexpr auto worker=L"Skyline81.exe";
#elif defined(OPENSCP_SCENE80)
        constexpr auto worker=L"Skyline80.exe";
#elif defined(OPENSCP_SCENE78)
        constexpr auto worker=L"Skyline78.exe";
#elif defined(OPENSCP_SCENE77)
        constexpr auto worker=L"Skyline77.exe";
#elif defined(OPENSCP_SCENE74)
        constexpr auto worker=L"Skyline74.exe";
#else
        constexpr auto worker=L"Skyline64.exe";
#endif
        wcscpy_s(slash+1,_countof(path)-(slash+1-path),worker);
        Owner file,mapping,parent,heapCopy,fenceCopy;
        file.h=CreateFileW(path,GENERIC_READ,FILE_SHARE_READ,nullptr,OPEN_EXISTING,FILE_ATTRIBUTE_NORMAL,nullptr);
        if(!verified(file.h,OPENSCP_SKYLINE_WORKER64))return false;
        SECURITY_ATTRIBUTES sa{sizeof(sa),nullptr,TRUE};
        mapping.h=CreateFileMappingW(INVALID_HANDLE_VALUE,&sa,PAGE_READWRITE,0,sizeof(Wire),nullptr);
        wake.h=CreateEventW(&sa,FALSE,FALSE,nullptr);
        auto self=GetCurrentProcess();
        if(!wake.h || !mapping.h ||
           !DuplicateHandle(self,self,self,&parent.h,SYNCHRONIZE,TRUE,0) ||
           !DuplicateHandle(self,heap,self,&heapCopy.h,0,TRUE,DUPLICATE_SAME_ACCESS) ||
           !DuplicateHandle(self,fence,self,&fenceCopy.h,0,TRUE,DUPLICATE_SAME_ACCESS))return false;
        wire=static_cast<Wire*>(MapViewOfFile(mapping.h,FILE_MAP_WRITE,0,0,sizeof(Wire)));
        if(!wire)return false;
        wire->version=wireVersion;
        wire->adapter=adapter;
        wire->bytes=bytes;
        wire->width=w;
        wire->height=h;
        wire->pitch=pitch;
        wire->reserved=scene?1u:0u;
        wire->white=white;
        wire->peak=peak;
        SIZE_T size=0;
        InitializeProcThreadAttributeList(nullptr,1,0,&size);
        std::unique_ptr<BYTE[]> buf(new(std::nothrow) BYTE[size]);
        if(!buf)return false;
        STARTUPINFOEXW si{};
        si.StartupInfo.cb=sizeof(si);
        si.lpAttributeList=reinterpret_cast<LPPROC_THREAD_ATTRIBUTE_LIST>(buf.get());
        if(!InitializeProcThreadAttributeList(si.lpAttributeList,1,0,&size))return false;
        HANDLE list[]={mapping.h,parent.h,wake.h,heapCopy.h,fenceCopy.h};
        wchar_t cmd[176]{};
        swprintf_s(cmd,L"%s --skyline-v1 %u %u %u %u %u",worker,
            HandleToULong(list[0]),HandleToULong(list[1]),HandleToULong(list[2]),
            HandleToULong(list[3]),HandleToULong(list[4]));
        PROCESS_INFORMATION pi{};
        const bool ok=UpdateProcThreadAttribute(si.lpAttributeList,0,PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
                         list,sizeof(list),nullptr,nullptr) &&
            CreateProcessW(path,cmd,nullptr,nullptr,TRUE,CREATE_NO_WINDOW|EXTENDED_STARTUPINFO_PRESENT,
                           nullptr,nullptr,&si.StartupInfo,&pi);
        DeleteProcThreadAttributeList(si.lpAttributeList);
        SetHandleInformation(wake.h,HANDLE_FLAG_INHERIT,0);
        if(!ok)return false;
        CloseHandle(pi.hThread);
        process.h=pi.hProcess;
        started=GetTickCount64();
        return true;
    }

    bool alive() const {return process.h && WaitForSingleObject(process.h,0)==WAIT_TIMEOUT;}
    // WAIT_FAILED cannot establish that the other owner has released its heap.
    bool exited() const {return process.h && WaitForSingleObject(process.h,0)==WAIT_OBJECT_0;}
    int state() const {
        if(!wire || !alive())return -18;
        const LONG ready=ReadAcquire(&wire->status);
        if(ready==1)return 1;
        return ready==0 && GetTickCount64()-started<5000?0:-18;
    }
    bool submit(UINT64 input,UINT mode){
        // Only reusable after the previous GPU completion. A late output
        // keeps the slot busy, so the worker cannot miss a request.
        wire->wait=input;
        wire->split=mode;
        return SetEvent(wake.h)!=FALSE;
    }
    void stop(){
        if(wire){
            InterlockedExchange(&wire->stop,1);
            SetEvent(wake.h);
            UnmapViewOfFile(wire);
            wire=nullptr;
        }
    }
    ~Remote(){stop();}
};
}
