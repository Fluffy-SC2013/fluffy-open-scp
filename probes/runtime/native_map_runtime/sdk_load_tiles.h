#pragma once
// EA cTerrainRegion::Update requests the root and four quadrants at
// 0x7fd678 before visiting selected nodes. Leave those and all MRU and
// publication passes alone. A postponed refinement must already have a
// finalized ancestor from SetLoadedPage / ReplaceLoadedPageRecursively.
namespace terrainBand::tiles {
using Request=void(__thiscall*)(Byte*,unsigned,unsigned,unsigned,unsigned);
static Request pending;
struct Window {
    LONG load;
    unsigned frame,issued;
};
static thread_local Window window;
static Byte* refinement(Byte* svt,unsigned lod,unsigned x,unsigned y){
    const auto levels=word(svt+0x300);
    if(levels<3 || levels>16 || lod>=levels-2)return nullptr;
    const auto start=word(svt+0x2f0),end=word(svt+0x2f4);
    if(!start || end<start || end-start!=24*levels)return nullptr;
    const auto layer=reinterpret_cast<const Byte*>(start+24*lod);
    unsigned side=word(layer+4);
    if(!side || side>4096 || x>=side || y>=side)return nullptr;
    const auto entries=word(layer+8),last=word(layer+12);
    if(!entries || last<entries || last-entries!=16*side*side)return nullptr;
    auto entry=reinterpret_cast<Byte*>(entries+16*(y*side+x));
    if(word(entry+12))return nullptr;
    auto page=reinterpret_cast<const Byte*>(word(entry+8));
    if(!page || word(page+0x44)!=9)return nullptr;
    const unsigned parent=word(page);
    if(parent<=lod || parent>=levels || word(page+4)!=(x>>(parent-lod)) ||
       word(page+8)!=(y>>(parent-lod)))return nullptr;
    return entry;
}
static void __fastcall request(Byte* svt,void*,unsigned lod,unsigned x,unsigned y,unsigned frame){
    auto pass=[&](){pending(svt,lod,x,y,frame);};
    LONG id=ReadAcquire(&load42::refinementGeneration);
#ifdef OPENSCP_SKYLINE_MEMORY
    // Reuse the load-time cap after UI return only while address space is
    // tight. Negative id separates this window from positive load serials.
    if(!id && load42::canResolve() && authoredMapActive() && sdk_va::streaming.tight())id=-1;
#endif
    if(!id || !inSdkCity() || !authoredMapActive())return pass();
    if(window.load!=id || window.frame!=frame)window={id,frame,0};
    auto entry=refinement(svt,lod,x,y);
    if(!entry)return pass();
    // The game's selection pass asks again next frame if still visible.
    // No borrowed page or camera coordinate survives the current call.
    if(window.issued>=2)return;
    pass();
    if(word(entry+12))++window.issued;
}
static bool matches(const Byte* base){
    auto body=[&](unsigned start,unsigned size,unsigned expected){
        unsigned hash=2166136261u;
        for(unsigned i=0;i<size;++i)hash=(hash^base[start+i])*16777619u;
        return hash==expected;
    };
    return body(0x7fd601,0x3c2,0x4aabbc22u) && body(0x80b1f0,0xf9,0x142e2322u) &&
        body(0x809910,0x71,0x8276ddedu) && body(0x809860,0xb0,0xf8014fd3u) &&
        body(0x8090d0,0xf4,0x33ef6b4eu);
}
static void prepare(){
    if(!matches(image))return;
    pending=reinterpret_cast<Request>(image+0x80b1f0);
    for(unsigned rva:{0x7fd7ceu,0x7fd81du,0x7fd992u}){
        auto site=image+rva;
        Bytes code;branch(code,site,reinterpret_cast<Byte*>(request),0xe8);
        patches.push_back({site,Bytes(site,site+5),code});
    }
}
}
