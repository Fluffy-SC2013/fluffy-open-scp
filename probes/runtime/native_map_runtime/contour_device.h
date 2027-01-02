#pragma once
#include <d3d9.h>
#include <atomic>
#include "contour_shader.h"
#ifdef OPENSCP_SDK_PRELOAD
#include "sdk_device_generation.h"
#include "sdk_storm.h"
#include "sdk_wind.h"
#ifdef OPENSCP_SKYLINE_VULKAN
#include "sdk_vulkan.h"
#ifdef OPENSCP_SCENE73
#include "sdk_live_scene.h"
#endif
#endif
#endif

extern "C" bool authoredMapActive();
extern "C" void mapDiagnostic(const char*);

namespace contour {
using CreateShader = HRESULT (WINAPI*)(IDirect3DDevice9*, const DWORD*, IDirect3DPixelShader9**);
using CreateDevice = HRESULT (WINAPI*)(IDirect3D9*, UINT, D3DDEVTYPE, HWND, DWORD,
                                      D3DPRESENT_PARAMETERS*, IDirect3DDevice9**);
using CreateDeviceEx = HRESULT (WINAPI*)(IDirect3D9Ex*, UINT, D3DDEVTYPE, HWND, DWORD,
                                        D3DPRESENT_PARAMETERS*, D3DDISPLAYMODEEX*,
                                        IDirect3DDevice9Ex**);
using SetShader = HRESULT (WINAPI*)(IDirect3DDevice9*, IDirect3DPixelShader9*);
using ReleaseShader = ULONG (WINAPI*)(IDirect3DPixelShader9*);

// Map each distinct COM vtable to its own original slot so IDirect3D9 vs
// IDirect3D9Ex or probe vs hardware devices in wrappers like dgVoodoo2/DXVK
// never cross-dispatch another class's method pointer.
template<class Fn, unsigned Capacity = 8>
struct SlotTable {
    struct Entry {
        std::atomic<const void*> vtable{nullptr};
        std::atomic<Fn> original{nullptr};
    };
    Entry entries[Capacity];
    std::atomic<LONG> count{0};

    Fn get(const void* object) const {
        const void* vtable = *reinterpret_cast<const void* const*>(object);
        // Bind publishes the completed entry before installing the wrapper.
        // An acquire load needs no locked read/modify/write on each draw.
        const LONG n = count.load(std::memory_order_acquire);
        for (LONG i = 0; i < n; ++i) {
            if (entries[i].vtable == vtable) return entries[i].original.load(std::memory_order_acquire);
        }
        return n > 0 ? entries[0].original.load(std::memory_order_acquire) : nullptr;
    }
};

static SlotTable<CreateShader> originalShader;
static SlotTable<CreateDevice> originalDevice;
static SlotTable<CreateDeviceEx> originalDeviceEx;
static SlotTable<SetShader> originalSet;
static SlotTable<ReleaseShader> originalShaderRelease;

// Windows may retire its app-compat dispatch during EndStateBlock.
// Accept only that transition to the system runtime, never an overlay.
inline bool systemMethod(void* address,const wchar_t* name){
    HMODULE module=nullptr;
    if(!address || !GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS |
        GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,reinterpret_cast<LPCWSTR>(address),&module))return false;
    wchar_t folder[MAX_PATH],path[MAX_PATH];
    const auto n=GetSystemDirectoryW(folder,MAX_PATH);
    const auto len=GetModuleFileNameW(module,path,MAX_PATH);
    return n && n<MAX_PATH && len>n && len<MAX_PATH && path[n]==L'\\' &&
           !_wcsnicmp(folder,path,n) && !_wcsicmp(path+n+1,name);
}
template<class Fn>
void bind(void* object, unsigned index, Fn replacement, SlotTable<Fn>& table, bool rearm = false) {
    static SRWLOCK lock = SRWLOCK_INIT;
    void** vtable = *reinterpret_cast<void***>(object);
    void** slot = vtable + index;
    AcquireSRWLockExclusive(&lock);
    bool known = (*slot == reinterpret_cast<void*>(replacement));
    for (LONG i = 0; !known && i < table.count; ++i) {
        if (table.entries[i].vtable != vtable) continue;
        known = true;
        // A mutable D3D9 device table may restore its original slots in
        // place. Never displace a different provider or record our wrapper.
        void* original = reinterpret_cast<void*>(table.entries[i].original.load(std::memory_order_acquire));
        if(!rearm)break;
        void* restored=*slot;
        if(restored!=original && !(systemMethod(original,L"apphelp.dll") &&
                                  systemMethod(restored,L"d3d9.dll")))break;
        DWORD oldProtect;
        if (VirtualProtect(slot, sizeof(void*), PAGE_READWRITE, &oldProtect)) {
            if(restored!=original)
                table.entries[i].original.store(reinterpret_cast<Fn>(restored),std::memory_order_release);
            if(InterlockedCompareExchangePointer(slot,reinterpret_cast<void*>(replacement),restored)!=restored)
                table.entries[i].original.store(reinterpret_cast<Fn>(original),std::memory_order_release);
            DWORD ignored;
            VirtualProtect(slot, sizeof(void*), oldProtect, &ignored);
        }
    }
    DWORD protection;
    if (!known && table.count < 8 && VirtualProtect(slot, sizeof(void*), PAGE_READWRITE, &protection)) {
        Fn current = reinterpret_cast<Fn>(*slot);
        const LONG idx = table.count;
        table.entries[idx].vtable = vtable;
        table.entries[idx].original = current;
        table.count.store(idx + 1, std::memory_order_release);
        void* prior = InterlockedCompareExchangePointer(slot, reinterpret_cast<void*>(replacement),
                                                        reinterpret_cast<void*>(current));
        if (prior != reinterpret_cast<void*>(current)) {
            table.count.store(idx, std::memory_order_release);
            table.entries[idx].vtable = nullptr;
            table.entries[idx].original = nullptr;
        }
        DWORD ignored;
        VirtualProtect(slot, sizeof(void*), protection, &ignored);
    }
    ReleaseSRWLockExclusive(&lock);
}

// D3D caches shaders across cities. Always return the unmodified shader to the
// game, cache the compiled 8K twin per (device, shader) so TileCache
// terrain updates during road dragging never re-run CreatePixelShader, and
// release the twin immediately when the game's pixel shader reaches refcount 0.
enum class VariantMode { Terrain, Reference, ClearBloom, FocusReference, ClearDepth, SimpleQuad,
                         CityClear, CityFocus };
