// Experimental x86 shared map runtime. Disk game executables are never opened for writing.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <tlhelp32.h>
#include <cstdint>
#include <cmath>
#include <cstring>
#include <cstdio>
#include <vector>
#include <array>
#include <string>
#include <stdexcept>
#include "recipe.h"

using Byte = unsigned char;
using Bytes = std::vector<Byte>;
static constexpr const char* kRuntimeContract = "openscp.native-8k/2026-12-14-r12";
static HMODULE selfModule;
static char d3d9BackendLabel[128] = "system";
extern "C" void setD3d9BackendLabel(const char* label) {
    strncpy_s(d3d9BackendLabel, label && label[0] ? label : "system", _TRUNCATE);
}
static wchar_t configuration[1024], logPath[1024], statusPath[1024], hostExeName[MAX_PATH];
static uint32_t hostPeTimestamp, hostImageSize;
static SRWLOCK bootLock = SRWLOCK_INIT;
// 0 = uninitialized, 1 = prepared (deferred install retry), 2 = installed, -1 = permanently disabled
static volatile LONG bootState;
static volatile LONG active;
// Queried on every pixel shader selection. Terrain publication and teardown
// use InterlockedExchange; the reader needs only the aligned acquire load.
extern "C" bool authoredMapActive() { return ReadAcquire(&active)==1; }
#include "map_environments.h"
static uint32_t environment, configuredEnvironment;
static void* terrain;
static void* owner;
static Byte* grid;
static Byte* codeMemory;
static size_t codeUsed;
static Byte* zoningCode;
static Byte* constructor;
static const unsigned gridSize = 34656;
static void* terrainOriginal;
static void* endOriginal;
static void* initOriginal;
static void* shutdownOriginal;
static void* destroyOriginal;
static void* bucketDestroy;
static void* bucketConstruct;

static void log(const char* text) {
    if (!logPath[0]) return;
    HANDLE file=CreateFileW(logPath,FILE_APPEND_DATA,FILE_SHARE_READ|FILE_SHARE_WRITE,
                            nullptr,OPEN_ALWAYS,FILE_ATTRIBUTE_NORMAL,nullptr);
    if(file==INVALID_HANDLE_VALUE)return;
    DWORD done;
    WriteFile(file,text,static_cast<DWORD>(strlen(text)),&done,nullptr);
    WriteFile(file,"\r\n",2,&done,nullptr); CloseHandle(file);
}
extern "C" void mapDiagnostic(const char* message) { log(message); }

static std::string jsonEscape(const char* text) {
    std::string out;
    if (!text) return out;
    for (const unsigned char* p = reinterpret_cast<const unsigned char*>(text); *p; ++p) {
        if (*p == '"' || *p == '\\') { out.push_back('\\'); out.push_back(static_cast<char>(*p)); }
        else if (*p >= 0x20) { out.push_back(static_cast<char>(*p)); }
    }
    return out;
}

static std::string wideBasenameUtf8(const wchar_t* wide) {
    if (!wide || !wide[0]) return "";
    int needed = WideCharToMultiByte(CP_UTF8, 0, wide, -1, nullptr, 0, nullptr, nullptr);
    if (needed <= 1) return "";
    std::string utf8(static_cast<size_t>(needed - 1), '\0');
    WideCharToMultiByte(CP_UTF8, 0, wide, -1, utf8.data(), needed, nullptr, nullptr);
    return jsonEscape(utf8.c_str());
}

static uint32_t word(const void* p) { uint32_t value; memcpy(&value,p,4); return value; }
static void put(Bytes& b,uint32_t value) { for(unsigned i=0;i<4;i++)b.push_back(Byte(value>>(8*i))); }
static void append(Bytes& b,std::initializer_list<Byte> v) { b.insert(b.end(),v); }
static void branch(Bytes& b,Byte* start,Byte* target,Byte opcode=0xe9) {
    b.push_back(opcode);put(b,uint32_t(target-(start+b.size()+4)));
}
static Byte* emit(const Bytes& body) {
    if(codeUsed+body.size()>65536)throw std::runtime_error("runtime code allocation exhausted");
    Byte* address=codeMemory+codeUsed;memcpy(address,body.data(),body.size());
    codeUsed=(codeUsed+body.size()+15)&~size_t(15);return address;
}
struct Patch { Byte* site; Bytes before,after; DWORD protect=0; };
static std::vector<Patch> patches;
static void patch(Byte* site,unsigned length,Byte* target) {
    Bytes replacement;branch(replacement,site,target);replacement.resize(length,0x90);
    patches.push_back({site,Bytes(site,site+length),replacement});
}
static Byte* trampoline(Byte* site,unsigned length) {
    // Every entry prefix below is validated and contains no PC-relative instruction.
    Bytes body(site,site+length);Byte* destination=codeMemory+codeUsed;
    branch(body,destination,site+length);return emit(body);
}
static void expect(Byte* p,std::initializer_list<Byte> data) {
    if(memcmp(p,data.begin(),data.size()))throw std::runtime_error("entry instruction contract mismatch");
}
struct Range { Byte* begin; unsigned size; };
static std::vector<Range> executable;
static Byte* image;
static unsigned imageSize;
static bool inImage(Byte* p,unsigned n) {
    uintptr_t a=reinterpret_cast<uintptr_t>(p),base=reinterpret_cast<uintptr_t>(image);
    return a>=base && n<=imageSize && a-base<=imageSize-n;
}
static std::vector<Byte*> matches(const char* text) {
    std::vector<int> pattern;
    while(*text) {
        if(*text==' '){text++;continue;}
        if(*text=='?'){pattern.push_back(-1);text+=2;continue;}
        char token[3]={text[0],text[1],0};pattern.push_back(strtoul(token,nullptr,16));text+=2;
    }
    std::vector<Byte*> found;
    for(auto range:executable)for(unsigned i=0;i+pattern.size()<=range.size;i++) {
        bool equal=true;
        for(unsigned j=0;j<pattern.size();j++)if(pattern[j]>=0 && range.begin[i+j]!=pattern[j]){equal=false;break;}
        if(equal)found.push_back(range.begin+i);
    }
    return found;
}
static Byte* unique(const char* pattern, const char* label="signature") {
    auto found=matches(pattern);
    if(found.size()!=1) {
        throw std::runtime_error(std::string(found.empty()?"missing runtime signature: ":"ambiguous runtime signature: ")+label);
    }
    return found[0];
}
static Byte* target(Byte* call) {return call+5+static_cast<int32_t>(word(call+1));}

