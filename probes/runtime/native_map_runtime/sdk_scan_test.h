#pragma once
// Standalone tests only. Keep the 35-EA scalar loop as the oracle.
namespace verifyScan36 {
using namespace destinations35;
static unsigned scalar(unsigned n,city12::road_edit::Range roads,city12::road_edit::Range rows,city12::road_edit::Range nodes,const Sinks& sinks){
    for(unsigned id=0;id<n;++id){
        auto row=reinterpret_cast<Byte*>(rows.start+id*20);
        if((word(reinterpret_cast<Byte*>(roads.start+id*4))&1) || int(word(row))<=0 ||
           word(reinterpret_cast<Byte*>(nodes.start+id*16+8))==0x7f7fffff)continue;
        auto entries=range(row,4);
        if(entries.start!=entries.end && sinks.accepts(entries))return id;
    }
    return n;
}
static city12::road_edit::Range span(void* p,unsigned bytes){return {unsigned(p),unsigned(p)+bytes,unsigned(p)+bytes};}
static void run(bool timing){
    unsigned seed=36;
    auto next=[&](){seed=1664525u*seed+1013904223u;return seed;};
    Sinks sinks{2};
    unsigned pair[]={0,1},bad[]={0,2};
    const auto good=span(pair,8),invalid=span(bad,8);
    for(unsigned n:{0u,1u,7u,8u,9u,15u,16u,17u,63u,257u,1024u,8191u,32768u}){
        std::vector<unsigned> capacity(n*5),live(n),distance(n*4);
        city12::road_edit::Range rows=span(capacity.data(),20*n),roads=span(live.data(),4*n),nodes=span(distance.data(),16*n);
        for(unsigned round=0;round<128;++round){
            for(unsigned i=0;i<n;i++){
                unsigned bits=next()>>8;
                live[i]=(bits>>12)&1;
                distance[i*4+2]=(bits&2048)?0:0x7f7fffff;
                capacity[i*5]=(bits&7)?0:((bits&8)?UINT_MAX:1);
                memcpy(&capacity[i*5+1],bits&16?&good:&invalid,12);
            }
            unsigned limit=round<64?n:next()%(n+1);
            assert(scalar(limit,roads,rows,nodes,sinks)==firstReachable(limit,roads,rows,nodes,sinks));
        }
        if(!timing || n<1024)continue;
        std::fill(live.begin(),live.end(),0);
        std::fill(distance.begin(),distance.end(),0);
        for(unsigned hit:{0u,n/2,n-1,n}){
            std::fill(capacity.begin(),capacity.end(),0);
            if(hit<n){
                capacity[hit*5]=1;
                memcpy(&capacity[hit*5+1],&good,12);
            }
            LARGE_INTEGER freq;
            QueryPerformanceFrequency(&freq);
            for(unsigned k=0;k<22;k++){
                const bool optimized=((k^(k>>1))&1)!=0;
                auto volatile fn=optimized?firstReachable:scalar;
                unsigned repeats=(std::max)(512u,8000000u/(hit+32));
                unsigned sum=0;
                LARGE_INTEGER a,b;
                QueryPerformanceCounter(&a);
                for(unsigned i=0;i<repeats;i++)sum+=fn(n,roads,rows,nodes,sinks);
                QueryPerformanceCounter(&b);
                assert(sum==hit*repeats);
                if(k>=2)printf("%u,%u,%u,%.3f\n",n,hit,optimized?36u:35u,
                    double(b.QuadPart-a.QuadPart)*1e9/double(freq.QuadPart)/repeats);
            }
        }
    }
    if(!timing)puts("PASS SDK36 destination scan 1664 differential trials, sparse, blocked, invalid, partial tail");
}
}