struct Variant {
    IDirect3DPixelShader9* key;
    IDirect3DDevice9* device;
    IDirect3DPixelShader9* compiled;
    VariantMode mode;
    DWORD code[SHADER_WORDS];
};
static Variant variants[64];

// 4-way set-associative negative cache (16,384 slots) prevents hash-collision
// GetFunction/HeapAlloc thrashing across the ~1,500 shaders in 0x40212004.
static constexpr unsigned UNRELATED_SETS = 4096;
static constexpr unsigned UNRELATED_WAYS = 4;
// Identity-only hits need no twin pointer or lifetime lock. The exclusive
// writer clears a key before attaching any variant to the same shader.
static std::atomic<IDirect3DPixelShader9*> unrelated[UNRELATED_SETS][UNRELATED_WAYS]{};
static unsigned char unrelatedHand[UNRELATED_SETS];
static unsigned bucket(IDirect3DPixelShader9* shader) {
    uintptr_t v = reinterpret_cast<uintptr_t>(shader);
    v ^= v >> 16;
    return static_cast<unsigned>((v >> 4) & (UNRELATED_SETS - 1));
}
// Keep a compact index into the existing table. A linear scan used to
// step over 896 shader words per entry even for a repeated binding.
// Links are one-based. Rebuild in reverse to preserve the exact first
// matching mode after wraparound, even when several keys hash together.
// Only key changes under the exclusive lock need a rebuild. Trimming or
// recreating a compiled twin never changes its key or table position.
struct VariantIndex {
    unsigned char head[256]{};
    unsigned char next[64]{};
#if defined(OPENSCP_SCENE74) && defined(OPENSCP_SDK_PRELOAD)
    // Published only after a full rebuild. A set bit still needs a locked
    // lookup for collisions, device ownership and the selected pass.
    std::atomic<unsigned> combine[8]{};
    bool mayCombine(IDirect3DPixelShader9* key) const {
        const unsigned b=bucket(key)%256;
        return (combine[b/32].load(std::memory_order_acquire)&(1u<<(b%32)))!=0;
    }
#endif

    void rebuild(const Variant (&slots)[64]) {
#if defined(OPENSCP_SCENE74) && defined(OPENSCP_SDK_PRELOAD)
        unsigned mask[8]{};
#endif
        memset(head, 0, sizeof(head));
        for (unsigned i = 64; i; --i) {
            if (!slots[i-1].key) continue;
            const unsigned b=bucket(slots[i-1].key)%256;
            auto& first = head[b];
#if defined(OPENSCP_SCENE74) && defined(OPENSCP_SDK_PRELOAD)
            const auto mode=slots[i-1].mode;
            if(mode==VariantMode::SimpleQuad || mode==VariantMode::ClearBloom ||
               mode==VariantMode::CityClear || mode==VariantMode::CityFocus)
                mask[b/32]|=1u<<(b%32);
#endif
            next[i-1] = first;
            first = static_cast<unsigned char>(i);
        }
#if defined(OPENSCP_SCENE74) && defined(OPENSCP_SDK_PRELOAD)
        for(unsigned i=0;i<8;++i)combine[i].store(mask[i],std::memory_order_release);
#endif
    }
    unsigned first(IDirect3DPixelShader9* key) const {
        return head[bucket(key) % 256];
    }
};
static VariantIndex variantIndex;
static SRWLOCK variantLock = SRWLOCK_INIT;
static unsigned nextVariant;
#ifdef OPENSCP_SDK_PRELOAD
static volatile LONG shaderEpoch;
namespace draw {
static void syncSceneThread(IDirect3DDevice9*);
#if defined(OPENSCP_SCENE73) || defined(OPENSCP_SCENE74)
extern "C" bool sdkCityFrameReady();
static bool scenePass(IDirect3DDevice9*);
#endif
struct Request {
    uintptr_t source;
    unsigned mode;
};
static bool repeated(IDirect3DDevice9*,Request);
static void rememberRequest(Request);
static bool alreadyBound(IDirect3DDevice9*,IDirect3DPixelShader9*);
static HRESULT submitShader(IDirect3DDevice9*,IDirect3DPixelShader9*,SetShader);
}
#endif

// A previous request can only stand for its effective binding until
// a writer publishes a new selection, including an eviction or replacement
// at the same address. Invalidate before releasing the exclusive lock.
static void publishVariants(bool changed=true){
#ifdef OPENSCP_SDK_PRELOAD
    if(changed)InterlockedIncrement(&shaderEpoch);
#else
    (void)changed;
#endif
    ReleaseSRWLockExclusive(&variantLock);
}

#if defined(OPENSCP_SCENE84) && defined(OPENSCP_SKYLINE_PHOTO) && defined(OPENSCP_SDK_PRELOAD)
#define OPENSCP_OCEAN_PHASE 1
namespace draw {static bool weatherPass(IDirect3DDevice9*);}
#include "sdk_ocean.h"
extern "C" unsigned sdkSelectedMaterials();
extern "C" bool sdkCloudCity();
extern "C" unsigned sdkSwellPercent();
extern "C" unsigned sdkFacadeTier();
extern "C" unsigned sdk_facade_material(const DWORD*,unsigned,DWORD*,unsigned);
#if defined(OPENSCP_SCENE74) && defined(OPENSCP_SKYLINE_FOCUS)
#define OPENSCP_FACADE_COMPARE 1
extern "C" unsigned sdk_facade_reference(const DWORD*,unsigned,DWORD*);
#include "sdk_facade_compare.h"
#ifdef OPENSCP_SCENE111
namespace draw {static void facadeSides(IDirect3DDevice9*,IDirect3DPixelShader9*);}
#endif
#endif
extern "C" bool sdk_selected_material(const DWORD*,unsigned,unsigned);
#include "sdk_weather_material.h"
#endif
static ULONG WINAPI releaseShader(IDirect3DPixelShader9* shader) {
    const ULONG remaining = originalShaderRelease.get(shader)(shader);
    if (remaining != 0 || !shader) return remaining;
#ifdef OPENSCP_OCEAN_PHASE
    ocean::forget(shader);
#ifdef OPENSCP_FACADE_COMPARE
    facadeCompare::discard(shader);
#endif
#endif
#ifdef OPENSCP_SDK_PRELOAD
    InterlockedIncrement(&shaderEpoch);
#endif
    IDirect3DPixelShader9* toRelease[64] = {};
    unsigned relCount = 0;
    AcquireSRWLockExclusive(&variantLock);
    for (auto& slot : unrelated[bucket(shader)]) if (slot == shader) slot.store(nullptr,std::memory_order_release);
    bool removed = false;
    for (auto& v : variants) if (v.key == shader) {
        removed = true;
        v.key = nullptr;
        v.device = nullptr;
        if (v.compiled) {
            toRelease[relCount++] = v.compiled;
            v.compiled = nullptr;
        }
    }
    if (removed) variantIndex.rebuild(variants);
    publishVariants();
    for (unsigned i = 0; i < relCount; ++i) toRelease[i]->Release();
    return 0;
}

