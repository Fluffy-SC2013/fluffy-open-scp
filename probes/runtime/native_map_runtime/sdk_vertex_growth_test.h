#pragma once
namespace vertexTest {
static unsigned received;
static long __cdecl fake(unsigned n,void** dst,void*){
    received=n;
    assert(dst && !*dst);
    return E_OUTOFMEMORY;
}
static void verify(Byte* base,bool enabled){
    using vertexPool::Entry;
    assert(vertexGrowth::matches(base));
    for(unsigned rva:{0x73ca0u,0x73dd0u,0x73f51u,0x74150u}){
        base[rva]^=1;assert(!vertexGrowth::matches(base));base[rva]^=1;
    }
    assert(target(base+0x73f51)==base+0x73ca0);
    unsigned found=0;
    for(const auto& p:patches)if(p.site==base+0x73f51){
        assert(p.after.size()==5 && p.after[0]==0xe8);
        assert(unsigned(p.site)+5+word(p.after.data()+1)==unsigned(vertexGrowth::grow));
        ++found;
    }
    assert(found==unsigned(enabled));
    if(!enabled)return;
    Entry last{base,4096,0,nullptr,nullptr};
    Entry mid{base,2048,1,nullptr,&last};
    Entry first{base,8192,0,nullptr,&mid};
    auto saved=vertexGrowth::allocate;
    assert(unsigned(saved)==unsigned(base+0x73ca0));
    vertexGrowth::allocate=fake;
    unsigned original=word(base+0xa6847c);
    sim16::put(base+0xa6847c,&first);
    auto check=[](unsigned bytes,unsigned expected,void* bufferOwner=nullptr){
        void* dst=nullptr;
        received=0;
        assert(vertexGrowth::grow(bytes,&dst,bufferOwner)==E_OUTOFMEMORY);
        assert(!dst && received==expected);
    };
    check(1024,1024);
    auto prior=InterlockedExchangePointer(&sdkTerrain,base);
    check(1024,4096);check(9000,9000);check(4096,4096);check(1024,1024,base);
    mid.busy=0;check(1024,2048);
    mid.owner=base;check(1024,1024);
    mid.owner=nullptr;mid.buffer=nullptr;check(1024,1024);
    mid.buffer=base;
    sceneDevice::lost();check(1024,1024);
    sceneDevice::restored();check(1024,2048);
    InterlockedExchangePointer(&sdkTerrain,prior);
    vertexGrowth::allocate=saved;
    sim16::put(base+0xa6847c,original);
    puts("PASS EA dynamic VB growth, owner, device loss, busy, size, failure and mismatch");
}
}
