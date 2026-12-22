#pragma once
// cPathRouteInfo retail directional graph, EA 89EE20..89F6B3.
namespace routes18 {
using Flag=unsigned short;
static void (__cdecl *fillStock)(Flag*,Flag*,const Flag*);
static void (__cdecl *constructStock)(Flag*,unsigned,const Flag*);
static void fillFlags(Flag* p,unsigned n,Flag value){
    auto group=_mm_set1_epi16(short(value));
    for(;n>=8;n-=8,p+=8)_mm_storeu_si128(reinterpret_cast<__m128i*>(p),group);
    while(n--)*p++=value;
}
static void __cdecl fill(Flag* p,Flag* end,const Flag* v){
    if(!inSdkCity() || !v || !p || unsigned(end)<unsigned(p) || ((unsigned(end)-unsigned(p))&1))
        return fillStock(p,end,v);
    if(p!=end)fillFlags(p,(unsigned(end)-unsigned(p))/2,*v);
}
static void __cdecl construct(Flag* p,unsigned n,const Flag* v){
    if(!inSdkCity() || !v || !p)return constructStock(p,n,v);
    if(n)fillFlags(p,n,*v);
}
using RouteFn=void(__thiscall*)(Byte*,unsigned);
static RouteFn pairStock,junctionStock;
static void (__thiscall *budgetStock)(Byte*,int);
static void (__thiscall *demandStock)(Byte*,unsigned,unsigned,int);
static unsigned (__thiscall *choiceStock)(Byte*,unsigned,unsigned,unsigned);
static unsigned __fastcall choice(Byte* r,void*,unsigned id,unsigned a,unsigned b){
    auto flags=range(r,0xec);
    if(!inSdkCity() || !flags.has(id,2))return choiceStock(r,id,a,b);
    if(reinterpret_cast<Byte*>(flags.start)[2*id+1])return word(r+0x100);
    auto x=range(r,0xcc),y=range(r,0xdc);
    if(!x.has(id,16) || !y.has(id,16))return choiceStock(r,id,a,b);
    float left=reinterpret_cast<Node*>(x.start)[id].g,right=reinterpret_cast<Node*>(y.start)[id].g;
    return left<right?0u:left>right?1u:2u;
}
static void refreshSide(Byte* r,unsigned j,unsigned id,unsigned dir){
    if(!solve(r,j,id,dir))relaxStock(r,j,id,dir);
}
static void __fastcall pairUpdate(Byte* r,void*,unsigned id){
    Network net(r);
    if(!inSdkCity() || !net.load(id,0) || !net.side[1].has(id,16))return pairStock(r,id);
    auto road=net.roads()[id];
    _mm_prefetch(reinterpret_cast<const char*>(net.node(id,1)),_MM_HINT_T0);
    refreshSide(r,road.ends[1],id,0);
    refreshSide(r,road.ends[0],id,1);
}
static void __fastcall demandUpdate(Byte* r,void*,unsigned id,unsigned dir,int delta){
    Network net(r);
    if(!inSdkCity() || !net.load(id,dir))return demandStock(r,id,dir,delta);
    auto v=range(r,0xac+16*dir);
    if(!v.has(id,20))return demandStock(r,id,dir,delta);
    auto p=reinterpret_cast<unsigned*>(v.start)+5*id;
    unsigned changeBy=unsigned((std::max)(delta,int(0u-*p)));
    *p+=changeBy;
    sim16::put(r+0x30,word(r+0x30)+changeBy);
    refreshSide(r,net.roads()[id].ends[dir^1],id,dir);
}
static void __fastcall junctionUpdate(Byte* r,void*,unsigned j){
    Network net(r);
    if(!inSdkCity() || !net.load(0,0) || !net.heads.has(j,4))return junctionStock(r,j);
    unsigned edges[4];
    unsigned n=net.exits(j,edges);
    for(unsigned k=0;k<n;k++){
        unsigned id=edges[k]>>1,dir=(edges[k]&1)^1;
        if(net.side[dir].has(id,16))_mm_prefetch(reinterpret_cast<const char*>(net.node(id,dir)),_MM_HINT_T0);
    }
    for(unsigned k=0;k<n;k++){
        unsigned id=edges[k]>>1;
        if(net.enabled(id))refreshSide(r,j,id,(edges[k]&1)^1);
    }
}
// Preserve the native iteration budget, including discarded or re-keyed nodes.
// No graph pointer survives a virtual call.
static void __fastcall frontier(Byte* r,void*,int budget){
    if(!inSdkCity())return budgetStock(r,budget);
    auto heap=reinterpret_cast<Heap*>(r+0x58);
    for(;budget>0;--budget){
        if(!valid(heap))return budgetStock(r,budget);
        if(heap->begin==heap->end)return;
        auto v=*heap->begin;
        road_edit::Directions sides(r);
        if(!sides.valid())return budgetStock(r,budget);
        unsigned d=0,id=0;
        for(;d<2;d++){
            auto side=sides.side[d];
            unsigned offset=unsigned(v)-side.start;
            if(offset<side.end-side.start && !(offset&15)){id=offset/16;break;}
        }
        if(d==2)return budgetStock(r,budget);
        auto graph=reinterpret_cast<Byte*>(word(r+4));
        if(!graph)return budgetStock(r,budget);
        auto live=range(graph,0x6c),roads=range(graph,0x7c);
        if(!live.validFor(4) || !roads.has(id,28))return budgetStock(r,budget);
        eraseAt(heap,v,0);
        if(!live.has(id,4) || (reinterpret_cast<unsigned*>(live.start)[id]&1))continue;
        auto road=reinterpret_cast<Road*>(roads.start)[id];
        float key=v->g>v->rhs?v->rhs:v->g;
        if(key>v->cost){city14::enqueue(heap,nullptr,v,key);continue;}
        bool lower=v->g>v->rhs;
        v->g=lower?v->rhs:FLT_MAX;
        auto table=reinterpret_cast<Byte*>(word(r));
        reinterpret_cast<RouteFn>(word(table+12))(r,road.ends[d]);
        if(!lower){
            auto now=range(reinterpret_cast<Byte*>(word(r+4)),0x7c);
            if(now.has(id,28))refreshSide(r,reinterpret_cast<Road*>(now.start)[id].ends[d^1],id,d);
        }
    }
}
}