static void remember(IDirect3DPixelShader9* shader, const DWORD* candidate,
                     IDirect3DDevice9* owner=nullptr, IDirect3DPixelShader9* warm=nullptr,
                     VariantMode mode=VariantMode::Terrain, bool append=false) {
    IDirect3DPixelShader9* toRelease[65] = {};
    unsigned relCount = 0;
    AcquireSRWLockExclusive(&variantLock);
    bool changed = candidate != nullptr;
    // Clear stale identities once, before attaching siblings to the same key.
    for (auto& v : variants) if (v.key == shader && (!append || v.mode==mode)) {
        changed = true;
        v.key = nullptr;
        v.device = nullptr;
        if (v.compiled) {
            toRelease[relCount++] = v.compiled;
            v.compiled = nullptr;
        }
    }
    const unsigned b = bucket(shader);
    auto& set = unrelated[b];
    for (auto& slot : set) if (slot == shader) slot.store(nullptr,std::memory_order_release);
    if (candidate) {
        auto& v = variants[nextVariant++ % 64];
        if (v.compiled) {
            toRelease[relCount++] = v.compiled;
            v.compiled = nullptr;
        }
        v.key = shader;
        v.mode = mode;
        v.device = warm ? owner : nullptr;
        v.compiled = warm; // adopt the creation reference
        memcpy(v.code, candidate, sizeof(v.code));
    } else {
        bool placed = false;
        for (auto& slot : set) if (!slot) {
            slot.store(shader,std::memory_order_release);
            placed = true;
            break;
        }
        if (!placed) {
            const unsigned way = unrelatedHand[b]++ & (UNRELATED_WAYS - 1);
            set[way].store(shader,std::memory_order_release);
        }
    }
    if (changed) variantIndex.rebuild(variants);
    publishVariants();
    for (unsigned i = 0; i < relCount; ++i) toRelease[i]->Release();
}

inline void evictCreationCache() {
#ifdef OPENSCP_FACADE_COMPARE
    facadeCompare::discard(nullptr);
#endif
    IDirect3DPixelShader9* toRelease[64] = {};
    unsigned relCount = 0;
    AcquireSRWLockExclusive(&variantLock);
    for (auto& v : variants) {
        v.key = nullptr;
        v.device = nullptr;
        if (v.compiled) {
            toRelease[relCount++] = v.compiled;
            v.compiled = nullptr;
        }
    }
    variantIndex.rebuild(variants);
    for(auto& set:unrelated)for(auto& slot:set)slot.store(nullptr,std::memory_order_release);
    publishVariants();
    for (unsigned i = 0; i < relCount; ++i) toRelease[i]->Release();
}

