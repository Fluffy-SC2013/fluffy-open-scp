#pragma once
// EA 71EC00 walks the pool in ascending slot order. At 724282 the only
// writes are nonzero deltas or a forced re-key. An empty attachment list
// yields zero, even when the last sink disappeared in this very turn.
namespace pools32 {
static Capacity capacityStock;
static bool capacityLayout(const Byte* base){
    unsigned hash=2166136261u;
    for(unsigned i=0x31ec00;i<0x31ec4a;++i)hash=(hash^base[i])*16777619u;
    return hash==0x355d64b7 && word(base+0x926c28)==0x71ec00 &&
           word(base+0x926c2c)==0x7240a0 && city12::road_edit::compatibleTransport(base);
}
struct CapacityRows {
    const Byte *left,*right,*costA,*costB;
    unsigned count;
    bool load(Byte* vehicleOwner,Byte* pool){
        using city12::road_edit::range;
        auto a=range(pool,0xac),b=range(pool,0xbc);
        auto x=range(vehicleOwner,0x188),y=range(vehicleOwner,0x198);
        if(!a.validFor(20) || !b.validFor(20) || !x.validFor(12) || !y.validFor(12) ||
           a.end-a.start!=b.end-b.start)return false;
        count=(a.end-a.start)/20;
        if(count>(x.end-x.start)/12 || count>(y.end-y.start)/12)return false;
        left=reinterpret_cast<const Byte*>(a.start);
        right=reinterpret_cast<const Byte*>(b.start);
        costA=reinterpret_cast<const Byte*>(x.start);
        costB=reinterpret_cast<const Byte*>(y.start);
        return true;
    }
    unsigned next(unsigned i,bool suppressForce)const{
        for(;i<count;++i){
            const auto a=left+20*i,b=right+20*i;
            if((word(a)|word(b)|(word(a+4)^word(a+8))|(word(b+4)^word(b+8))) ||
               (!suppressForce && (costA[12*i+8]|costB[12*i+8])))break;
        }
        return i;
    }
};
template<class Visit> static bool updateCapacity(Byte* vehicleOwner,Byte* pool,Visit visit){
    CapacityRows rows;
    Directory dir;
    if(!dir.load(vehicleOwner) || !rows.load(vehicleOwner,pool))return false;
    unsigned index=0;
    while(index<dir.count && dir.at(index)!=pool)++index;
    if(index==dir.count)return false;
    const unsigned version=city12::routeEpoch(),graph=word(pool+4),count=rows.count;
    // Never cache sink capacity across callbacks. Even a same-size road
    // replacement or a changed reservation can affect the very next row.
    unsigned id=0;
    while((id=rows.next(id,pool[0x105]!=0))<count){
        visit(id);
        if(!inSdkCity() || city12::routeEpoch()!=version || !dir.owns(vehicleOwner,index,pool) ||
           word(pool+4)!=graph)return true;
        ++id;
        if(!rows.load(vehicleOwner,pool) || rows.count!=count){
            // Never walk past a shrunk or invalidated row range using the old count.
            if(!rows.load(vehicleOwner,pool))return true;
            const unsigned limit=(std::min)(count,rows.count);
            for(;id<limit;++id){
                visit(id);
                if(!inSdkCity() || city12::routeEpoch()!=version ||
                   !dir.owns(vehicleOwner,index,pool) || word(pool+4)!=graph ||
                   !rows.load(vehicleOwner,pool) || id+1>=rows.count)break;
            }
            return true;
        }
    }
    return true;
}
static void __fastcall capacityDelta(Byte* vehicleOwner,void*,Byte* pool){
    if(!inSdkCity() || word(vehicleOwner)!=0xd26b84 || !pool || word(pool+4)!=word(vehicleOwner+0xa4) ||
       !updateCapacity(vehicleOwner,pool,[&](unsigned id){
           city12::road_edit::refresh(vehicleOwner,nullptr,pool,int(id));
       }))capacityStock(vehicleOwner,pool);
}
}
