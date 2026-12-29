#pragma once
// P05: 4BD1CB forcibly publishes particle constant 0x226. 425160
// records a restore entry only for a different pointer. With the same
// pointer it just ORs two dirty masks. The caller has already stored
// the new vector. Never suppress those stores or a subsequent draw.
namespace particleState {
using Set=void(__cdecl*)(unsigned,unsigned,unsigned);
static Set native;
static bool redundant(unsigned id,unsigned ptr,unsigned force,unsigned current,
                      unsigned mask,unsigned aggregate){
    return id==0x226 && ptr==0xe77484 && force==1 && ptr==current &&
           (mask&(1u<<(0x226%32))) && (aggregate&8);
}
static void __cdecl publish(unsigned id,unsigned ptr,unsigned force){
    if(inSdkCity() && redundant(id,ptr,force,word(image+0xa71de0),
                               word(image+0xa7148c),word(image+0xa73ddc)))return;
    native(id,ptr,force);
}
static bool matches(const Byte* base){
    auto dig=[&](unsigned rva,unsigned n,unsigned expected){
        unsigned h=2166136261u;
        for(unsigned i=0;i<n;i++)h=(h^base[rva+i])*16777619u;
        return h==expected;
    };
    return dig(0x25160,0x6f,0x164a6803) && dig(0xbd19b,0x3a,0x16398d3e);
}
static void prepare(){
    if(!matches(image))return;
    native=reinterpret_cast<Set>(image+0x25160);
    auto site=image+0xbd1cb;
    Bytes code;
    branch(code,site,reinterpret_cast<Byte*>(publish),0xe8);
    patches.push_back({site,Bytes(site,site+5),code});
}
}