#ifdef OPENSCP_SDK_PRELOAD
extern "C" unsigned sdk_material(const DWORD*,unsigned,DWORD*,unsigned);
extern "C" bool sdkMaterialsEnabled();
extern "C" bool sdk_material_candidate(unsigned);
extern "C" unsigned sdk_material_cached(const DWORD*,unsigned,DWORD*,bool,unsigned);
#ifdef OPENSCP_SKYLINE_COMPARE
#pragma comment(lib,"user32.lib")
extern "C" unsigned sdk_bloom_reference(const DWORD*,unsigned,DWORD*,unsigned);
static thread_local bool showReference;
#ifdef OPENSCP_SKYLINE_FOCUS
extern "C" unsigned sdk_focus_variant(const DWORD*,unsigned,DWORD*,unsigned,bool);
#if defined(OPENSCP_SCENE107) && defined(OPENSCP_SDK_PRELOAD)
extern "C" unsigned sdk_city_bloom(const DWORD*,unsigned,DWORD*,unsigned,bool);
#endif
extern "C" bool sdkCityActive();
// A bind can precede BeginScene or come from a different playback thread.
// Persist the user's choice, never a thread's last BeginScene result.
struct FocusToggle {
    std::atomic<bool> enabled{true},held{false};
    bool update(bool pressed){
        if(!held.exchange(pressed) && pressed)enabled=!enabled;
        return enabled;
    }
};
static FocusToggle focusToggle;
static bool cityFocus(){return focusToggle.enabled && sdkCityActive();}
#endif
static bool cityChord(int key){
    if(!(GetAsyncKeyState(key)&0x8000) || !(GetAsyncKeyState(VK_CONTROL)&0x8000))return false;
    DWORD pid=0;
    GetWindowThreadProcessId(GetForegroundWindow(),&pid);
    return pid==GetCurrentProcessId();
}
#ifdef OPENSCP_SCENE111
enum class ComparisonKey { None, Facade, Split };
static ComparisonKey comparisonKey(){
    if(cityChord(VK_F8))
        return (GetAsyncKeyState(VK_SHIFT)&0x8000)?ComparisonKey::Facade:ComparisonKey::Split;
    return cityChord(VK_F6)?ComparisonKey::Facade:ComparisonKey::None;
}
// Read both comparisons at the same boundaries. A press that arrives after
// the walls were drawn can acknowledge input, never a material switch.
static bool comparisonAtResolve(){
    const auto key=comparisonKey();
    if(key==ComparisonKey::Facade && facadeCompare::feedback==facadeCompare::Feedback::Off)
        facadeCompare::feedback=facadeCompare::Feedback::Requested;
    return key==ComparisonKey::Split && !facadeCompare::held;
}
#endif
#endif
// Corrected terrain shaders are immutable and device-local. Prepare
// only known variants, only for authored maps with ample address space.
// On pressure or compilation failure retain the existing lazy path.
static IDirect3DPixelShader9* warmVariant(IDirect3DDevice9* device,const DWORD* code,
                                        unsigned available){
    if(available<256 || !sdkMaterialsEnabled() || !authoredMapActive())return nullptr;
    IDirect3DPixelShader9* warm=nullptr;
    auto create=originalShader.get(device);
    if(!create || FAILED(create(device,code,&warm)))return nullptr;
    return warm;
}
// Evict older twins first. Their exact source-specific bytecode remains
// available for lazy compilation. Never call Release under variantLock.
static void trimCompiled(IDirect3DDevice9* device,unsigned keep){
#ifdef OPENSCP_FACADE_COMPARE
    facadeCompare::discard(nullptr,device);
#endif
    IDirect3DPixelShader9* release[64];
    unsigned count=0;
    AcquireSRWLockExclusive(&variantLock);
    for(unsigned i=0;i<64;++i){
        auto& v=variants[(nextVariant-1-i)%64];
        if(v.device!=device || !v.compiled)continue;
        if(keep){--keep;continue;}
        release[count++]=v.compiled;
        v.compiled=nullptr;
        v.device=nullptr;
    }
    publishVariants(count!=0);
    for(unsigned i=0;i<count;++i)release[i]->Release();
}
static unsigned availableMB(){
    MEMORYSTATUSEX info={};
    info.dwLength=sizeof(info);
    return GlobalMemoryStatusEx(&info)?unsigned(info.ullAvailVirtual>>20):0;
}
static unsigned twinBudget(unsigned available){
    return available>=256?64u:available>=128?8u:0u;
}
static bool compactWater(){
    char value[16]={};
    return GetEnvironmentVariableA("OPENSCP_WATER_SSR",value,sizeof(value))==7 &&
        !strcmp(value,"compact");
}
#include "sdk_material_residency.h"
#ifdef OPENSCP_SCENE74
#include "sdk_lot_atlas.h"
#endif
#if defined(OPENSCP_SCENE107) && defined(OPENSCP_SDK_PRELOAD)
#include "sdk_facade_relief.h"
#endif
struct Alternatives {
#ifdef OPENSCP_OCEAN_PHASE
    DWORD ocean[2048];
    bool road,fog;
#endif
    DWORD light[SHADER_WORDS];
#ifdef OPENSCP_SKYLINE_FOCUS
    DWORD focus[SHADER_WORDS],focusReference[SHADER_WORDS];
#if defined(OPENSCP_SCENE107) && defined(OPENSCP_SDK_PRELOAD)
    DWORD clearCity[SHADER_WORDS],focusCity[SHADER_WORDS];
#endif
#endif
};
static unsigned materialCode(const DWORD* code,DWORD (&out)[2048],bool compact,unsigned available,
                             Alternatives* alt){
#ifdef OPENSCP_OCEAN_PHASE
    if(alt && (uintptr_t(code)&3)){
        const unsigned mask=sdkSelectedMaterials();
        if(mask && !(mask&4))return 0;
#if defined(OPENSCP_SCENE107) && defined(OPENSCP_SDK_PRELOAD)
        // Packed streams can have an unaligned shader after the preceding
        // record. Copy only a complete combiner or shadow receiver. The Rust adapter
        // still checks its exact retail identity. Leave all other passes alone.
        auto src=reinterpret_cast<const BYTE*>(code);
        if(!mask && sdkFacadeTier()==3 && facadeRelief::read(src)==0xffff0300){
            DWORD aligned[185]={0xffff0300};
            auto p=src+4;
            while((facadeRelief::read(p)&65535)==D3DSIO_COMMENT){
                p+=4*(1+((facadeRelief::read(p)>>16)&32767));
                if(p-src>65536*4)return 0;
            }
            for(unsigned n=0;n<184;){
                const auto op=facadeRelief::read(p+4*n);
                if(op==D3DSIO_END){
                    if(n==39 || n==183 || n==120){
                        memcpy(aligned+1,p,4*(n+1));
                        return materialCode(aligned,out,compact,available,alt);
                    }
                    break;
                }
                n+=1+((op>>24)&15);
            }
        }
#endif
        const unsigned count=weatherMaterial::packedFog(reinterpret_cast<const BYTE*>(code),out,alt->ocean);
        alt->fog=count!=0;
        return count;
    }
#endif
    if(!code || (uintptr_t(code)&3) || *code!=0xffff0300)return false;
    const DWORD* body=code+1;
    while((*body&65535)==65534){
        body+=1+((*body>>16)&32767);
        if(body-code>65536)return false;
    }
    unsigned n=0;
    while(n<1496 && body[n]!=65535)n+=1+((body[n]>>24)&15);
    bool depth=false;
#ifdef OPENSCP_SKYLINE_FOCUS
    depth=alt && (n+1==84 || n+1==257);
#endif
    if(n>=1496)return 0;
#ifdef OPENSCP_OCEAN_PHASE
    // Explicit sessions may only enter the exact selected material passes.
    // Never run the legacy weather, atlas, focus or postprocessing profile.
    if(const unsigned mask=sdkSelectedMaterials()){
        if((mask&4) && alt && weatherMaterial::fog(body,n+1,alt->ocean)){
            alt->fog=true;
            out[0]=0xffff0300;
            memcpy(out+1,body,(n+1)*4);
            return n+2;
        }
        if(n+1!=190 && n+1!=353 && n+1!=653 && n+1!=688)return 0;
        DWORD selected[688];
        memcpy(selected,body,(n+1)*sizeof(DWORD));
        if(!sdk_selected_material(selected,n+1,mask))return 0;
        const unsigned count=sdk_material_cached(selected,n+1,out,compact,available);
        if(count && alt && (n+1==688 || n+1==353) &&
           !ocean::sdk_swell_variant(selected,n+1,alt->ocean,2048,compact))alt->ocean[0]=0;
        return count;
    }
#endif
#ifdef OPENSCP_SCENE74
    if(auto words=lotAtlas::protect(body,n+1,out))return words;
#endif
#ifdef OPENSCP_OCEAN_PHASE
    if(alt){
        alt->fog=weatherMaterial::fog(body,n+1,alt->ocean);
        if(alt->fog || weatherMaterial::road(body,n+1,alt->ocean)){
            // The stock body remains the fallback if variant creation fails.
            alt->road=!alt->fog;
            out[0]=0xffff0300;
            memcpy(out+1,body,(n+1)*4);
            return n+2;
        }
    }
#endif
    if(!depth && !sdk_material_candidate(n+1))return 0;
    // Copy under the adapter exception guard before taking any cache lock.
    DWORD input[1496];
    memcpy(input,body,(n+1)*sizeof(DWORD));
#ifdef OPENSCP_SKYLINE_FOCUS
    if(depth){
        if(!sdk_focus_variant(input,n+1,alt->focus,SHADER_WORDS,false))return 0;
        // Use the exact retail instructions when focus is off or outside a city.
        out[0]=0xffff0300;
        memcpy(out+1,input,(n+1)*sizeof(DWORD));
        return n+2;
    }
#endif
    const unsigned count=sdk_material_cached(input,n+1,out,compact,available);
#ifdef OPENSCP_OCEAN_PHASE
    if(count && alt && (n+1==688 || n+1==353) &&
       !ocean::sdk_swell_variant(input,n+1,alt->ocean,2048,compact))alt->ocean[0]=0;
#endif
#ifdef OPENSCP_SKYLINE_COMPARE
    if(count && alt && (n+1==40 || n+1==184)){
        if(!sdk_bloom_reference(input,n+1,alt->light,SHADER_WORDS))alt->light[0]=0;
#ifdef OPENSCP_SKYLINE_FOCUS
        if(!sdk_focus_variant(input,n+1,alt->focus,SHADER_WORDS,false) ||
           !sdk_focus_variant(input,n+1,alt->focusReference,SHADER_WORDS,true))
            alt->focus[0]=alt->focusReference[0]=0;
#if defined(OPENSCP_SCENE107) && defined(OPENSCP_SDK_PRELOAD)
        if(sdkFacadeTier()==3 && alt->focus[0] &&
           (!sdk_city_bloom(input,n+1,alt->clearCity,SHADER_WORDS,false) ||
            !sdk_city_bloom(input,n+1,alt->focusCity,SHADER_WORDS,true)))
            alt->clearCity[0]=alt->focusCity[0]=0;
#endif
#endif
    }
#else
    (void)alt;
#endif
    return count;
}
static unsigned tryMaterial(const DWORD* code,DWORD (&out)[2048],bool compact=compactWater(),
                            unsigned available=availableMB(),Alternatives* alt=nullptr){
    __try{return materialCode(code,out,compact,available,alt);}
    __except(EXCEPTION_EXECUTE_HANDLER){return false;}
}
#endif
#if defined(OPENSCP_SCENE74) && defined(OPENSCP_SDK_PRELOAD)
#include "sdk_atlas_gradient.h"
#include "sdk_tree_relief.h"
#include "sdk_facade_relief.h"
#ifdef OPENSCP_OCEAN_PHASE
// Packed streams can be unaligned. Copy only bounded candidate bodies to
// aligned storage before calling Rust, which verifies the complete hash.
static unsigned facadeLighting(const DWORD* code,DWORD (&out)[2048],unsigned tier,bool reference=false){
    __try {
        auto p=reinterpret_cast<const BYTE*>(code);
        if(!p || facadeRelief::read(p)!=0xffff0300)return 0;
        p+=4;
        while((facadeRelief::read(p)&65535)==D3DSIO_COMMENT){
            p+=4*(1+((facadeRelief::read(p)>>16)&32767));
            if(p-reinterpret_cast<const BYTE*>(code)>65536*4)return 0;
        }
        unsigned n=0;
        for(;n<1496;){
            const auto op=facadeRelief::read(p+4*n);
            if(op==D3DSIO_END)break;
            n+=1+((op>>24)&15);
        }
        if(n>=1496 || !sdk_material_candidate(n+1))return 0;
        DWORD body[1496];
        memcpy(body,p,(n+1)*4);
#ifdef OPENSCP_FACADE_COMPARE
        if(reference && tier==3)return sdk_facade_reference(body,n+1,out);
#else
        (void)reference;
#endif
        return sdk_facade_material(body,n+1,out,tier);
    }__except(EXCEPTION_EXECUTE_HANDLER){return 0;}
}
#endif
// Exact retail simpleQuad (0x708020c8) PS body identical across all 4 quality
// tiers (T0..T3): dcl_texcoord_pp v0.xy; dcl_2d s0; texld_pp oC0, v0, s0; end.
static bool isSimpleQuadCode(const DWORD* code){
    // Packed 40212004 contains this same blit at different byte
    // alignments. A missed key here skips the pre-HUD lighting resolve.
    const auto start=reinterpret_cast<const BYTE*>(code);
    if(!start || facadeRelief::read(start)!=0xffff0300)return false;
    auto body=start+4;
    for(;;){
        const auto op=facadeRelief::read(body);
        if((op&65535)!=D3DSIO_COMMENT)break;
        body+=4*(1+((op>>16)&32767));
        if(body-start>65536*4)return false;
    }
    static constexpr DWORD kSimpleQuad[11]={
        0x0200001fu,0x80000005u,0x90230000u,
        0x0200001fu,0x90000000u,0xa00f0800u,
        0x03000042u,0x802f0800u,0x90e40000u,0xa0e40800u,
        0x0000ffffu
    };
    return !memcmp(body,kSimpleQuad,sizeof(kSimpleQuad));
}
static bool trySimpleQuad(const DWORD* code){
    __try{return isSimpleQuadCode(code);}
    __except(EXCEPTION_EXECUTE_HANDLER){return false;}
}
#endif
static HRESULT WINAPI createShader(IDirect3DDevice9* device, const DWORD* code,
                                   IDirect3DPixelShader9** result) {
#ifdef OPENSCP_SDK_PRELOAD
    InterlockedIncrement(&shaderEpoch);
    DWORD material[2048];
#ifdef OPENSCP_SKYLINE_COMPARE
    Alternatives alternate={};
    auto* alt=&alternate;
#else
    constexpr Alternatives* alt=nullptr;
#endif
    unsigned count=0,headroom=0;
#ifdef OPENSCP_SCENE74
    bool reliefOnly=false;
#ifdef OPENSCP_SCENE111
    bool building=false;
#endif
#ifdef OPENSCP_OCEAN_PHASE
    const unsigned tier=sdkFacadeTier();
#else
    constexpr unsigned tier=4; // legacy relief only
#endif
#endif
#ifdef OPENSCP_OCEAN_PHASE
    const bool selective=sdkSelectedMaterials()!=0;
#else
    constexpr bool selective=false;
#endif
    if(result && (selective || sdkMaterialsEnabled())){
        headroom=availableMB();
#if defined(OPENSCP_SCENE74) && defined(OPENSCP_OCEAN_PHASE)
        if(tier>=1 && tier<=3)count=facadeLighting(code,material,tier);
#endif
#ifdef OPENSCP_SCENE111
        building=count!=0 && tier==3 && !selective;
#endif
        if(!count)count=tryMaterial(code,material,compactWater(),headroom,alt);
#ifdef OPENSCP_SCENE74
        if(!selective)count=treeRelief::protect(code,material,count);
        if(tier>=2 && !count){
            count=facadeRelief::build(code,nullptr,0,material,tier==2);
            reliefOnly=count!=0;
#ifdef OPENSCP_SCENE111
            if(reliefOnly && tier==3 && !selective)facadeRelief::orientNormal(material,count);
#endif
        }
#endif
    }
    if(count && count<=2048){
        if(!selective)if(auto warm=resident::lookup(device,material,count,headroom)){
            *result=warm;
            return D3D_OK;
        }
        auto create=originalShader.get(device);
#ifdef OPENSCP_OCEAN_PHASE
        if(alt->ocean[0]==0xffff0300){
            IDirect3DPixelShader9* moving=nullptr;
            if(SUCCEEDED(create(device,alt->ocean,&moving)) && moving){
                bind(moving,2,releaseShader,originalShaderRelease);
                if((*reinterpret_cast<void***>(moving))[2]==reinterpret_cast<void*>(releaseShader) &&
                   ocean::track(moving,alt->road,alt->fog)){
                    remember(moving,nullptr);
                    if(!selective)resident::keep(device,moving,material,count,headroom);
                    *result=moving;
                    return D3D_OK;
                }
                moving->Release();
            }
        }
#endif
#ifdef OPENSCP_SKYLINE_FOCUS
        // Use the optical pass as the actual shader, just like the neon
        // enhancement. A retained binding or a cache eviction must not
        // silently turn off the lens. Keep the clear program for menus and
        // opt-out. The residency key stays the exact enhanced source.
        bool optical=alt->focus[0]==0xffff0300 && count<=SHADER_WORDS;
        const DWORD* program=optical?alt->focus:material;
#ifdef OPENSCP_SCENE74
        DWORD stable[2048];
        if(!optical && !reliefOnly && ((!selective && atlas::gradient(material,count,stable)) ||
           (tier>=2 && facadeRelief::build(code,material,count,stable,tier==2))))program=stable;
#endif
        auto created=create(device,program,result);
#ifdef OPENSCP_FACADE_COMPARE
        // Saving bytecode uses the fixed table, not a second GPU program.
        // Low creation-time headroom must not permanently remove comparison.
        const bool compareFacade=SUCCEEDED(created) && program==stable && tier==3 && !selective;
#endif
#ifdef OPENSCP_SCENE74
        if(program==stable && FAILED(created))created=create(device,material,result);
#endif
        if(optical && FAILED(created)){
            optical=false;
            created=create(device,material,result);
        }
#else
        auto created=create(device,material,result);
#endif
        if(SUCCEEDED(created) && *result){
            bind(*result,2,releaseShader,originalShaderRelease);
#ifdef OPENSCP_SKYLINE_COMPARE
            if((*reinterpret_cast<void***>(*result))[2]==reinterpret_cast<void*>(releaseShader)){
#ifdef OPENSCP_FACADE_COMPARE
                if(compareFacade){
                    // Use retail color + the same relief as the enhanced
                    // program. Comparing two lit finishes masked shared edits
                    // and excluded the eight non-reflective color passes.
                    const auto len=facadeRelief::build(code,nullptr,0,stable);
                    if(len)facadeCompare::remember(device,*result,stable,len);
                }
#ifdef OPENSCP_SCENE111
                if(building || (reliefOnly && tier==3 && !selective))
                    facadeCompare::trackSurface(device,*result);
#endif
#endif
                bool registered=false;
                auto add=[&](const DWORD* words,VariantMode mode){
                    if(words[0]!=0xffff0300)return;
                    remember(*result,words,device,warmVariant(device,words,headroom),mode,registered);
                    registered=true;
                };
                add(alt->light,VariantMode::Reference);
#ifdef OPENSCP_SKYLINE_FOCUS
                if(optical){
                    memset(material+count,0,(SHADER_WORDS-count)*sizeof(DWORD));
                    add(material,alt->light[0]?VariantMode::ClearBloom:VariantMode::ClearDepth);
                    add(alt->focusReference,VariantMode::FocusReference);
#if defined(OPENSCP_SCENE107) && defined(OPENSCP_SDK_PRELOAD)
                    add(alt->clearCity,VariantMode::CityClear);
                    add(alt->focusCity,VariantMode::CityFocus);
#endif
                }
#endif
                if(!registered)remember(*result,nullptr);
            }else
#endif
            remember(*result,nullptr);
            if(!selective && created==D3D_OK)resident::keep(device,*result,material,count,headroom);
            return created;
        }
    }
#endif
    const HRESULT hr = originalShader.get(device)(device, code, result);
    if (FAILED(hr) || !result || !*result) return hr;
    bind(*result, 2, releaseShader, originalShaderRelease);
    DWORD candidate[SHADER_WORDS] = {};
    bool changed = false;
    __try { changed = rewrite(code, candidate); }
    __except(EXCEPTION_EXECUTE_HANDLER) { changed = false; }
    IDirect3DPixelShader9* warm=nullptr;
#ifdef OPENSCP_SDK_PRELOAD
    if(changed && sdkMaterialsEnabled()){
        const auto available=availableMB();
        if(available<256)trimCompiled(device,twinBudget(available));
        if((*reinterpret_cast<void***>(*result))[2]==reinterpret_cast<void*>(releaseShader))
            warm=warmVariant(device,candidate,available);
    }
#endif
    remember(*result, changed ? candidate : nullptr,device,warm);
#if defined(OPENSCP_SCENE74) && defined(OPENSCP_SDK_PRELOAD)
    if(!selective && !changed && trySimpleQuad(code)){
        DWORD marker[SHADER_WORDS]={0xffff0300};
        remember(*result,marker,device,nullptr,VariantMode::SimpleQuad);
    }
#endif
    return hr;
}

