#pragma once
// EA 11702 only. Use EA's allocation, accounting and destruction paths.
// No SDK allocation table, allocator callback or change to the save format.
namespace heapGrowth {
using Add=Byte* (__thiscall *)(Byte*,unsigned,unsigned);
using Alloc=Byte* (__thiscall *)(Byte*,unsigned,const char*,unsigned);
static Add add;
static Alloc coreAlloc;
static bool matches(const Byte* base){
    auto body=[&](unsigned start,unsigned size,unsigned expected){
        unsigned hash=2166136261u;
        for(unsigned i=0;i<size;++i)hash=(hash^base[start+i])*16777619u;
        return hash==expected;
    };
    return heapGc::matches(base) && body(0x52b240,0xc7,0x6fcdf3bdu) &&
           body(0x52cce0,0x46,0xa5f3e03eu) && body(0x4e4d70,0x13,0x2505edfdu) &&
           body(0x4e7660,0x40,0x08a5ea54u) && body(0x4e5b70,0xc9,0x115f1761u) &&
           !memcmp(base+0x92f7a4,"Resource/RecordData",20);
}
static constexpr unsigned granule=65536;
static constexpr unsigned defaultCore=16u<<20;
static constexpr unsigned defaultStep=4u<<20;
static unsigned rounded(unsigned chunk){
    // AddCoreInternal includes a 32-byte header and two 8-byte fences.
    return (chunk+48+granule-1)&~(granule-1);
}
static Byte* reserve(Byte* heap,unsigned chunk,unsigned floor,Add nativeAdd,
                     decltype(heapGc::api.option) option){
    const unsigned minimum=rounded(chunk);
    const unsigned preferred=(std::max)(minimum,floor);
    // SetOption(5) clamps to option 4. Restore in that order on both exits.
    option(heap,4,preferred);
    option(heap,5,(std::min)(preferred,256u<<10));
    auto block=nativeAdd(heap,chunk,0);
    if(!block && preferred>minimum){
        option(heap,4,minimum);
        option(heap,5,minimum);
        block=nativeAdd(heap,chunk,0);
    }
    option(heap,4,defaultCore);
    option(heap,5,defaultStep);
    return block;
}
static Byte* __fastcall grow(Byte* heap,void*,unsigned chunk,unsigned commitAll){
    // ExtendCoreInternal has already tried the uncommitted tails. Only
    // change the minimum for a new *secondary* core under the native lock.
    if(commitAll || !chunk || chunk>=defaultCore-48 || heap!=heapGc::owner())
        return add(heap,chunk,commitAll);
    auto lock=reinterpret_cast<CRITICAL_SECTION*>(heap+0x8f0);
    if(word(heap+0x8e8)!=unsigned(lock) || unsigned(lock->OwningThread)!=GetCurrentThreadId() ||
       lock->RecursionCount!=1 || word(heap+0x908)!=1 || heap[0]!=1 || !heap[0x86d] ||
       word(heap+0x860)==unsigned(heap+0x848) || word(heap+0x8d4)!=4096 ||
       word(heap+0x8dc)!=defaultCore || word(heap+0x8e0)!=defaultStep)
        return add(heap,chunk,commitAll);
    // Route EA's MMapMalloc top-down (Option 11 = mbMMapTopDown) so transient
    // mapped records never interleave with bottom-up secondary cores.
    if(!heap[0x898])heapGc::api.option(heap,11,1);
    return reserve(heap,chunk,sdk_va::streaming.tight()?2u*granule:4u<<20,add,heapGc::api.option);
}
static Byte* record(Byte* self,unsigned size,const char* tag,unsigned flags,
                    Alloc alloc,bool eligible){
    // CoreAllocatorGeneral::Alloc_2 forwards flags to Malloc. Bit 3 goes
    // straight to MMapMalloc (no fatal callback on failure). FreeInternal
    // recognizes this chunk and MEM_RELEASEs it when MemoryStream closes.
    if(eligible && !flags && size>=granule && size<0x40000000u){
        if(auto mapped=alloc(self,size,tag,8))return mapped;
    }
    return alloc(self,size,tag,flags);
}
static Byte* __fastcall compressed(Byte* self,unsigned size,const char* tag,unsigned flags){
    const auto alloc=(*reinterpret_cast<Alloc**>(self))[2];
    // PFRecordRead::LoadOnDemand, compressed branch only. The first RW4
    // header read may request a whole record before decompression starts.
    bool eligible=false;
    if(size>=granule && alloc==coreAlloc && tag==reinterpret_cast<char*>(heapGc::module+0x92f7a4)){
        auto heap=heapGc::owner();
        eligible=heap && word(self+4)==unsigned(heap) && word(heap+0x8d8)==4096;
    }
    return record(self,size,tag,flags,alloc,eligible);
}
static void prepare(Byte* base){
    if(!base || base!=heapGc::module || !matches(base) || sdk_va::envFlag("OPENSCP_DISABLE_HEAP_GROWTH"))return;
    add=reinterpret_cast<Add>(base+0x4e5840);
    coreAlloc=reinterpret_cast<Alloc>(base+0x52cce0);
    auto redirect=[](Byte* site,unsigned length,Byte* replacement){
        Bytes code;
        branch(code,site,replacement,0xe8);
        code.resize(length,0x90);
        patches.push_back({site,Bytes(site,site+length),code});
    };
    redirect(base+0x4e6144,5,reinterpret_cast<Byte*>(grow));
    // Replace mov eax,[eax+8]; push edx; call eax. ECX=self and EDX=size
    // are already live, and fastcall pops the two remaining arguments.
    redirect(base+0x52b274,6,reinterpret_cast<Byte*>(compressed));
}
}
