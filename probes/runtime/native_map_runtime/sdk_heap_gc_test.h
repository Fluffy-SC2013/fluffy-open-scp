#pragma once
// Independent x86 process only. Reproduce the two linked lists, actual
// Windows reservations and EA's double fence. Never execute the input PE.
namespace heapGcTest {
using heapGc::Core;
static unsigned calls,releases,sequence;
static Core* partialTail;
static void __fastcall clearBins(Byte* h,void*){
    assert(word(h+4)==0x49);
    sim16::put(h+4,0x48u);
    ++calls;
}
static void __fastcall setOption(Byte* h,void*,unsigned index,unsigned value){
    if(index==11){h[0x898]=value!=0;return;}
    assert((index==4 || index==5) && value>=65536 && !(value&65535));
    sim16::put(h+(index==4?0x8dc:0x8e0),value);
}
static unsigned __fastcall trimTail(Byte* h,void*,unsigned pad){
    assert(!pad && word(h+0x8e0)==128u<<10);
    auto mutex=reinterpret_cast<CRITICAL_SECTION*>(h+0x8f0);
    assert(mutex->RecursionCount==1);
    ++calls;
    if(!partialTail)return 0;
    // A live prefix pins this core. Only the trailing 64 KiB can
    // be decommitted, and the reservation must survive it.
    auto c=partialTail;
    partialTail=nullptr;
    auto tail=reinterpret_cast<Byte*>(c)+c->committed-65536;
    assert(VirtualFree(tail,65536,MEM_DECOMMIT));
    c->committed-=65536;
    return 65536;
}
static void __fastcall unlinkChunk(Byte* h,void*,Byte* p){
    assert(sequence==0 && word(h+0x8e0)==4u<<20);
    auto prev=reinterpret_cast<Byte*>(word(p+8)),next=reinterpret_cast<Byte*>(word(p+12));
    sim16::put(prev+12,next);sim16::put(next+8,prev);
    sequence=1;
}
static void __fastcall unlinkCore(Byte*,void*,Core* c){
    assert(sequence==1);
    c->prev->next=c->next;c->next->prev=c->prev;
    sequence=2;
}
static bool __fastcall freeCore(Byte*,void*,Core* c,bool shutdown){
    assert(sequence==2 && !shutdown && c->canFree);
    assert(VirtualFree(c,0,MEM_RELEASE));
    ++releases;
    sequence=0;
    return true;
}
static Core* makeCore(Core* head,Byte* bin,unsigned size,unsigned reserve=16u<<20){
    auto c=static_cast<Core*>(VirtualAlloc(nullptr,reserve,MEM_RESERVE,PAGE_READWRITE));
    assert(c && VirtualAlloc(c,size,MEM_COMMIT,PAGE_READWRITE)==c);
    auto first=reinterpret_cast<Byte*>(c+1);
    *c={first,size,reserve,0,1,1,1,nullptr,nullptr,head->prev,head};
    c->prev->next=c;head->prev=c;
    unsigned bytes=size-sizeof(Core)-16;
    sim16::put(first+4,bytes|1);
    auto next=reinterpret_cast<Byte*>(word(bin+12));
    sim16::put(first+8,bin);sim16::put(first+12,next);
    sim16::put(bin+12,first);sim16::put(next+8,first);
    sim16::put(first+bytes,bytes);
    sim16::put(first+bytes+4,8u);sim16::put(first+bytes+8,8u);sim16::put(first+bytes+12,9u);
    return c;
}
static unsigned attempts,limit,seenFlags;
static Byte* __fastcall growMock(Byte* h,void*,unsigned bytes,unsigned commit){
    ++attempts;
    const auto length=word(h+0x8dc);
    assert(!commit && length>=bytes+48 && word(h+0x8e0)<=length);
    if(length>limit)return nullptr;
    return reinterpret_cast<Byte*>(makeCore(reinterpret_cast<Core*>(h+0x848),h+0x38,length,length));
}
static Byte* __fastcall allocMock(Byte* self,void*,unsigned length,const char*,unsigned flags){
    seenFlags=16*seenFlags+flags;
    if(!flags)return self;
    assert(flags==8);
    return limit ? static_cast<Byte*>(VirtualAlloc(nullptr,length,MEM_RESERVE|MEM_COMMIT,PAGE_READWRITE)):nullptr;
}
static void checkPressure(Byte* h,Byte* base){
    auto save=sdk_va::streaming;
    auto lock=reinterpret_cast<CRITICAL_SECTION*>(h+0x8f0);
    loadtest::mock(heapGrowth::add,growMock);
    loadtest::mock(heapGrowth::coreAlloc,allocMock);
    sim16::put(h+0x8d8,4096u);
    h[0x86d]=1;
    // Captured 71-EA request. Only a 128 KiB reservation fits.
    limit=131072;
    assert(!heapGrowth::grow(h,nullptr,97104,0) && attempts==1);
    EnterCriticalSection(lock);
    sim16::put(h+0x908,1u);
    sdk_va::streaming={false,UINT64_MAX};
    auto first=heapGrowth::grow(h,nullptr,97104,0);
    assert(first && attempts==3);
    sdk_va::streaming={true,UINT64_MAX};
    auto second=heapGrowth::grow(h,nullptr,97104,0);
    assert(second && attempts==4);
    assert(!heapGrowth::grow(h,nullptr,131072,0) && attempts==5);
    assert(word(h+0x8dc)==16u<<20 && word(h+0x8e0)==4u<<20);
    sim16::put(h+0x908,0u);
    LeaveCriticalSection(lock);
    assert(heapGc::run() && releases==5);
    MEMORY_BASIC_INFORMATION info={};
    for(auto c:{first,second})assert(VirtualQuery(c,&info,sizeof(info)) && info.State==MEM_FREE);
    heapGrowth::Alloc table[3]={nullptr,nullptr,heapGrowth::coreAlloc};
    Byte self[8]={};
    sim16::put(self,table);sim16::put(self+4,h);
    auto tag=reinterpret_cast<const char*>(base+0x92f7a4);
    sdk_va::streaming={false,UINT64_MAX};
    auto p=heapGrowth::compressed(self,97096,tag,0);
    assert(p && seenFlags==8 && VirtualQuery(p,&info,sizeof(info)) && info.RegionSize==98304);
    assert(h[0x898]==1);
    p[97095]=42;
    assert(VirtualFree(p,0,MEM_RELEASE));
    limit=seenFlags=0;
    assert(heapGrowth::compressed(self,97096,tag,0)==self && seenFlags==0x80);
    seenFlags=0;
    assert(heapGrowth::compressed(self,97096,tag+1,0)==self && !seenFlags);
    assert(heapGrowth::compressed(self,4096,tag,0)==self && !seenFlags);
    sdk_va::streaming=save;
    puts("PASS 71-EA 97096-byte request, 128 KiB fragmented fallback, option restore, mapped and ordinary record paths");
}
static void check(){
    heapGc::Api ops{};
    loadtest::mock(ops.consolidate,clearBins);
    loadtest::mock(ops.option,setOption);
    loadtest::mock(ops.trim,trimTail);
    loadtest::mock(ops.unlinkChunk,unlinkChunk);
    loadtest::mock(ops.unlinkCore,unlinkCore);
    loadtest::mock(ops.freeCore,freeCore);
    alignas(8) Byte shared[0x938]={};
    Byte* h=shared+0x18;
    auto m=reinterpret_cast<CRITICAL_SECTION*>(h+0x8f0);
    InitializeCriticalSection(m);
    sim16::put(h+0x8e8,m);
    sim16::put(h+0x8d4,4096u);sim16::put(h+0x8dc,16u<<20);sim16::put(h+0x8e0,4u<<20);
    h[0]=h[0x86c]=1;h[4]=0x49;
    auto head=reinterpret_cast<Core*>(h+0x848);
    head->next=head->prev=head;
    Byte* bin=h+0x38;
    sim16::put(bin+8,bin);sim16::put(bin+12,bin);
    sim16::put(h+0x8d0,bin);
    auto primary=makeCore(head,bin,65536);primary->canFree=0;
    auto full=makeCore(head,bin,16u<<20);
    auto live=makeCore(head,bin,65536);
    auto part=makeCore(head,bin,4u<<20);
    auto top=makeCore(head,bin,65536);
    sim16::put(h+0x840,top->first);
    auto fence=reinterpret_cast<Byte*>(live)+live->committed-16;
    sim16::put(fence+4,9u);
    assert(!heapGc::emptyCore(h,live));
    sim16::put(fence+4,8u);sim16::put(fence+12,0u);
    assert(!heapGc::emptyCore(h,live));
    sim16::put(fence+12,9u);live->callback=m;
    assert(!heapGc::emptyCore(h,live));
    live->callback=nullptr;
    // Corrupt 0x40000000 large-bin skip pointers must be rejected.
    sim16::put(live->first+4,word(live->first+4)|0x40000000u);
    assert(!heapGc::emptyCore(h,live));
    // Valid 0x40000000 skip-list links must be accepted and released.
    alignas(8) Byte skipHead[32]={};
    sim16::put(skipHead+16,live->first);sim16::put(skipHead+20,live->first);
    sim16::put(live->first+16,skipHead);sim16::put(live->first+20,skipHead);
    assert(heapGc::emptyCore(h,live));
    sim16::put(live->first+4,word(live->first+4)&~0x40000000u);
    sim16::put(live->first+16,0u);sim16::put(live->first+20,0u);
    // Mid-core mLastRemainder pins the core; head-of-core mLastRemainder is reclaimable.
    sim16::put(h+0x844,live->first+32);
    assert(!heapGc::emptyCore(h,live));
    sim16::put(h+0x844,live->first);
    assert(heapGc::emptyCore(h,live));
    sim16::put(h+0x844,0u);
    sim16::put(fence+4,9u);
    assert(heapGc::emptyCore(h,part) && heapGc::emptyCore(h,full));
    assert(!heapGc::emptyCore(h,primary) && !heapGc::emptyCore(h,top));
    EnterCriticalSection(m);
    assert(!heapGc::collect(h,ops) && !calls);
    LeaveCriticalSection(m);
    h[0]=0;assert(!heapGc::collect(h,ops));h[0]=1;
    assert(heapGc::collect(h,ops) && releases==2 && calls==2 && !sequence);
    MEMORY_BASIC_INFORMATION info={};
    for(auto c:{full,part})assert(VirtualQuery(c,&info,sizeof(info)) && info.State==MEM_FREE);
    assert(primary->next==live && live->prev==primary && live->next==top && top->prev==live);
    assert(word(primary->first+8)==unsigned(live->first) && word(live->first+8)==unsigned(top->first));
    assert(heapGc::collect(h,ops) && releases==2 && calls==3 && !m->RecursionCount);
    // Reclaim an empty core marked with valid 0x40000000 skip-list links AND pinned by mLastRemainder.
    sim16::put(fence+4,8u);
    sim16::put(live->first+4,word(live->first+4)|0x40000000u);
    sim16::put(live->first+16,skipHead);sim16::put(live->first+20,skipHead);
    sim16::put(h+0x844,live->first);
    assert(heapGc::collect(h,ops) && releases==3 && primary->next==top && !word(h+0x844) && h[0x898]==1);
    auto pinned=makeCore(head,bin,131072);
    sim16::put(pinned->first+4,0x101u);
    pinned->first[48]=0xe1;
    partialTail=pinned;
    auto base=static_cast<Byte*>(VirtualAlloc(nullptr,0xc6e000,MEM_RESERVE|MEM_COMMIT,PAGE_READWRITE));
    assert(base);
    sim16::put(base+0xa4f960,shared);
    sim16::put(base+0xbf9f94,h);
    sim16::put(shared+16,11702u);
    const auto savedModule=heapGc::module;
    const auto savedApi=heapGc::api;
    heapGc::module=base;heapGc::api=ops;
    assert(!heapGc::run());
    sim16::put(shared+0x930,base+0x8f7f58);
    sim16::put(h+0x8b8,base+0x4e4f40);sim16::put(h+0x8bc,h);
    assert(!heapGc::run());
    sim16::put(h+0x8b8,base+0x17cf0);sim16::put(h+0x8bc,0u);
    const auto before=calls;
    const auto saveId=InterlockedExchange(&load42::generation,123456);
    heapGc::phaseSix();heapGc::phaseSix();
    assert(calls==before+1 && !partialTail && releases==3 && pinned->first[48]==0xe1);
    assert(VirtualQuery(reinterpret_cast<Byte*>(pinned)+65536,&info,sizeof(info)) &&
           info.State==MEM_RESERVE && info.AllocationBase==pinned);
    sdkTrimLoadCaches();
    assert(calls==before+2 && releases==3);
    checkPressure(h,base);
    InterlockedExchange(&load42::generation,saveId);
    heapGc::module=savedModule;heapGc::api=savedApi;
    assert(VirtualFree(base,0,MEM_RELEASE) && VirtualFree(pinned,0,MEM_RELEASE));
    assert(VirtualFree(primary,0,MEM_RELEASE) && VirtualFree(top,0,MEM_RELEASE));
    DeleteCriticalSection(m);
    puts("PASS x86 heap GC: 2 empty cores 32 MiB VA / 20 MiB commit, pinned and top retained, second pass and final unpin");
}
static void verify(Byte* data){
    assert(heapGrowth::matches(data) && target(data+0x4e6144)==data+0x4e5840);
    for(unsigned at:{0x4e6144u,0x52b274u,0x52cd1du,0x4e4d7au,0x4e7684u,0x4e5bb0u,0x92f7a4u}){
        data[at]^=1;assert(!heapGrowth::matches(data));data[at]^=1;
    }
    assert(heapGc::matches(data));
    assert(target(data+0x1995)==data+0x4e65a0 && target(data+0x4e68a1)==data+0x4e5360 &&
           target(data+0x4e68af)==data+0x4e5440 && word(data+0x4e56b8)==0x8e5586);
    assert(target(data+0x1a641)==data+0x4e4f70);
    for(unsigned at:{0x1a63du,0x8f7f58u,0x198au,0x2246u,0x4e4c8eu,0x4e5360u,0x4e5473u,0x4e56b8u,0x4e576au,
                     0x4e597au,0x4e5ac1u,0x4e5cd0u,0x4e60bcu,0x4e62c4u,0x4e6404u,0x4e6466u,
                     0x4e66dau,0x4e68afu,0x4e6cd4u}){
        data[at]^=1;assert(!heapGc::matches(data));data[at]^=1;
    }
}
}