// GetFunction reports original bytecode, sometimes with debug comments stripped.
// Query its length first, since the retail and rewritten buffers differ in size.
static bool recover(IDirect3DPixelShader9* shader, DWORD (&code)[SHADER_WORDS]) {
    bind(shader, 2, releaseShader, originalShaderRelease);
    UINT bytes = 0;
    if (FAILED(shader->GetFunction(nullptr, &bytes)) || bytes == 0 ||
        bytes > 262144 || bytes % sizeof(DWORD)) return false;
    if (bytes < 64) {
        remember(shader, nullptr);
        return false;
    }
    auto raw = static_cast<DWORD*>(HeapAlloc(GetProcessHeap(), 0, bytes));
    if (!raw) return false;
    bool matched = false;
    if (SUCCEEDED(shader->GetFunction(raw, &bytes))) {
        __try { matched = rewrite(raw, code); }
        __except(EXCEPTION_EXECUTE_HANDLER) { matched = false; }
    }
    HeapFree(GetProcessHeap(), 0, raw);
    remember(shader, matched ? code : nullptr);
    return matched;
}

static void checkBinding(IDirect3DDevice9* device, IDirect3DPixelShader9* corrected, bool recovered) {
    static volatile LONG reported;
    const LONG bit = recovered ? 2 : 1;
    if ((reported & bit) || (InterlockedOr(&reported, bit) & bit)) return;
    IDirect3DPixelShader9* bound = nullptr;
    const HRESULT hr = device->GetPixelShader(&bound);
    if (FAILED(hr) || bound != corrected) mapDiagnostic("contour: binding readback failed");
    else mapDiagnostic(recovered ? "contour: recovered and bound 8K shader" :
                                   "contour: cached 8K shader binding verified");
    if (bound) bound->Release();
}

