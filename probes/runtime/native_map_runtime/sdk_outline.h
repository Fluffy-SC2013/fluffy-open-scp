#pragma once
// EA DrawLayer 0C575AD7. Only inspect the four lot and path range
// passes. Unit selection and all nonempty draws keep their native order.
namespace outline {
using Lot=void(__thiscall*)(Byte*,unsigned,unsigned,Byte**,void*);
using Road=void(__thiscall*)(Byte*,unsigned,unsigned,Byte**,void*,unsigned);
static Lot hover,selected;
static Road paths;
static bool ready(unsigned layer,Byte** viewers){
    if(!inSdkCity() || layer!=0xc575ad7 || (sceneDevice::current()&1) ||
       !viewers || !*viewers)return false;
    // 43A370 refreshes viewport state when the target changes size.
    // Never omit this work on first use, resize or target replacement.
    auto v=*viewers;
    auto camera=reinterpret_cast<Byte*>(word(v+0x2a4));
    if(!camera)return false;
    auto raster=reinterpret_cast<Byte*>(word(camera+0x40));
    if(!raster)raster=reinterpret_cast<Byte*>(word(camera+0x50));
    if(!raster || unsigned(raster)!=word(v+0x2a8))return false;
    unsigned size=word(raster+12),w=size&65535,h=size>>16;
    return w && h && w==word(v+0x2ac) && h==word(v+0x2b0);
}
static bool empty(Byte* obj,unsigned offset,unsigned stride,unsigned countOffset){
    const auto rows=city12::road_edit::range(obj,offset);
    if(!rows.validFor(stride))return false;
    // Scan all backing buckets, including inactive ones. A stray nonzero
    // count can only retain a pass, never suppress a visible range.
    for(auto p=rows.start;p<rows.end;p+=stride)
        if(word(reinterpret_cast<const Byte*>(p+countOffset)))return false;
    return true;
}
template<bool selection>
static void __fastcall lot(Byte* obj,void*,unsigned flags,unsigned layer,Byte** views,void* stats){
    if(flags==(selection?3u:1u) && ready(layer,views) &&
       empty(obj,selection?0x114:0x104,56,20))return;
    (selection?selected:hover)(obj,flags,layer,views,stats);
}
static void __fastcall road(Byte* obj,void*,unsigned flags,unsigned layer,Byte** views,void* stats,unsigned highlight){
    if(((highlight==1 && flags==4) || (highlight==2 && flags==5)) && ready(layer,views) &&
       empty(obj,0x250,0x258,highlight==1?0x84:0xbc))return;
    paths(obj,flags,layer,views,stats,highlight);
}
static bool matches(const Byte* base){
    auto dig=[&](unsigned rva,unsigned n,unsigned expected){
        unsigned v=2166136261u;
        for(unsigned i=0;i<n;i++)v=(v^base[rva+i])*16777619u;
        return v==expected;
    };
    return dig(0x27f57e,0xb9,0x616145c8) && dig(0x2d4170,0x84,0xeb954625) &&
           dig(0x2d4200,0x84,0x835590ce) && dig(0x3fa9e0,0xae,0x9f046683) &&
           dig(0x3fa8ce,0x1d,0xb40687fe) && dig(0x3a370,0x1b9,0xe48d9ee0);
}
static void prepare(){
    if(!matches(image))return;
    hover=reinterpret_cast<Lot>(image+0x2d4170);
    selected=reinterpret_cast<Lot>(image+0x2d4200);
    paths=reinterpret_cast<Road>(image+0x3fa9e0);
    auto add=[](unsigned rva,Byte* dest){
        auto site=image+rva;
        Bytes code;
        branch(code,site,dest,0xe8);
        patches.push_back({site,Bytes(site,site+5),code});
    };
    add(0x27f592,reinterpret_cast<Byte*>(lot<false>));
    add(0x27f5e5,reinterpret_cast<Byte*>(lot<true>));
    add(0x27f608,reinterpret_cast<Byte*>(road));
    add(0x27f62b,reinterpret_cast<Byte*>(road));
}
}