// Recognize both stock SimCity.exe and renamed game binaries (e.g. SimCity_CN.exe)
// while ignoring small helper launchers or non-game tools in the same directory.
static bool probeSimCityImageRaw(const Byte* base, unsigned mappedLimit=0) {
    if (!base) return false;
    auto dos = reinterpret_cast<const IMAGE_DOS_HEADER*>(base);
    if (dos->e_magic != IMAGE_DOS_SIGNATURE || dos->e_lfanew <= 0 || dos->e_lfanew > 0x1000) return false;
    auto nt = reinterpret_cast<const IMAGE_NT_HEADERS32*>(base + dos->e_lfanew);
    if (nt->Signature != IMAGE_NT_SIGNATURE || nt->FileHeader.Machine != IMAGE_FILE_MACHINE_I386) return false;
    unsigned total = nt->OptionalHeader.SizeOfImage;
    if (total < 0x800000) return false;
    if (mappedLimit && mappedLimit < total) total = mappedLimit;
    static const wchar_t kMarker[] = L"SimCity_App.package";
    const size_t markerBytes = sizeof(kMarker) - sizeof(wchar_t);
    auto sections = IMAGE_FIRST_SECTION(nt);
    for (unsigned i = 0; i < nt->FileHeader.NumberOfSections; ++i) {
        if (!(sections[i].Characteristics & IMAGE_SCN_MEM_READ)
            || (sections[i].Characteristics & IMAGE_SCN_MEM_DISCARDABLE)) continue;
        unsigned rva = sections[i].VirtualAddress;
        unsigned span = sections[i].Misc.VirtualSize ? sections[i].Misc.VirtualSize : sections[i].SizeOfRawData;
        if (rva >= total) continue;
        if (span > total - rva) span = total - rva;
        if (span < markerBytes) continue;
        const Byte* start = base + rva;
        for (unsigned off = 0; off + markerBytes <= span; off += 2) {
            if (start[off] == 'S' && !memcmp(start + off, kMarker, markerBytes)) return true;
        }
    }
    return false;
}
static bool probeSimCityImage(const Byte* base, unsigned mappedLimit=0) {
    __try { return probeSimCityImageRaw(base, mappedLimit); }
    __except (EXCEPTION_EXECUTE_HANDLER) { return false; }
}
static void recordHostPeFacts(const Byte* base) {
    __try {
        if (!base) return;
        auto dos = reinterpret_cast<const IMAGE_DOS_HEADER*>(base);
        if (dos->e_magic != IMAGE_DOS_SIGNATURE || dos->e_lfanew <= 0 || dos->e_lfanew > 0x1000) return;
        auto nt = reinterpret_cast<const IMAGE_NT_HEADERS32*>(base + dos->e_lfanew);
        if (nt->Signature != IMAGE_NT_SIGNATURE) return;
        hostPeTimestamp = nt->FileHeader.TimeDateStamp;
        hostImageSize = nt->OptionalHeader.SizeOfImage;
    } __except (EXCEPTION_EXECUTE_HANDLER) {}
}

