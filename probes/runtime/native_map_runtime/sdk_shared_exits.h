#pragma once
// Inside routes18. No generation counter can prove that a live pool has
// the same costs. Share a numeric traversal plan, never a car's decision.
namespace shared {
using U=unsigned;
struct RingPlan {
    U count;
    U edges[4];
    bool matches(const Road* rows,U n,U first)const{
        if(!count || edges[0]!=first)return false;
        for(U k=0;k<count;k++){
            const U edge=edges[k],id=edge>>1;
            if(id>=n)return false;
            U next=rows[id].links[edge&1];
            if(k+1<count){
                if(next!=edges[k+1])return false;
            }else if(count<4 && next/2!=first/2)return false;
        }
        return true;
    }
};
// The common case is a complete, active through junction. Validate the
// publication, direction rules and both ends on each visit. A terminal,
// live edit or allocation in flight takes the full scalar policy below.
static U live(Byte* route,U id,U dir,U* ids,float* costs){
    Network net(route);
    if(!net.load(id,dir))return UINT_MAX;
    const U n=net.count();
    // Overlap the independent incoming columns with the head/link chase.
    _mm_prefetch(reinterpret_cast<const char*>(net.node(id,dir)),_MM_HINT_T0);
    _mm_prefetch(reinterpret_cast<const char*>(net.roads()+id),_MM_HINT_T0);
    _mm_prefetch(reinterpret_cast<const char*>(net.flags.start)+2*id,_MM_HINT_T0);
    for(U off:{0xacu,0xbcu}){
        const auto list=range(route,off);
        if(list.has(id,20))_mm_prefetch(reinterpret_cast<const char*>(list.start)+20*id,_MM_HINT_T0);
    }
    auto liveRows=range(net.graph,0x6c);
    if(!net.flags.has(n-1,2) || !net.side[0].has(n-1,16) ||
       !net.side[1].has(n-1,16) || !liveRows.has(n-1,4))return UINT_MAX;
    auto stamps=reinterpret_cast<const U*>(liveRows.start);
    _mm_prefetch(reinterpret_cast<const char*>(stamps+id),_MM_HINT_T0);
    _mm_prefetch(reinterpret_cast<const char*>(net.node(id,dir^1)),_MM_HINT_T0);
    const auto rows=net.roads();
    const U j=rows[id].ends[dir^1];
    if(j>=(net.heads.end-net.heads.start)/4 || (stamps[id]&1))return UINT_MAX;
    const U first=reinterpret_cast<const U*>(net.heads.start)[j];
    static thread_local RingPlan plans[64];
    auto& plan=plans[(first*2654435761u)>>26];
    const bool hit=plan.matches(rows,n,first);
    U edge=first;
    if(!hit)plan.count=0;
    const float current=net.node(id,dir)->g;
    bool progress=false,allowed=false;
    U back=0,used=0,lastType=UINT_MAX;
    U limit=hit?plan.count:4u;
    for(U k=0;k<limit;k++){
        const U e=hit?plan.edges[k]:edge,i=e>>1,d=e&1;
        if(i>=n){plan.count=0;return UINT_MAX;}
        const auto& row=rows[i];
        if(!hit){
            plan.edges[k]=e;
            edge=row.links[d];
            if(edge/2==first/2)limit=k+1;
        }
        if(net.oneWay(i) && d==(word(route+0x100)^1))continue;
        // Several arms usually use the same road type. Evaluate its
        // stamp, kind and route permission just once per run.
        if(row.index!=lastType){
            lastType=row.index;
            allowed=net.enabled(i);
        }
        if(!allowed)continue;
        const float cost=net.node(i,d)->g;
        if(i==id)back|=1u<<used;
        else{
            const U next=row.links[d^1]>>1;
            if(next==i || next>=n || ((stamps[i]|stamps[next])&1))return UINT_MAX;
            progress|=cost<current && cost<FLT_MAX && std::isfinite(cost);
        }
        ids[used]=e;costs[used++]=cost;
    }
    plan.count=limit;
    if(!back || !progress || !noStops(net,id))return used;
    U out=0;
    for(U k=0;k<used;k++)if(!(back&(1u<<k))){
        ids[out]=ids[k];costs[out++]=costs[k];
    }
    return out;
}
}
static unsigned candidates(Byte* route,unsigned id,unsigned dir,unsigned* ids,float* costs,bool vehicle){
    if(vehicle && !retry && inSdkCity() && ids && costs){
        unsigned n=shared::live(route,id,dir,ids,costs);
        if(n!=UINT_MAX)return n;
    }
    return scalarCandidates(route,id,dir,ids,costs,vehicle);
}

namespace shared {
extern "C" U sdk_group_vehicle_exits(const U*,U,U,U*,U*);
struct Answer {
    U ids[4];
    float costs[4];
    U n;
};
// Owner-only adapter for a single immutable field. The live selector has
// no such guarantee, so never retain an answer across its callbacks.
// A false return leaves the caller responsible for ordinary scalar work.
struct ExitBatch {
    std::vector<U> words,keys,slots;
    std::vector<Answer> rows;
    bool resolve(Byte* route,const U* incoming,U count){
        if(!trafficMode::assisted || retry || !inSdkCity() || !route || !incoming || !count)return false;
        Network net(route);
        if(!net.load(0,0))return false;
        const U n=net.count();
        if(!net.flags.has(n-1,2) || !net.side[0].has(n-1,16) || !net.side[1].has(n-1,16))return false;
        const U directed=2*n;
        U unique;
        try{
            words.resize((directed+31)/32);
            keys.resize((std::min)(directed,count));
            unique=sdk_group_vehicle_exits(incoming,count,directed,words.data(),keys.data());
            if(!unique || unique>rows.max_size())return false;
            rows.resize(unique);
            slots.resize(unique==directed?0:directed);
        }catch(const std::bad_alloc&){return false;}
        for(U i=0;i<unique;i++){
            const U e=keys[i];
            if(!slots.empty())slots[e]=i;
            auto& out=rows[i];
            out.n=candidates(route,e/2,e&1,out.ids,out.costs,true);
        }
        return true;
    }
    // Only for a key from the successful call's input.
    const Answer& operator[](U e)const{return rows[slots.empty()?e:slots[e]];}
};
}
