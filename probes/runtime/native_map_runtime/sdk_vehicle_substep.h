#pragma once
// Inside vehicles30::motion48. Retail 736080 calls SortAgents before
// DoVehiclePreUpdate. Only this vehicle call gets the ordered-list path.
namespace substep55 {
using Sort=void(__cdecl*)(Byte*,Byte*,U);
using Spline=void(__cdecl*)(const U*,float,U*,U*);
static Sort ascending,descending;
static Spline interpolate;
static bool matches(const Byte* base){
    auto digest=[&](U start,U end){
        U h=2166136261u;
        for(U i=start;i<end;i++)h=(h^base[i])*16777619u;
        return h;
    };
    return word(base+0x926c1c)==0x83eda0 &&
        digest(0x336080,0x3360bc)==0xc0bb197f &&
        digest(0x43eda0,0x43ee40)==0xed9acd8d &&
        digest(0x3264f0,0x326608)==0x4b679d77 &&
        digest(0x31dcb0,0x31deb0)==0x3e2f2cc7 &&
        digest(0x325a20,0x325c00)==0xb47417e5 &&
        digest(0x32ae80,0x32b690)==0x583e90e5 &&
        digest(0x224b10,0x224d34)==0x2588bc9b;
}
// Equal T, signed zero ties and unordered values must still take EASTL:
// a partition may change their relative order even on an ordered road.
static bool ordered(const Byte* first,const Byte* last,bool reverse){
    float previous=real(first);
    for(auto p=first+20;p!=last;p+=20){
        const float value=real(p);
        if(!(reverse?previous<value:previous>value))return false;
        previous=value;
    }
    return true;
}
static bool validListRange(U start,U end){
    if(start==end)return true;
    return start!=0 && start<end && !(start&3u) &&
           ((end-start)%20u)==0 && (end-start)<=65536u*20u;
}
static bool sortLists(Byte* paths,U n){
    // Pre-validate every per-list [start, end) range before sorting so a
    // transiently malformed or reversed span never reaches ordered() or EASTL.
    for(U i=0;i<n;i++){
        auto path=paths+56*i;
        for(U dir=0;dir<2;dir++){
            auto list=path+24+16*dir;
            if(!validListRange(word(list),word(list+4)))return false;
        }
    }
    for(U i=0;i<n;i++,paths+=56){
        for(U dir=0;dir<2;dir++){
            auto list=paths+24+16*dir;
            U start=word(list),end=word(list+4);
            if(start==end)continue;
            auto first=reinterpret_cast<Byte*>(start),last=reinterpret_cast<Byte*>(end);
            if(ordered(first,last,dir!=0))continue;
            (dir?ascending:descending)(first,last,0);
        }
    }
    return true;
}
static void __fastcall sortVehicles(Byte* obj,void*){
    using Native=void(__thiscall*)(Byte*);
    auto table=reinterpret_cast<Byte*>(word(obj));
    auto native=reinterpret_cast<Native>(word(table+0x98));
    if(!current || current->obj!=obj || U(table)!=0xd26b84 ||
       U(native)!=0x83eda0 || !retail::supportedMxcsr(_mm_getcsr()))return native(obj);
    auto paths=range(obj,0x110);
    if(!paths.validFor(56) || paths.end-paths.start>32768*56)return native(obj);
    if(!sortLists(reinterpret_cast<Byte*>(paths.start),(paths.end-paths.start)/56))
        native(obj);
}

// 624B10 is a pure SSE polynomial of 12 words and t. Compare every
// input bit, including FTZ. Never cache a transaction, agent or decision.
static void __cdecl stationary(const U* points,float t,U* pos,U* vel){
    const U mx=_mm_getcsr();
    if(!current || !storage || !retail::supportedMxcsr(mx))
        return interpolate(points,t,pos,vel);
    U key=word(&t),mode=mx&0xffc0;
    auto& row=storage->stopped[((key^points[0])*2654435761u)>>20];
    if(row.mode==mode && row.t==key && !memcmp(row.points,points,48)){
        memcpy(pos,row.position,12);
        memcpy(vel,row.velocity,12);
        return;
    }
    interpolate(points,t,pos,vel);
    row.t=key;row.mode=mode;
    memcpy(row.points,points,48);
    memcpy(row.position,pos,12);
    memcpy(row.velocity,vel,12);
}
// 72AF70 only, ESI is the live vehicle. Keep the original cdecl stack
// and tail-call retail for motion, including the first step after a stop.
static __declspec(naked) void __cdecl roadSpline(const U*,float,U*,U*){
    __asm {
        cmp dword ptr [esi+15ch],0
        jne moving
        jmp stationary
    moving:
        jmp dword ptr [interpolate]
    }
}
}
