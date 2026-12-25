#pragma once
// EA cGraphicsGame::UpdateTransports publishes two in-place callbacks.
// Keep the handler's own decisions, brake state, transforms and lights.
// Only replace its two final model submissions. No retained slot pointers.
namespace transportPose {
using Plain=void(__thiscall*)(Byte*,unsigned,const Byte*);
using Colored=void(__thiscall*)(Byte*,unsigned,const Byte*,const Byte*);
static Plain plainStock;
static Colored coloredStock;
static bool matches(const Byte* base){
    auto digest=[&](unsigned start,unsigned length){
        unsigned hash=2166136261u;
        for(unsigned i=0;i<length;++i)hash=(hash^base[start+i])*16777619u;
        return hash;
    };
    // Both callbacks, LOD setters, cTransform assignment and 3x3 comparison.
    return word(base+0x28b22c)==0x67fda0 && word(base+0x28b23b)==0x67fd30 &&
           base[0x28b22b]==0x68 && base[0x28b23a]==0x68 &&
           digest(0x27fd30,0x6a)==0xb78af9d6 && digest(0x27fda0,0xbe)==0xa360f5b5 &&
           digest(0x813b20,0x22)==0x06428fb8 && digest(0x813aa0,0x4f)==0xb2f37c2f &&
           digest(0xbb9d0,0xc4)==0xd65fb856 && digest(0x291b0,0xac)==0xfe6fa5e0;
}
static bool equal4(const Byte* a,const Byte* b){
    __m128 x,y;
    memcpy(&x,a,16);memcpy(&y,b,16);
    return _mm_movemask_ps(_mm_cmpeq_ps(x,y))==15;
}
// 4BB9D0 tests the low flags word and four floats, then tests rotation
// only for bit 1. The other word is the destination revision, not data.
// Ordered compare treats signed zero as equal and NaNs as changed.
static bool same(const Byte* a,const Byte* b){
    auto flags=word(a)&65535;
    if(flags!=(word(b)&65535) || !equal4(a+4,b+4))return false;
    if(!(flags&2))return true;
    return equal4(a+20,b+20) && equal4(a+36,b+36) && equal4(a+40,b+40);
}
static const Byte* row(Byte* set,unsigned table,unsigned stride,unsigned slot){
    return reinterpret_cast<const Byte*>(word(set+table))+stride*slot+4;
}
static void __fastcall plain(Byte* set,void*,unsigned slot,const Byte* value){
    if(!inSdkCity() || !same(row(set,0x198,60,slot),value))
        plainStock(set,slot,value);
}
static void __fastcall colored(Byte* set,void*,unsigned slot,const Byte* value,const Byte* color){
    // A parked vehicle can brake or be replaced in the same slot. Compare
    // the full RGBA payload bitwise even if the transform is unchanged.
    if(!inSdkCity() || !same(row(set,0x198,60,slot),value) ||
       memcmp(row(set,0x1b0,20,slot),color,16))
        coloredStock(set,slot,value,color);
}
static void prepare(){
    // Unknown builds retain both native calls together.
    if(!matches(image))return;
    plainStock=reinterpret_cast<Plain>(image+0x813b20);
    coloredStock=reinterpret_cast<Colored>(image+0x813aa0);
    auto submit=[](Byte* site,Byte* handler){
        Bytes code;
        branch(code,site,handler,0xe8);
        patches.push_back({site,Bytes(site,site+5),code});
    };
    submit(image+0x27fd57,reinterpret_cast<Byte*>(plain));
    submit(image+0x27fe18,reinterpret_cast<Byte*>(colored));
}
}
