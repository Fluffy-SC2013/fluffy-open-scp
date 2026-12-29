#pragma once
// cPathRouteInfo retail directional graph, EA 89EE20..89F6B3.
namespace routes18 {
#include "sdk_frontier_batch.h"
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
// A normal junction changes rhs and queue ranks only. Share its outgoing
// costs across approaches, then publish in the exact original edge order.
// One-way reversal mutates g and therefore stays on the sequential path.
struct Approach {Arc arc;float base,current;int demand;};
static_assert(sizeof(Approach)==24 && sizeof(Relaxed)==12);
extern "C" bool sdk_junction(const Approach*,unsigned,bool,Relaxed*);
static unsigned gatherRows(Network& net,Heap* heap,const unsigned* edges,unsigned n,Approach* rows,Node** nodes){
    auto r=net.route;
    Range travel[2],lists[2];
    auto penalties=range(net.graph,0x90);
    for(unsigned d=0;d<2;++d){
        auto ptr=reinterpret_cast<Byte*>(word(r+8+4*d));
        if(!ptr)return 0;
        travel[d]=range(ptr,0);
        lists[d]=range(r,0xac+d*16);
    }
    unsigned used=0,ids[4]={};
    for(unsigned k=0;k<n;++k){
        unsigned id=edges[k]>>1,d=edges[k]&1,in=d^1;
        if(!net.segments.has(id,28))return 0;
        if(!net.enabled(id))continue;
        if(!net.flags.has(id,2) || net.oneWay(id) || !net.side[0].has(id,16) ||
           !net.side[1].has(id,16) || !penalties.has(id,4) || !lists[in].has(id,20) ||
           !travel[0].has(id,4) || !travel[1].has(id,4))return 0;
        for(unsigned a=0;a<used;a++)if(ids[a]==id)return 0;
        auto demand=int(reinterpret_cast<unsigned*>(lists[in].start)[5*id]);
        if(!demand && !r[0x104] && reinterpret_cast<Byte*>(net.flags.start)[2*id]==1){
            if(!lists[d].has(id,20))return 0;
            demand=int(reinterpret_cast<unsigned*>(lists[d].start)[5*id]);
        }
        auto node=net.node(id,in);
        if(node->rank>=0 && (unsigned(node->rank)>=unsigned(heap->end-heap->begin)
            || heap->begin[node->rank]!=node))return 0;
        ids[used]=id; nodes[used]=node;
        rows[used++]={{reinterpret_cast<float*>(travel[d].start)[id],
            reinterpret_cast<float*>(penalties.start)[id],net.node(id,d)->g},
            reinterpret_cast<float*>(travel[in].start)[id],node->g,demand};
    }
    return used;
}
#ifdef OPENSCP_TRAFFIC64
#include "sdk_pending64.h"
#endif
static bool batchJunction(Network& net,unsigned j,const unsigned* edges,unsigned n){
    if(n<2 || n>4)return false;
    auto r=net.route;
    auto routeManager=manager();
    if(!routeManager)return false;
    const bool reverse=returnAllowed(routeManager,j);
    // Recheck after the native query. Storage may have moved on a road edit.
    Network live(r);
    unsigned currentEdges[4];
    if(!live.load(0,0) || live.exits(j,currentEdges)!=n ||
       memcmp(edges,currentEdges,n*sizeof(unsigned)))return false;
    net=live;
    auto heap=reinterpret_cast<Heap*>(r+0x58);
    if(!valid(heap) || unsigned(heap->limit)-unsigned(heap->end)<4*n ||
       unsigned(heap->end)-unsigned(heap->begin)>0x4000000-4*n)return false;
    Node* nodes[4]={};
    Approach rows[4]={};
    unsigned used=gatherRows(net,heap,edges,n,rows,nodes);
    if(used<2)return false;
    Relaxed out[4]={};
#if defined(OPENSCP_TRAFFIC64) && defined(OPENSCP_INDEPENDENT_OWNER)
    if(!consumePending(j,rows,used,reverse,out))
#endif
    {
        if(!sdk_junction(rows,used,reverse,out))return false;
    }
    for(unsigned k=0;k<used;++k)commitCost(heap,nodes[k],out[k]);
    return true;
}
static void __fastcall junctionUpdate(Byte* r,void*,unsigned j){
    Network net(r);
    if(!inSdkCity() || !net.load(0,0) || !net.heads.has(j,4))return junctionStock(r,j);
    unsigned edges[4];
    unsigned n=currentBatch?currentBatch->read(net.roads(),net.count(),
        reinterpret_cast<unsigned*>(net.heads.start)[j],edges):0;
    if(!n)n=net.exits(j,edges);
    if(n>=2){
        if(batchJunction(net,j,edges,n))return;
        net=Network(r);
        if(!net.load(0,0) || !net.heads.has(j,4))return junctionStock(r,j);
        n=net.exits(j,edges);
    }
    for(unsigned k=0;k<n;k++){
        unsigned id=edges[k]>>1,dir=(edges[k]&1)^1;
        if(net.side[dir].has(id,16))_mm_prefetch(reinterpret_cast<const char*>(net.node(id,dir)),_MM_HINT_T0);
    }
    for(unsigned k=0;k<n;k++){
        unsigned id=edges[k]>>1;
        if(net.enabled(id))refreshSide(r,j,id,(edges[k]&1)^1);
    }
}
#ifdef OPENSCP_TRAFFIC64
#include "sdk_owner46.h"
#ifdef OPENSCP_INDEPENDENT_OWNER
#include "sdk_batch39.h"
#endif
#endif
// Preserve the native iteration budget, including discarded or re-keyed nodes.
// No graph pointer survives a virtual call.
static void __fastcall frontier(Byte* r,void*,int budget){
    if(!inSdkCity())return budgetStock(r,budget);
#ifdef OPENSCP_TRAFFIC64
    traffic37::settlement::Debit debit;
#endif
    auto fallback=[&](){
#ifdef OPENSCP_TRAFFIC64
        debit.opaque=true;
#endif
        budgetStock(r,budget);
    };
    auto heap=reinterpret_cast<Heap*>(r+0x58);
    FrontierBatch batch;
    unsigned stripe=0;
#ifdef OPENSCP_TRAFFIC64
    unsigned prefix=0;
    // Retail 0x71edb0 (DoSimulatePools Pass 2) passes budget=2000 (0x7d0).
    // With retailSet bulk permissions enabled, execute up to 4000 pops in ONE
    // IPC transaction; otherwise chunk into <= 1000-pop slices.
    auto runOwner46=[&](bool markWhole)->bool{
        bool any=false;
        const int cap=owner46::retailSet?4000:1000;
        while(budget>0 && valid(heap) && heap->begin!=heap->end){
            const int slice=(std::min)(budget,cap);
            traffic37::U used=0;
            if(!owner46::turn(r,heap,slice,debit,&used))break;
            any=true;
            budget-=int(used);
            if(heap->begin==heap->end)break;
        }
        if(any && (budget<=0 || !valid(heap) || heap->begin==heap->end)){
            if(markWhole)debit.whole=true;
            return true;
        }
        return false;
    };
#ifdef OPENSCP_INDEPENDENT_OWNER
    PendingScope pending;
    const int originalBudget=budget;
    if(owner46::legacyReplay){
        if(originalBudget==1000)budget-=int(batch39::take(r,heap));
    }else
#endif
    {
        if(valid(heap) && heap->begin!=heap->end && ReadAcquire(&traffic37::enabled)){
            unsigned roads=0;
            if(trafficMode::assisted && owner46::retailSet){
                const auto side=range(r,0xcc);
                if(side.validFor(16))roads=(side.end-side.start)/16;
            }
            prefix=localStart(request,unsigned(heap->end-heap->begin),budget,roads);
        }
        if(!prefix && runOwner46(true))return;
    }
#endif
    while(budget>0){
        if(!valid(heap))return fallback();
        if(heap->begin==heap->end)return;
#ifdef OPENSCP_TRAFFIC64
        // A shallow queue can fan out. Transfer its current exact heap once,
        // after the local prefix. On failure continue with the same suffix.
        if(prefix && stripe==prefix && runOwner46(false))return;
        // Stop exactly at the handoff boundary. A rejected handoff leaves
        // this owner the remaining budget, never a second full turn.
        if(!stripe || stripe==prefix || !(stripe&7)){
            unsigned limit=prefix>stripe?prefix-stripe:unsigned(budget);
            unsigned consumed=owner46::lowerRun(r,heap,limit);
            if(consumed){
                stripe+=consumed;debit.local+=consumed;budget-=int(consumed);
                continue;
            }
        }
#endif
#if defined(OPENSCP_TRAFFIC64) && defined(OPENSCP_INDEPENDENT_OWNER)
        if(stripe==8)pending.allow=false;
#endif
        if(!(stripe++&7))batch.gather(r,*heap,budget);
        auto v=*heap->begin;
        road_edit::Directions sides(r);
        if(!sides.valid())return fallback();
        unsigned d=0,id=0;
        for(;d<2;d++){
            auto side=sides.side[d];
            unsigned offset=unsigned(v)-side.start;
            if(offset<side.end-side.start && !(offset&15)){id=offset/16;break;}
        }
        if(d==2)return fallback();
        auto graph=reinterpret_cast<Byte*>(word(r+4));
        if(!graph)return fallback();
        auto live=range(graph,0x6c),roads=range(graph,0x7c);
        if(!live.validFor(4) || !roads.has(id,28))return fallback();
        eraseAt(heap,v,0);
        --budget;
#ifdef OPENSCP_TRAFFIC64
        ++debit.local;
#endif
        if(!live.has(id,4))continue;
        const unsigned stamp=reinterpret_cast<unsigned*>(live.start)[id];
        if(stamp&1)continue;
        auto road=reinterpret_cast<Road*>(roads.start)[id];
        float key=v->g>v->rhs?v->rhs:v->g;
        if(key>v->cost){city14::enqueue(heap,nullptr,v,key);continue;}
        bool lower=v->g>v->rhs;
        v->g=lower?v->rhs:FLT_MAX;
        const unsigned version=routeEpoch();
        auto table=reinterpret_cast<Byte*>(word(r));
        {
            BatchScope scope(batch);
            reinterpret_cast<RouteFn>(word(table+12))(r,road.ends[d]);
        }
        if(!inSdkCity() || version!=routeEpoch() || word(r+4)!=unsigned(graph))return;
        if(!lower){
            auto current=range(graph,0x6c);
            if(!current.has(id,4) ||
               reinterpret_cast<unsigned*>(current.start)[id]!=stamp)continue;
            auto now=range(graph,0x7c);
            if(now.has(id,28))refreshSide(r,reinterpret_cast<Road*>(now.start)[id].ends[d^1],id,d);
        }
    }
#if defined(OPENSCP_TRAFFIC64) && defined(OPENSCP_INDEPENDENT_OWNER)
    if(owner46::legacyReplay && inSdkCity() && ReadAcquire(&traffic37::enabled)){
        if(originalBudget==1000)batch39::offer(r,heap);
        if(stripe>=8)offerPending(r,heap);
    }
#endif
}
}
