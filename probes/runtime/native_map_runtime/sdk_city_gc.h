#pragma once
// A city ends before its graphics managers do. Reuse the existing EA
// UpdateManagers boundary and native cache policy. No background sweeper,
// device reset, manual COM releases or iteration over game allocations.
namespace cityGc {
using Flush=void(__cdecl*)(unsigned);
using Purge=void(__thiscall*)(Byte*);
static Flush flush;
static Flush all;
static Purge purgeUnused;
static Byte* registry;
static volatile LONG pending;
static volatile LONG evictPending;
static bool matches(const Byte* base){
    auto body=[&](unsigned start,unsigned size,unsigned expected){
        unsigned hash=2166136261u;
        for(unsigned i=0;i<size;++i)hash=(hash^base[start+i])*16777619u;
        return hash==expected;
    };
    // UpdateManagers -> FlushCache(4,5) -> cLRUCache::Flush ->
    // UnregisterResource, plus cTextureManager::PurgeUnused/Remove.
    // The native routines lock their own lists and release only entries
    // with a single remaining reference.
    return body(0x5bf60,0xad,0x8b6dcb91u) && body(0x306f0,0x37,0x4b0c9cf2u) &&
           body(0x302c0,0x84,0xcf5e0f3fu) && body(0x2ffa0,0x11b,0x6473d455u) &&
           body(0xfb579,0x82,0xa75b4927u) && body(0x30730,0x41,0xbe9982f4u) &&
           body(0xfacf0,0x3a,0x3cfd44dbu) && body(0xfac10,0xd2,0x24f9e57cu) &&
           word(base+0x9058e4)==0x4facf0u;
}
static void prepare(Byte* base){
    flush=base && matches(base)?reinterpret_cast<Flush>(base+0x306f0):nullptr;
    all=flush && !sdk_va::envFlag("OPENSCP_DISABLE_FULL_CACHE_GC") ?
        reinterpret_cast<Flush>(base+0x30730):nullptr;
    purgeUnused=flush && !sdk_va::envFlag("OPENSCP_DISABLE_TEXTURE_PURGE") ?
        reinterpret_cast<Purge>(base+0xfacf0):nullptr;
    registry=all?base+0xa55f30:nullptr;
}
static void releaseScratch(){
    // TLS is only accessed by its own thread. Never invalidate a worker
    // snapshot, nested transport callback or a still-borrowed vertex span.
    auto& scratch=scene::localSnapshot();
    if(!scratch.busy)scratch={};
    if(!trafficFrame::inside && !trafficFrame::current)trafficFrame::history()={};
}
static void retired(){
    releaseScratch();
    loadAccel::texTtl::retire();
    InterlockedExchange(&pending,flush?1:0);
}
static void entering(){
    InterlockedExchange(&pending,0);
    InterlockedExchange(&loadAccel::texTtl::remainingScans,0);
    releaseScratch();
    loadAccel::migration::finishScripts();
    heapGc::run();
}
static void purgeTextures(){
    if(!purgeUnused || !retail::textureManager || !retail::enterTextures || !retail::leaveTextures)return;
    Byte* mgr=retail::textureManager();
    if(!mgr || word(mgr)!=retail::textureVtable)return;
    if(int(retail::enterTextures(mgr+0x38,retail::burstTimeout))<=0)return;
    purgeUnused(mgr);
    retail::leaveTextures(mgr+0x38);
}
static void menu(Byte* system){
    LONG stage=ReadAcquire(&pending);
    if(!stage || !flush || !system || inSdkCity() || ReadAcquire(&load42::generation))return;
    if(stage==2 && ReadAcquire(&loadAccel::texTtl::remainingScans)>0)return;
    if(!word(system+0x1c) || !word(system+0x28))return;
    if(InterlockedCompareExchange(&pending,0,stage)!=stage)return;
    releaseScratch();
    loadAccel::migration::finishScriptsOnMenu();
    files::releaseHistory();
    files::releaseActiveIdle();
    files::releaseIdle(false);
    if(inSdkCity() || ReadAcquire(&load42::generation))return;
    // FlushAllCaches(1) uses the registry's delayed release list, followed
    // by all twelve native LRUs. Never force-release a borrowed resource.
    // Follow immediately with cTextureManager::PurgeUnused under its native
    // mutex so refCount==1 city textures free on the first menu frame rather
    // than lingering across 64..256 TTL ticks on fast city switches.
    if(all && registry && word(registry))all(1);
    else {
        flush(4);
        if(!inSdkCity() && !ReadAcquire(&load42::generation))flush(5);
    }
    if(!inSdkCity() && !ReadAcquire(&load42::generation)){
        purgeTextures();
        if(stage==1 && purgeUnused){
            LONG scans=ReadAcquire(&loadAccel::texTtl::remainingScans);
            if(scans>8)InterlockedCompareExchange(&loadAccel::texTtl::remainingScans,8,scans);
        }
    }
    bool gcContended=false;
    if(!inSdkCity() && !ReadAcquire(&load42::generation)){
        const bool hasHeap=heapGc::owner()!=nullptr;
        gcContended=hasHeap && !heapGc::run();
        HeapCompact(GetProcessHeap(),0);
        InterlockedExchange(&evictPending,1);
    }
    // Retry on heap lock contention; otherwise schedule the second pass
    // after the bounded texture scans to catch delayed-release dependants.
    if(gcContended && !inSdkCity() && !ReadAcquire(&load42::generation))
        InterlockedCompareExchange(&pending,stage,0);
    else if(stage==1 && !inSdkCity() && !ReadAcquire(&load42::generation))
        InterlockedCompareExchange(&pending,2,0);
}
}
