#pragma once
// EA cPathRouteInfo 89EED0 and 89F020. Only read game addresses on the
// simulation owner. The numerical bridge sees at most four value triples.
namespace routes18 {
using namespace city12;
using road_edit::range;
using road_edit::Range;
struct Arc {float travel,penalty,downstream;};
struct Relaxed {float rhs,key;unsigned dirty;};
extern "C" void sdk_route_relax(const Arc*,unsigned,float,float,int,Relaxed*);
static void (__thiscall *relaxStock)(Byte*,unsigned,unsigned,unsigned);
static unsigned (__thiscall *filterStock)(Byte*,unsigned,unsigned,unsigned*,float*);
static void* (__cdecl *manager)();
static bool (__thiscall *returnAllowed)(void*,unsigned);
struct Network {
    Byte* route;
    Byte* graph;
    Range segments,heads,stamps,types,flags,side[2];
    explicit Network(Byte* r):route(r),graph(reinterpret_cast<Byte*>(word(r+4))){}
    bool load(unsigned id,unsigned dir){
        if(!graph || dir>1)return false;
        segments=range(graph,0x7c);heads=range(graph,0x130);
        stamps=range(graph,0xc0);types=range(graph,0xd0);
        flags=range(route,0xec);
        side[0]=range(route,0xcc);side[1]=range(route,0xdc);
        return segments.has(id,28) && heads.validFor(4) && stamps.validFor(4) &&
               types.validFor(24) && flags.has(id,2) && side[dir].has(id,16);
    }
    const Road* roads()const{return reinterpret_cast<const Road*>(segments.start);}
    unsigned count()const{return (segments.end-segments.start)/28;}
    bool oneWay(unsigned i)const{return reinterpret_cast<Byte*>(flags.start)[2*i+1]!=0;}
    Node* node(unsigned i,unsigned dir)const{return reinterpret_cast<Node*>(side[dir].start)+i;}
    bool enabled(unsigned i)const{
        unsigned t=roads()[i].index;
        if(t>=(stamps.end-stamps.start)/4 || t>=(types.end-types.start)/24 ||
           (reinterpret_cast<unsigned*>(stamps.start)[t]&1))return false;
        unsigned kind=reinterpret_cast<unsigned*>(types.start)[6*t];
        return kind<256 && (word(route+0x38+4*(kind>>5))&(1u<<(kind&31)));
    }
    unsigned exits(unsigned junction,unsigned* ids)const{
        if(junction>=(heads.end-heads.start)/4)return 0;
        return adjacent(roads(),count(),reinterpret_cast<unsigned*>(heads.start)[junction],ids,true);
    }
};
// 89C110 is the vehicle next-link selector. A shared reverse distance
// field can make an empty cul-de-sac look reachable via its own return
// edge. Exclude only proven empty terminal spurs, before the car enters
// them. Never change the field itself, a requested reversal, or the last
// way out. Any sink attachment (also a full or reserved stop) protects it.
static unsigned throughExits(const Network& net,unsigned incoming,unsigned* ids,float* costs,unsigned n){
    if(n<2)return n;
    const auto live=range(net.graph,0x6c);
    const auto a=range(net.route,0xac),b=range(net.route,0xbc);
    unsigned skip=0;
    bool alternative=false;
    for(unsigned k=0;k<n;k++){
        const unsigned edge=ids[k],seg=edge>>1,exitSide=(edge&1)^1;
        if(seg==incoming)continue;
        if(!live.has(seg,4) || (reinterpret_cast<const unsigned*>(live.start)[seg]&1))return n;
        const auto& road=net.roads()[seg];
        const unsigned next=road.links[exitSide]>>1;
        if(next!=seg){
            if(!net.segments.has(next,28) || !live.has(next,4) ||
               (reinterpret_cast<const unsigned*>(live.start)[next]&1))return n;
            alternative|=std::isfinite(costs[k]) && costs[k]<FLT_MAX;
            continue;
        }
        const unsigned j=road.ends[exitSide];
        if(!net.heads.has(j,4) || reinterpret_cast<const unsigned*>(net.heads.start)[j]!=(edge^1) ||
           !a.has(seg,20) || !b.has(seg,20) || road.ends[0]==road.ends[1])return n;
        auto empty=[&](Range rows){
            auto row=reinterpret_cast<const Byte*>(rows.start)+20*seg;
            auto sinks=range(row,4);
            return !word(row) && sinks.validFor(8) && sinks.start==sinks.end;
        };
        if(empty(a) && empty(b))skip|=1u<<k;
    }
    if(!skip || !alternative)return n;
    unsigned used=0;
    for(unsigned k=0;k<n;k++)if(!(skip&(1u<<k))){
        ids[used]=ids[k];costs[used++]=costs[k];
    }
    return used;
}
static unsigned __fastcall filter(Byte* route,void*,unsigned id,unsigned dir,unsigned* ids,float* costs){
    Network net(route);
    if(!inSdkCity() || !ids || !costs || !net.load(id,dir))return filterStock(route,id,dir,ids,costs);
    unsigned edges[4],used=0;
    unsigned n=net.exits(net.roads()[id].ends[dir^1],edges);
    for(unsigned j=0;j<n;j++){
        unsigned edge=edges[j],i=edge>>1,d=edge&1;
        if(!net.flags.has(i,2) || !net.side[d].has(i,16))continue;
        if(net.oneWay(i) && d==(word(route+0x100)^1))continue;
        if(!net.enabled(i))continue;
        ids[used]=edge;costs[used++]=net.node(i,d)->g;
    }
    if(trafficMode::assisted && _ReturnAddress()==image+0x49c154)
        return throughExits(net,id,ids,costs,used);
    return used;
}
static void commitCost(Heap* heap,Node* v,const Relaxed& next){
    v->rhs=next.rhs;
    if(v->rank>=0){
        if(next.dirty)change(heap,nullptr,v,next.key);
        else city12::remove(heap,nullptr,v);
    }else if(next.dirty)city14::enqueue(heap,nullptr,v,next.key);
}
static bool solve(Byte* route,unsigned junction,unsigned id,unsigned dir){
    Network net(route);
    if(!net.load(id,dir) || !net.heads.has(junction,4))return false;
    const bool oneWay=net.oneWay(id);
    if(oneWay && word(route+0x100)>1)return false;
    auto heap=reinterpret_cast<Heap*>(route+0x58);
    if(!valid(heap))return false;
    if(oneWay && dir==(word(route+0x100)^1)){
        // 89F22B: block this edge before evaluating the opposite side.
        // A rejected solve must leave the stock caller its original input.
        Node* blocked=net.node(id,dir);
        const float g=blocked->g,rhs=blocked->rhs;
        blocked->g=blocked->rhs=FLT_MAX;
        if(!solve(route,net.roads()[id].ends[dir],id,dir^1)){
            blocked->g=g;blocked->rhs=rhs;
            return false;
        }
        if(blocked->rank>=0)city12::remove(heap,nullptr,blocked);
        return true;
    }
    auto list=range(route,0xac+16*dir);
    if(!list.has(id,20))return false;
    int demand=int(word(reinterpret_cast<Byte*>(list.start)+20*id));
    if(!demand && ((!route[0x104] && reinterpret_cast<Byte*>(net.flags.start)[2*id]==1) ||
                    (oneWay && dir==word(route+0x100)))){
        auto opposite=range(route,0xac+16*(dir^1));
        if(!opposite.has(id,20))return false;
        demand=int(word(reinterpret_cast<Byte*>(opposite.start)+20*id));
    }
    Range travel[2];
    for(unsigned d=0;d<2;d++){
        auto v=reinterpret_cast<Byte*>(word(route+8+4*d));
        if(!v)return false;
        travel[d]=range(v,0);
        if(!travel[d].validFor(4))return false;
    }
    if(!travel[dir].has(id,4))return false;
    auto penalties=range(net.graph,0x90);
    if(!penalties.validFor(4))return false;
    unsigned edges[4],used=0;
    unsigned n=net.exits(junction,edges);
    bool reverse=n==1;
    if(!reverse){
        auto routeManager=manager();
        if(!routeManager)return false;
        reverse=returnAllowed(routeManager,junction);
    }
    Arc arcs[4];
    for(unsigned j=0;j<n;j++){
        unsigned i=edges[j]>>1,d=edges[j]&1;
        if((i==id && !reverse) || !net.enabled(i))continue;
        if(!net.side[d].has(i,16) || !travel[d].has(i,4) || !penalties.has(i,4))return false;
        arcs[used++]={reinterpret_cast<float*>(travel[d].start)[i],
                      reinterpret_cast<float*>(penalties.start)[i],net.node(i,d)->g};
    }
    Node* v=net.node(id,dir);
    Relaxed next;
    sdk_route_relax(arcs,used,reinterpret_cast<float*>(travel[dir].start)[id],v->g,demand,&next);
    commitCost(heap,v,next);
    return true;
}
static void __fastcall relax(Byte* route,void*,unsigned junction,unsigned id,unsigned dir){
    if(!inSdkCity() || _ReturnAddress()==image+0x49f260 || !solve(route,junction,id,dir))relaxStock(route,junction,id,dir);
}
}