static HRESULT selectShader(IDirect3DDevice9* device, IDirect3DPixelShader9* shader,
                            bool compare=false,bool focus=false) {
    auto origSet=[](IDirect3DDevice9* d,IDirect3DPixelShader9* value){
        const auto method=originalSet.get(d);
#ifdef OPENSCP_SDK_PRELOAD
        return draw::submitShader(d,value,method);
#else
        return method(d,value);
#endif
    };
    if (!shader) return origSet(device,shader);
#ifdef OPENSCP_FACADE_COMPARE
    if(facadeCompare::held){
        if(auto reference=facadeCompare::reference(device,shader)){
            const auto hr=origSet(device,reference);
            reference->Release();
#ifdef OPENSCP_SCENE111
            if(hr==D3D_OK && draw::scenePass(device))
                facadeCompare::feedback=facadeCompare::Feedback::Applied;
#endif
            if(SUCCEEDED(hr))return hr;
        }
    }
#endif
    const bool authored=authoredMapActive();
#if defined(OPENSCP_SCENE107) && defined(OPENSCP_SDK_PRELOAD)
    const bool lighting=city_vk::illuminate && !compare && variantIndex.mayCombine(shader);
    if (!authored && !compare && focus && !lighting) return origSet(device,shader);
#elif defined(OPENSCP_SKYLINE_FOCUS) && defined(OPENSCP_SDK_PRELOAD)
    if (!authored && !compare && focus) return origSet(device,shader);
#else
    if (!authored && !compare && !focus) return origSet(device,shader);
#endif
#ifdef OPENSCP_SDK_PRELOAD
    const draw::Request request{reinterpret_cast<uintptr_t>(shader),
        unsigned(authored) | (unsigned(compare)<<1) | (unsigned(focus)<<2)
#if defined(OPENSCP_SCENE107) && defined(OPENSCP_SDK_PRELOAD)
        | (unsigned(lighting)<<3)
#endif
    };
    if(draw::repeated(device,request))return D3D_OK;
#endif
    IDirect3DPixelShader9* cached = nullptr;
    DWORD code[SHADER_WORDS];
    bool found = false;
    const auto& set = unrelated[bucket(shader)];
    if (set[0].load(std::memory_order_acquire)==shader || set[1].load(std::memory_order_acquire)==shader ||
        set[2].load(std::memory_order_acquire)==shader || set[3].load(std::memory_order_acquire)==shader) {
#ifdef OPENSCP_SDK_PRELOAD
        if(draw::alreadyBound(device,shader)){
            draw::rememberRequest(request);
            return D3D_OK;
        }
#endif
        return origSet(device, shader);
    }
    VariantMode selected=VariantMode::Terrain;
    bool known=false;
    AcquireSRWLockShared(&variantLock);
#if defined(OPENSCP_SCENE107) && defined(OPENSCP_SDK_PRELOAD)
    // Keep the regular clear variant when the new pair was evicted or
    // could not be built. Never depend on insertion order after wraparound.
    const auto cityMode=focus?VariantMode::CityFocus:VariantMode::CityClear;
    bool useCity=false;
    if(lighting)for(unsigned link=variantIndex.first(shader);link;link=variantIndex.next[link-1]){
        const auto& v=variants[link-1];
        if(v.key==shader && v.mode==cityMode && (!v.device || v.device==device)){useCity=true;break;}
    }
#endif
    for (unsigned link=variantIndex.first(shader); link; link=variantIndex.next[link-1]) {
        auto& v=variants[link-1];
        if (v.key != shader) continue;
        known=true;
#if defined(OPENSCP_SCENE107) && defined(OPENSCP_SDK_PRELOAD)
        if(useCity ? v.mode!=cityMode : (v.mode==VariantMode::CityFocus || v.mode==VariantMode::CityClear))continue;
#endif
        if(v.mode==VariantMode::Terrain && !authored)continue;
        if(v.mode==VariantMode::SimpleQuad)continue;
        if(v.mode==VariantMode::Reference && (!compare || focus))continue;
        if(v.mode==VariantMode::ClearBloom && (focus || compare))continue;
        if(v.mode==VariantMode::FocusReference && (!focus || !compare))continue;
        if(v.mode==VariantMode::ClearDepth && focus)continue;
        selected=v.mode;
        if (v.device == device && v.compiled) {
#ifdef OPENSCP_SDK_PRELOAD
            // Compare the selected variant under its existing lifetime lock.
            // No COM reference or cached shader pointer escapes this fast path.
            if (draw::alreadyBound(device, v.compiled)) {
                draw::rememberRequest(request);
                ReleaseSRWLockShared(&variantLock);
                return D3D_OK;
            }
#endif
            cached = v.compiled;
            cached->AddRef();
        } else {
            memcpy(code, v.code, sizeof(code));
        }
        found = true;
        break;
    }
    ReleaseSRWLockShared(&variantLock);
    if(known && !found)return origSet(device,shader);
    const bool comparison=selected!=VariantMode::Terrain;
    if (cached) {
        const HRESULT hr = origSet(device, cached);
        if (!comparison && SUCCEEDED(hr)) checkBinding(device, cached, false);
        cached->Release();
        return hr;
    }
    if (!found) {
        memset(code, 0, sizeof(code));
        if (!authored || !recover(shader, code)) return origSet(device, shader);
    }
    IDirect3DPixelShader9* corrected = nullptr;
    HRESULT hr = originalShader.get(device)(device, code, &corrected);
    if (FAILED(hr) || !corrected) {
        if(comparison)return origSet(device,shader);
        return FAILED(hr) ? hr : E_FAIL;
    }
    IDirect3DPixelShader9* displaced = nullptr;
    unsigned budget=64;
#ifdef OPENSCP_SDK_PRELOAD
    if(sdkMaterialsEnabled()){
        budget=twinBudget(availableMB());
        if(budget<64)trimCompiled(device,budget?budget-1:0);
    }
#endif
    AcquireSRWLockExclusive(&variantLock);
    for (auto& v : variants) if (budget && v.key == shader && v.mode==selected) {
        displaced = v.compiled;
        v.device = device;
        v.compiled = corrected;
        corrected->AddRef();
        break;
    }
    publishVariants();
    if (displaced) displaced->Release();
    hr = origSet(device, corrected);
    if (!comparison && SUCCEEDED(hr)) checkBinding(device, corrected, !found);
    corrected->Release();
    return hr;
}

