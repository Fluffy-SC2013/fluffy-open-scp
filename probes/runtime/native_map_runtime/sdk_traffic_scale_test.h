#pragma once
// Detached x86 simulation. One complete bidirectional field, one exit query
// and one 10-sample inverse arc length per agent. No game or save access.
namespace scale {
using sim16::put;
using verify13::setRange;
using load42::now;
using load42::Tick;
using namespace routes18;
struct Curve { unsigned distances[10]; float length; };
struct Grid {
    Byte route[0x120]={},graph[0x140]={},types[24]={};
    unsigned table[4]={0,0,0,unsigned(&junctionUpdate)},stamp=0;
    road_edit::Range cost[2];
    unsigned n;
    std::vector<unsigned> heads,live,loads;
    std::vector<unsigned short> flags;
    std::vector<Road> edges;
    std::vector<float> penalty,travel;
    std::vector<Curve> curves;
    std::vector<Node> nodes;
    std::vector<Node*> queue;
    Heap* heap=reinterpret_cast<Heap*>(route+0x58);
    explicit Grid(unsigned count):n(count),live(n),loads(10*n),flags(n),edges(n),
        penalty(n),travel(2*n),curves(n),nodes(2*n),queue(2*n+16){
        const unsigned width=(std::max)(2u,unsigned(std::sqrt(n*.5)));
        std::vector<std::vector<unsigned>> fan(n+1);
        unsigned k=0;
        auto connect=[&](unsigned a,unsigned b){
            edges[k].ends[0]=a;edges[k].ends[1]=b;
            fan[a].push_back(2*k);fan[b].push_back(2*k+1);
            float last=0,sum=0;
            for(unsigned j=1;j<=10;++j){
                float t=j*.1f,y=float(10+k%57)*t*(1.f-t),dx=float(8+k%11);
                sum+=std::sqrt(dx*dx+(last-y)*(last-y));last=y;
                curves[k].distances[j-1]=word(&sum);
            }
            curves[k].length=sum;
            penalty[k]=float(k%3)*.25f;
            travel[k]=sum/float(6+k%11);travel[k+n]=sum/float(7+k%9);
            ++k;
        };
        for(unsigned i=0;k<n;++i){
            if(i>=width)connect(i-width,i);
            if(k<n && i%width)connect(i-1,i);
        }
        for(auto& f:fan){
            if(f.empty())break;
            assert(f.size()<=4);
            heads.push_back(f[0]);
            for(unsigned j=0;j<f.size();++j)edges[f[j]/2].links[f[j]&1]=f[(j+1)%f.size()];
        }
        *heap={queue.data(),queue.data(),queue.data()+queue.size()};
        put(route,unsigned(table));put(route+4,unsigned(graph));put(route+0x38,1u);
        setRange(graph,0x7c,edges.data(),28*n);setRange(graph,0x90,penalty.data(),4*n);
        setRange(graph,0x6c,live.data(),4*n);setRange(graph,0xc0,&stamp,4);
        setRange(graph,0xd0,types,24);setRange(graph,0x130,heads.data(),4*unsigned(heads.size()));
        setRange(route,0xec,flags.data(),2*n);
        for(unsigned d=0;d<2;++d){
            setRange(route,0xac+16*d,loads.data()+5*n*d,20*n);
            setRange(route,0xcc+16*d,nodes.data()+n*d,16*n);
            setRange(reinterpret_cast<Byte*>(&cost[d]),0,travel.data()+n*d,4*n);
            put(route+8+4*d,unsigned(&cost[d]));
        }
        InterlockedIncrement(&meshEpoch);
    }
    void seed(unsigned round){
        heap->end=heap->begin;
        std::fill(nodes.begin(),nodes.end(),Node{0,-1,FLT_MAX,FLT_MAX});
        std::fill(loads.begin(),loads.end(),0u);
        for(unsigned i=0;i<8;++i){
            unsigned id=(round*97+i*n/8)%n;
            loads[5*id]=15+i;
            assert(solve(route,edges[id].ends[1],id,0));
        }
    }
    unsigned agents(unsigned count,unsigned round){
        unsigned hash=0;
        for(unsigned i=0;i<count;i++){
            unsigned id=(i*7919u+round*97u)%n,dir=(i/7)&1;
            unsigned ids[4];float costs[4];
            unsigned used=candidates(route,id,dir,ids,costs,trafficMode::assisted);
            assert(used && used<=4);
            unsigned best=0;
            for(unsigned j=1;j<used;++j)if(costs[j]<costs[best])best=j;
            float t,over;
            const auto& c=curves[id];
            const float d=c.length*float((i*71u+round)%1024)/1024.f;
            assert(vehicles30::motion48::inlineAdvanceCurve(c.distances,dir,d,&t,&over));
            assert(t>=0 && t<=1.00001f && !over);
            hash=hash*31+ids[best]+word(&t)+word(&costs[best]);
        }
        return hash;
    }
};
// Stress the same production heap on graphs larger than the transfer
// arena. A local slowdown changes both approaches to an actual road.
static void growth(Session& s,unsigned n,double us){
    Grid g(n);
    auto& ledger=s.memory->ledger;
    std::vector<Tick> slices;
    auto drain=[&](){
        Tick elapsed=0;
        while(g.heap->begin!=g.heap->end){
            const auto pops=ledger.local;
            auto begin=now();
            frontier(g.route,nullptr,2000);
            const auto t=now()-begin;
            assert(ledger.local>pops && ledger.local-pops<=2000);
            slices.push_back(t);elapsed+=t;
        }
        return elapsed;
    };
    trafficMode::assisted=true;
    g.seed(0);
    const auto full=drain();
    for(auto& v:g.nodes)assert(v.rank==-1 && v.g==v.rhs);
    const unsigned turns=unsigned(slices.size());
    assert(turns==n/1000);
    std::sort(slices.begin(),slices.end());
    auto p50=slices[(turns-1)/2],p95=slices[(turns*95+99)/100-1],worst=slices.back();
    auto base=g.nodes;
    if(n<=traffic37::ownerRoads){
        // Removing a sink produces a cascade of rising costs. Compare
        // both direction arrays and every pending heap pointer mid-wave.
        const auto loads=g.loads;
        std::vector<Node> reference;
        std::vector<Node*> order;
        for(bool assisted:{false,true}){
            trafficMode::assisted=assisted;
            demandUpdate(g.route,nullptr,0,0,-15);
            frontier(g.route,nullptr,113);
            if(!assisted){
                reference=g.nodes;order.assign(g.heap->begin,g.heap->end);
            }else{
                assert(!memcmp(g.nodes.data(),reference.data(),32*n));
                assert(std::equal(order.begin(),order.end(),g.heap->begin,g.heap->end));
            }
            std::copy(base.begin(),base.end(),g.nodes.begin());
            std::copy(loads.begin(),loads.end(),g.loads.begin());
            g.heap->end=g.heap->begin;
            put(g.route+0x30,0u);
        }
    }
    for(unsigned i=0;i<32;i++){
        unsigned id=(i*7919+31)%n;
        const auto prior=g.travel[id];
        auto change=[&](float value){
            g.travel[id]=value;
            const auto old=ledger.local;
            const auto begin=now();
            junctionUpdate(g.route,nullptr,g.edges[id].ends[0]);
            pairUpdate(g.route,nullptr,id);
            drain();
            auto t=now()-begin;
            return std::make_pair(t,ledger.local-old);
        };
        auto delay=change(prior*4.f),restore=change(prior);
        if(!i || i==31){
            for(unsigned j=0;j<2*n;j++){
                const auto& v=g.nodes[j];
                assert(v.rank==-1 && v.g==base[j].g && v.rhs==base[j].rhs);
            }
        }
        printf("%u,%u,%.3f,%u,%.3f,%.3f,%.3f,%.3f,%u,%.3f,%u\n",n,i,full*us,turns,
               p50*us,p95*us,worst*us,delay.first*us,unsigned(delay.second),restore.first*us,unsigned(restore.second));
    }
}
static int runGrowth(const wchar_t* file){
    setvbuf(stdout,nullptr,_IONBF,0);
    auto s=start(file);
    turnManager[12]=unsigned(turnNode);turnNode[4]=0;
    routes18::manager=permissionOwner;
    loadtest::mock(routes18::returnAllowed,permissionAt);
    owner46::retailSet=true;
    InterlockedExchangePointer(&sdkTerrain,state);
    LARGE_INTEGER freq;QueryPerformanceFrequency(&freq);
    puts("roads,round,full_us,slices,p50_us,p95_us,max_us,delay_us,delay_pops,restore_us,restore_pops");
    for(unsigned n:{1000u,4000u,16000u,64000u,128000u,256000u,512000u,1024000u})
        growth(*s,n,1.e6/freq.QuadPart);
    retire();clearGraphs();
    return 0;
}
struct Trial {
    Tick first=0,total=0,agents=0,worst=0;
    unsigned slices=0,hash=0,local=0,calls=0;
};
static void measure(Session& s,unsigned n,unsigned cars,double us){
    Grid g(n);
    auto& ledger=s.memory->ledger;
    std::vector<Node> expected,partial;
    std::vector<Node*> order;
    for(unsigned round=0;round<=32;++round){
        Trial trials[3];
        for(unsigned pair=0;pair<3;++pair){
            unsigned mode=(pair+round)%3;
            trafficMode::assisted=mode!=0;
            auto& t=trials[mode];
            g.seed(round);
            if(mode==2)InterlockedExchange(&traffic37::enabled,0);
            const auto old=ledger.local,before=ledger.calls;
            while(g.heap->end!=g.heap->begin){
                auto begin=now();
                frontier(g.route,nullptr,2000);
                auto elapsed=now()-begin;
                t.total+=elapsed;t.worst=(std::max)(t.worst,elapsed);
                if(!t.slices++){
                    t.first=elapsed;
                    if(!pair){
                        partial=g.nodes;order.assign(g.heap->begin,g.heap->end);
                    }else{
                        assert(!memcmp(g.nodes.data(),partial.data(),32*n));
                        assert(unsigned(g.heap->end-g.heap->begin)==order.size());
                        assert(std::equal(order.begin(),order.end(),g.heap->begin));
                    }
                }
                assert(t.slices<=n/100+10);
            }
            t.local=unsigned(ledger.local-old);t.calls=unsigned(ledger.calls-before);
            if(mode==2)InterlockedExchange(&traffic37::enabled,1);
            if(!pair)expected=g.nodes;
            else assert(!memcmp(g.nodes.data(),expected.data(),32*n));
            if(mode!=2){
                auto begin=now();
                t.hash=g.agents(cars,round);t.agents=now()-begin;
            }
        }
        if(!round)continue;
        for(unsigned mode=0;mode<3;++mode){
            auto& t=trials[mode];
            assert(t.slices==trials[0].slices);
            printf("%u,%u,%u,%u,%.3f,%.3f,%.3f,%.3f,%u,%u,%u,%u\n",n,cars,round,mode,
                   t.first*us,t.total*us,t.worst*us,t.agents*us,t.slices,t.local,t.calls,t.hash);
        }
    }
}
static int run(const wchar_t* file){
    _set_error_mode(_OUT_TO_STDERR);
    setvbuf(stdout,nullptr,_IONBF,0);
    auto s=start(file);
    turnManager[12]=unsigned(turnNode);turnNode[4]=0;
    routes18::manager=permissionOwner;
    loadtest::mock(routes18::returnAllowed,permissionAt);
    owner46::retailSet=true;
    InterlockedExchangePointer(&sdkTerrain,state);
    LARGE_INTEGER freq;QueryPerformanceFrequency(&freq);
    puts("roads,cars,round,mode,first_us,drain_us,worst_us,agents_us,slices,local,calls,checksum");
    for(unsigned n:{1000u,2000u,4000u,8000u,16000u,32000u,64000u})
        measure(*s,n,n*10,1.e6/freq.QuadPart);
    for(unsigned n:{1000u,4000u,16000u})measure(*s,n,n==1000?40000:10000,1.e6/freq.QuadPart);
    retire();clearGraphs();
    return 0;
}
}
