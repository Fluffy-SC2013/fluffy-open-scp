#pragma once
// Read-only adapter for a quiescent EA-layout route. No allocation, callbacks,
// ownership changes or cross-thread pointers. The caller supplies the matching
// topology and turn policy, and must exclude edits until commit or cancellation.
namespace route_transfer {
using city12::road_edit::range;
using city12::road_edit::Range;
struct Source {
    routes18::Network net;
    Range demand[2]={},travel[2]={};
    unsigned depth=0;
    explicit Source(Byte* route):net(route){}
    bool inspect(unsigned count){
        if(!count || count>262144 || !net.load(0,0) || net.count()!=count ||
           !net.flags.has(count-1,2))return false;
        auto r=net.route;
        auto live=range(net.graph,0x6c);
        auto h=reinterpret_cast<city12::Heap*>(r+0x58);
        if(!live.has(count-1,4) || !city12::valid(h))return false;
        depth=(unsigned(h->end)-unsigned(h->begin))/4;
        if(depth>count*2 || (depth && unsigned(h->begin)<65536))return false;
        for(unsigned d=0;d<2;++d){
            auto ptr=reinterpret_cast<Byte*>(word(r+8+d*4));
            if(!ptr)return false;
            travel[d]=range(ptr,0);
            demand[d]=range(r,0xac+d*16);
            if(!travel[d].has(count-1,4) || !demand[d].has(count-1,20) ||
               !net.side[d].validFor(16) || net.side[d].end-net.side[d].start!=count*16)return false;
        }
        if(net.side[0].start<net.side[1].end && net.side[1].start<net.side[0].end)return false;
        unsigned found=0;
        for(unsigned i=0;i<count;++i){
            // One-way reversal and disabled segments have native side effects.
            // No partial admission or renumbering of the remaining links.
            if((reinterpret_cast<unsigned*>(live.start)[i]&1) || net.oneWay(i) || !net.enabled(i))return false;
            for(unsigned d=0;d<2;++d){
                auto v=net.node(i,d);
                float cost=reinterpret_cast<float*>(travel[d].start)[i];
                if(!std::isfinite(v->cost) || !std::isfinite(v->g) || !std::isfinite(v->rhs) ||
                   !(cost>=0 && cost<=1e15f) || reinterpret_cast<unsigned*>(demand[d].start)[i*5]>INT_MAX)return false;
                if(v->rank==-1)continue;
                // Compare pointer identities without ever dereferencing a queue entry.
                if(unsigned(v->rank)>=depth || h->begin[v->rank]!=v)return false;
                ++found;
            }
        }
        return found==depth;
    }
    void inputs(unsigned id,unsigned* dst)const{
        unsigned i=id/2,d=id&1;
        dst[0]=word(reinterpret_cast<Byte*>(travel[d].start)+i*4);
        dst[1]=reinterpret_cast<unsigned*>(demand[d].start)[5*i];
        dst[2]=!net.route[0x104] && reinterpret_cast<Byte*>(net.flags.start)[2*i]==1?3u:1u;
    }
};
}