#if defined(OPENSCP_SCENE74) && defined(OPENSCP_SDK_PRELOAD)
#include "sdk_scene_composite.h"
#endif
static HRESULT WINAPI setShader(IDirect3DDevice9* device, IDirect3DPixelShader9* shader) {
#ifdef OPENSCP_SDK_PRELOAD
    draw::syncSceneThread(device);
#endif
#ifdef OPENSCP_OCEAN_PHASE
    ocean::restore(device);
    if(sdkSelectedMaterials()){
        const auto hr=selectShader(device,shader);
        if(hr==D3D_OK && shader){
            const unsigned type=ocean::kind(shader);
            if(type==1)ocean::update(device,shader,sdkSwellPercent());
            if(type==3)ocean::cloudOnly(device,sdkCloudCity());
        }
        return hr;
    }
#endif
#if defined(OPENSCP_SCENE74) && defined(OPENSCP_SDK_PRELOAD)
    composite::beforeShader(device,shader);
#endif
#if defined(OPENSCP_SCENE73) && defined(OPENSCP_SDK_PRELOAD)
    // The verified bloom combine writes the city before EA draws UI.
    // Never substitute the menu, isolated depth pass, or an unknown shader.
    if(ReadAcquire(&live73::enabled)){
        live73::Guard lock;
        auto* live=lock.held?live73::active:nullptr;
        if(live && live->device==device){
            live->unbind();
            bool combine=false;
            if(shader && sdkCityActive() && draw::sdkCityFrameReady() && !authoredMapActive() &&
               live->epoch==sdkCityRenderEpoch() && draw::scenePass(device)){
                AcquireSRWLockShared(&variantLock);
                for(unsigned link=variantIndex.first(shader);link;link=variantIndex.next[link-1]){
                    auto& v=variants[link-1];
                    if(v.key==shader && (!v.device || v.device==device) && v.mode==VariantMode::ClearBloom){combine=true;break;}
                }
                ReleaseSRWLockShared(&variantLock);
            }
            if(combine && live->bind(originalShader.get(device))){
                auto hr=draw::submitShader(device,live->shader.Get(),originalSet.get(device));
                if(hr==D3D_OK){live->original=shader;return hr;}
                live->unbind();
            }
        }
    }
#endif
#if defined(OPENSCP_SKYLINE_FOCUS) && defined(OPENSCP_SDK_PRELOAD)
    const auto selected=selectShader(device,shader,showReference,cityFocus());
#ifdef OPENSCP_SCENE111
    if(selected==D3D_OK)draw::facadeSides(device,shader);
#endif
#ifdef OPENSCP_OCEAN_PHASE
    // Foreign writes invalidate the draw cache, not the current scene.
    if(selected==D3D_OK && draw::weatherPass(device)){
        // The load ledger is optional (e.g. traffic bypass). It cannot
        // authorize rain/flash until ready, but a city can already draw sky.
        if(!ocean::enabledSky && !showReference && ocean::kind(shader)==3 && sdkCloudCity())
            ocean::cloudOnly(device,true,true);
        else ocean::update(device,shader);
    }
#endif
#ifdef OPENSCP_SCENE74
    composite::shaderBound(device,shader,selected);
#endif
    return selected;
#elif defined(OPENSCP_SKYLINE_COMPARE) && defined(OPENSCP_SDK_PRELOAD)
    return selectShader(device,shader,showReference);
#else
    return selectShader(device,shader);
#endif
}

