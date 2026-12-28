#pragma once
// A city ends before its graphics managers do. Reuse the existing EA
// UpdateManagers boundary and native cache policy. No background sweeper,
// device reset, manual COM releases or iteration over game allocations.
namespace cityGc {
using Flush=void(__cdecl*)(unsigned);
static Flush flush;
static Flush all;
static Byte* registry;
static volatile LONG pending;
static bool matches(const Byte* base){
    auto body=[&](unsigned start,unsigned size,unsigned expected){
        unsigned hash=2166136261u;
        for(unsigned i=0;i<size;++i)hash=(hash^base[start+i])*16777619u;
        return hash==expected;
    };
    // UpdateManagers -> FlushCache(4,5) -> cLRUCache::Flush ->
    // UnregisterResource. The native routine locks its own list and
    // unregisters only a resource with a single remaining reference.
    return body(0x5bf60,0xad,0x8b6dcb91u) && body(0x306f0,0x37,0x4b0c9cf2u) &&
           body(0x302c0,0x84,0xcf5e0f3fu) && body(0x2ffa0,0x11b,0x6473d455u) &&
           body(0xfb579,0x82,0xa75b4927u) && body(0x30730,0x41,0xbe9982f4u);
}
static void prepare(Byte* base){
    flush=base && matches(base)?reinterpret_cast<Flush>(base+0x306f0):nullptr;
    all=flush && !sdk_va::envFlag("OPENSCP_DISABLE_FULL_CACHE_GC") ?
        reinterpret_cast<Flush>(base+0x30730):nullptr;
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
static void menu(Byte* system){
    LONG stage=ReadAcquire(&pending);
    if(!stage || !flush || !system || inSdkCity() || ReadAcquire(&load42::generation))return;
    if(stage==2 && ReadAcquire(&loadAccel::texTtl::remainingScans)>0)return;
    if(!word(system+0x1c) || !word(system+0x28))return;
    if(InterlockedCompareExchange(&pending,0,stage)!=stage)return;
    releaseScratch();
    files::releaseHistory();
    files::releaseIdle(false);
    if(inSdkCity() || ReadAcquire(&load42::generation))return;
    // FlushAllCaches(1) uses the registry's delayed release list, followed
    // by all twelve native LRUs. Never force-release a borrowed resource.
    // Repeat after texture expiry to catch references dropped by dependants.
    if(all && registry && word(registry))all(1);
    else {
        flush(4);
        if(!inSdkCity() && !ReadAcquire(&load42::generation))flush(5);
    }
    if(!inSdkCity() && !ReadAcquire(&load42::generation))heapGc::run();
    // The native texture pass may have only just dropped the last
    // non-cache reference. Collect once more after the bounded scans.
    if(stage==1 && !inSdkCity() && !ReadAcquire(&load42::generation))
        InterlockedCompareExchange(&pending,2,0);
}
}