extern "C" bool contourEnabled = false;
static void writeStatus(const char* state, const char* detail) {
    if (!statusPath[0]) return;
    char header[640];
    sprintf_s(
        header,
        "{\r\n"
        "  \"contract\": \"%s\",\r\n"
        "  \"executable\": \"%s\",\r\n"
        "  \"d3d9Backend\": \"%s\",\r\n"
        "  \"peTimestamp\": \"0x%08x\",\r\n"
        "  \"imageSize\": \"0x%08x\",\r\n"
        "  \"configuredEnvironment\": \"0x%08x\",\r\n"
        "  \"discoveredMaps\": %u,\r\n"
        "  \"hooksPrepared\": %u,\r\n"
        "  \"hooksInstalled\": %s,\r\n"
        "  \"contourEnabled\": %s,\r\n"
        "  \"state\": \"%s\",\r\n"
        "  \"detail\": \"%s\"\r\n"
        "}\r\n",
        kRuntimeContract,
        wideBasenameUtf8(hostExeName).c_str(),
        jsonEscape(d3d9BackendLabel).c_str(),
        hostPeTimestamp,
        hostImageSize,
        configuredEnvironment,
        static_cast<unsigned>(mapEnvironments.size()),
        static_cast<unsigned>(patches.size()),
        contourEnabled ? "true" : "false",
        contourEnabled && !mapEnvironments.empty() ? "true" : "false",
        jsonEscape(state).c_str(),
        jsonEscape(detail).c_str()
    );
    HANDLE file = CreateFileW(statusPath, GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE,
                              nullptr, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (file == INVALID_HANDLE_VALUE) return;
    DWORD done = 0;
    WriteFile(file, header, static_cast<DWORD>(strlen(header)), &done, nullptr);
    CloseHandle(file);
}

#include "height_sampling.h"

static void releaseGrid() {
    if(!owner)return;
    // Clear routing before releasing; game calls this only on its city lifecycle thread.
    owner=nullptr;
    for(unsigned i=0;i<962;i++)reinterpret_cast<void(__thiscall*)(void*)>(bucketDestroy)(grid+i*36);
    memset(grid,0,gridSize);log("zoning: released private grid");
}
#ifdef OPENSCP_SDK_PRELOAD
// Separate from the authored-map flag. Both stock and authored cities have
// terrain. Startup, menus and teardown must keep the stock loading contract.
#include "sdk_traffic_mode.h"
#include "sdk_native_profile.h"
#include "sdk_load_ledger.h"
#ifdef OPENSCP_TRAFFIC64
#include "sdk_traffic64.h"
namespace city12 {static void clearGraphs();}
#endif
namespace sim17 {static void stop();}
#ifdef OPENSCP_SKYLINE_MEMORY
namespace files {static void releaseIdle(bool retired);}
namespace cityGc {static void retired();static void entering();}
#endif
static void* volatile sdkTerrain;
static volatile LONG meshEpoch,meshMap,meshScale;
static volatile LONG meshLive;
extern "C" void sdk_mesh_clear();
extern "C" void sdk_mesh_source(const wchar_t*,unsigned,const unsigned*);
static void releaseMeshes(){
    if(InterlockedExchange(&meshLive,0)){
        InterlockedIncrement(&meshEpoch);
        sdk_mesh_clear();
    }
}
static bool inSdkCity() {
    // Aligned x86 pointer load. Publication and teardown remain interlocked.
    return ReadPointerAcquire(&sdkTerrain)!=nullptr;
}
static void releaseCityCaches();
#endif
static void __fastcall terrainInit(void* object,void*,void* config,void* envProps,void* game,
                                   unsigned newSystem,unsigned ecoSize,unsigned env) {
    InterlockedExchange(&active,0);
    terrain=object;
#ifdef OPENSCP_SDK_PRELOAD
    if(nativeProfile::legacy()){
        sim17::stop();
        releaseCityCaches();
        InterlockedIncrement(&meshEpoch);
        releaseMeshes();
#ifdef OPENSCP_SKYLINE_MEMORY
        cityGc::entering();
#endif
        InterlockedExchange(&meshMap,LONG(env));
        InterlockedExchange(&meshScale,LONG(ecoSize));
        InterlockedExchange(&load42::frameReady,0);
        InterlockedExchangePointer(&sdkTerrain,object);
#ifdef OPENSCP_TRAFFIC64
        load42::world();
        city12::clearGraphs();
        if(!trafficMode::bypass && hostPeTimestamp==0x69ebfe4d && hostImageSize==0xc6e000)traffic37::begin(selfModule);
#endif
    }else if(nativeProfile::needsCity()){
        InterlockedIncrement(&meshEpoch);
        InterlockedExchangePointer(&sdkTerrain,object);
    }
#ifdef OPENSCP_TRAFFIC64
    load42::Scope terrainTiming(load42::Terrain);
#endif
#endif
    environment=knownMap(env)?env:0;
    if(environment)InterlockedExchange(&active,1);
#if defined(OPENSCP_SDK_PRELOAD) && defined(OPENSCP_SKYLINE_MEMORY)
    if(nativeProfile::legacy() && environment)files::releaseIdle(false);
#endif
    log(environment?"terrain: selected authored map":"terrain: stock map");
    reinterpret_cast<void(__thiscall*)(void*,void*,void*,void*,unsigned,unsigned,unsigned)>(terrainOriginal)
        (object,config,envProps,game,newSystem,ecoSize,env);
}
static void __fastcall terrainEnd(void* object,void*) {
    const bool owned=terrain && reinterpret_cast<void**>(object)[6]==terrain;
    if(owned) {
#ifdef OPENSCP_SDK_PRELOAD
        if(nativeProfile::legacy()){
            sim17::stop();
            sdk_mesh_source(nullptr,0,nullptr);
#ifdef OPENSCP_SKYLINE_MEMORY
            files::releaseIdle(true);
#endif
            InterlockedCompareExchangePointer(&sdkTerrain,nullptr,terrain);
#ifdef OPENSCP_TRAFFIC64
            load42::retire();
            traffic37::retire();
            city12::clearGraphs();
#endif
            releaseCityCaches();
            releaseMeshes();
        }else if(nativeProfile::needsCity()){
            InterlockedCompareExchangePointer(&sdkTerrain,nullptr,terrain);
            InterlockedIncrement(&meshEpoch);
        }
#endif
        InterlockedExchange(&active,0);terrain=nullptr;log("terrain: deactivated");
    }
    reinterpret_cast<void(__thiscall*)(void*)>(endOriginal)(object);
#if defined(OPENSCP_SDK_PRELOAD) && defined(OPENSCP_SKYLINE_MEMORY)
    if(nativeProfile::legacy() && owned && !inSdkCity())cityGc::retired();
#endif
}
static void __fastcall zoningInit(void* object,void*,float x0,float y0,float x1,float y1,float parcel) {
    releaseGrid();
    reinterpret_cast<void(__thiscall*)(void*,float,float,float,float,float)>(initOriginal)(object,x0,y0,x1,y1,parcel);
    if(active!=1 || x0!=-4096 || y0!=-4096 || x1!=4096 || y1!=4096 || parcel!=256)return;
    for(unsigned i=0;i<962;i++)reinterpret_cast<void(__thiscall*)(void*)>(bucketConstruct)(grid+i*36);
    reinterpret_cast<void(__thiscall*)(void*,float,float,float,float,float)>(zoningCode+entry_init+0x3c0)
        (grid,x0,y0,x1,y1,parcel);
    owner=object;log("zoning: enabled 31x31 grid");
}
static void __fastcall zoningShutdown(void* object,void*) {
    if(object==owner)releaseGrid();
    reinterpret_cast<void(__thiscall*)(void*)>(shutdownOriginal)(object);
}
static void __fastcall zoningDestroy(void* object,void*) {
    if(object==owner)releaseGrid();
    reinterpret_cast<void(__thiscall*)(void*)>(destroyOriginal)(object);
}
static bool copied(int relative) {
    for(auto m:methods)if(relative>=m.offset && relative<m.offset+int(m.size))return true;
    return false;
}
static void relocateZoning() {
    Bytes payload(8212,0xcc);
    for(auto method:methods) {
        Byte* source=constructor+method.offset;
        if(!inImage(source,method.size))throw std::runtime_error("zoning method out of image");
        Bytes normalized(source,source+method.size);
        for(unsigned i=0;i<method.maskCount;i++) {
            auto mask=masks[method.firstMask+i];
            memset(normalized.data()+mask.offset-method.offset,0,mask.size);
        }
        uint32_t digest=2166136261;
        for(auto byte:normalized)digest=(digest^byte)*16777619;
        if(digest!=method.digest) {
            char detail[96];
            sprintf_s(detail,"unsupported zoning instruction layout at %+d (0x%08x)",method.offset,digest);
            throw std::runtime_error(detail);
        }
        memcpy(payload.data()+method.offset+0x3c0,source,method.size);
    }
    zoningCode=codeMemory+codeUsed;
    for(auto operation:operations) {
        Byte* destination=payload.data()+operation.offset+0x3c0;
        uint32_t value=0;memcpy(&value,destination,operation.size);
        if(operation.kind==0)value=operation.value;
        else if(operation.kind==1)value+=operation.value;
        else if(operation.kind==3) {
            int displacement=operation.size==1?int(int8_t(value)):int32_t(value);
            Byte* originalTarget=constructor+operation.value+displacement;
            int relative=int(originalTarget-constructor);
            Byte* newTarget=copied(relative)?zoningCode+relative+0x3c0:originalTarget;
            auto replacement=newTarget-(zoningCode+operation.value+0x3c0);
            if(operation.size==1 && (replacement<-128 || replacement>127))throw std::runtime_error("short branch relocation overflow");
            value=uint32_t(replacement);
        }
        memcpy(destination,&value,operation.size);
    }
    emit(payload);
    // Existing temporary parcel early return must release its inserted native handle.
    Byte* early=zoningCode+0x1892+0x3c0;
    expect(early,{0x5f,0x5e,0x5d,0x5b,0x83,0xc4,0x70,0xc2,0x0c,0x00});
    Bytes cleanup={0x80,0x7c,0x24,0x13,0x00,0x74,0x0a,0x50,0x55,0x8b,0xcb};
    Byte* dest=codeMemory+codeUsed;
    branch(cleanup,dest,zoningCode+entry_remove+0x3c0,0xe8);
    cleanup.push_back(0x58);
    append(cleanup,{0x5f,0x5e,0x5d,0x5b,0x83,0xc4,0x70,0xc2,0x0c,0x00});
    Byte* stub=emit(cleanup);Bytes replacement;branch(replacement,early,stub);memcpy(early,replacement.data(),5);
}
static void route(Byte* site,unsigned length,int relative) {
    Byte* stock=trampoline(site,length);
    Byte* dest=codeMemory+codeUsed;
    Bytes body={0x9c,0x3b,0x0d};put(body,uint32_t(&owner));
    append(body,{0x75,0x0c,0x9d,0x8b,0x0d});put(body,uint32_t(&grid));
    branch(body,dest,zoningCode+relative+0x3c0);
    body.push_back(0x9d);branch(body,dest,stock);
    patch(site,length,emit(body));
}
static void surface(Byte* site,unsigned length,std::initializer_list<Byte> scale) {
    Byte* dest=codeMemory+codeUsed;Bytes body(site,site+length);
    append(body,{0x9c,0x83,0x3d});put(body,uint32_t(&active));
    append(body,{0x01,0x75,Byte(scale.size())});body.insert(body.end(),scale);
    body.push_back(0x9d);branch(body,dest,site+length);patch(site,length,emit(body));
}

#ifdef OPENSCP_SDK_PRELOAD
extern "C" void openscp_sdk_preload();
extern "C" void sdk_trim_bridge_caches();
#include "sdk_entries.h"
static void trimStreamCaches() {
#ifdef OPENSCP_SKYLINE_MEMORY
    files::releaseHistory();
#endif
    files::SaveView::trim();
    files::trimFreeWindows();
    sdk_trim_bridge_caches();
}
extern "C" void sdkTrimLoadCaches() {
    trimStreamCaches();
#ifdef OPENSCP_SKYLINE_MEMORY
    // Vulkan admission re-queries both total VA and the largest hole.
    // Never block the render thread on a busy simulation heap.
    heapGc::run();
#endif
}
extern "C" bool sdkConsumePendingEvict() {
#ifdef OPENSCP_SKYLINE_MEMORY
    return InterlockedExchange(&cityGc::evictPending,0)!=0;
#else
    return false;
#endif
}
static void releaseCityCaches() {
    loadAccel::groups::discard();
    trimStreamCaches();
#ifdef OPENSCP_TRAFFIC64
    vehicles30::motion48::clear();
#endif
}
static bool sdkReady;
extern "C" bool sdkMaterialsEnabled(){return sdkReady;}
extern "C" bool sdkCloudCity(){return inSdkCity();}
extern "C" unsigned sdkSelectedMaterials(){return nativeProfile::materials();}
extern "C" unsigned sdkFacadeTier(){return nativeProfile::facadeTier();}
extern "C" unsigned sdkSwellPercent(){return nativeProfile::swellPercent();}
extern "C" bool sdkCityActive(){return sdkReady && inSdkCity();}
#ifdef OPENSCP_SKYLINE_VULKAN
extern "C" bool sdkCityFrameReady(){return load42::canResolve();}
#ifdef OPENSCP_SKYLINE_UNIFIED
extern "C" LONG sdkCityRenderEpoch(){return ReadAcquire(&meshEpoch);}
#endif
#endif
#define OPENSCP_INSTALL_LABEL "installed map + SDK city runtime"
#else
#define OPENSCP_INSTALL_LABEL "installed 23 hooks"
#include "traffic_observation.h"
#endif
#include "road_flattening.h"
#include "ground_face.h"
#include "terrain_surface_size.h"

static void prepare(Byte* capturedImage=nullptr) {
    patches.clear();
    executable.clear();
    codeUsed=0;
    image=capturedImage?capturedImage:reinterpret_cast<Byte*>(GetModuleHandleW(nullptr));
    auto dos=reinterpret_cast<IMAGE_DOS_HEADER*>(image);
    if(dos->e_magic!=IMAGE_DOS_SIGNATURE)throw std::runtime_error("invalid host DOS header");
    auto nt=reinterpret_cast<IMAGE_NT_HEADERS32*>(image+dos->e_lfanew);
    if(nt->Signature!=IMAGE_NT_SIGNATURE || nt->FileHeader.Machine!=IMAGE_FILE_MACHINE_I386)
        throw std::runtime_error("expected x86 game module");
    imageSize=nt->OptionalHeader.SizeOfImage;
    auto sections=IMAGE_FIRST_SECTION(nt);
    for(unsigned i=0;i<nt->FileHeader.NumberOfSections;i++)if(sections[i].Characteristics&IMAGE_SCN_MEM_EXECUTE) {
        if(!inImage(image+sections[i].VirtualAddress,sections[i].Misc.VirtualSize))throw std::runtime_error("invalid code section");
        executable.push_back({image+sections[i].VirtualAddress,sections[i].Misc.VirtualSize});
    }
#ifdef OPENSCP_SDK_PRELOAD
    sdkReady=false;
    if(!nativeProfile::legacy() && mapEnvironments.empty() &&
       !(nativeProfile::flags&nativeProfile::clouds) &&
       (!(nativeProfile::flags&nativeProfile::path) || trafficMode::bypass)){
        prepareSelected(nt);
        return;
    }
#endif
    Byte* terrainEntry=unique("89 86 20 7A 02 00 8B AE 24 7A 02 00 3B FD","terrain.init")-0x84;
    expect(terrainEntry,{0x6a,0xff,0x64,0xa1,0,0,0,0});
    Byte* endEntry=unique("53 56 8B F1 33 DB 38 5E 15 74 0F 8B 4E 18 3B CB 74 05","terrain.end");
#ifdef OPENSCP_SDK_PRELOAD
    // A stock installation needs only the city lifecycle and SDK entries.
    // No zoning relocation, terrain scaling or authored-map patches.
    if(mapEnvironments.empty()){
        sdkReady=false;
        codeMemory=reinterpret_cast<Byte*>(VirtualAlloc(nullptr,65536,MEM_COMMIT|MEM_RESERVE,PAGE_READWRITE));
        if(!codeMemory)throw std::runtime_error("runtime allocation failed");
        terrainOriginal=trampoline(terrainEntry,8);patch(terrainEntry,8,reinterpret_cast<Byte*>(terrainInit));
        endOriginal=trampoline(endEntry,6);patch(endEntry,6,reinterpret_cast<Byte*>(terrainEnd));
        if(nativeProfile::legacy()){
            prepareRetail(nt);
            sdkReady=true;
        }else{
            prepareSelected(nt);
            if(!nativeProfile::needsCity()){
                // Release both lifecycle bindings if no selected feature needs them.
                patches.erase(patches.begin(),patches.begin()+2);
                codeUsed=0;
            }
        }
        DWORD prior;
        if(!VirtualProtect(codeMemory,65536,PAGE_EXECUTE_READ,&prior))throw std::runtime_error("cannot protect private code");
        FlushInstructionCache(GetCurrentProcess(),codeMemory,codeUsed);
        return;
    }
#endif
    Byte* projection=unique("D9 05 ?? ?? ?? ?? D9 1C 24 50 51 52 E8 ?? ?? ?? ?? D9 43 04 83 C4 0C","projection");
    expect(projection+30,{0xd9,0x05});expect(projection+50,{0xe8});
    Byte* width=reinterpret_cast<Byte*>(word(projection+2));
    if(!inImage(width,4) || word(width)!=0x45000000 || word(projection+32)!=uint32_t(width)
       || target(projection+12)!=target(projection+50))throw std::runtime_error("projection semantic mismatch");
    Byte* stamp=unique("F3 0F 10 3D ?? ?? ?? ?? 0F 28 E0 F3 0F 58 C2 0F 28 D9 F3 0F 5C E2 F3 0F 58 CA F3 0F 5C DA F3 0F 5C F7 0F 28 D6 F3 0F 5C EF","stamp");
    Byte* half=reinterpret_cast<Byte*>(word(stamp+4));
    if(!inImage(half,4)||word(half)!=0x44800000)throw std::runtime_error("stamp half extent mismatch");
    expect(stamp+0x4c,{0x0f,0x28,0xc1,0xf3,0x0f,0x5e,0x44,0x24,0x50});
    for(auto pair: {std::pair<int,int>{0x155,24},{0x18a,12}}) {
        expect(stamp+pair.first,{0xd9,0x05});expect(stamp+pair.first+pair.second,{0xe8});
        if(word(stamp+pair.first+2)!=uint32_t(width)||target(stamp+pair.first+pair.second)!=target(projection+12))
            throw std::runtime_error("stamp alignment mismatch");
    }
    constructor=unique("56 68 ?? ?? ?? ?? 68 ?? ?? ?? ?? 6A 31 8B F1 6A 24 56 E8 ?? ?? ?? ??","zoning.ctor");
    bucketDestroy=reinterpret_cast<void*>(word(constructor+2));bucketConstruct=reinterpret_cast<void*>(word(constructor+7));
    Byte* destroyEntry=unique("56 8B F1 8B 86 F8 06 00 00 85 C0 74 0F","zoning.dtor");
    if(word(destroyEntry+0x36)!=uint32_t(bucketDestroy))throw std::runtime_error("zoning destructor mismatch");
    if(!grid)grid=reinterpret_cast<Byte*>(VirtualAlloc(nullptr,gridSize,MEM_COMMIT|MEM_RESERVE,PAGE_READWRITE));
    if(!codeMemory)codeMemory=reinterpret_cast<Byte*>(VirtualAlloc(nullptr,65536,MEM_COMMIT|MEM_RESERVE,PAGE_READWRITE));
    if(!grid||!codeMemory)throw std::runtime_error("runtime allocation failed");
    relocateZoning();
    terrainOriginal=trampoline(terrainEntry,8);patch(terrainEntry,8,reinterpret_cast<Byte*>(terrainInit));
    endOriginal=trampoline(endEntry,6);patch(endEntry,6,reinterpret_cast<Byte*>(terrainEnd));
    expect(constructor-0xb0,{0xf3,0x0f,0x10,0x44,0x24,0x04});
    initOriginal=trampoline(constructor-0xb0,6);patch(constructor-0xb0,6,reinterpret_cast<Byte*>(zoningInit));
    expect(constructor-0x30,{0x53,0x56,0x8b,0xd9,0x57});
    shutdownOriginal=trampoline(constructor-0x30,5);patch(constructor-0x30,5,reinterpret_cast<Byte*>(zoningShutdown));
    destroyOriginal=trampoline(destroyEntry,9);patch(destroyEntry,9,reinterpret_cast<Byte*>(zoningDestroy));
    // Prefix lengths were decoded by the recipe generator's snapshot tests.
    route(constructor+entry_remove,5,entry_remove);
    route(constructor+entry_point,6,entry_point);
    route(constructor+entry_polygon,6,entry_polygon);
    route(constructor+entry_add,6,entry_add);
    route(constructor+entry_parcel,5,entry_parcel);
    surface(projection,6,{0xd8,0xc0,0xd8,0xc0});surface(projection+30,6,{0xd8,0xc0,0xd8,0xc0});
    surface(stamp,8,{0xf3,0x0f,0x58,0xff,0xf3,0x0f,0x58,0xff});
    surface(stamp+0x4f,6,{0xf3,0x0f,0x58,0xc0,0xf3,0x0f,0x58,0xc0});
    surface(stamp+0x155,6,{0xd8,0xc0,0xd8,0xc0});surface(stamp+0x18a,6,{0xd8,0xc0,0xd8,0xc0});
    prepareHeightSampling();
#ifndef OPENSCP_SDK_PRELOAD
    prepareTrafficObservation();
#endif
    prepareRoadFlattening();
    prepareGroundFace();
    prepareSurfacePair();
#ifdef OPENSCP_SDK_PRELOAD
    // No sites are installed until prepare finishes. Keep the full map plan
    // if any SDK entry fails validation, even after other entries matched.
    const auto mapCount=patches.size(), mapBytes=codeUsed;
    sdkReady=false;
    try {
        if(nativeProfile::legacy()){
            prepareRetail(nt);
            sdkReady=true;
        }else prepareSelected(nt);
    } catch(const std::runtime_error& error) {
        patches.resize(mapCount);
        codeUsed=mapBytes;
        log(error.what());
    }
#endif
    DWORD old;
    if(!VirtualProtect(codeMemory,65536,PAGE_EXECUTE_READ,&old))throw std::runtime_error("cannot protect private code");
    FlushInstructionCache(GetCurrentProcess(),codeMemory,codeUsed);
}

static bool install() {
    // Allocate handles and records before suspending. No C++ allocations or logging
    // while other threads may own allocator/loader locks.
    std::vector<HANDLE> handles;
    HANDLE snapshot=CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD,0);
    if(snapshot==INVALID_HANDLE_VALUE)return false;
    THREADENTRY32 row={sizeof(row)};
    bool enumerated=Thread32First(snapshot,&row)!=FALSE;
    if(enumerated)do {
        if(row.th32OwnerProcessID==GetCurrentProcessId() && row.th32ThreadID!=GetCurrentThreadId()) {
            HANDLE thread=OpenThread(THREAD_SUSPEND_RESUME|THREAD_GET_CONTEXT,FALSE,row.th32ThreadID);
            if(!thread) {
                // Threads exiting between snapshot and OpenThread report ERROR_INVALID_PARAMETER.
                if(GetLastError()==ERROR_INVALID_PARAMETER)continue;
                for(auto h:handles)CloseHandle(h);
                CloseHandle(snapshot);
                return false;
            }
            handles.push_back(thread);
        }
    }while(Thread32Next(snapshot,&row));
    CloseHandle(snapshot);if(!enumerated)return false;
    size_t suspended=0;bool ok=true;
    for(auto thread:handles) {
        if(SuspendThread(thread)==DWORD(-1)){
            // A thread that terminated just before SuspendThread cannot execute patch sites.
            DWORD exitCode=0;
            if(GetExitCodeThread(thread,&exitCode) && exitCode!=STILL_ACTIVE)continue;
            ok=false;break;
        }
        suspended++;
        CONTEXT context={};context.ContextFlags=CONTEXT_CONTROL;
        if(!GetThreadContext(thread,&context)){ok=false;break;}
        for(auto& p:patches)if(context.Eip>=uint32_t(p.site)&&context.Eip<uint32_t(p.site+p.before.size()))ok=false;
        if(!ok)break;
    }
    size_t writable=0;
    if(ok)for(auto& p:patches) {
        if(memcmp(p.site,p.before.data(),p.before.size()) || !VirtualProtect(p.site,p.before.size(),PAGE_EXECUTE_READWRITE,&p.protect)){ok=false;break;}
        writable++;
    }
    if(ok)for(auto& p:patches)memcpy(p.site,p.after.data(),p.after.size());
    for(size_t i=writable;i>0;i--) {auto& p=patches[i-1];DWORD unused;VirtualProtect(p.site,p.before.size(),p.protect,&unused);}
    if(ok)FlushInstructionCache(GetCurrentProcess(),nullptr,0);
    for(size_t i=0;i<suspended;i++)ResumeThread(handles[i]);
    for(auto h:handles)CloseHandle(h);
    return ok;
}

