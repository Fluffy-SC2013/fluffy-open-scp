#pragma once
#include "sdk_capture_audio.h"
#include <bcrypt.h>
#pragma comment(lib,"bcrypt.lib")

#include <mutex>
namespace frame_export {
using std::wstring;
struct Handle {
    HANDLE h=nullptr;
    Handle()=default;
    Handle(const Handle&)=delete;
    Handle& operator=(const Handle&)=delete;
    explicit operator bool() const{return h && h!=INVALID_HANDLE_VALUE;}
    void close(){if(*this)CloseHandle(h);h=nullptr;}
    ~Handle(){close();}
};
static void warning(const wchar_t* zh,const wchar_t* en){
#ifndef CAPTURE_TEST
    MessageBoxW(nullptr,PRIMARYLANGID(GetUserDefaultUILanguage())==LANG_CHINESE?zh:en,
                L"OpenSCP",MB_ICONWARNING|MB_OK|MB_SETFOREGROUND);
#else
    (void)zh;fwprintf(stderr,L"%ls\n",en);
#endif
}
static wstring filename(const wstring& dir,const wchar_t* suffix){
    SYSTEMTIME t{};GetLocalTime(&t);
    static unsigned serial=0;
    wchar_t name[128]{};
    swprintf_s(name,L"\\Spark_%04u-%02u-%02u_%02u-%02u-%02u_%03u_%lu_%u%s",
        t.wYear,t.wMonth,t.wDay,t.wHour,t.wMinute,t.wSecond,t.wMilliseconds,GetCurrentProcessId(),++serial,suffix);
    return dir+name;
}
static bool encoderMatches(HANDLE file){
    // Keep this file open without share-write/delete during all child launches.
    if(file==INVALID_HANDLE_VALUE)return false;
    BCRYPT_ALG_HANDLE alg=nullptr;
    BCRYPT_HASH_HANDLE hash=nullptr;
    BYTE digest[32]{};
    if(BCryptOpenAlgorithmProvider(&alg,BCRYPT_SHA256_ALGORITHM,nullptr,0)<0)return false;
    bool valid=BCryptCreateHash(alg,&hash,nullptr,0,nullptr,0,0)>=0;
    BYTE data[65536];DWORD count=0;
    while(valid){
        valid=ReadFile(file,data,sizeof(data),&count,nullptr)!=FALSE;
        if(!valid || !count)break;
        valid=BCryptHashData(hash,data,count,0)>=0;
    }
    valid=valid && BCryptFinishHash(hash,digest,sizeof(digest),0)>=0;
    if(hash)BCryptDestroyHash(hash);
    BCryptCloseAlgorithmProvider(alg,0);
    char hex[65]{};
    for(unsigned i=0;i<32;++i)sprintf_s(hex+2*i,3,"%02x",unsigned(digest[i]));
    return valid && strcmp(hex,OPENSCP_CAPTURE_CODEC_HASH)==0;
}
static bool launchCodec(const wstring& args,HANDLE input,Handle& process){
    const wstring path=OPENSCP_CAPTURE_CODEC;
    wstring command=L"\""+path+L"\" -nostdin -hide_banner -loglevel error -n "+args;
    SECURITY_ATTRIBUTES sa{sizeof(sa),nullptr,TRUE};
    Handle null;
    null.h=CreateFileW(L"NUL",GENERIC_WRITE|GENERIC_READ,FILE_SHARE_READ|FILE_SHARE_WRITE,&sa,
                       OPEN_EXISTING,FILE_ATTRIBUTE_NORMAL,nullptr);
    if(!null)return false;
    STARTUPINFOEXW si{};si.StartupInfo.cb=sizeof(si);
    si.StartupInfo.dwFlags=STARTF_USESTDHANDLES;
    si.StartupInfo.hStdInput=input?input:null.h;
    si.StartupInfo.hStdOutput=si.StartupInfo.hStdError=null.h;
    SIZE_T size=0;InitializeProcThreadAttributeList(nullptr,1,0,&size);
    std::vector<BYTE> attrs(size);
    si.lpAttributeList=reinterpret_cast<LPPROC_THREAD_ATTRIBUTE_LIST>(attrs.data());
    if(!InitializeProcThreadAttributeList(si.lpAttributeList,1,0,&size))return false;
    HANDLE list[]={null.h,input};
    PROCESS_INFORMATION pi{};
    bool ok=UpdateProcThreadAttribute(si.lpAttributeList,0,PROC_THREAD_ATTRIBUTE_HANDLE_LIST,list,
                                     input?sizeof(list):sizeof(HANDLE),nullptr,nullptr) &&
        CreateProcessW(path.c_str(),command.data(),nullptr,nullptr,TRUE,CREATE_NO_WINDOW|EXTENDED_STARTUPINFO_PRESENT,
                       nullptr,path.substr(0,path.find_last_of(L"\\/")).c_str(),&si.StartupInfo,&pi);
    DeleteProcThreadAttributeList(si.lpAttributeList);
    if(!ok)return false;
    CloseHandle(pi.hThread);
    process.h=pi.hProcess;
    return true;
}
static bool completed(Handle& process,DWORD timeout){
    DWORD status=1;
    bool ok=process && WaitForSingleObject(process.h,timeout)==WAIT_OBJECT_0 &&
            GetExitCodeProcess(process.h,&status) && status==0;
    if(!ok && process && WaitForSingleObject(process.h,0)==WAIT_TIMEOUT){
        TerminateProcess(process.h,1);WaitForSingleObject(process.h,1500);
    }
    process.close();return ok;
}
struct Video {
    Handle process,pipe;
    std::mutex cancelLock;
    std::atomic<bool> cancelled{false};
    GameAudio audio;
    LONG session=0;
    UINT64 began=0,count=0;
    wstring path,picture,pcm,combined;
    DWORD pid=0;
    unsigned width=0,height=0;
    void cancel(){
        cancelled.store(true,std::memory_order_release);
        audio.closing.store(true,std::memory_order_release);
        std::lock_guard<std::mutex> guard(cancelLock);
        // Terminate a hung codec first so its read end closes and any blocked
        // WriteFile returns ERROR_BROKEN_PIPE without racing CloseHandle on pipe.h.
        if(process && WaitForSingleObject(process.h,0)==WAIT_TIMEOUT)
            TerminateProcess(process.h,1);
        if(pipe)CancelIoEx(pipe.h,nullptr);
    }
    bool begin(const wstring& dir,LONG token,UINT64 start,UINT w,UINT h,UINT vendorId=0x10de){
        // Only parent loss / a fatal worker error cancels the whole pump.
        // Never start another queued recording after this point.
        if(cancelled.load(std::memory_order_acquire))return false;
        path=filename(dir,L".mp4");picture=path+L".video.mp4";
        pcm=path+L".audio.pcm";combined=path+L".mux.mp4";
        Handle read,writePipe;
        SECURITY_ATTRIBUTES sa{sizeof(sa),nullptr,TRUE};
        if(!CreatePipe(&read.h,&writePipe.h,&sa,1024*1024) ||
           !SetHandleInformation(writePipe.h,HANDLE_FLAG_INHERIT,0))return false;
        // Pad odd dimensions for 4:2:0. Never resize the original picture.
        const wstring vkDev=(vendorId==0x10de)?L"vulkan=vk:NVIDIA":L"vulkan=vk:0";
        wstring args=L"-f rawvideo -pixel_format bgra -video_size "+std::to_wstring(w)+L"x"+
            std::to_wstring(h)+L" -framerate 60 -i pipe:0 -an -filter_threads 2 "
            L"-init_hw_device "+vkDev+L" -filter_hw_device vk "
            L"-vf pad=ceil(iw/2)*2:ceil(ih/2)*2,scale=out_color_matrix=bt709:out_range=tv,format=nv12,hwupload "
            L"-c:v h264_vulkan -qp 17 -g 120 -bf 0 -colorspace bt709 -color_trc bt709 -color_primaries bt709 "
            L"-movflags +frag_keyframe+empty_moov+default_base_moof \""+picture+L"\"";
        Handle proc;
        if(!launchCodec(args,read.h,proc))return false;
        {
            std::lock_guard<std::mutex> guard(cancelLock);
            if(cancelled.load(std::memory_order_acquire))return false;
            pipe.h=writePipe.h;writePipe.h=nullptr;
            process.h=proc.h;proc.h=nullptr;
        }
        session=token;began=start;count=0;width=w;height=h;
        audio.start(pid,pcm,start);
        return true;
    }
    bool send(const BYTE* pixels,UINT64 until){
        const DWORD bytes=width*height*4u;
        while(count<until){
            if(cancelled.load(std::memory_order_acquire))return false;
            HANDLE h=nullptr;
            {
                std::lock_guard<std::mutex> guard(cancelLock);
                h=pipe.h;
            }
            if(!h)return false;
            DWORD n=0;
            if(!WriteFile(h,pixels,bytes,&n,nullptr) || n!=bytes)return false;
            ++count;
        }
        return true;
    }
    bool finish(){
        if(!session)return true;
        {
            std::lock_guard<std::mutex> guard(cancelLock);
            pipe.close();
        }
        const bool sound=audio.stop();
        Handle proc;
        {
            std::lock_guard<std::mutex> guard(cancelLock);
            proc.h=process.h;process.h=nullptr;
        }
        bool ok=completed(proc,15000) && count;
        session=0;
        // Publish only closed files. If audio fails, retain the complete video.
        if(ok && sound && !cancelled.load(std::memory_order_acquire)){
            Handle mux;
            auto args=L"-i \""+picture+L"\" -f s16le -ar 48000 -ac 2 -i \""+pcm+
                L"\" -map 0:v:0 -map 1:a:0 -c:v copy -c:a aac -b:a 192k -af apad -shortest \""+combined+L"\"";
            if(launchCodec(args,nullptr,mux) && completed(mux,120000) && MoveFileW(combined.c_str(),path.c_str())){
                DeleteFileW(picture.c_str());DeleteFileW(pcm.c_str());return true;
            }
            DeleteFileW(combined.c_str());
        }
        DeleteFileW(pcm.c_str());
        if(ok)ok=MoveFileW(picture.c_str(),path.c_str())!=FALSE;
        if(!ok)DeleteFileW(picture.c_str());
        return ok;
    }
    ~Video(){finish();}
};
}
