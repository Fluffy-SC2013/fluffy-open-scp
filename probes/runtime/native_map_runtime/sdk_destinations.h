#pragma once
// EA 7291CC calls 7275A0, then consumes the returned begin/end pair
// immediately, without checking the selected segment or its attached sinks.
// The old +138 lookup is keyed only by the sink entry. Do not retain a
// segment ID across requests, even if two cities reuse every address.
namespace destinations35 {
using namespace city12::road_edit;
struct Choices {
    unsigned* begin;
    unsigned* end;
    unsigned ids[2];
};
static_assert(offsetof(Choices,end)==4);
static bool matches(const Byte* base){
    auto digest=[&](unsigned start,unsigned end){
        unsigned hash=2166136261u;
        for(unsigned i=start;i<end;++i)hash=(hash^base[i])*16777619u;
        return hash;
    };
    return digest(0x3275a0,0x3276f8)==0xa4023365 &&
           digest(0x329160,0x329303)==0x35413b66 &&
           digest(0x333760,0x3339da)==0x927d68f9 &&
           digest(0x1e43f0,0x1e43f7)==0x28b82200 &&
           digest(0x1e4a80,0x1e4a90)==0x5b9898c6 &&
           word(base+0x926ab0)==0x7f7fffff && word(base+0x926c04)==0x729160 &&
           word(base+0x926c78)==0x733760 && word(base+0x920a78)==0x5e43f0 &&
           word(base+0x920a80)==0x5e4a80;
}
static Choices* (__thiscall *stock)(Byte*,unsigned,Byte*);
// Scan only this request's common extent. Most rows in a destination pool
// have zero capacity. In that case avoid reading the road and node arrays.
static unsigned firstReachable(unsigned n,city12::road_edit::Range roads,city12::road_edit::Range rows,city12::road_edit::Range nodes,const Sinks& sinks){
    unsigned id=0;
    while(id<n){
        auto row=reinterpret_cast<const Byte*>(rows.start+id*20);
        if(n-id>=8 && !(word(row)|word(row+20)|word(row+40)|word(row+60)|
                       word(row+80)|word(row+100)|word(row+120)|word(row+140))){
            id+=8;
            continue;
        }
        const unsigned stop=(std::min)(id+8,n);
        for(;id<stop;++id,row+=20){
            if(int(word(row))<=0 || (word(reinterpret_cast<Byte*>(roads.start+id*4))&1) ||
               word(reinterpret_cast<Byte*>(nodes.start+id*16+8))==0x7f7fffff)continue;
            auto entries=range(row,4);
            if(entries.start!=entries.end && sinks.accepts(entries))return id;
        }
    }
    return n;
}
static Choices* __fastcall current(Byte* trafficOwner,void*,unsigned entry,Byte* pool){
    perf::Timer timer(perf::counters.tDestinations);
    if(perf::bypassTraffic() && stock)return stock(trafficOwner,entry,pool);
    perf::add(perf::counters.destCalls);
    // No allocator, callbacks, or game pointers in the returned storage.
    // The sole reader runs synchronously on this simulation thread.
    static thread_local Choices out;
    out.begin=out.end=out.ids;
    if(!inSdkCity() || !trafficOwner || !pool){perf::add(perf::counters.destGuardRej);return &out;}
    const auto version=city12::routeEpoch();
    auto indices=range(trafficOwner,0x120);
    if(!indices.has(entry,4)){perf::add(perf::counters.destGuardRej);return &out;}
    auto slot=word(reinterpret_cast<Byte*>(indices.start+entry*4));
    pools32::Directory directory;
    if(!directory.owns(trafficOwner,slot,pool)){perf::add(perf::counters.destGuardRej);return &out;}
    auto graph=reinterpret_cast<Byte*>(word(trafficOwner+0xa4));
    Sinks sinks;
    if(!graph || word(pool+4)!=unsigned(graph) || !sinks.load(trafficOwner)){
        perf::add(perf::counters.destGuardRej);
        return &out;
    }
    auto roads=range(graph,0x6c);
    if(!roads.validFor(4)){perf::add(perf::counters.destGuardRej);return &out;}
    // 727629..7276E7 takes the first live, positive-capacity, reachable
    // segment per direction. Leave selection between directions to EA.
    for(unsigned dir=0;dir<2;dir++){
        auto rows=range(pool,0xac+16*dir),nodes=range(pool,0xcc+16*dir);
        if(!rows.validFor(20) || !nodes.validFor(16))continue;
        unsigned n=(std::min)((roads.end-roads.start)/4,
                   (std::min)((rows.end-rows.start)/20,(nodes.end-nodes.start)/16));
        unsigned id=firstReachable(n,roads,rows,nodes,sinks);
        if(id!=n)*out.end++=id*2+dir;
    }
    if(!inSdkCity() || version!=city12::routeEpoch()){
        out.end=out.begin;
        perf::add(perf::counters.destGuardRej);
    }else if(out.end!=out.begin){
        perf::add(perf::counters.destNonEmpty);
    }else{
        perf::add(perf::counters.destEmpty);
    }
    return &out;
}
}
