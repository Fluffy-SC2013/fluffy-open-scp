#pragma once
// GB::cEcoGame::MigrateGame makes a fresh MemoryStream, calls WriteInternal,
// rewinds, reads the new version, and releases it. Only this synchronous
// round trip may use SP::CompressStream's native uncompressed path.
namespace loadAccel::migration {
static bool (__thiscall *writeInternal)(Byte*,Byte*);
static Byte* (__cdecl *compress)(Byte*,Byte**,bool);
static thread_local Byte* scratch;
static bool matches(const Byte* base){
    auto body=[&](unsigned start,unsigned size,unsigned expected){
        unsigned hash=2166136261u;
        for(unsigned i=0;i<size;++i)hash=(hash^base[start+i])*16777619u;
        return hash==expected;
    };
    // Includes the rewind and Read, v20 header, gzip detection with
    // position restore, and both plain-stream returns. No disk caller.
    return body(0x1ee4b0,0xa6,0x2d9abe2c) && body(0x1bd40,0x61,0xa8770a67) &&
        body(0x520b70,0x64,0xb32afd5c) && body(0x1e26f0,0x36,0x1d21bff4) &&
        body(0x1ed820,0x90,0x79574c36) && body(0x5dd10,0x62,0x5b233805) &&
        body(0x5dfa0,0x77,0x8d43c33e) && body(0x5df20,0x79,0xdef8ff96) &&
        streamFast::matches(base);
}
static bool room(unsigned va,unsigned ram,load42::Tick largest){
    return va>=512 && ram>=1024 && largest && largest<=files::SaveView::maxDecoded;
}
static auto memoryStatus=&GlobalMemoryStatusEx;
static bool admit(Byte* game,Byte* stream){
    const LONG id=ReadAcquire(&load42::generation);
    if(!id || !game || !stream || !game[0x404] || !game[0x406] || !game[0x408] ||
       word(stream)!=streamFast::kVtblMem0 || word(stream+0x14) || word(stream+0x1c))return false;
    MEMORYSTATUSEX m={};
    m.dwLength=sizeof(m);
    if(!memoryStatus(&m))return false;
    load42::Lock guard;
    return id==load42::generation && !load42::words[load42::World] &&
        room(unsigned(m.ullAvailVirtual>>20),unsigned(m.ullAvailPhys>>20),load42::extra[load42::MaxDecodedSeen]);
}
static bool __fastcall migrateWrite(Byte* game,void*,Byte* stream){
    struct Restore { Byte* prior; ~Restore(){scratch=prior;} } restore{scratch};
    scratch=admit(game,stream)?stream:nullptr;
    return writeInternal(game,stream);
}
static Byte* __cdecl selectStream(Byte* stream,Byte** wrapper,bool enabled){
    if(stream && stream==scratch && wrapper && !*wrapper){
        scratch=nullptr; // Consume the permission once, even on a nested save.
        enabled=false;
    }
    return compress(stream,wrapper,enabled);
}
// GetCurrentGameScripts calls FlushLoadedScripts(1) only on a key miss.
// With the EA capacity of one, this can evict the previous unreferenced
// version just before the next legacy city needs it again. During the
// migration reread only, let the native vector hold that second key.
// Keep native version/add-on matching, refcounts and all later evictions.
static void (__cdecl *flush)(int);
static bool (__thiscall *readGame)(Byte*,Byte*,unsigned,int,const unsigned*,unsigned*);
static const Byte* loaded;
static thread_local LONG rereading;
#ifdef OPENSCP_SKYLINE_MEMORY
// FlushLoadedScripts walks an unsynchronized native vector. Track the
// borrowed generation atomically so menu/city entry on any thread can
// restore normal capacity when no migration reread is active.
static volatile LONG borrowedSlot;
static void finishScripts(){
    const LONG id=InterlockedExchange(&borrowedSlot,0);
    if(!id || id!=ReadAcquire(&load42::generation) || rereading || !flush || !loaded)return;
    const unsigned first=word(loaded),end=word(loaded+4);
    if(first && end>first && end-first==2*sizeof(void*))flush(0);
}
static void finishScriptsOnMenu(){
    if(!InterlockedExchange(&borrowedSlot,0) || rereading || !flush || !loaded)return;
    const unsigned first=word(loaded),end=word(loaded+4);
    if(first && end>first && end-first==2*sizeof(void*))flush(0);
}
#endif
static void __cdecl reserveScripts(int space){
    if(space==1 && rereading && rereading==ReadAcquire(&load42::generation) &&
       word(loaded) && word(loaded+4)-word(loaded)==sizeof(void*)){
#ifdef OPENSCP_SKYLINE_MEMORY
        InterlockedExchange(&borrowedSlot,rereading);
#endif
        space=0;
    }
    flush(space);
}
static bool __fastcall migrateRead(Byte* game,void*,Byte* stream,unsigned version,int count,
                                   const unsigned* ids,unsigned* versions){
    struct Restore { LONG prior; ~Restore(){rereading=prior;} } restore{rereading};
    const LONG id=ReadAcquire(&load42::generation);
    rereading=0;
    if(id && stream && word(stream)==streamFast::kVtblMem0){
        MEMORYSTATUSEX m={};m.dwLength=sizeof(m);
        if(memoryStatus(&m)){
            load42::Lock guard;
            if(id==load42::generation && !load42::words[load42::World] &&
               room(unsigned(m.ullAvailVirtual>>20),unsigned(m.ullAvailPhys>>20),
                    load42::extra[load42::MaxDecodedSeen]))rereading=id;
        }
    }
    return readGame(game,stream,version,count,ids,versions);
}
static bool scriptMatches(const Byte* base){
    auto body=[&](unsigned start,unsigned size,unsigned expected){
        unsigned hash=2166136261u;
        for(unsigned i=0;i<size;++i)hash=(hash^base[start+i])*16777619u;
        return hash==expected;
    };
    return word(base+0x9f751c)==1 && body(0x1c8720,0x207,0x80f6abb5u) &&
        body(0x1c8930,0x61,0x5d928a1bu) && body(0x1c8a90,0x136,0xdc43b09cu) &&
        body(0x1c9530,0x274,0xa2fc382cu);
}
static void prepare(Byte* base){
    if(!matches(base))return;
    writeInternal=reinterpret_cast<decltype(writeInternal)>(base+0x1e26f0);
    compress=reinterpret_cast<decltype(compress)>(base+0x5dfa0);
    auto route=[&](unsigned offset,auto fn){
        auto site=base+offset;
        Bytes code;branch(code,site,reinterpret_cast<Byte*>(fn),0xe8);
        patches.push_back({site,Bytes(site,site+5),code});
    };
    route(0x1ee4ed,migrateWrite);
    route(0x1e2716,selectStream);
    if(scriptMatches(base)){
        loaded=base+0xbdcd90;
        flush=reinterpret_cast<decltype(flush)>(base+0x1c8a90);
        readGame=reinterpret_cast<decltype(readGame)>(base+0x1ed820);
        route(0x1ee527,migrateRead);
        route(0x1c9698,reserveScripts);
    }
}
}
