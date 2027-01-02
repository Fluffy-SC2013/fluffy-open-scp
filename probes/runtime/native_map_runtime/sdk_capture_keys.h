#pragma once
#include "sdk_capture_wire.h"
namespace frame_export {
using Request=void (__thiscall*)(Byte*);
static Byte* retailBase;
static void request(Byte* capture,bool scene){
    // Named saves and scripted captures keep their own dimensions and name.
    if(capture && word(capture)==word(capture+4) && photo(scene))return;
    reinterpret_cast<Request>(retailBase+(scene?0x392090:0x392080))(capture);
}
static void __fastcall withHud(Byte* capture,void*){request(capture,false);}
static void __fastcall sceneOnly(Byte* capture,void*){request(capture,true);}
static bool allowRetailAviFallback(){
    return sdk_va::envFlag("OPENSCP_ALLOW_RETAIL_AVI_FALLBACK");
}
static void* resolveMovieKey(void* native,bool nativeRecording,bool scene){
    // Do not take over an existing native movie started by another caller.
    if(native && nativeRecording && !ReadAcquire(&recording))return native;
    if(!ReadAcquire(&available) && !ReadAcquire(&recording)){
        // Never silently hand off to the 32-bit retail AVI encoder (640x360
        // MJPEG on the EA heap, which can fault on null allocator returns
        // under high VA pressure) unless explicitly requested.
        return allowRetailAviFallback()?native:nullptr;
    }
    // This call site's null branch exits just the V command. All other
    // MovieSystem calls (including cutscenes) keep the original interface.
    return toggle(scene)?nullptr:(allowRetailAviFallback()?native:nullptr);
}
static void* __cdecl movieKey(){
    auto native=reinterpret_cast<void* (__cdecl*)()>(retailBase+0x5c30)();
    bool nativeRecording=false;
    if(native && !ReadAcquire(&recording)){
        using IsRecording=bool (__thiscall*)(void*);
        nativeRecording=reinterpret_cast<IsRecording>((*reinterpret_cast<void***>(native))[12])(native);
    }
    if(nativeRecording)return native;
    if(!ReadAcquire(&available) && !ReadAcquire(&recording))
        return allowRetailAviFallback()?native:nullptr;
    bool scene=false;
    using BoolProperty=bool (__cdecl*)(void*,unsigned,bool*);
    reinterpret_cast<BoolProperty>(retailBase+0xb9c0)(*reinterpret_cast<void**>(retailBase+0xa4ffc4),0x456f97a,&scene);
    return resolveMovieKey(native,false,scene);
}
static void videoEvents(){
    static bool announced=false;
    const bool running=recordingStarted();
    if(!retailBase || announced==running)return;
    auto server=reinterpret_cast<void* (__cdecl*)()>(retailBase+0x5be0)();
    if(!server)return;
    using Send=void (__thiscall*)(void*,unsigned,void*,void*);
    announced=running;
    reinterpret_cast<Send>((*reinterpret_cast<void***>(server))[5])(server,running?103805971u:103805972u,nullptr,nullptr);
}
static bool takeNotice(void* filename){
    if(!retailBase || !filename || !TryAcquireSRWLockExclusive(&noticeLock))return false;
    wchar_t path[_countof(notice)]{};
    if(*notice){memcpy(path,notice,sizeof(path));*notice=0;}
    ReleaseSRWLockExclusive(&noticeLock);
    if(!*path)return false;
    using Assign=void (__thiscall*)(void*,const wchar_t*,const wchar_t*);
    reinterpret_cast<Assign>(retailBase+0x6130)(filename,path,path+wcslen(path));
    return true;
}
static const screenshot::Site keys[]={
    {0x374eb7,reinterpret_cast<Byte*>(sceneOnly)},
    {0x374ec1,reinterpret_cast<Byte*>(withHud)},
    {0x375690,reinterpret_cast<Byte*>(movieKey)}
};
static bool matches(const Byte* base){
    auto body=[&](unsigned at,unsigned size,unsigned hash){
        unsigned value=2166136261u;
        for(unsigned i=0;i<size;++i)value=(value^base[at+i])*16777619u;
        return value==hash;
    };
    return base && body(0x374e56,0x75,0x54297a7au) && body(0x37567f,0xf4,0xb8a2701eu) &&
        body(0x392080,0x20,0xddd09071u) && body(0xb9c0,0x3b,0x995a2113u) &&
        body(0x391f40,0x137,0xc03d6d29u) && body(0x391d40,0x40,0xd0f5de73u) &&
        body(0x3921c0,0x42,0x57ee9890u) && body(0x370cef,0xb,0x510689dfu) &&
        body(0x5be0,6,0xaab0b3b2u) && body(0x5c30,6,0x66cad2aeu) && body(0x6130,0x30,0x368684bau);
}
static void prepare(Byte* base){
    if(!screenshot::matches(base) || !matches(base) || sdk_va::envFlag("OPENSCP_DISABLE_SCREENSHOT_READBACK") ||
       sdk_va::envFlag("OPENSCP_DISABLE_EXTERNAL_CAPTURE"))return;
    retailBase=base;
    screenshot::requestScene=reinterpret_cast<Request>(base+0x392090);
    for(auto s:keys){
        auto at=base+s.at;
        Bytes code;
        branch(code,at,s.target,0xe8);
        patches.push_back({at,Bytes(at,at+5),code});
    }
    InterlockedExchange(&installed,1);
}
}
