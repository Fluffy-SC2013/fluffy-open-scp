#pragma once
// EA road vehicles, on the simulation owner. One common cubic feeds both
// the retail distance table and the pose interpolator.
namespace vehicles30::turns {
using Spline=void(__thiscall*)(Byte*,unsigned,unsigned,unsigned,unsigned,Byte*,Byte*,Byte*);
using Plan=bool(__thiscall*)(Byte*,Byte*,Byte*,Byte*,unsigned,unsigned,bool);
using Clear=int(__thiscall*)(Byte*,Byte*,int);
static Spline nativeSpline;
static Plan nativePlan;
static Clear nativeClear;
static bool roadVehicle(Byte* obj){
    return inSdkCity() && word(obj)==0xd26b84 && word(obj+0x30)==0x54abdf8c;
}
// For a semicircle the midpoint must project half a chord ahead. B(1/2)
// weights both handles by 3/8, so use 2/3 of the lane-centre separation.
// Keep the actual incoming/outgoing 3D tangents, grade and both endpoints.
static bool roundReturn(Byte* spline){
    float a[12];
    memcpy(a,spline,sizeof a);
    for(float v:a)if(!std::isfinite(v))return false;
    float dx=a[3]-a[0],dy=a[7]-a[4];
    float ax=a[1]-a[0],ay=a[5]-a[4],bx=a[2]-a[3],by=a[6]-a[7];
    float chord=std::sqrt(dx*dx+dy*dy),u=std::sqrt(ax*ax+ay*ay),v=std::sqrt(bx*bx+by*by);
    // Only widen a shortcut with two coherent, transverse handles.
    if(!(chord>0 && std::isfinite(chord) && u>0 && v>0 && ax*bx+ay*by>0 &&
         std::fabs(ax*dy-ay*dx)>.5f*u*chord && std::fabs(bx*dy-by*dx)>.5f*v*chord))return false;
    float reach=chord*(2.f/3.f);
    if(u>=reach || v>=reach)return false;
    for(unsigned i:{0u,4u,8u}){
        a[i+1]=a[i]+(a[i+1]-a[i])*(reach/u);
        a[i+2]=a[i+3]+(a[i+2]-a[i+3])*(reach/v);
        if(!std::isfinite(a[i+1]) || !std::isfinite(a[i+2]))return false;
    }
    memcpy(spline,a,sizeof a);
    return true;
}
static void __fastcall spline(Byte* obj,void*,unsigned seg,unsigned dir,unsigned next,unsigned out,
                              Byte* entry,Byte* agent,Byte* result){
    nativeSpline(obj,seg,dir,next,out,entry,agent,result);
    if(seg==next && dir<2 && out==(dir^1) && roadVehicle(obj))
        roundReturn(result?result:agent+4);
}
// 71DB30 maintains the stationary clock and its own replan interval.
// Use the same stop threshold as 72AE80. Require the tail of the intended
// exit to be stopped as well. Never alter a scheduled stop or forced route.
static bool obstruction(Byte* obj,Byte* agent,unsigned seg,unsigned dir,routes18::Detour& request){
    const unsigned from=word(agent+0x9c)&65535,to=word(agent+0xa0)&65535;
    if(from>=32768 || to>=32768 || dir>1 || (from>>1)!=seg || (from&1)!=dir ||
       (to>>1)==seg || (word(agent+0x40)&0x20403) || (agent[0x1d4]&1) ||
       word(agent+0xcc)!=word(agent+0xd0) || real(agent+0x15c)!=0)return false;
    const float limit=real(obj+0x2a8);
    if(!(limit>0 && std::isfinite(limit) && real(agent+0x184)>=limit))return false;
    auto graph=reinterpret_cast<Byte*>(word(obj+0xa4));
    auto paths=range(obj,0x110);
    if(!graph || !paths.has(to>>1,56))return false;
    auto path=reinterpret_cast<Byte*>(paths.start)+56*(to>>1);
    auto list=range(path,24+16*(to&1));
    if(!list.has(0,20))return false;
    unsigned key=word(reinterpret_cast<Byte*>(list.end)-4);
    auto tail=key<=INT_MAX?lookup(obj,key):nullptr;
    if(!tail || (word(tail+0x9c)&65535)!=to || real(tail+0x15c)!=0 ||
       !(real(tail+0x184)>=limit))return false;
    request={obj,from,to};
    return true;
}
static bool __fastcall plan(Byte* obj,void*,Byte* agent,Byte* transaction,Byte* entry,
                            unsigned seg,unsigned dir,bool allow){
    routes18::Detour request;
    struct Scope {
        const routes18::Detour* saved=routes18::retry;
        ~Scope(){routes18::retry=saved;}
    } scope;
    routes18::retry=roadVehicle(obj) && obstruction(obj,agent,seg,dir,request)?&request:nullptr;
    return nativePlan(obj,agent,transaction,entry,seg,dir,allow);
}
// Only the gridlock call in DoSimulatePools. The owner already retries
// stopped agents in SimVehicles. A failed retry must keep its slot live.
static int __fastcall retain(Byte* obj,void*,Byte* agents,int count){
    return roadVehicle(obj)?0:nativeClear(obj,agents,count);
}
static bool layout(const Byte* base){
    auto digest=[&](unsigned offset,unsigned size,unsigned expected){
        unsigned h=2166136261u;
        for(unsigned i=0;i<size;i++)h=(h^base[offset+i])*16777619u;
        return h==expected;
    };
    return digest(0x322cf0,0x582,0x933abd07) && digest(0x3339e0,0x11a0,0x735fc256) &&
           digest(0x336080,0x880,0x61ee16ed) && digest(0x31db30,0xe0,0x51c8d195) &&
           digest(0x3294b0,0x127,0x90554637) && digest(0x3289f0,0x440,0x01e652c8) &&
           digest(0x49c110,0x300,0x2085a9d9) && digest(0x32ae80,0xd00,0xe27b8b1) &&
           digest(0x49daa0,0xa0,0xebdaf407);
}
}
