#pragma once
namespace sharing {
using namespace routes18;
using scale::Grid;
using sim16::put;
using verify13::setRange;
using load42::now;
using load42::Tick;
using shared::Answer;
using shared::ExitBatch;
static void compare(const Answer& a,const Answer& b){
    assert(a.n<=4 && a.n==b.n && !memcmp(a.ids,b.ids,4*a.n) && !memcmp(a.costs,b.costs,4*a.n));
}
static void verify(Grid& g,unsigned id,unsigned dir){
    Answer a{},b{};
    a.n=scalarCandidates(g.route,id,dir,a.ids,a.costs,true);
    b.n=candidates(g.route,id,dir,b.ids,b.costs,true);
    compare(a,b);
}
static void mutations(){
    Grid a(1000),b(1000);
    unsigned seed=71;
    auto random=[&](){seed=1664525u*seed+1013904223u;return seed;};
    for(unsigned i=0;i<50000;i++){
        // Same graph size, no epoch bumps. Pools, directions, live stamps,
        // adjacency and demand can all change independently between cars.
        auto& g=i&1?a:b;
        unsigned id=random()%g.n,d=(random()>>16)&1;
        const unsigned j=g.edges[id].ends[d^1];
        unsigned first=g.heads[j],edge=first;
        for(unsigned k=0;k<(i&3);k++)edge=g.edges[edge/2].links[edge&1];
        unsigned p=edge/2;
        g.nodes[id+g.n*d].g=float(i%23);
        float value;
        unsigned raw=random();
        memcpy(&value,&raw,4);
        g.nodes[p+(edge&1)*g.n].g=i%7?float(random()%31):value;
        verify(g,id,d);
        switch(i%10){
            case 0:g.flags[p]^=256;break;
            case 1:g.live[p]^=1;break;
            case 2:g.heads[j]=edge;break;
            case 3:g.edges[p].index^=1;break;
            case 4:g.loads[p*5]^=1;break;
            case 5:g.loads[5*(g.n+p)]^=1;break;
            case 6:g.route[0x38]^=1;break;
            case 7:g.stamp^=1;break;
            case 8:g.route[0x100]^=1;break;
            case 9:{
                auto& link=g.edges[p].links[edge&1];auto saved=link;
                link=i%3?edge:UINT_MAX;verify(g,id,d);link=saved;
            }
        }
        verify(g,id,d);
    }
}
static void settle(Grid& g,unsigned round=0){
    g.seed(round);
    while(g.heap->begin!=g.heap->end)frontier(g.route,nullptr,2000);
}
static std::vector<unsigned> requests(unsigned n,unsigned cars,bool scatter){
    std::vector<unsigned> q(cars);
    for(unsigned i=0;i<cars;i++){
        q[i]=unsigned(2ull*n*i/cars);
    }
    if(scatter){
        unsigned seed=131;
        for(unsigned i=cars;i>1;--i){
            seed=seed*1664525u+1013904223u;
            std::swap(q[i-1],q[seed%i]);
        }
    }
    return q;
}
static void validate(Grid& g,ExitBatch& batch,const std::vector<unsigned>& q){
    assert(batch.resolve(g.route,q.data(),unsigned(q.size())));
    for(unsigned i=0;i<q.size();i++){
        Answer r{};
        r.n=scalarCandidates(g.route,q[i]/2,q[i]&1,r.ids,r.costs,true);
        compare(r,batch[q[i]]);
    }
}
static void isolation(){
    Grid a(1000),b(1000);settle(a);settle(b);
    auto q=requests(a.n,13003,true);
    ExitBatch batch;
    validate(a,batch,q);
    for(auto& v:b.nodes)v.g=17;
    validate(b,batch,q);
    a.loads[15]=1;a.flags[67]=256;a.live[1]=1;
    validate(a,batch,q);
    auto check=[&](){assert(!batch.resolve(a.route,q.data(),unsigned(q.size())));};
    const Detour detour{a.route,0,2};
    retry=&detour;check();assert(retry==&detour);retry=nullptr;
    trafficMode::assisted=false;check();trafficMode::assisted=true;
    q.back()=UINT_MAX;check();
}
static unsigned consume(unsigned hash,const Answer& r){
    hash=hash*31+r.n;
    for(unsigned k=0;k<r.n;k++)hash=hash*31+r.ids[k]+word(&r.costs[k]);
    return hash;
}
template<bool fast> static __declspec(noinline) unsigned scan(Grid& g,const std::vector<unsigned>& q){
    unsigned hash=0;
    for(unsigned e:q){
        Answer r;
        r.n=fast?candidates(g.route,e/2,e&1,r.ids,r.costs,true):
                 scalarCandidates(g.route,e/2,e&1,r.ids,r.costs,true);
        hash=consume(hash,r);
    }
    return hash;
}
static __declspec(noinline) unsigned grouped(Grid& g,const std::vector<unsigned>& q,ExitBatch& batch){
    if(!batch.resolve(g.route,q.data(),unsigned(q.size())))return scan<true>(g,q);
    unsigned hash=0;
    for(unsigned e:q)hash=consume(hash,batch[e]);
    return hash;
}
static void sample(Grid& g,unsigned cars,bool scatter,double us,unsigned rounds){
    const auto q=requests(g.n,cars,scatter);
    ExitBatch batch;
    const unsigned distinct=(std::min)(2*g.n,cars);
    validate(g,batch,q);
    assert(batch.rows.size()==distinct);
    for(unsigned i=0;i<=rounds;i++){
        Tick times[3];
        unsigned hashes[3];
        for(unsigned j=0;j<3;j++){
            const unsigned mode=(i+j)%3;
            const auto start=now();
            hashes[mode]=mode==2?grouped(g,q,batch):mode?scan<true>(g,q):scan<false>(g,q);
            times[mode]=now()-start;
        }
        assert(hashes[0]==hashes[1] && hashes[0]==hashes[2]);
        if(i)printf("%u,%u,%u,%u,%.3f,%.3f,%.3f,%u,%u\n",g.n,cars,unsigned(scatter),i,
                    times[0]*us,times[1]*us,times[2]*us,distinct,hashes[0]);
    }
}
// One shuffled stream, independent fields. Include partition and gathering
// in the measured batch, and consume all answers in the input order.
static void pools(unsigned roads,unsigned cars,unsigned count,double us){
    const auto q=requests(roads,cars,true);
    std::vector<std::unique_ptr<Grid>> grids;
    std::vector<ExitBatch> batches(count);
    std::vector<std::vector<unsigned>> split(count);
    for(unsigned p=0;p<count;p++){
        grids.emplace_back(std::make_unique<Grid>(roads));
        settle(*grids.back(),p);
    }
    std::vector<unsigned> poolIds(cars);
    unsigned seed=7919;
    for(auto& p:poolIds){
        seed=1664525u*seed+1013904223u;
        p=unsigned((uint64_t(seed)*count)>>32);
    }
    for(unsigned round=0;round<=21;round++){
        Tick times[3];
        unsigned hashes[3]={};
        for(unsigned j=0;j<3;j++){
            const unsigned m=(round+j)%3;
            const auto start=now();
            auto& hash=hashes[m];
            if(m==2){
                for(auto& s:split)s.clear();
                for(unsigned i=0;i<cars;i++)split[poolIds[i]].push_back(q[i]);
                for(unsigned p=0;p<count;p++){
                    auto& keys=split[p];
                    assert(batches[p].resolve(grids[p]->route,keys.data(),unsigned(keys.size())));
                }
                for(unsigned i=0;i<cars;i++)hash=consume(hash,batches[poolIds[i]][q[i]]);
            }else{
                for(unsigned i=0;i<cars;i++){
                    auto r=grids[poolIds[i]]->route;
                    unsigned e=q[i];
                    Answer a;
                    a.n=m?candidates(r,e/2,e&1,a.ids,a.costs,true):
                          scalarCandidates(r,e/2,e&1,a.ids,a.costs,true);
                    hash=consume(hash,a);
                }
            }
            times[m]=now()-start;
        }
        assert(hashes[0]==hashes[1] && hashes[0]==hashes[2]);
        unsigned distinct=0;
        for(auto& b:batches)distinct+=unsigned(b.rows.size());
        if(!round){
            for(unsigned p=0;p<count;p++)validate(*grids[p],batches[p],split[p]);
        }else printf("%u,%u,%u,%u,%.3f,%.3f,%.3f,%u,%u\n",roads,cars,count,round,
                     times[0]*us,times[1]*us,times[2]*us,distinct,hashes[0]);
    }
}
struct Queue {
    std::vector<Node> nodes;
    std::vector<Node*> ptrs;
    Heap h;
    explicit Queue(unsigned n):nodes(n),ptrs(n),h{ptrs.data(),ptrs.data(),ptrs.data()+n}{}
    void fill(unsigned seed,unsigned mask){
        for(auto& v:nodes){
            seed=1664525u*seed+1013904223u;
            city14::enqueue(&h,nullptr,&v,float((seed>>8)&mask));
        }
    }
    template<bool fast> __declspec(noinline) Tick drain(std::vector<unsigned>& order){
        auto start=now();
        unsigned i=0;
        while(h.begin!=h.end){
            auto v=*h.begin;
            order[i++]=unsigned(v-nodes.data());
            if constexpr(fast)owner46::popRoot(&h,v);else eraseAt(&h,v,0);
        }
        return now()-start;
    }
};
static int queues(){
    setvbuf(stdout,nullptr,_IONBF,0);
    InterlockedExchangePointer(&sdkTerrain,state);
    LARGE_INTEGER freq;QueryPerformanceFrequency(&freq);
    const double us=1.e6/freq.QuadPart;
    for(unsigned mask:{0u,7u,65535u}){
        Queue a(2049),b(2049);
        a.fill(91,mask);b.fill(91,mask);
        a.nodes[17].cost=b.nodes[17].cost=NAN;
        while(a.h.begin!=a.h.end){
            auto va=*a.h.begin,vb=*b.h.begin;
            assert(va-a.nodes.data()==vb-b.nodes.data());
            eraseAt(&a.h,va,0);owner46::popRoot(&b.h,vb);
            assert(a.h.end-a.h.begin==b.h.end-b.h.begin);
            assert(!memcmp(a.nodes.data(),b.nodes.data(),a.nodes.size()*sizeof(Node)));
            for(unsigned i=0;i<unsigned(a.h.end-a.h.begin);i++)
                assert(a.ptrs[i]-a.nodes.data()==b.ptrs[i]-b.nodes.data());
        }
    }
    puts("nodes,round,scalar_us,root_us");
    for(unsigned n:{128u,1024u,8192u,65536u,262144u}){
        Queue q(n);
        std::vector<unsigned> a(n),b(n);
        for(unsigned i=0;i<=21;i++){
            Tick t[2];
            for(unsigned j=0;j<2;j++){
                const unsigned m=j^(i&1);
                q.fill(i+13,65535);
                t[m]=m?q.drain<true>(b):q.drain<false>(a);
            }
            assert(a==b);
            if(i)printf("%u,%u,%.3f,%.3f\n",n,i,t[0]*us,t[1]*us);
        }
    }
    return 0;
}
static int run(bool mixed=false){
    setvbuf(stdout,nullptr,_IONBF,0);
    turnManager[12]=unsigned(turnNode);turnNode[4]=0;
    routes18::manager=permissionOwner;
    loadtest::mock(routes18::returnAllowed,permissionAt);
    owner46::retailSet=true;
    InterlockedExchangePointer(&sdkTerrain,state);
    trafficMode::assisted=true;
    LARGE_INTEGER freq;QueryPerformanceFrequency(&freq);
    const double us=1.e6/freq.QuadPart;
    if(mixed){
        puts("roads,cars,pools,round,scalar_us,shared_us,batch_us,distinct,hash");
        for(unsigned p:{1u,4u,16u,64u}){
            pools(1000,40000,p,us);
            pools(16000,160000,p,us);
        }
        return 0;
    }
    mutations();isolation();
    puts("roads,cars,shuffled,round,scalar_us,shared_us,batch_us,distinct,hash");
    for(unsigned n:{1000u,16000u,64000u}){
        Grid g(n);settle(g);
        for(unsigned i=0;i<2*g.n;i++)verify(g,i>>1,i&1);
        for(bool scatter:{false,true}){
            for(unsigned c:{10000u,40000u,160000u,640000u,1024000u}){
                if(c==1024000 && n==16000)continue;
                sample(g,c,scatter,us,21);
            }
        }
    }
    return 0;
}
}
