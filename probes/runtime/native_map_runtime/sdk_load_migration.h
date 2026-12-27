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
}
}
