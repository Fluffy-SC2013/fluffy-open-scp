#pragma once
namespace city12 {
// Retail 89FFB0 resizes both direction arrays but omits the pointer
// remapping done by C2D360 for the single-array variant. Queue entries
// are addresses of 16-byte Nodes, NOT edge IDs.
namespace road_edit {
struct Range {
    unsigned start,end,limit;
    bool validFor(unsigned stride) const {
        if(!start)return !end && !limit;
        return start>=65536 && start<=end && end<=limit &&
               !(start&3) && (end-start)%stride==0 &&
               (limit-start)%stride==0;
    }
    bool has(unsigned index,unsigned stride) const {
        return validFor(stride) && index<(end-start)/stride;
    }
};
static Range range(const Byte* object,unsigned offset){
    Range v;
    memcpy(&v,object+offset,sizeof(v));
    return v;
}
struct Directions {
    Range side[2];
    explicit Directions(Byte* obj):side{range(obj,0xcc),range(obj,0xdc)}{}
    bool valid()const{return side[0].validFor(16) && side[1].validFor(16);}
};
static void (__thiscall *resizeStock)(Byte*,unsigned);
static void (__thiscall *refreshStock)(Byte*,Byte*,int);

static Node* relocate(unsigned address,const Directions& old,const Directions& now){
    for(unsigned d=0;d<2;++d){
        auto& from=old.side[d];
        if(address<from.start || address>=from.end)continue;
        unsigned offset=address-from.start;
        if(offset%16 || offset>=now.side[d].end-now.side[d].start)return nullptr;
        return reinterpret_cast<Node*>(now.side[d].start+offset);
    }
    return nullptr;
}
static void rebind(Heap* h,const Directions& old,const Directions& now){
    if(!old.valid() || !now.valid() || !valid(h))return;
    // Read old addresses as integers only. The allocator can already have
    // recycled either buffer for the other direction or a traffic list.
    unsigned count=(unsigned(h->end)-unsigned(h->begin))/4;
    unsigned kept=0;
    for(unsigned i=0;i<count;i++){
        Node* live=relocate(unsigned(h->begin[i]),old,now);
        if(!live)continue;
        h->begin[kept++]=live;
    }
    // Drop stale back references. Do not infer new work from a residual
    // rank (the empty-queue failure in the 01:38 report).
    for(auto& r:now.side)
        for(unsigned p=r.start;p<r.end;p+=16)reinterpret_cast<Node*>(p)->rank=-1;
    unsigned size=0;
    for(unsigned i=0;i<kept;i++){
        Node* node=h->begin[i];
        if(node->rank>=0)continue;
        if(size==i && (!i || !(h->begin[(i-1)/2]->cost>node->cost))){
            node->rank=int(size);
        }else{
            sdk_route_sift(h->begin,size+1,size,node);
        }
        ++size;
    }
    h->end=size?h->begin+size:h->begin;
}
static void __fastcall resize(Byte* obj,void*,unsigned n){
    Directions before(obj);
    resizeStock(obj,n);
    Directions after(obj);
    if(!memcmp(&before,&after,sizeof(before)))return;
    if(inSdkCity())InterlockedIncrement(&routeRevision);
    rebind(reinterpret_cast<Heap*>(obj+0x58),before,after);
}

// EA 5D2711 iterates count (+2D8) records at +2DC, stride 32.
// SinkInfo (5E4A80) itself does no range check before shifting the key.
struct Sinks {
    unsigned count=0;
    bool load(Byte* trafficOwner){
        auto game=reinterpret_cast<Byte*>(word(trafficOwner+0x44));
        if(!game)return false;
        auto table=reinterpret_cast<Byte*>(word(game));
        if(!table || word(table+0x1f0)!=0x5e43f0 || word(table+0x1f8)!=0x5e4a80)return false;
        unsigned start=word(game+0x2dc);
        count=word(game+0x2d8);
        return !count || (start>=65536 && !(start&3) && count<=(UINT_MAX-start)/32);
    }
    bool accepts(Range entries)const{
        if(!entries.validFor(8) || entries.end-entries.start>0x1000000)return false;
        for(unsigned p=entries.start;p<entries.end;p+=8)
            if(word(reinterpret_cast<Byte*>(p+4))>=count)return false;
        return true;
    }
};
// 71EC00 iterates the +AC vector only. 7240A0 uses both directions and
// indexes a nested vector of eight-byte entries without checking its bounds.
static bool ready(Byte* route,unsigned id,const Sinks* sinks=nullptr){
    for(unsigned d:{0u,16u}){
        auto list=range(route,0xac+d);
        if(!list.has(id,20) || !range(route,0xcc+d).has(id,16))return false;
        auto row=reinterpret_cast<Byte*>(list.start+id*20);
        auto entries=range(row,4);
        if(sinks){
            if(!sinks->accepts(entries))return false;
        }else if(!entries.validFor(8) || entries.end-entries.start>0x1000000)return false;
    }
    return range(route,0xec).has(id,2);
}
static bool (*transport)(Byte*,Byte*,unsigned);
static void __fastcall refresh(Byte* manager,void*,Byte* route,int id){
    perf::Timer timer(perf::counters.tRefresh);
    perf::add(perf::counters.refreshCalls);
    Sinks sinks;
    if(id<0 || !manager || !route || !sinks.load(manager) ||
       !ready(route,unsigned(id),&sinks)){
        perf::add(perf::counters.refreshGuardSkip);
        return;
    }
    if(transport && inSdkCity() && !perf::bypassTraffic() && transport(manager,route,unsigned(id))){
        perf::add(perf::counters.refreshFast);
        return;
    }
    perf::add(perf::counters.refreshStock);
    refreshStock(manager,route,id);
}
}
}
