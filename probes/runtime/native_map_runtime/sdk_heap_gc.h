#pragma once
// Only the matched EA 11702 shared GeneralAllocator. No CRT/D3D heap,
// external AddCore memory, virtual multi-pool or direct free of game data.
namespace heapGc {
struct Core {
    Byte* first;
    unsigned committed,reserved;
    Byte mapped,canFree,onShutdown,canTrim;
    void* callback;
    void* context;
    Core *prev,*next;
};
static_assert(sizeof(Core)==32 && offsetof(Core,prev)==0x18);
struct Api {
    void (__thiscall *consolidate)(Byte*);
    void (__thiscall *option)(Byte*,unsigned,unsigned);
    unsigned (__thiscall *trim)(Byte*,unsigned);
    void (__thiscall *unlinkChunk)(Byte*,Byte*);
    void (__thiscall *unlinkCore)(Byte*,Core*);
    bool (__thiscall *freeCore)(Byte*,Core*,bool);
};
static Api api;
static Byte* module;
static bool matches(const Byte* base){
    auto body=[&](unsigned start,unsigned size,unsigned expected){
        unsigned hash=2166136261u;
        for(unsigned i=0;i<size;++i)hash=(hash^base[start+i])*16777619u;
        return hash==expected;
    };
    // Factory, shared pointer publication, mutex, unlink/free, SetOption
    // including its jump table, allocation, fenceposts and shutdown order.
    return word(base+0x1a63d)==0x417cf0 && !memcmp(base+0x8f7f58,"Shared",7) &&
           body(0x1960,0x5d,0x01b0834cu) && body(0x2210,0x46,0x4b0fcc29u) &&
           body(0x4e4c80,0x1b,0xd42a11a0u) && body(0x4e5360,0x19,0xc277a9a8u) &&
           body(0x4e5440,0x46,0x06d80a11u) && body(0x4e54c0,0x228,0xea9493c8u) &&
           body(0x4e56f0,0x90,0x7b81724au) && body(0x4e5840,0x1c8,0x78c2abfau) &&
           body(0x4e5a10,0x153,0xdad8ea2eu) && body(0x4e5cd0,0x180,0x8198ae94u) &&
           body(0x4e5fd0,0x240,0x82a459afu) && body(0x4e6210,0x1f0,0x5d45207au) &&
           body(0x4e6400,0x37,0x3da39df2u) && body(0x4e6440,0x160,0x199e464du) &&
           body(0x4e65a0,0x200,0x6962759bu) && body(0x4e687a,0x3c,0x77e084a2u) &&
           body(0x4e6930,0x690,0x3162f88eu);
}
static void prepare(Byte* base){
    module=nullptr;
    if(!base || sdk_va::envFlag("OPENSCP_DISABLE_HEAP_GC") || !matches(base))return;
    api={reinterpret_cast<decltype(api.consolidate)>(base+0x4e6440),
         reinterpret_cast<decltype(api.option)>(base+0x4e54c0),
         reinterpret_cast<decltype(api.trim)>(base+0x4e5a10),
         reinterpret_cast<decltype(api.unlinkChunk)>(base+0x4e56f0),
         reinterpret_cast<decltype(api.unlinkCore)>(base+0x4e5360),
         reinterpret_cast<decltype(api.freeCore)>(base+0x4e5440)};
    module=base;
}
static bool privateCore(const Core* c){
    MEMORY_BASIC_INFORMATION m={};
    if(!VirtualQuery(c,&m,sizeof(m)) || m.AllocationBase!=c || m.BaseAddress!=c ||
       m.Type!=MEM_PRIVATE || m.State!=MEM_COMMIT || m.RegionSize!=c->committed ||
       (m.Protect!=PAGE_READWRITE && m.Protect!=PAGE_EXECUTE_READWRITE))return false;
    if(c->committed==c->reserved)return true;
    auto tail=reinterpret_cast<const Byte*>(c)+c->committed;
    return VirtualQuery(tail,&m,sizeof(m)) && m.AllocationBase==c && m.State==MEM_RESERVE &&
           m.RegionSize==c->reserved-c->committed;
}
static bool emptyCore(Byte* heap,Core* c){
    // AddCoreInternal: only ordinary, secondary system reservations.
    auto start=reinterpret_cast<Byte*>(c);
    if(c->mapped || c->canFree!=1 || c->canTrim!=1 || c->onShutdown!=1 ||
       c->callback || c->context || c->reserved>(16u<<20) || (c->reserved&65535) ||
       c->committed<65536 || c->committed>c->reserved || (c->committed&65535) ||
       c->first!=start+sizeof(Core))return false;
    // The current top and initial top are not bin owners.
    // Ignore mLastRemainder (+0x844) only when explicitly checking whether
    // clearing it allows releasing an otherwise completely empty core.
    for(unsigned offset:{0x840u,0x8d0u})
        if(word(heap+offset)-unsigned(start)<c->reserved)return false;
    const unsigned lastRem=word(heap+0x844);
    if(lastRem-unsigned(start)<c->reserved && lastRem!=unsigned(c->first))return false;
    auto p=c->first;
    const unsigned bytes=c->committed-sizeof(Core)-16;
    // One coalesced chunk up to AddDoubleFencepost. The first fence's
    // PREV_INUSE bit must be zero. A same-sized live allocation fails here.
    // Native UnlinkChunk (0x4e56f0) also unlinks 0x40000000 large-bin skip-list
    // nodes once their skip links (or same-size predecessor) are verified.
    const unsigned hdr=word(p+4);
    const bool tree=(hdr&0x40000000u)!=0;
    if((hdr&~0x40000000u)!=(bytes|1u) || !privateCore(c))return false;
    auto fence=p+bytes;
    if(word(fence)!=bytes || word(fence+4)!=8 || word(fence+8)!=8 || word(fence+12)!=9)return false;
    auto prev=reinterpret_cast<Byte*>(word(p+8)),next=reinterpret_cast<Byte*>(word(p+12));
    if(!prev || !next || prev==p || next==p ||
       word(prev+12)!=unsigned(p) || word(next+8)!=unsigned(p))return false;
    if(tree){
        const bool samePrev=bytes>=65488u && (word(prev+4)&0x3ffffff8u)==bytes;
        if(!samePrev){
            auto sp=reinterpret_cast<Byte*>(word(p+16)),sn=reinterpret_cast<Byte*>(word(p+20));
            if(!sp || !sn || sp==p || sn==p ||
               word(sp+20)!=unsigned(p) || word(sn+16)!=unsigned(p))return false;
        }
    }
    return true;
}
static bool collect(Byte* heap,const Api& ops){
    auto mutex=reinterpret_cast<CRITICAL_SECTION*>(heap+0x8f0);
    if(word(heap+0x8e8)!=unsigned(mutex) || !TryEnterCriticalSection(mutex))return false;
    struct Unlock {CRITICAL_SECTION* p;~Unlock(){LeaveCriticalSection(p);}} unlock{mutex};
    // Skip recursion (in particular a malloc failure callback), shutdown,
    // non-default policies and any build without the shared allocator lock.
    if(mutex->RecursionCount!=1 || word(heap+0x908) || heap[0]!=1 ||
       (word(heap+4)&~1u)!=0x48 || heap[0x86c]!=1 || word(heap+0x868) ||
       word(heap+0x8d4)!=4096 || word(heap+0x8dc)!=(16u<<20) ||
       word(heap+0x8e0)!=(4u<<20))return false;
    auto head=reinterpret_cast<Core*>(heap+0x848);
    if(!head->next || !head->prev || head->next==head || head->next->canFree ||
       head->next->prev!=head || head->prev->next!=head)return false;
    if(!heap[0x898])ops.option(heap,11,1);
    if(word(heap+4)&1u)ops.consolidate(heap);
    // TrimCore only decommits a tail in half-increment steps. Temporarily
    // use a 64 KiB step while exclusively locked. Restore before unlocking.
    ops.option(heap,5,128u<<10);
    ops.trim(heap,0);
    ops.option(heap,5,4u<<20);
    // No SDK writes to bin/skip-list pointers. The native unlink routines
    // maintain them. FreeCore(false) releases the entire reservation.
    for(auto c=head->prev;c!=head && c!=head->next;){
        Core* prior=c->prev;
        if(!prior || prior==c || prior->next!=c || !c->next || c->next->prev!=c)break;
        if(emptyCore(heap,c)){
            if(word(heap+0x844)==unsigned(c->first))
                *reinterpret_cast<unsigned*>(heap+0x844)=0;
            ops.unlinkChunk(heap,c->first);
            ops.unlinkCore(heap,c);
            ops.freeCore(heap,c,false);
        }
        c=prior;
    }
    return true;
}
static Byte* owner(){
    if(!module)return nullptr;
    auto shared=reinterpret_cast<Byte*>(word(module+0xa4f960));
    if(!shared || word(module+0xbf9f94)!=unsigned(shared+0x18) ||
       word(shared+16)!=11702 || shared[20])return nullptr;
    // Another EA library can publish an OS-global allocator first.
    // Require this factory's name pointer and the post-PreInit handler
    // (0x1a641 replaces the constructor's assertion callback).
    if(word(shared+0x930)!=unsigned(module+0x8f7f58) ||
       word(shared+0x18+0x8b8)!=unsigned(module+0x17cf0) || word(shared+0x18+0x8bc))return nullptr;
    return shared+0x18;
}
static bool run(){
    auto heap=owner();
    return heap && collect(heap,api);
}
static void phaseSix(){
    static thread_local LONG done;
    static thread_local ULONGLONG nextTight;
    const LONG id=ReadAcquire(&load42::generation);
    if(!id)return;
    if(id!=done){
        if(run()){done=id;nextTight=GetTickCount64()+1000ull;}
        return;
    }
    if(sdk_va::streaming.tight()){
        const auto now=GetTickCount64();
        if(now>=nextTight){
            nextTight=now+1000ull;
            run();
        }
    }
}
}
