#pragma once
// EA 83E654 -> 83B630 (normal) and D26B98 -> 7203A0 (all).
// Both operate on the simulation thread. Capacity callbacks can edit the
// graph. Never pull a second pool forward over the preceding propagation.
namespace pools32 {
using Update=void(__thiscall*)(Byte*);
using Next=Byte*(__thiscall*)(Byte*,unsigned*);
using Capacity=void(__thiscall*)(Byte*,Byte*);
using Propagate=void(__thiscall*)(Byte*,int);
static Update regularStock,allStock;
// 83E654 is shared by both transports. Only the vehicle implementation
// of Next uses the 0x1F8 directory with 0x108-byte pools. In particular
// pedestrian Next (73D7E0) indexes +268 with a 0xAC stride.
static unsigned vehicleNext=0x721f40;
static bool vehicleDirectory(Byte* traffic){
    return word(reinterpret_cast<Byte*>(word(traffic))+0xb8)==vehicleNext;
}
static bool matches(const Byte* base){
    auto digest=[&](unsigned start,unsigned end){
        unsigned hash=2166136261u;
        for(unsigned i=start;i<end;++i)hash=(hash^base[i])*16777619u;
        return hash;
    };
    return digest(0x43b630,0x43b6a4)==0xcf8abb02 &&
           digest(0x3203a0,0x320473)==0xb585d696 &&
           word(base+0x926b98)==0x7203a0 && word(base+0x926c28)==0x71ec00 &&
           word(base+0x926c3c)==0x721f40;
}
template<class T> static T method(Byte* object,unsigned offset){
    return reinterpret_cast<T>(word(reinterpret_cast<Byte*>(word(object))+offset));
}
struct Directory {
    unsigned table,first,count;
    bool load(Byte* traffic){
        // EA deque: four 0x108-byte pools per block; end may point to
        // the beginning of an empty final block.
        unsigned begin=word(traffic+0x1f8),a=word(traffic+0x1fc),aEnd=word(traffic+0x200);
        table=word(traffic+0x204);
        unsigned end=word(traffic+0x208),b=word(traffic+0x20c),last=word(traffic+0x214);
        if(!table || table>last || (table|last)&3 || !a || !b ||
           aEnd-a!=4*0x108 || begin-a>=4*0x108 || end-b>4*0x108 ||
           (begin-a)%0x108 || (end-b)%0x108)return false;
        first=(begin-a)/0x108;
        unsigned limit=(last-table)+(end-b)/0x108;
        if(limit<first || limit>0x1000000)return false;
        count=limit-first;
        return true;
    }
    Byte* at(unsigned i)const{
        unsigned slot=first+i;
        auto page=reinterpret_cast<Byte**>(table)[slot/4];
        return page?page+0x108*(slot%4):nullptr;
    }
    bool owns(Byte* traffic,unsigned i,Byte* pool){
        return pool && load(traffic) && i<count && at(i)==pool;
    }
};
static bool run(Byte* traffic,Byte* pool,unsigned index,[[maybe_unused]] bool rotation=false){
    const auto before=city12::routeEpoch();
    const auto graph=word(pool+4);
    method<Capacity>(traffic,0xa4)(traffic,pool);
    if(!inSdkCity() || before!=city12::routeEpoch())return false;
    // Capacity callbacks can replace the deque without resizing a route.
    // Re-resolve the slot before touching the old pointer on BOTH schedules.
    Directory now;
    if(!now.owns(traffic,index,pool) || graph!=word(pool+4))return false;
#ifdef OPENSCP_TRAFFIC64
    routes18::PoolIndex scope(index,rotation?routes18::Request::Rotation:routes18::Request::Full);
#endif
    method<Propagate>(pool,8)(pool,1000);
    return inSdkCity() && before==city12::routeEpoch() &&
           now.owns(traffic,index,pool) && graph==word(pool+4);
}
static void __fastcall regular(Byte* traffic,void*){
    if(!inSdkCity())return regularStock(traffic);
#ifdef OPENSCP_TRAFFIC64
    const auto vt=word(traffic);
    traffic37::settlement::PoolPass pass(vt==0xd26db4?traffic37::settlement::Walking:
        vt==0xd26b84?traffic37::settlement::Driving:traffic37::settlement::OtherTransport);
#endif
    // Next advances the cursor. Fall through to the original BEFORE calling
    // it, even if unrelated bytes happen to form a plausible directory.
    if(!vehicleDirectory(traffic))return regularStock(traffic);
    routes18::PoolScope scope;
#ifdef OPENSCP_TRAFFIC64
    routes18::owner46::nextPass();
#endif
    auto cursor=reinterpret_cast<unsigned*>(traffic+0x130);
    const unsigned initial=*cursor;
    unsigned remaining=2;
    do{
        const auto before=city12::routeEpoch();
        auto pool=method<Next>(traffic,0xb8)(traffic,cursor);
        if(!pool || !inSdkCity() || before!=city12::routeEpoch())return;
        Directory live;
        if(!live.owns(traffic,*cursor,pool))return;
        if(pool[0x88])pool[0x88]=0;
        else{
            if(!run(traffic,pool,*cursor,true))return;
            --remaining;
        }
    }while(remaining && *cursor!=initial);
}
static void __fastcall all(Byte* traffic,void*){
    if(!inSdkCity())return allStock(traffic);
    Directory pools;
    if(!pools.load(traffic))return allStock(traffic);
    routes18::PoolScope scope;
#ifdef OPENSCP_TRAFFIC64
    routes18::owner46::nextPass();
#endif
    const unsigned count=pools.count;
    for(unsigned i=0;i<count;++i){
        if(i && (!pools.load(traffic) || i>=pools.count))return;
        auto pool=pools.at(i);
        if(!pool || !run(traffic,pool,i))return;
    }
}
}