static bool tryInstallWithRetry() {
    for (int attempt = 0; attempt < 3; ++attempt) {
        if (install()) return true;
        if (attempt + 1 < 3) { SwitchToThread(); Sleep(1); }
    }
    return false;
}

static void reportInstalled(bool deferred) {
    const char* detail=deferred ? OPENSCP_INSTALL_LABEL " after deferred retry; disk EXE unchanged"
                                : OPENSCP_INSTALL_LABEL "; disk EXE unchanged";
#ifdef OPENSCP_SDK_PRELOAD
    if(mapEnvironments.empty())detail="installed stock city SDK; disk EXE unchanged";
    if(!sdkReady)detail="installed map only; SDK profile mismatch; disk EXE unchanged";
    if(!nativeProfile::legacy())detail=nativeProfile::detail();
#endif
    log(detail);
    writeStatus("active",detail);
}

static bool needsContour(){
#ifdef OPENSCP_SDK_PRELOAD
    return nativeProfile::legacy() || nativeProfile::materials() || !mapEnvironments.empty();
#else
    return true;
#endif
}
static void prepareAndInstall() {
    try {
        prepare();
        if (patches.empty() || tryInstallWithRetry()) {
            contourEnabled=needsContour();
            InterlockedExchange(&bootState, 2);
            reportInstalled(false);
        } else {
            InterlockedExchange(&bootState, 1);
            log("runtime: installation deferred (thread or memory check failed)");
            writeStatus("deferred", "installation deferred (thread or memory check failed)");
        }
    } catch(const std::exception& error) {
        InterlockedExchange(&bootState, -1);
        log(error.what());
        log("runtime: disabled; no hooks installed");
        writeStatus("disabled", error.what());
    }
}
static void guardedInstall() {
    __try {prepareAndInstall();}
    __except(EXCEPTION_EXECUTE_HANDLER){
        InterlockedExchange(&bootState, -1);
        log("runtime: inaccessible or undecoded code; disabled");
        writeStatus("disabled", "inaccessible or undecoded code");
    }
}

