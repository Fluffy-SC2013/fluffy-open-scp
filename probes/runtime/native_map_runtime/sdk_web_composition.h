#pragma once
// EA cEAWebKitWebView::Render calls EndUpdate, HardwareRenderer::Draw,
// BeginUpdate. Draw itself closes and restores the SAME source viewer.
// Keep Draw as the sole owner of that pair for a nonempty hardware list.
// Neither input dispatch nor the lifetime of a surface crosses this call.
namespace webComposition {
using Render=void(__thiscall*)(Byte*,Byte*,Byte*,unsigned);
using Draw=void(__thiscall*)(Byte*,Byte*,Byte*,Byte*);
using End=void(__thiscall*)(Byte*);
using Begin=bool(__thiscall*)(Byte*);
static Render original;
static Draw draw;
static End end;
static Begin begin;
static bool matches(const Byte* base){
    auto digest=[&](unsigned start,unsigned length){
        unsigned h=2166136261u;
        for(unsigned i=0;i<length;++i)h=(h^base[start+i])*16777619u;
        return h;
    };
    return word(base+0x964d1c)==0xa356d0 &&
        digest(0x6356d0,0x64)==0x085adf97 && digest(0x6442a0,0x29a)==0x9a77d5e6 &&
        digest(0x37cf0,0x1d)==0x4a1825c9 && digest(0x3a370,0x1b9)==0xe48d9ee0 &&
        digest(0x39080,0xf)==0x95cce529;
}
static void __fastcall render(Byte* web,void*,Byte* viewer,Byte* stats,unsigned flags){
    perf::Timer timer(perf::counters.tWebComp);
    auto native=[&](){original(web,viewer,stats,flags);};
    if(!inSdkCity() || (sceneDevice::current()&1) || !viewer || !web[0x3c])return native();
    auto renderer=reinterpret_cast<Byte*>(word(web+0x154));
    if(!renderer)return native();
    auto camera=reinterpret_cast<Byte*>(word(viewer+0x2a4));
    if(!camera || (!word(camera+0x40) && !word(camera+0x50)))return native();
    const unsigned commands=word(renderer+8),last=word(renderer+12);
    const unsigned vertices=word(renderer+24),tail=word(renderer+28);
    if(last<commands || (last-commands)%28 || tail<vertices || (tail-vertices)%44 ||
       (!commands && last) || (!vertices && tail))return native();
    if(last==commands){
        // An orphan point buffer still needs the native reset. For a
        // genuinely idle view retain the caller's shader data refresh.
        if(vertices!=tail)return native();
        end(viewer);
        if(!begin(viewer))begin(viewer);
        return;
    }
    // Clear-only lists still have visible effects without any vertices.
    // Preserve the ordering of target switches, masks and transparent draws.
    auto material=reinterpret_cast<Byte*>(word(web+(web[0x68]?0x50:0x4c)));
    draw(renderer,viewer,stats,material);
}
}
