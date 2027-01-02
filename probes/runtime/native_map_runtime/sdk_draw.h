#pragma once
// Included inside contour. Cache only successful numeric writes between
// BeginScene/EndScene. Never retain textures, shaders or other COM objects.
namespace draw {
using Device=IDirect3DDevice9;
using Block=IDirect3DStateBlock9;
using Scene=HRESULT(WINAPI*)(Device*);
using Make=HRESULT(WINAPI*)(Device*,D3DSTATEBLOCKTYPE,Block**);
using End=HRESULT(WINAPI*)(Device*,Block**);
using Apply=HRESULT(WINAPI*)(Block*);
using Render=HRESULT(WINAPI*)(Device*,D3DRENDERSTATETYPE,DWORD);
using Stage=HRESULT(WINAPI*)(Device*,DWORD,D3DTEXTURESTAGESTATETYPE,DWORD);
using Sampler=HRESULT(WINAPI*)(Device*,DWORD,D3DSAMPLERSTATETYPE,DWORD);
using Constants=HRESULT(WINAPI*)(Device*,UINT,const float*,UINT);
static SlotTable<Scene> start,stop,record;
static SlotTable<Make> make;
static SlotTable<End> finish;
static SlotTable<Apply> replay;
static SlotTable<Render> render;
static SlotTable<Stage> stage;
static SlotTable<Sampler> sampler;
using TextureWrite=HRESULT(WINAPI*)(Device*,DWORD,IDirect3DBaseTexture9*);
static SlotTable<TextureWrite> textures;
struct CubeBias { Device* device; DWORD requested; };
static SRWLOCK cubeBiasLock=SRWLOCK_INIT;
static CubeBias cubeBias;
static CubeBias snapshotCubeBias(Device* d){
    AcquireSRWLockShared(&cubeBiasLock);
    const CubeBias copy=cubeBias.device==d?cubeBias:CubeBias{};
    ReleaseSRWLockShared(&cubeBiasLock);
    return copy;
}
static void clearCubeBias(Device* d){
    AcquireSRWLockExclusive(&cubeBiasLock);
    if(cubeBias.device==d)cubeBias={};
    ReleaseSRWLockExclusive(&cubeBiasLock);
}
enum class ReflectionType { Unknown, Other, Cube };
struct Reflection { ReflectionType type; };
static thread_local Reflection reflection;
static void restoreCubeBias(Device*);
static void inheritCubeBias(Device*);
static SlotTable<Constants> vertex,pixel;
using DiscreteSend=HRESULT(WINAPI*)(Device*,UINT,const int*,UINT);
static SlotTable<DiscreteSend> bank[4];
struct Discrete {unsigned words[165];};
static thread_local Discrete discrete;
using MatrixWrite=HRESULT(WINAPI*)(Device*,D3DTRANSFORMSTATETYPE,const D3DMATRIX*);
using MaterialWrite=HRESULT(WINAPI*)(Device*,const D3DMATERIAL9*);
static SlotTable<MatrixWrite> transform,multiply;
static SlotTable<MaterialWrite> material;
struct Fixed {unsigned words[205];};
static thread_local Fixed fixedCache;
using ViewWrite=HRESULT(WINAPI*)(Device*,const D3DVIEWPORT9*);
using RectWrite=HRESULT(WINAPI*)(Device*,const RECT*);
using TargetWrite=HRESULT(WINAPI*)(Device*,DWORD,IDirect3DSurface9*);
using DepthWrite=HRESULT(WINAPI*)(Device*,IDirect3DSurface9*);
static SlotTable<ViewWrite> views;
static SlotTable<RectWrite> scissors;
static SlotTable<TargetWrite> targets;
#ifdef OPENSCP_SCENE74
static SlotTable<DepthWrite> depths;
#endif
#ifdef OPENSCP_SKYLINE_MEMORY
extern "C" bool sdkConsumePendingEvict();
#ifdef OPENSCP_SKYLINE_VULKAN
using MakeTexture=HRESULT(WINAPI*)(Device*,UINT,UINT,UINT,DWORD,D3DFORMAT,D3DPOOL,IDirect3DTexture9**,HANDLE*);
using UnlockTex=HRESULT(WINAPI*)(IDirect3DTexture9*,UINT);
static SlotTable<MakeTexture> makeTexture;
static SlotTable<UnlockTex> unlockTexture;
static volatile LONG pacedFlushes;
static bool issueUpload(Device*,IDirect3DQuery9**);
static void waitUpload(IDirect3DQuery9*);
static void paceUpload(Device*,bool wait=true);
#include "sdk_managed_pages.h"
#endif
#endif
struct Raster {unsigned words[11];};
static thread_local Raster raster;
static_assert(sizeof(D3DVIEWPORT9)==24 && sizeof(RECT)==16);
extern "C" bool sdk_draw_raster(Raster*,bool,const void*,bool);
static_assert(sizeof(D3DMATRIX)==64 && sizeof(D3DMATERIAL9)==68);
extern "C" bool sdk_draw_fixed(Fixed*,unsigned,const void*,unsigned,bool);
extern "C" bool sdk_draw_discrete(Discrete*,unsigned,const int*,unsigned,bool);
struct State { unsigned data[2856]; };
extern "C" bool sdkCityActive();
#ifdef OPENSCP_SKYLINE_VULKAN
extern "C" bool sdkCityFrameReady();
#endif
extern "C" unsigned long long sdk_draw_uploads(const State*,unsigned,const float*,unsigned);
extern "C" unsigned sdk_draw_dirty(const State*,unsigned,const float*,unsigned);
extern "C" void sdk_draw_clear(State*);
extern "C" bool sdk_draw_scalar(State*,unsigned,unsigned,bool);
extern "C" bool sdk_draw_vectors(State*,unsigned,const float*,unsigned,bool);
static thread_local State state;
#if defined(OPENSCP_SKYLINE_VULKAN) && defined(OPENSCP_SKYLINE_UNIFIED)
static thread_local rainSky::Weights weather;
static thread_local bool skyReady;
#endif
static thread_local Device* current;
static thread_local LONG stamp;
static volatile LONG generation,disabled,recording;
// BeginScene runs on SimCity's main thread while RenderCmdQueue::Play replays
// shader/constant/rasterizer/EndScene calls on a render worker thread.
// Carry per-frame scene inputs across threads via an atomic serial + snapshot
// without turning on cross-thread numeric state deduplication.
static std::atomic<Device*> sceneOwner{nullptr};
static std::atomic<LONG> sceneSerial{0};
static SRWLOCK sceneLock=SRWLOCK_INIT;
struct SceneSnapshot {
    Device* device=nullptr;
    bool active=false;
#ifdef OPENSCP_SKYLINE_COMPARE
    bool showReference=false;
#endif
#if defined(OPENSCP_SKYLINE_VULKAN) && defined(OPENSCP_SKYLINE_UNIFIED)
    rainSky::Weights weather{};
    bool skyReady=false;
#endif
#ifdef OPENSCP_OCEAN_PHASE
    float wet=0,mist=0,flash=0;
    bool enabledSky=false;
    bool windActive=false;
    cityWind::Motion windMotion{};
#endif
#ifdef OPENSCP_FACADE_COMPARE
    bool facadeHeld=false;
#endif
#ifdef OPENSCP_SCENE107
    bool illuminate=false;
#endif
};
static SceneSnapshot publishedScene;
static thread_local LONG adoptedSerial=0;
static bool drawCacheOff(){
    static const bool off=[](){
        char buf[16]={};
        DWORD n=GetEnvironmentVariableA("OPENSCP_DISABLE_DRAW_CACHE",buf,sizeof(buf));
        return n>0 && n<sizeof(buf) && (buf[0]=='1' || buf[0]=='y' || buf[0]=='Y' || buf[0]=='t' || buf[0]=='T');
    }();
    return off;
}
#ifdef OPENSCP_SCENE111
static bool shadowTuningOff(){
    static const bool off=[](){
        char buf[16]={};
        DWORD n=GetEnvironmentVariableA("OPENSCP_DISABLE_SHADOW_TUNING",buf,sizeof(buf));
        return n>0 && n<sizeof(buf) && (buf[0]=='1' || buf[0]=='y' || buf[0]=='Y' || buf[0]=='t' || buf[0]=='T');
    }();
    return off;
}
#endif
// Compare the effective binding after contour selection, never the
// caller's shader. Keep only the numeric identity for the current scene.
struct PixelBinding {uintptr_t address;LONG epoch;bool known;Request request;};
static thread_local PixelBinding boundPixel;
static void invalidate(){InterlockedIncrement(&generation);}
static bool eligible(Device* d){
    if(current==d && stamp==generation && !disabled && !recording)return true;
    // Foreign-thread writes invalidate the render thread's state.
    if(!current && !disabled)invalidate();
    return false;
}
// An uncached write (for example packed constants) revokes numeric
// reuse for the frame. It does not end the device's scene. Effects
// which revalidate actual bindings must not depend on that cache.
// Cross-thread RCQ playback still belongs to the active scene of device d.
static bool activeScene(Device* d){
    return d && !disabled && !recording &&
           (current==d || sceneOwner.load(std::memory_order_acquire)==d);
}
static Device* activeDevice(){
    return current?current:sceneOwner.load(std::memory_order_acquire);
}
static void publishScene(Device* d,bool active){
    SceneSnapshot snap{};
    snap.device=active?d:nullptr;
    snap.active=active;
#ifdef OPENSCP_SKYLINE_COMPARE
    snap.showReference=showReference;
#endif
#if defined(OPENSCP_SKYLINE_VULKAN) && defined(OPENSCP_SKYLINE_UNIFIED)
    snap.weather=weather;
    snap.skyReady=skyReady;
#endif
#ifdef OPENSCP_OCEAN_PHASE
    snap.wet=ocean::wet;
    snap.mist=ocean::mist;
    snap.flash=ocean::flash;
    snap.enabledSky=ocean::enabledSky;
    snap.windActive=cityWind::active;
    snap.windMotion=cityWind::motion;
#endif
#ifdef OPENSCP_FACADE_COMPARE
    snap.facadeHeld=facadeCompare::held;
#endif
#ifdef OPENSCP_SCENE107
    snap.illuminate=city_vk::illuminate;
#endif
    AcquireSRWLockExclusive(&sceneLock);
    publishedScene=snap;
    const LONG next=sceneSerial.fetch_add(1,std::memory_order_acq_rel)+1;
    sceneOwner.store(active?d:nullptr,std::memory_order_release);
    ReleaseSRWLockExclusive(&sceneLock);
    adoptedSerial=next;
}
static void clearScene(Device* d){
    AcquireSRWLockExclusive(&sceneLock);
    if(!d || publishedScene.device==d){
        publishedScene={};
        sceneOwner.store(nullptr,std::memory_order_release);
    }
    const LONG next=sceneSerial.fetch_add(1,std::memory_order_acq_rel)+1;
    ReleaseSRWLockExclusive(&sceneLock);
    adoptedSerial=next;
}
#ifdef OPENSCP_OCEAN_PHASE
static void bindWind(Device*);
#endif
static void syncSceneThread(Device* d){
    const LONG cur=sceneSerial.load(std::memory_order_acquire);
    if(adoptedSerial==cur)return;
    SceneSnapshot snap{};
    AcquireSRWLockShared(&sceneLock);
    snap=publishedScene;
    const LONG synced=sceneSerial.load(std::memory_order_acquire);
    ReleaseSRWLockShared(&sceneLock);
    adoptedSerial=synced;
    const bool match=d && snap.active && snap.device==d;
#ifdef OPENSCP_SKYLINE_COMPARE
    showReference=match?snap.showReference:false;
#endif
#if defined(OPENSCP_SKYLINE_VULKAN) && defined(OPENSCP_SKYLINE_UNIFIED)
    weather=match?snap.weather:rainSky::Weights{};
    skyReady=match?snap.skyReady:false;
#endif
#ifdef OPENSCP_OCEAN_PHASE
    ocean::wet=match?snap.wet:0;
    ocean::mist=match?snap.mist:0;
    ocean::flash=match?snap.flash:0;
    ocean::enabledSky=match?snap.enabledSky:false;
    cityWind::active=match?snap.windActive:false;
    if(match && snap.windActive){
        cityWind::motion=snap.windMotion;
        bindWind(d);
    }
#endif
#ifdef OPENSCP_FACADE_COMPARE
    facadeCompare::held=match?snap.facadeHeld:false;
#endif
#ifdef OPENSCP_SCENE107
    city_vk::illuminate=match?snap.illuminate:false;
#endif
}
static bool bindingCurrent(Device* d){
    return boundPixel.known && boundPixel.epoch==ReadAcquire(&shaderEpoch) &&
           current==d && stamp==generation && !disabled && !recording;
}
static bool alreadyBound(Device* d,IDirect3DPixelShader9* value){
    return boundPixel.address==reinterpret_cast<uintptr_t>(value) && bindingCurrent(d);
}
// Retain only numbers, and only after shader selection confirmed the
// actual bound shader. Any new binding starts without a remembered request.
static void rememberRequest(Request request){boundPixel.request=request;}
static bool repeated(Device* d,Request request){
    return boundPixel.request.source==request.source && boundPixel.request.mode==request.mode &&
           bindingCurrent(d);
}
static HRESULT submitShader(Device* d,IDirect3DPixelShader9* value,SetShader method){
    if(!eligible(d) || drawCacheOff()){
        InterlockedIncrement(&shaderEpoch);
        return method(d,value);
    }
    const LONG revision=shaderEpoch;
    const auto address=reinterpret_cast<uintptr_t>(value);
    if(boundPixel.known && boundPixel.epoch==revision && boundPixel.address==address)
        return D3D_OK;
    boundPixel={};
    const HRESULT hr=method(d,value);
    if(hr==D3D_OK && eligible(d) && revision==shaderEpoch)
        boundPixel={address,revision,true,{}};
    return hr;
}
#if defined(OPENSCP_SCENE73) || defined(OPENSCP_SCENE74)
static bool scenePass(Device* d){return activeScene(d);}
#endif
#ifdef OPENSCP_SCENE111
// Thin balcony decks and eaves can have a single set of triangles. Only
// suspend culling while a matched building program is bound. Keep the
// application's last request, including state writes after SetPixelShader.
// A device can play back shader and rasterizer writes on a different
// thread than BeginScene. The numeric cache is thread-local, culling is
// a device state. Carry it across playback and state block boundaries.
static std::atomic<Device*> facadeScene;
static SRWLOCK sideLock=SRWLOCK_INIT;
struct SideGuard {
    SideGuard(){AcquireSRWLockExclusive(&sideLock);}
    ~SideGuard(){ReleaseSRWLockExclusive(&sideLock);}
};
struct FacadeCull {Device* device;DWORD requested;bool applied;bool building;bool shadowBias;};
static FacadeCull facadeCull;
static bool writeCull(Device* d,DWORD mode){
    const auto set=render.get(d);
    if(!set || set(d,D3DRS_CULLMODE,mode)!=D3D_OK){invalidate();return false;}
    if(eligible(d))sdk_draw_scalar(&state,D3DRS_CULLMODE,mode,true);
    return true;
}
static void restoreLocked(Device* d){
    if(facadeCull.device!=d || !facadeCull.applied || recording)return;
    if(facadeCull.requested==D3DCULL_NONE || writeCull(d,facadeCull.requested))
        facadeCull.applied=false;
}
static void restoreCull(Device* d,bool finishScene=false){
    if(!d)return;
    SideGuard guard;
    if(finishScene && facadeScene==d)facadeScene=nullptr;
    if(finishScene && facadeCull.device==d){
        facadeCull.building=false;
        facadeCull.shadowBias=false;
    }
    restoreLocked(d);
}
static bool wantsShadowTwoSided(Device* d){
    return !shadowTuningOff() && facadeCull.shadowBias &&
           facadeCull.device==d && facadeCull.requested==D3DCULL_CW;
}
static void facadeSides(Device* d,IDirect3DPixelShader9* shader){
    if(facadeScene!=d || recording)return;
    const bool building=facadeCompare::building(d,shader);
    SideGuard guard;
    if(facadeScene!=d || recording)return;
    if(facadeCull.device==d)facadeCull.building=building;
    if(!building){
        if(!wantsShadowTwoSided(d))restoreLocked(d);
        return;
    }
    if(facadeCull.applied)return;
    DWORD mode=0;
    if(FAILED(d->GetRenderState(D3DRS_CULLMODE,&mode))){
        // Pure devices can refuse state readback. Use a confirmed request
        // for this device only, never guess the game's winding order.
        if(facadeCull.device!=d)return;
        mode=facadeCull.requested;
    }
    if(mode==D3DCULL_NONE || writeCull(d,D3DCULL_NONE))
        facadeCull={d,mode,true,true,facadeCull.device==d && facadeCull.shadowBias};
}
static void inheritCull(Device* d){
    if(!d || facadeScene!=d || recording)return;
    Microsoft::WRL::ComPtr<IDirect3DPixelShader9> shader;
    if(d->GetPixelShader(&shader)==D3D_OK)facadeSides(d,shader.Get());
}
#endif
#ifdef OPENSCP_OCEAN_PHASE
static bool weatherPass(Device* d){return activeScene(d);}
// VS c255 is outside all four stock vertex banks (highest constant 248).
// Restore the previous value only if no intervening client changed it.
struct Canopy {Device* device;float saved[4],value[4];};
static SRWLOCK canopyLock=SRWLOCK_INIT;
static Canopy canopy;
static void clearCanopy(Device* d){
    AcquireSRWLockExclusive(&canopyLock);
    if(canopy.device==d)canopy={};
    ReleaseSRWLockExclusive(&canopyLock);
}
static bool maskCanopy(Device* d,UINT first,UINT n,const float* p,float* scratch){
    AcquireSRWLockExclusive(&canopyLock);
    if(canopy.device!=d){
        ReleaseSRWLockExclusive(&canopyLock);
        return false;
    }
    const unsigned offset=4*(255u-first);
    memcpy(scratch,p,n*16);
    memcpy(canopy.saved,p+offset,16);
    memcpy(scratch+offset,canopy.value,16);
    ReleaseSRWLockExclusive(&canopyLock);
    return true;
}
static void restoreWind(Device* d){
    if(!d)return;
    Canopy copy{};
    AcquireSRWLockExclusive(&canopyLock);
    if(canopy.device==d){
        copy=canopy;
        canopy.device=nullptr;
    }
    ReleaseSRWLockExclusive(&canopyLock);
    if(!copy.device)return;
    float actual[4];
    if(SUCCEEDED(d->GetVertexShaderConstantF(255,actual,1)) &&
       !memcmp(actual,copy.value,sizeof(actual)))d->SetVertexShaderConstantF(255,copy.saved,1);
}
static void bindWind(Device* d){
    if(!d || !cityWind::active)return;
    AcquireSRWLockShared(&canopyLock);
    const bool already=canopy.device!=nullptr;
    ReleaseSRWLockShared(&canopyLock);
    if(already)return;
    Canopy next{};
    if(FAILED(d->GetVertexShaderConstantF(255,next.saved,1)))return;
    cityWind::motion.trees(next.value);
    if(SUCCEEDED(d->SetVertexShaderConstantF(255,next.value,1))){
        next.device=d;
        AcquireSRWLockExclusive(&canopyLock);
        canopy=next;
        ReleaseSRWLockExclusive(&canopyLock);
    }
}
static void inheritOcean(Device* d){
    if(!d || !weatherPass(d) || ocean::boundTo(d))return;
    Microsoft::WRL::ComPtr<IDirect3DPixelShader9> shader;
    if(d->GetPixelShader(&shader)!=D3D_OK || !shader)return;
    const unsigned type=ocean::kind(shader.Get());
    if(!type)return;
#ifdef OPENSCP_SKYLINE_COMPARE
    if(!ocean::enabledSky && !showReference && type==3 && sdkCloudCity())
        ocean::cloudOnly(d,true,true);
    else
#endif
        ocean::update(d,shader.Get());
}
#endif
static HRESULT WINAPI begin(Device* d){
    resident::drop();
    current=nullptr;
    invalidate();
#ifdef OPENSCP_OCEAN_PHASE
    cityWind::active=false;
    ocean::wet=ocean::mist=ocean::flash=0;
    ocean::enabledSky=false;
#endif
    HRESULT hr=start.get(d)(d);
#ifdef OPENSCP_SKYLINE_COMPARE
    // Read the chord once per scene, outside the shader cache lock.
    const bool inCity=hr==D3D_OK && sdkCityActive();
#ifdef OPENSCP_SCENE111
    if(inCity && city_vk::ultraProfile() && !recording && render.get(d)){
        facadeScene=d;
        inheritCull(d);
    }
#endif
    showReference=inCity && cityChord(VK_F9);
#ifdef OPENSCP_FACADE_COMPARE
#ifdef OPENSCP_SCENE111
    facadeCompare::beginComparison(inCity && comparisonKey()==ComparisonKey::Facade,
        !disabled && !recording && city_vk::ultraProfile());
    const bool compareCity=facadeCompare::held;
#else
    const bool compareCity=inCity && !disabled && !recording && sdkFacadeTier()==3 && cityChord(VK_F6);
#if defined(OPENSCP_SCENE109) || !defined(OPENSCP_SCENE107)
    // Compare retail walls and glass while retaining relief.
    facadeCompare::held=compareCity;
#endif
#endif
#ifdef OPENSCP_SCENE107
    city_vk::illuminate=inCity && !disabled && !recording && city_vk::ultraProfile() && !compareCity;
#endif
#endif
#ifdef OPENSCP_SCENE74
    composite::begin(d,inCity && !recording && !disabled && sdkCityFrameReady(),
                     inCity && cityChord(VK_F7));
#endif
#ifdef OPENSCP_SCENE73
    if(hr==D3D_OK && !recording)
        live73::begin(d,inCity && sdkCityFrameReady() && !authoredMapActive() && !disabled,
                      inCity && cityChord(VK_F7),sdkCityRenderEpoch());
#endif
#ifdef OPENSCP_SKYLINE_FOCUS
    if(inCity)focusToggle.update(cityChord(VK_F10));
#endif
#endif
    if(hr==D3DERR_DEVICELOST)sceneDevice::lost();
    if(hr==D3D_OK && !disabled && !recording && sdkCityActive()){
#if defined(OPENSCP_SKYLINE_VULKAN) && defined(OPENSCP_SKYLINE_UNIFIED)
        weather={};
        skyReady=sdkCityFrameReady();
#ifdef OPENSCP_SKYLINE_COMPARE
        skyReady=skyReady && !showReference;
#endif
        if(skyReady){
            const unsigned epoch=unsigned(sdkCityRenderEpoch()),device=sceneDevice::current();
            weather=rainSky::read(epoch,device);
#ifdef OPENSCP_OCEAN_PHASE
            ocean::wet=weather.wet;
            ocean::mist=weather.mist;
            ocean::flash=weather.flash;
            ocean::enabledSky=true;
            cityWind::begin(epoch,device);
#endif
        }
#endif
        sdk_draw_clear(&state);
        memset(&discrete,0,sizeof(discrete));
        memset(&fixedCache,0,sizeof(fixedCache));
        raster={};
        boundPixel={};
        reflection={};
        stamp=generation;
        current=d;
        publishScene(d,true);
        inheritCubeBias(d);
#ifdef OPENSCP_OCEAN_PHASE
        bindWind(d);
#endif
    }else{
        publishScene(d,false);
    }
    return hr;
}
static HRESULT WINAPI end(Device* d){
    syncSceneThread(d);
#ifdef OPENSCP_SCENE111
    restoreCull(d,true);
#endif
#ifdef OPENSCP_OCEAN_PHASE
    ocean::restore(d);
    restoreWind(d);
    cityWind::active=false;
    ocean::wet=ocean::mist=ocean::flash=0;
    ocean::enabledSky=false;
#endif
#ifdef OPENSCP_SCENE74
    const bool resolved=composite::end(d);
#ifdef OPENSCP_ASYNC_RETURN
    if(resolved)city_vk::releaseReadyCopy();
#endif
#endif
#ifdef OPENSCP_SCENE73
    if(ReadAcquire(&live73::enabled)){
        live73::Guard lock(true);
        auto live=live73::active;
        if(live && live->device==d && live->bound){
            if(live->original)originalSet.get(d)(d,live->original.Get());
            live->unbind();
        }
    }
#endif
    restoreCubeBias(d);
#ifdef OPENSCP_SKYLINE_COMPARE
    showReference=false;
#ifdef OPENSCP_FACADE_COMPARE
#ifdef OPENSCP_SCENE111
    const bool split=sdkCityActive() && comparisonAtResolve();
    const facadeCompare::Feedback comparison=facadeCompare::feedback.exchange(facadeCompare::Feedback::Off);
#endif
    facadeCompare::held=false;
#ifdef OPENSCP_SCENE107
    city_vk::illuminate=false;
#endif
#endif
#endif
    resident::drop();
    current=nullptr;
    clearScene(d);
    invalidate();
    HRESULT hr=stop.get(d)(d);
#if defined(OPENSCP_SKYLINE_MEMORY) && defined(OPENSCP_SKYLINE_VULKAN)
    managed::expireRows(hr==D3DERR_DEVICELOST || !sdkCityActive());
#ifdef OPENSCP_SCENE84
    managed::collectUpload();
#endif
    if(hr==D3DERR_DEVICELOST)managed::nextRaster.drop();
    else managed::nextRaster.expire();
#endif
#if defined(OPENSCP_SKYLINE_MEMORY) && !defined(OPENSCP_SKYLINE_UNIFIED)
    // After cityGc::menu() releases city textures, flush managed GPU copies
    // on the next menu EndScene even when Vulkan was inactive or stock D3D9 ran.
    if(hr==D3D_OK && !recording && !sdkCityActive() && sdkConsumePendingEvict())
        d->EvictManagedResources();
#endif
#ifdef OPENSCP_SKYLINE_VULKAN
    if(hr==D3D_OK && !recording
#ifdef OPENSCP_SCENE74
       && !resolved
#endif
    ){
#ifdef OPENSCP_SKYLINE_ISOLATE
        // Device selection is fixed for the entire process. A system device
        // has no Vulkan state to service, including during a map change.
        if(!city_vk::stockOptIn())return hr;
#endif
        const bool city=sdkCityActive();
#if defined(OPENSCP_SKYLINE_MEMORY) && defined(OPENSCP_SKYLINE_UNIFIED)
        // Drop only our compiled variants on the first menu EndScene.
        // The immutable bytecode remains available for the next city.
        static thread_local bool hadCity=false;
        if(!city && hadCity){
            managed::nextRaster.drop();
            trimCompiled(d,0);
        }
        hadCity=city;
#endif
        // The loader also presents frames after publishing the terrain.
        // Never submit or start a new worker from a loading frame.
        if(!city || sdkCityFrameReady())
#ifdef OPENSCP_SCENE111
            city_vk::finish(d,city,city && split);
#else
            city_vk::finish(d,city,city && cityChord(VK_F8));
#endif
#ifdef OPENSCP_SKYLINE_UNIFIED
        else{
#ifdef OPENSCP_SKYLINE_MEMORY
            static thread_local LONG primedEpoch=0;
            const LONG epoch=sdkCityRenderEpoch();
            if(primedEpoch!=epoch && authoredMapActive()){
                primedEpoch=epoch;
                managed::nextRaster.prepare();
            }
#endif
            city_vk::loading();
        }
#endif
    }else if(hr==D3DERR_DEVICELOST){
        city_vk::reset();
    }
#endif
#ifdef OPENSCP_CAPTURE86
    if(hr==D3D_OK && !recording && sdkCityActive() && sdkCityFrameReady())city_vk::captureEnd(d);
#endif
#ifdef OPENSCP_SCENE111
    if(comparison!=facadeCompare::Feedback::Off && hr==D3D_OK && !recording && sdkCityActive())
        facadeCompare::showComparison(d,comparison);
#endif
    if(hr==D3DERR_DEVICELOST)sceneDevice::lost();
    return hr;
}
static void resume(){
    invalidate();
    if(current && !recording && !disabled){
        sdk_draw_clear(&state);
        memset(&discrete,0,sizeof(discrete));
        memset(&fixedCache,0,sizeof(fixedCache));
        raster={};
        boundPixel={};
        reflection={};
        stamp=generation;
    }
}
static HRESULT WINAPI apply(Block* b){
    Device* const active=activeDevice();
    syncSceneThread(active);
#ifdef OPENSCP_SCENE111
    const auto scene=facadeScene.load();
    restoreCull(scene);
#endif
#ifdef OPENSCP_OCEAN_PHASE
    if(active)ocean::restore(active);
    restoreWind(active);
#endif
    if(active)restoreCubeBias(active);
    invalidate();
    HRESULT hr=replay.get(b)(b);
    resume();
#ifdef OPENSCP_SCENE111
    inheritCull(scene);
#endif
#ifdef OPENSCP_OCEAN_PHASE
    if(active && !recording && !disabled){
        bindWind(active);
        inheritOcean(active);
    }
#endif
    return hr;
}
template<class F> static bool attach(void* obj,unsigned index,F handler,SlotTable<F>& table){
    bind(obj,index,handler,table,true);
    return (*reinterpret_cast<void***>(obj))[index]==reinterpret_cast<void*>(handler);
}
static void watch(Block** out){
    if(!out || !*out || !attach(*out,5,apply,replay))InterlockedExchange(&disabled,1);
}
static HRESULT WINAPI create(Device* d,D3DSTATEBLOCKTYPE kind,Block** out){
    syncSceneThread(d);
#ifdef OPENSCP_SCENE111
    restoreCull(d);
#endif
#ifdef OPENSCP_OCEAN_PHASE
    const auto wave=ocean::snapshot(d);
    restoreWind(d);
    ocean::restore(d);
#endif
    // Captured state must describe the game's request, not the transient
    // reflection adjustment. Keep the current draw unchanged after capture.
    const auto prior=snapshotCubeBias(d);
    restoreCubeBias(d);
    HRESULT hr=make.get(d)(d,kind,out);
#ifdef OPENSCP_SCENE111
    inheritCull(d);
#endif
#ifdef OPENSCP_OCEAN_PHASE
    if(activeScene(d))bindWind(d);
    ocean::reapply(d,wave);
#endif
    if(prior.device==d && !recording && !snapshotCubeBias(d).device)
        d->SetSamplerState(6,D3DSAMP_MIPMAPLODBIAS,prior.requested);
    if(SUCCEEDED(hr))watch(out);
    return hr;
}
static void install(Device*);
static void restoreBindings(Device* d){
    install(d);
    if(originalShader.count && originalSet.count){
        bind(d,106,createShader,originalShader,true);
        bind(d,107,setShader,originalSet,true);
    }
}
using Reset=HRESULT(WINAPI*)(Device*,D3DPRESENT_PARAMETERS*);
static SlotTable<Reset> resets;
static HRESULT WINAPI resetDevice(Device* d,D3DPRESENT_PARAMETERS* params){
#ifdef OPENSCP_SCENE111
    restoreCull(d,true);
    {SideGuard guard;if(facadeCull.device==d)facadeCull={};}
#endif
#ifdef OPENSCP_OCEAN_PHASE
    ocean::clearDevice(d);
    clearCanopy(d);
#endif
#ifdef OPENSCP_SCENE74
    composite::end(d);
#endif
#ifdef OPENSCP_SCENE73
    {live73::Guard lock(true);live73::close();}
#endif
    clearCubeBias(d);
#ifdef OPENSCP_SKYLINE_VULKAN
    city_vk::reset();
#endif
    resident::drop();
    current=nullptr;
    clearScene(d);
    invalidate();
    sceneDevice::lost();
    trimCompiled(d,0);
#if defined(OPENSCP_SKYLINE_MEMORY) && defined(OPENSCP_SKYLINE_VULKAN)
    managed::dropGpu(d);
#endif
    HRESULT hr=resets.get(d)(d,params);
    if(SUCCEEDED(hr)){
        restoreBindings(d);
        sceneDevice::restored();
    }
    return hr;
}
static HRESULT WINAPI endRecord(Device*,Block**);
static HRESULT WINAPI setTexture(Device*,DWORD,IDirect3DBaseTexture9*);
static thread_local LONG recordedHere;
static HRESULT WINAPI beginRecord(Device* d){
#ifdef OPENSCP_SCENE111
    restoreCull(d);
#endif
#ifdef OPENSCP_OCEAN_PHASE
    ocean::restore(d);
#endif
    restoreCubeBias(d);
    invalidate();
    InterlockedIncrement(&recording);
    HRESULT hr=record.get(d)(d);
    if(FAILED(hr))InterlockedDecrement(&recording);
    // The system runtime can switch to a separate dispatch table while
    // recording. EndStateBlock must run through the matching original.
    else if(!attach(d,61,endRecord,finish)){
        InterlockedExchange(&disabled,1);
        InterlockedDecrement(&recording);
    }else{
#if defined(OPENSCP_SKYLINE_MEMORY) && defined(OPENSCP_SKYLINE_VULKAN)
        // Recording may select a separate system dispatch table.
        if(managed::active())attach(d,65,setTexture,textures);
#endif
        ++recordedHere;
    }
#ifdef OPENSCP_SCENE111
    if(FAILED(hr))inheritCull(d);
#endif
    return hr;
}
static HRESULT WINAPI endRecord(Device* d,Block** out){
    HRESULT hr=finish.get(d)(d,out);
    if(SUCCEEDED(hr)){
        restoreBindings(d);
        watch(out);
        if(recordedHere>0){--recordedHere;InterlockedDecrement(&recording);}
    }else if(!out && recordedHere>0){
        restoreBindings(d);
        --recordedHere;
        InterlockedDecrement(&recording);
    }
    resume();
#ifdef OPENSCP_SCENE111
    inheritCull(d);
#endif
    return hr;
}
template<class F> static HRESULT scalar(Device* d,unsigned key,DWORD value,F send){
    if(!eligible(d) || drawCacheOff())return send();
    if(sdk_draw_scalar(&state,key,value,false))return D3D_OK;
    HRESULT hr=send();
    if(hr==D3D_OK && eligible(d))sdk_draw_scalar(&state,key,value,true);
    else invalidate();
    return hr;
}
static HRESULT WINAPI setRender(Device* d,D3DRENDERSTATETYPE k,DWORD v){
    syncSceneThread(d);
    auto send=[&](){return render.get(d)(d,k,v);};
#ifdef OPENSCP_SCENE111
    if(k==D3DRS_CULLMODE && !recording && city_vk::ultraProfile() &&
       (v==D3DCULL_NONE || v==D3DCULL_CW || v==D3DCULL_CCW)){
        SideGuard guard;
        const bool biasOn=facadeScene==d && !shadowTuningOff() &&
                          facadeCull.device==d && facadeCull.shadowBias;
        if(facadeCull.device==d && facadeCull.applied){
            facadeCull.requested=v;
            // Keep D3DCULL_NONE for matched building shaders or CW casters in
            // shadow passes; restore explicit CCW (terrain) during shadow bias.
            if(facadeCull.building || (biasOn && v==D3DCULL_CW))return D3D_OK;
            const auto hr=scalar(d,unsigned(k),v,send);
            if(hr==D3D_OK)facadeCull.applied=false;
            return hr;
        }
        if(biasOn && v==D3DCULL_CW){
            if(writeCull(d,D3DCULL_NONE)){
                facadeCull={d,v,true,facadeCull.building,true};
                return D3D_OK;
            }
        }
        const auto hr=scalar(d,unsigned(k),v,send);
        if(hr==D3D_OK && !facadeCull.applied)
            facadeCull={d,v,false,facadeCull.device==d && facadeCull.building,
                        facadeCull.device==d && facadeCull.shadowBias};
        return hr;
    }
    if(k==D3DRS_DEPTHBIAS && !recording && facadeScene==d && !shadowTuningOff()){
        const auto hr=scalar(d,unsigned(k),v,send);
        if(hr==D3D_OK){
            // Retail CSM sets a float depth bias (e.g. 0.00025..0.001f); ignore
            // synthetic sub-1e-7 integer test words. Only suspend D3DCULL_CW
            // (thin balcony/eave casters), never terrain's D3DCULL_CCW.
            const bool biasOn=(v&0x7fffffffu)>=0x34000000u;
            SideGuard guard;
            if(facadeScene==d && !recording){
                if(facadeCull.device!=d){
                    DWORD mode=0;
                    if(SUCCEEDED(d->GetRenderState(D3DRS_CULLMODE,&mode)))
                        facadeCull={d,mode,false,false,false};
                }
                if(facadeCull.device==d){
                    facadeCull.shadowBias=biasOn;
                    if(biasOn && facadeCull.requested==D3DCULL_CW && !facadeCull.applied){
                        if(writeCull(d,D3DCULL_NONE))facadeCull.applied=true;
                    }else if(!biasOn && !facadeCull.building && facadeCull.applied){
                        restoreLocked(d);
                    }
                }
            }
        }
        return hr;
    }
#endif
    // Leave vendor command channels (RESZ, A2M, etc.) untouched.
    switch(k){
        case D3DRS_FILLMODE: case D3DRS_SHADEMODE: case D3DRS_DITHERENABLE:
        case D3DRS_CLIPPING: case D3DRS_CLIPPLANEENABLE: case D3DRS_LASTPIXEL:
        case D3DRS_MULTISAMPLEANTIALIAS: case D3DRS_MULTISAMPLEMASK:
        case D3DRS_DIFFUSEMATERIALSOURCE: case D3DRS_SPECULARMATERIALSOURCE:
        case D3DRS_AMBIENTMATERIALSOURCE: case D3DRS_EMISSIVEMATERIALSOURCE:
        case D3DRS_LOCALVIEWER: case D3DRS_ANTIALIASEDLINEENABLE:
        case D3DRS_FOGENABLE: case D3DRS_FOGCOLOR: case D3DRS_FOGTABLEMODE:
        case D3DRS_FOGSTART: case D3DRS_FOGEND: case D3DRS_FOGDENSITY:
        case D3DRS_FOGVERTEXMODE: case D3DRS_RANGEFOGENABLE:
        case D3DRS_LIGHTING: case D3DRS_AMBIENT: case D3DRS_SPECULARENABLE:
        case D3DRS_COLORVERTEX: case D3DRS_NORMALIZENORMALS: case D3DRS_TEXTUREFACTOR:
        case D3DRS_ZENABLE: case D3DRS_ZWRITEENABLE: case D3DRS_ZFUNC:
        case D3DRS_ALPHATESTENABLE: case D3DRS_ALPHAFUNC: case D3DRS_ALPHAREF:
        case D3DRS_ALPHABLENDENABLE: case D3DRS_SRCBLEND: case D3DRS_DESTBLEND:
        case D3DRS_BLENDOP: case D3DRS_CULLMODE: case D3DRS_COLORWRITEENABLE:
        case D3DRS_SCISSORTESTENABLE: case D3DRS_SRGBWRITEENABLE:
        case D3DRS_STENCILFAIL: case D3DRS_STENCILZFAIL: case D3DRS_STENCILPASS:
        case D3DRS_STENCILMASK: case D3DRS_STENCILWRITEMASK:
        case D3DRS_TWOSIDEDSTENCILMODE: case D3DRS_CCW_STENCILFUNC:
        case D3DRS_CCW_STENCILFAIL: case D3DRS_CCW_STENCILZFAIL: case D3DRS_CCW_STENCILPASS:
        case D3DRS_COLORWRITEENABLE1: case D3DRS_COLORWRITEENABLE2: case D3DRS_COLORWRITEENABLE3:
        case D3DRS_SEPARATEALPHABLENDENABLE: case D3DRS_BLENDOPALPHA:
        case D3DRS_SRCBLENDALPHA: case D3DRS_DESTBLENDALPHA: case D3DRS_BLENDFACTOR:
        case D3DRS_DEPTHBIAS: case D3DRS_SLOPESCALEDEPTHBIAS:
        case D3DRS_STENCILENABLE: case D3DRS_STENCILFUNC: case D3DRS_STENCILREF:
            return scalar(d,unsigned(k),v,send);
        default:return send();
    }
}
// Opt-in stage-6 reflection cubemap mip-LOD bias (e.g. OPENSCP_CUBE_LOD_BIAS=-2.0).
// Retail building4CombineFinalPS samples texCUBE(reflectionSampler : s6, reflectedView)
// using 8-bit quantized G-Buffer normals, whose screen-space derivatives scale linearly
// with cubemap width and otherwise clamp 512x512 cubemaps back to mip 2 (~128x128).
// Applied strictly when stage == 6, key == D3DSAMP_MIPMAPLODBIAS, and the currently
// bound texture on stage 6 is verified to be D3DRTYPE_CUBETEXTURE.
static int cubeLodBiasOverride=-1;
static DWORD cubeLodBiasOverrideBits=0;
static bool cubeLodBiasConfig(DWORD& outBits){
    if(cubeLodBiasOverride>=0){
        if(cubeLodBiasOverride==1){outBits=cubeLodBiasOverrideBits;return true;}
        return false;
    }
#ifdef OPENSCP_SCENE111
    // Match the paired launcher even after an EA client handoff.
    if(city_vk::ultraProfile()){outBits=0xc0000000u;return true;}
#endif
    static int biasState=-1;
    static DWORD bits=0;
    if(biasState<0){
        char buf[32]={};
        DWORD n=GetEnvironmentVariableA("OPENSCP_CUBE_LOD_BIAS",buf,sizeof(buf));
        biasState=0;
        if(n>0 && n<sizeof(buf)){
            char* end=nullptr;
            float v=strtof(buf,&end);
            if(end!=buf && *end=='\0' && v<0.f && v>=-4.f){
                memcpy(&bits,&v,4);
                biasState=1;
            }
        }
    }
    if(biasState==1){outBits=bits;return true;}
    return false;
}
static constexpr unsigned cubeBiasKey=256+6*16+D3DSAMP_MIPMAPLODBIAS;
static void restoreCubeBias(Device* d){
    if(!d || recording)return;
    CubeBias copy{};
    AcquireSRWLockExclusive(&cubeBiasLock);
    if(cubeBias.device==d){
        copy=cubeBias;
        cubeBias={};
    }
    ReleaseSRWLockExclusive(&cubeBiasLock);
    if(!copy.device)return;
    const DWORD requested=copy.requested;
    const HRESULT hr=sampler.get(d)(d,6,D3DSAMP_MIPMAPLODBIAS,requested);
    if(hr==D3D_OK){
        if(eligible(d))sdk_draw_scalar(&state,cubeBiasKey,requested,true);
    }else invalidate();
}
// A material can write its sampler first or omit an unchanged write.
// Capture the requested value before overriding it, using the same cache
// key and restore path as explicit sampler writes.
static HRESULT WINAPI setSampler(Device*,DWORD,D3DSAMPLERSTATETYPE,DWORD);
static void applyCubeBias(Device* d,DWORD bits){
    if(!activeScene(d) ||
       (*reinterpret_cast<void***>(d))[69]!=reinterpret_cast<void*>(setSampler))return;
    AcquireSRWLockShared(&cubeBiasLock);
    const bool already=cubeBias.device!=nullptr;
    ReleaseSRWLockShared(&cubeBiasLock);
    if(already)return;
    DWORD requested=0;
    if(d->GetSamplerState(6,D3DSAMP_MIPMAPLODBIAS,&requested)!=D3D_OK || requested==bits)return;
    auto send=[&](){return sampler.get(d)(d,6,D3DSAMP_MIPMAPLODBIAS,bits);};
    if(scalar(d,cubeBiasKey,bits,send)==D3D_OK){
        AcquireSRWLockExclusive(&cubeBiasLock);
        cubeBias={d,requested};
        ReleaseSRWLockExclusive(&cubeBiasLock);
    }
}
// EndScene restores the application bias but D3D9 retains texture bindings.
static void inheritCubeBias(Device* d){
    DWORD bits=0;
    if(!cubeLodBiasConfig(bits) ||
       (*reinterpret_cast<void***>(d))[65]!=reinterpret_cast<void*>(setTexture))return;
    IDirect3DBaseTexture9* value=nullptr;
    if(d->GetTexture(6,&value)!=D3D_OK || !value)return;
    const bool cube=value->GetType()==D3DRTYPE_CUBETEXTURE;
    value->Release();
    if(cube)applyCubeBias(d,bits);
}
// A texture change does not reset sampler state. Restore the requested
// value on a successful unbind or type change even if EA elides its next
// SetSamplerState. No texture references or extra reads on other stages.
static void reflectionBound(Device* d,IDirect3DBaseTexture9* value){
    if(recording)return;
    // A foreign thread must revoke the render thread's cached type.
    if(!current && !disabled)invalidate();
    DWORD bits=0;
    const bool enabled=activeScene(d) && cubeLodBiasConfig(bits);
    if(snapshotCubeBias(d).device!=d && !enabled){
        reflection={};
        return;
    }
    const bool cube=value && value->GetType()==D3DRTYPE_CUBETEXTURE;
    if(current==d)reflection={cube?ReflectionType::Cube:ReflectionType::Other};
    if(!cube)restoreCubeBias(d);
    else if(enabled)applyCubeBias(d,bits);
}
static HRESULT WINAPI setTexture(Device* d,DWORD i,IDirect3DBaseTexture9* value){
    syncSceneThread(d);
#if defined(OPENSCP_SKYLINE_MEMORY) && defined(OPENSCP_SKYLINE_VULKAN)
    if(auto page=managed::asPage(value)){
        const HRESULT status=page->bindTo(d,i,textures.get(d));
        if(i==6 && status==D3D_OK)reflectionBound(d,nullptr); // pages are always 2D
        return status;
    }
#endif
    const HRESULT hr=textures.get(d)(d,i,value);
#ifdef OPENSCP_SCENE74
    if(i==0 && hr==D3D_OK && value)composite::sourceBound(d,value);
#endif
    if(i==6 && hr==D3D_OK)reflectionBound(d,value);
    return hr;
}
static HRESULT WINAPI setSampler(Device* d,DWORD i,D3DSAMPLERSTATETYPE k,DWORD v){
    syncSceneThread(d);
    const bool scoped=i==6 && k==D3DSAMP_MIPMAPLODBIAS && !recording;
    const DWORD requested=v;
    DWORD biasBits=0;
    if(scoped && activeScene(d) && cubeLodBiasConfig(biasBits) &&
       (*reinterpret_cast<void***>(d))[65]==reinterpret_cast<void*>(setTexture)){
        // Remember only the resource type in the same validated scene as
        // scalar writes. Never retain a COM address or cache a failed read.
        if(reflection.type==ReflectionType::Unknown || !eligible(d) || drawCacheOff()){
            IDirect3DBaseTexture9* tex=nullptr;
            if(d->GetTexture(6,&tex)==D3D_OK){
                reflection.type=tex && tex->GetType()==D3DRTYPE_CUBETEXTURE?
                    ReflectionType::Cube:ReflectionType::Other;
                if(tex)tex->Release();
            }else reflection.type=ReflectionType::Unknown;
        }
        if(reflection.type==ReflectionType::Cube)v=biasBits;
    }
    auto send=[&](){return sampler.get(d)(d,i,k,v);};
    const HRESULT hr=i<16 && unsigned(k)<16?scalar(d,256+i*16+unsigned(k),v,send):send();
    if(scoped && hr==D3D_OK){
        if(v!=requested){
            AcquireSRWLockExclusive(&cubeBiasLock);
            cubeBias={d,requested};
            ReleaseSRWLockExclusive(&cubeBiasLock);
        }else clearCubeBias(d);
    }
    return hr;
}
static HRESULT WINAPI setStage(Device* d,DWORD i,D3DTEXTURESTAGESTATETYPE k,DWORD v){
    auto send=[&](){return stage.get(d)(d,i,k,v);};
    // CONSTANT is stage type 32, outside the packed 32-wide stage bank.
    // Use unused scalar slots above the D3D9 render state range (0..209).
    if(i<8 && k==D3DTSS_CONSTANT)return scalar(d,224+i,v,send);
    return i<8 && unsigned(k)<32?scalar(d,512+i*32+unsigned(k),v,send):send();
}
template<bool ps> static HRESULT WINAPI setConstants(Device* d,UINT first,const float* p,UINT n){
    syncSceneThread(d);
    auto send=[&](){return (ps?pixel:vertex).get(d)(d,first,p,n);};
    if(!p || (unsigned(p)&3) || first>=256 || !n || n>256-first){
        invalidate();
        return send();
    }
    const bool cached=eligible(d);
#ifdef OPENSCP_OCEAN_PHASE
    // A bulk constant upload can include the unused slot after binding.
    // Preserve the newer game value for restoration, and cache only what
    // we actually submit. Single explicit writes keep their normal priority.
    if(weatherPass(d) && n>1){
        constexpr unsigned slot=ps?215:255;
        if(first<=slot && slot-first<n){
            static thread_local float weatherBank[256*4];
            const bool masked=ps?ocean::maskConstant(d,first,n,p,weatherBank)
                                :maskCanopy(d,first,n,p,weatherBank);
            if(masked)p=weatherBank;
        }
    }
#endif
#if defined(OPENSCP_SKYLINE_VULKAN) && defined(OPENSCP_SKYLINE_UNIFIED)
    // Shadow the values actually sent, including partial dirty uploads.
    // A three-register SunSky upload includes direction and direct light.
    // The separate atmosphere tail is still needed for dry dawn fog.
#ifdef OPENSCP_SCENE111
    const bool directional=n>=3 && city_vk::ultraProfile();
#else
    constexpr bool directional=false;
#endif
    if(activeScene(d) && skyReady &&
       (n>=5 || directional || weather.cover || weather.mist || weather.clearing)){
        static thread_local float adjusted[256*4];
        p=rainSky::adjust(p,n,weather,adjusted,directional);
    }
#endif
    if(!cached || drawCacheOff())return send();
    unsigned index=first+(ps?256:0);
    if(n>=4){
        const auto pair=n>=34?sdk_draw_uploads(&state,index,p,n):sdk_draw_dirty(&state,index,p,n);
        unsigned span=unsigned(pair);
        if(pair>>32){
            unsigned startAt=span>>16,length=span&0xffff;
            HRESULT partial=(ps?pixel:vertex).get(d)(d,first+startAt,p+4*startAt,length);
            if(partial!=D3D_OK){invalidate();return partial;}
            if(!eligible(d))return send();
            sdk_draw_vectors(&state,index+startAt,p+4*startAt,length,true);
            span=unsigned(pair>>32);
        }
        const unsigned skip=span>>16;
        n=span&0xffff;
        if(!n)return D3D_OK;
        p+=4*skip;first+=skip;index+=skip;
    }else if(sdk_draw_vectors(&state,index,p,n,false))return D3D_OK;
    HRESULT hr=send();
    if(hr==D3D_OK && eligible(d))sdk_draw_vectors(&state,index,p,n,true);
    else invalidate();
    return hr;
}
// D3D9 Set{Vertex,Pixel}ShaderConstant{I,B}. Keep BOOL bit patterns
// intact and do not poison the shadow after invalid or failed writes.
template<unsigned slot> static HRESULT WINAPI setDiscrete(Device* d,UINT first,const int* p,UINT n){
    auto send=[&](){return bank[slot].get(d)(d,first,p,n);};
    if(!p || (unsigned(p)&3) || first>=16 || !n || n>16-first){
        invalidate();
        return send();
    }
    if(!eligible(d) || drawCacheOff())return send();
    constexpr unsigned width=slot<2?4:1;
    unsigned base=(slot<2?64*slot:128+16*(slot-2))+first*width;
    if(sdk_draw_discrete(&discrete,base,p,n*width,false))return D3D_OK;
    HRESULT hr=send();
    if(hr==D3D_OK && eligible(d))sdk_draw_discrete(&discrete,base,p,n*width,true);
    else invalidate();
    return hr;
}
template<class F> static HRESULT numeric(Device* d,unsigned key,const void* p,unsigned n,F send){
    if(!p || (unsigned(p)&3)){invalidate();return send();}
    if(!eligible(d) || drawCacheOff())return send();
    if(sdk_draw_fixed(&fixedCache,key,p,n,false))return D3D_OK;
    HRESULT hr=send();
    if(hr==D3D_OK && eligible(d))sdk_draw_fixed(&fixedCache,key,p,n,true);
    else invalidate();
    return hr;
}
static HRESULT WINAPI setMatrix(Device* d,D3DTRANSFORMSTATETYPE type,const D3DMATRIX* p){
    auto send=[&](){return transform.get(d)(d,type,p);};
    if(type==D3DTS_WORLD)return numeric(d,0,p,16,send);
    if(type==D3DTS_VIEW)return numeric(d,1,p,16,send);
    if(type==D3DTS_PROJECTION)return numeric(d,2,p,16,send);
    if(type>=D3DTS_TEXTURE0 && type<=D3DTS_TEXTURE7)
        return numeric(d,3+unsigned(type)-D3DTS_TEXTURE0,p,16,send);
    return send();
}
static HRESULT WINAPI multiplyMatrix(Device* d,D3DTRANSFORMSTATETYPE type,const D3DMATRIX* p){
    // Multiplication is relative to driver state and cannot be deduplicated.
    if(eligible(d))memset(&fixedCache,0,sizeof(fixedCache));
    return multiply.get(d)(d,type,p);
}
static HRESULT WINAPI setMaterial(Device* d,const D3DMATERIAL9* p){
    return numeric(d,11,p,17,[&](){return material.get(d)(d,p);});
}
template<class T,class F> static HRESULT rasterWrite(Device* d,bool rect,const T* p,F send){
    if(!p || (unsigned(p)&3)){invalidate();return send(d,p);}
    if(!eligible(d) || drawCacheOff())return send(d,p);
    if(sdk_draw_raster(&raster,rect,p,false))return D3D_OK;
    HRESULT hr=send(d,p);
    if(hr==D3D_OK && eligible(d))sdk_draw_raster(&raster,rect,p,true);
    else invalidate();
    return hr;
}
static HRESULT WINAPI setView(Device* d,const D3DVIEWPORT9* p){
    return rasterWrite(d,false,p,[](Device* dev,const D3DVIEWPORT9* view){
        return views.get(dev)(dev,view);
    });
}
static HRESULT WINAPI setRect(Device* d,const RECT* p){
    return rasterWrite(d,true,p,[](Device* dev,const RECT* rect){
        return scissors.get(dev)(dev,rect);
    });
}
static HRESULT WINAPI setTarget(Device* d,DWORD slot,IDirect3DSurface9* surface){
    syncSceneThread(d);
#ifdef OPENSCP_SCENE74
    if(!slot && scenePass(d))composite::leavingTarget(d,surface);
#endif
    // A target switch can implicitly reset viewport and scissor.
    if(!slot && eligible(d))raster={};
    HRESULT hr=targets.get(d)(d,slot,surface);
    if(!slot && eligible(d))raster={};
    return hr;
}
#ifdef OPENSCP_SCENE74
static HRESULT WINAPI setDepth(Device* d,IDirect3DSurface9* surface){
    syncSceneThread(d);
    if(scenePass(d))composite::leavingDepth(d,surface);
    return depths.get(d)(d,surface);
}
#endif
#if defined(OPENSCP_SKYLINE_MEMORY) && defined(OPENSCP_SKYLINE_VULKAN)
// On D3D9On12, lazily uploading dozens of large D3DPOOL_MANAGED textures on
// City Frame #1 allocates 16 MiB/4 MiB staging slabs simultaneously and peaks
// x86 VA by ~380-465 MiB (retained after texture release). PreLoading each
// large managed texture on final mip UnlockRect outside BeginScene + flushing
// a transient EventQuery recycles one staging slab with zero COM retention.
static HRESULT WINAPI unlockManaged(IDirect3DTexture9* tex,UINT level){
    HRESULT hr=unlockTexture.get(tex)(tex,level);
    if(FAILED(hr) || !tex || current || recording)return hr;
    const UINT levels=tex->GetLevelCount();
    if(!levels || level+1!=levels)return hr;
    D3DSURFACE_DESC desc{};
    if(FAILED(tex->GetLevelDesc(0,&desc)) || desc.Pool!=D3DPOOL_MANAGED)return hr;
    const UINT64 pixels=UINT64(desc.Width)*desc.Height;
    if(pixels<512ull*512ull)return hr;
    tex->PreLoad();
    static thread_local UINT64 pendingPixels=0;
    pendingPixels+=pixels;
    if(pendingPixels<1024ull*1024ull)return hr;
    pendingPixels=0;
    Microsoft::WRL::ComPtr<IDirect3DDevice9> dev;
    Microsoft::WRL::ComPtr<IDirect3DDevice9On12> provider;
    if(SUCCEEDED(tex->GetDevice(&dev)) && SUCCEEDED(dev.As(&provider)))paceUpload(dev.Get());
    return hr;
}
static bool issueUpload(Device* dev,IDirect3DQuery9** out){
    return SUCCEEDED(dev->CreateQuery(D3DQUERYTYPE_EVENT,out)) &&
           SUCCEEDED((*out)->Issue(D3DISSUE_END));
}
static void waitUpload(IDirect3DQuery9* query){
    const ULONGLONG flushStart=GetTickCount64();
    while(query->GetData(nullptr,0,D3DGETDATA_FLUSH)==S_FALSE){
        if(GetTickCount64()-flushStart>=250ull)break;
        Sleep(0);
    }
    InterlockedIncrement(&pacedFlushes);
}
static void paceUpload(Device* dev,bool wait){
    Microsoft::WRL::ComPtr<IDirect3DQuery9> query;
    if(issueUpload(dev,&query)){
        // Give a resident whole-level rewrite a head start on the GPU.
        // Never keep the query alive or count submission as completion.
        if(!wait){
            query->GetData(nullptr,0,D3DGETDATA_FLUSH);
            return;
        }
        waitUpload(query.Get());
    }
}
static HRESULT WINAPI createManagedTexture(Device* d,UINT w,UINT h,UINT levels,DWORD usage,
                                           D3DFORMAT fmt,D3DPOOL pool,IDirect3DTexture9** out,
                                           HANDLE* shared){
    if(out && !shared && pool==D3DPOOL_MANAGED && !usage &&
       managed::eligible(d,w,h,levels,fmt,setTexture) &&
       managed::create(d,w,h,levels,fmt,out))return D3D_OK;
    HRESULT hr=makeTexture.get(d)(d,w,h,levels,usage,fmt,pool,out,shared);
    if(SUCCEEDED(hr) && out && *out && pool==D3DPOOL_MANAGED && !(usage&D3DUSAGE_RENDERTARGET) &&
       UINT64(w)*h>=512ull*512ull){
        bind(*out,20,unlockManaged,unlockTexture);
    }
    return hr;
}
#endif
#ifdef OPENSCP_SKYLINE_PHOTO
#include "sdk_photo_tree.h"
#endif
static void install(Device* d){
    invalidate();
#ifdef OPENSCP_SKYLINE_PHOTO
    bind(d,91,createVertexProgram,vertexPrograms,true);
#endif
    DWORD bias=0;
    // Only opt-in reflection profiles need the paired texture write.
    // If unavailable, setSampler leaves the original bias alone.
    if(cubeLodBiasConfig(bias))attach(d,65,setTexture,textures);
#if defined(OPENSCP_SKYLINE_MEMORY) && defined(OPENSCP_SKYLINE_VULKAN)
    if(!sdk_va::envFlag("OPENSCP_DISABLE_9ON12_PRELOAD")){
        Microsoft::WRL::ComPtr<IDirect3DDevice9On12> provider;
        if(SUCCEEDED(d->QueryInterface(IID_PPV_ARGS(&provider)))){
            if(!sdk_va::envFlag("OPENSCP_DISABLE_9ON12_PAGES")){
                attach(d,65,setTexture,textures);
                attach(d,64,managed::getTexture,managed::reads);
                attach(d,31,managed::updateTexture,managed::updates);
            }
            attach(d,23,createManagedTexture,makeTexture);
        }
    }
#endif
#ifdef OPENSCP_SCENE74
    attach(d,65,setTexture,textures);
    attach(d,39,setDepth,depths);
#endif
    if(!attach(d,16,resetDevice,resets) || !attach(d,59,create,make) || !attach(d,60,beginRecord,record) ||
       !attach(d,61,endRecord,finish) || !attach(d,42,end,stop) ||
#ifdef OPENSCP_SCENE111
       // Keep BeginScene input paired with EndScene even when an optional
       // numeric state cache binding later disables caching.
       !attach(d,41,begin,start) ||
#endif
       !attach(d,37,setTarget,targets) || !attach(d,47,setView,views) ||
       !attach(d,75,setRect,scissors) || !attach(d,44,setMatrix,transform) || !attach(d,46,multiplyMatrix,multiply) ||
       !attach(d,49,setMaterial,material) || !attach(d,57,setRender,render) || !attach(d,67,setStage,stage) ||
       !attach(d,69,setSampler,sampler) || !attach(d,94,setConstants<false>,vertex) ||
       !attach(d,96,setDiscrete<0>,bank[0]) || !attach(d,111,setDiscrete<1>,bank[1]) ||
       !attach(d,98,setDiscrete<2>,bank[2]) || !attach(d,113,setDiscrete<3>,bank[3]) ||
       !attach(d,109,setConstants<true>,pixel)
#ifndef OPENSCP_SCENE111
       || !attach(d,41,begin,start)
#endif
       )
        InterlockedExchange(&disabled,1);
}
}