extern "C" void bootstrap() {
    LONG state = InterlockedCompareExchange(&bootState, 0, 0);
    if (state == 2 || state == -1) return;
    AcquireSRWLockExclusive(&bootLock);
    state = InterlockedCompareExchange(&bootState, 0, 0);
    if (state == 1) {
        if (patches.empty() || tryInstallWithRetry()) {
            contourEnabled=needsContour();
            InterlockedExchange(&bootState, 2);
            reportInstalled(true);
        }
        ReleaseSRWLockExclusive(&bootLock);
        return;
    }
    if (state != 0) {
        ReleaseSRWLockExclusive(&bootLock);
        return;
    }

    const DWORD cfgLen = GetModuleFileNameW(selfModule,configuration,_countof(configuration));
    wchar_t* end = (cfgLen && cfgLen < _countof(configuration)) ? wcsrchr(configuration,L'\\') : nullptr;
    if(!end || _countof(configuration) - size_t(end + 1 - configuration) < 48){InterlockedExchange(&bootState,-1);ReleaseSRWLockExclusive(&bootLock);return;}
    wcscpy_s(end+1,_countof(configuration)-size_t(end+1-configuration),L"OpenSCP-map-runtime.ini");
    if(GetFileAttributesW(configuration)==INVALID_FILE_ATTRIBUTES) {
        InterlockedExchange(&bootState,-1);
        ReleaseSRWLockExclusive(&bootLock);
        return;
    }

    wchar_t path[1024]={};GetModuleFileNameW(nullptr,path,_countof(path));
    const wchar_t* name=wcsrchr(path,L'\\');name=name?name+1:path;
    const Byte* hostBase = reinterpret_cast<const Byte*>(GetModuleHandleW(nullptr));
    if(_wcsicmp(name,L"SimCity.exe") && !probeSimCityImage(hostBase)) {
        // Leave non-game helper executables in the folder untouched.
        InterlockedExchange(&bootState,-1);
        ReleaseSRWLockExclusive(&bootLock);
        return;
    }

    wcsncpy_s(hostExeName,name,_TRUNCATE);
    recordHostPeFacts(hostBase);
    wcscpy_s(statusPath,configuration);
    wchar_t* statusEnd=wcsrchr(statusPath,L'\\');
    if(statusEnd)wcscpy_s(statusEnd+1,_countof(statusPath)-size_t(statusEnd+1-statusPath),L"OpenSCP-map-runtime.status.json");

    GetPrivateProfileStringW(L"runtime",L"log",L"",logPath,_countof(logPath),configuration);
    log((std::string("graphics: d3d9 backend = ") + d3d9BackendLabel).c_str());
    environment=GetPrivateProfileIntW(L"map",L"environment",0,configuration);
    configuredEnvironment=environment;
#ifdef OPENSCP_SDK_PRELOAD
    // Once on the existing factory path, outside DllMain, before map discovery.
    nativeProfile::configure(configuration);
    if(nativeProfile::legacy())openscp_sdk_preload();
#endif
#ifndef OPENSCP_SDK_PRELOAD
    if(!environment || GetPrivateProfileIntW(L"map",L"width",0,configuration)!=8192) {
        InterlockedExchange(&bootState,-1);
        log("runtime: no enabled 8K descriptor");
        writeStatus("disabled","no enabled 8K descriptor in OpenSCP-map-runtime.ini");
        ReleaseSRWLockExclusive(&bootLock);
        return;
    }
#endif
    try {
        mapEnvironments.clear();
        if(environment && GetPrivateProfileIntW(L"map",L"width",0,configuration)==8192)
            discoverMaps(std::wstring(configuration,end+1)+L"..\\SimCityData\\");
#ifndef OPENSCP_SDK_PRELOAD
        if(mapEnvironments.empty()) {
            InterlockedExchange(&bootState,-1);
            log("runtime: no eligible 8K packages");
            writeStatus("disabled","no eligible 8K packages discovered in SimCityData");
            ReleaseSRWLockExclusive(&bootLock);
            return;
        }
#endif
    } catch(...) {
        InterlockedExchange(&bootState,-1);
        log("runtime: map discovery failed");
        writeStatus("disabled","map discovery failed");
        ReleaseSRWLockExclusive(&bootLock);
        return;
    }
    guardedInstall();
    ReleaseSRWLockExclusive(&bootLock);
}
BOOL WINAPI DllMain(HINSTANCE module,DWORD reason,LPVOID) {
    if(reason==DLL_PROCESS_ATTACH){selfModule=module;DisableThreadLibraryCalls(module);}
    return TRUE;
}