#ifdef OPENSCP_SDK_PRELOAD
#include "sdk_draw.h"
#endif
inline HRESULT WINAPI createDevice(IDirect3D9* factory, UINT adapter, D3DDEVTYPE type,
                                   HWND focus, DWORD flags, D3DPRESENT_PARAMETERS* params,
                                   IDirect3DDevice9** output) {
    HRESULT hr = originalDevice.get(factory)(factory, adapter, type, focus, flags, params, output);
    if (SUCCEEDED(hr) && output && *output) {
        bind(*output, 106, createShader, originalShader);
        bind(*output, 107, setShader, originalSet);
#ifdef OPENSCP_SDK_PRELOAD
        if(sdkMaterialsEnabled())draw::install(*output);
#endif
    }
    return hr;
}

inline HRESULT WINAPI createDeviceEx(IDirect3D9Ex* factory, UINT adapter, D3DDEVTYPE type,
                                     HWND focus, DWORD flags, D3DPRESENT_PARAMETERS* params,
                                     D3DDISPLAYMODEEX* fullscreenMode,
                                     IDirect3DDevice9Ex** output) {
    HRESULT hr = originalDeviceEx.get(factory)(factory, adapter, type, focus, flags, params,
                                               fullscreenMode, output);
    if (SUCCEEDED(hr) && output && *output) {
        auto* device = static_cast<IDirect3DDevice9*>(*output);
        bind(device, 106, createShader, originalShader);
        bind(device, 107, setShader, originalSet);
#ifdef OPENSCP_SDK_PRELOAD
        if(sdkMaterialsEnabled())draw::install(device);
#endif
    }
    return hr;
}
}
