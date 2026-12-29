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
        const unsigned first=reinterpret_cast<unsigned*>(heads.start)[junction];
        if(!trafficMode::assisted)return adjacent(roads(),count(),first,ids,true);
        // Sparse edits need only this ring, even on a previously unseen map.
        unsigned n=0,e=first;
        while(n<4 && e/2<count()){
            ids[n++]=e;
            e=roads()[e/2].links[e&1];
            if(e/2==first/2)break;
        }
        return n;
    }
};
// Scoped to one native stopped-car replan. Never publish an individual
// vehicle's obstruction to the shared cost field or later lookahead steps.
struct Detour {
    Byte* owner;
    unsigned incoming,blocked;
};
static thread_local const Detour* retry;
static __forceinline bool noStops(const Network& net,unsigned seg){
    for(unsigned off:{0xacu,0xbcu}){
        auto list=range(net.route,off);
        if(!list.has(seg,20))return false;
        auto row=reinterpret_cast<const Byte*>(list.start)+20*seg;
        if(word(row))return false;
        auto sinks=range(row,4);
        if(sinks.start!=sinks.end || !sinks.validFor(8))return false;
    }
    return true;
}
// 89C110 selects the next directed link. Preserve target approaches and
// sole exits. A legal reversal is still driven over the intersection curve.
static unsigned throughExits(const Network& net,unsigned incoming,unsigned dir,unsigned* ids,float* costs,unsigned n){
    auto detour=retry;
    Range roads{};
    if(detour && word(detour->owner+0xa4)==unsigned(net.graph) && detour->incoming==2*incoming+dir){
        retry=nullptr;
        roads=range(detour->owner,0x110);
    }else detour=nullptr;
    if(n<2)return n;
    const auto live=range(net.graph,0x6c);
    if(!live.has(net.count()-1,4))return n;
    const auto stamps=reinterpret_cast<const unsigned*>(live.start);
    if(stamps[incoming]&1)return n;
    unsigned skip=0,back=0,open=0,blocked=0;
    bool alternative=false,progress=false;
    float current=net.node(incoming,dir)->g;
    for(unsigned k=0;k<n;k++){
        const unsigned edge=ids[k],seg=edge>>1,exitSide=(edge&1)^1;
        if(seg==incoming){back|=1u<<k;continue;}
        if(stamps[seg]&1)return n;
        const auto& road=net.roads()[seg];
        const unsigned next=road.links[exitSide]>>1;
        if(next!=seg){
            if(next>=net.count() || (stamps[next]&1))return n;
        }else{
            const unsigned j=road.ends[exitSide];
            if(!net.heads.has(j,4) || reinterpret_cast<const unsigned*>(net.heads.start)[j]!=(edge^1) ||
               road.ends[0]==road.ends[1])return n;
            if(noStops(net,seg)){skip|=1u<<k;continue;}
        }
        if(detour && edge==detour->blocked)blocked=1u<<k;
        if(!(costs[k]<FLT_MAX && std::isfinite(costs[k])))continue;
        alternative=true;
        progress|=costs[k]<current;
        if(detour && edge!=detour->blocked && edge<=0x7fff && roads.has(seg,56)){
            auto row=reinterpret_cast<const Byte*>(roads.start)+56*seg;
            auto list=range(row,24+16*(edge&1));
            if(list.validFor(20) && list.start==list.end)open|=1u<<k;
        }
    }
    if(!alternative)return n;
    // Avoid forcing a loop if every forward path leads back here. Protect
    // both sides of a service destination, including reservations.
    if((back && progress) || (blocked && open)){
        if(noStops(net,incoming)){
            if(progress)skip|=back;
            if(blocked && open && noStops(net,detour->blocked>>1))skip=~open;
        }
    }
    if(!skip)return n;
    unsigned used=0;
    for(unsigned k=0;k<n;k++)if(!(skip&(1u<<k))){
        ids[used]=ids[k];costs[used++]=costs[k];
    }
    return used;
}
static unsigned scalarCandidates(Byte* route,unsigned id,unsigned dir,unsigned* ids,float* costs,bool vehicle){
    Network net(route);
    if(!inSdkCity() || !ids || !costs || !net.load(id,dir))return filterStock(route,id,dir,ids,costs);
    unsigned edges[4],used=0;
    const auto junction=net.roads()[id].ends[dir^1];
    if(vehicle && junction<(net.heads.end-net.heads.start)/4 &&
       net.flags.has(net.count()-1,2) && net.side[0].has(net.count()-1,16) && net.side[1].has(net.count()-1,16)){
        // Large route pools have separate, cold demand columns. Overlap
        // those reads with the live ring walk. Never reuse previous costs.
        for(unsigned off:{0xacu,0xbcu}){
            const auto list=range(route,off);
            if(list.has(id,20))_mm_prefetch(reinterpret_cast<const char*>(list.start)+20*id,_MM_HINT_T0);
        }
        // The selector already has the live road rows. Read at most four
        // links directly. Validate column bounds once for the entire ring.
        const unsigned first=reinterpret_cast<const unsigned*>(net.heads.start)[junction];
        unsigned e=first;
        for(unsigned k=0;k<4 && e/2<net.count();++k){
            const unsigned i=e/2,d=e&1;
            if((!net.oneWay(i) || d!=(word(route+0x100)^1)) && net.enabled(i)){
                ids[used]=e;costs[used++]=net.node(i,d)->g;
            }
            e=net.roads()[i].links[d];
            if(e/2==first/2)break;
        }
        return throughExits(net,id,dir,ids,costs,used);
    }
    const unsigned n=net.exits(junction,edges);
    for(unsigned j=0;j<n;j++){
        unsigned edge=edges[j],i=edge>>1,d=edge&1;
        if(!net.flags.has(i,2) || !net.side[d].has(i,16))continue;
        if(net.oneWay(i) && d==(word(route+0x100)^1))continue;
        if(!net.enabled(i))continue;
        ids[used]=edge;costs[used++]=net.node(i,d)->g;
    }
    return used;
}
#include "sdk_shared_exits.h"
static unsigned __fastcall filter(Byte* route,void*,unsigned id,unsigned dir,unsigned* ids,float* costs){
    return candidates(route,id,dir,ids,costs,trafficMode::assisted && _ReturnAddress()==image+0x49c154);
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
