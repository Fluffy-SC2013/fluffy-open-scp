// Independent x86 owner. No game handles, runtime installation or process inspection.
#include <initializer_list>
#ifdef NDEBUG
#error Replay needs its assertions
#endif
namespace replay64 {
using namespace city12;
using verify13::setRange;
using sim16::put;
using Words=std::vector<unsigned>;
static_assert(sizeof(void*)==4);
static unsigned bits(float v){return word(&v);}
struct Pipe {
    unsigned epoch=0,seq=0;
    void transfer(bool send,void* p,unsigned bytes){
        auto data=static_cast<Byte*>(p);
        while(bytes){
            DWORD done=0;
            auto ok=send?WriteFile(GetStdHandle(STD_OUTPUT_HANDLE),data,bytes,&done,nullptr):
                         ReadFile(GetStdHandle(STD_INPUT_HANDLE),data,bytes,&done,nullptr);
            if(!ok || !done)ExitProcess(9);
            bytes-=done;data+=done;
        }
    }
    template<class Send>
    Words stream(unsigned op,unsigned bytes,Send send,bool reject=false,unsigned prior=0){
        unsigned header[]={0x34365452,op,prior?prior:epoch,1,++seq,2,bytes};
        transfer(true,header,sizeof(header));
        send();
        unsigned reply[7];
        transfer(false,reply,sizeof(reply));
        assert(reply[0]==header[0] && reply[1]==unsigned(reject) && !memcmp(reply+2,header+2,16));
        assert(reply[6]<=20*1024*1024 && !(reply[6]&3));
        Words out(reply[6]/4);
        transfer(false,out.data(),reply[6]);
        return out;
    }
    Words request(unsigned op,const Words& payload,bool reject=false,unsigned prior=0){
        unsigned bytes=unsigned(payload.size()*4);
        return stream(op,bytes,[&]{transfer(true,const_cast<unsigned*>(payload.data()),bytes);},reject,prior);
    }
};
static bool __fastcall allowed(void*,void*,unsigned){return false;}
static void differential(Pipe& pipe){
    constexpr unsigned width=12,N=width*width,M=2*width*(width-1);
    Byte route[0x120]={},graph[0x140]={},lists[2][20*M]={},types[24]={};
    unsigned table[4]={0,0,0,unsigned(&routes18::junctionUpdate)},stamp=0,live[M]={};
    unsigned short flags[M]={};
    float penalties[M]={},travel[2][M]={};
    Node nodes[2][M]={};
    Node* queue[2*M+16]={};
    Road roads[M]={};
    unsigned heads[N],count=0;
    std::vector<Words> fan(N);
    auto connect=[&](unsigned a,unsigned b){
        auto& road=roads[count];
        road.ends[0]=a;road.ends[1]=b;
        fan[a].push_back(count*2);fan[b].push_back(count*2+1);
        ++count;
    };
    for(unsigned i=0;i<N;i++){
        if(i%width+1<width)connect(i,i+1);
        if(i+width<N)connect(i,i+width);
    }
    for(unsigned i=0;i<N;i++){
        auto& f=fan[i];heads[i]=f[0];
        for(unsigned j=0;j<f.size();j++)roads[f[j]/2].links[f[j]&1]=f[(j+1)%f.size()];
    }
    assert(count==M);
    auto heap=reinterpret_cast<Heap*>(route+0x58);
    *heap={queue,queue,queue+_countof(queue)};
    put(route,unsigned(table));put(route+4,unsigned(graph));put(route+0x38,1u);
    setRange(graph,0x7c,roads,sizeof(roads));setRange(graph,0x90,penalties,sizeof(penalties));
    setRange(graph,0x6c,live,sizeof(live));setRange(graph,0xc0,&stamp,4);
    setRange(graph,0xd0,types,24);setRange(graph,0x130,heads,sizeof(heads));
    setRange(route,0xec,flags,sizeof(flags));
    road_edit::Range cost[2];
    for(unsigned d=0;d<2;d++){
        setRange(route,0xac+d*16,lists[d],20*M);
        setRange(route,0xcc+d*16,nodes[d],16*M);
        setRange(reinterpret_cast<Byte*>(&cost[d]),0,travel[d],4*M);
        put(route+8+4*d,unsigned(&cost[d]));
        for(auto& v:nodes[d])v={0,-1,FLT_MAX,FLT_MAX};
    }
    InterlockedExchangePointer(&sdkTerrain,state);
    InterlockedIncrement(&meshEpoch);
    routes18::manager=verify18::owner;loadtest::mock(routes18::returnAllowed,allowed);
    Words world={M,N,2,1<<20,0},pool={0};
    for(unsigned i=0;i<M;i++){
        auto& r=roads[i];
        penalties[i]=float(i%3)*0.25f;
        world.insert(world.end(),{r.ends[0],r.ends[1],r.links[0],r.links[1],bits(penalties[i])});
        for(unsigned d=0;d<2;d++){
            travel[d][i]=float(1+(i*13+d*7)%21);
            pool.insert(pool.end(),{bits(travel[d][i]),0,1});
        }
    }
    for(unsigned head:heads)world.insert(world.end(),{head,0});
    ++pipe.epoch;
    assert(pipe.request(1,world)==Words{64});
    assert(pipe.request(2,pool).size()==3);
    unsigned token=pipe.seq;
    unsigned passes=0;
    auto compare=[&](unsigned limit,unsigned edge,unsigned demand,float weight){
        Words data={0,token,2,limit,unsigned(edge!=UINT_MAX),2*M};
        if(edge!=UINT_MAX){
            unsigned i=edge/2,d=edge&1;
            bool changed=travel[d][i]!=weight;
            travel[d][i]=weight;
            put(lists[d]+20*i,demand);
            assert(routes18::solve(route,roads[i].ends[d^1],i,d));
            if(changed)routes18::junctionUpdate(route,nullptr,roads[i].ends[d]);
            data.insert(data.end(),{edge,bits(weight),demand});
        }
        for(unsigned i=0;i<M*2;i++)data.push_back(i);
        auto result=pipe.request(3,data);
        routes18::frontier(route,nullptr,int(limit));
        assert(result.size()==2+4*M && result[1]==unsigned(heap->end-heap->begin));
        for(unsigned i=0;i<M*2;i++){
            auto& node=nodes[i&1][i/2];
            assert(result[2+i*2]==bits(node.g) && result[3+i*2]==bits(node.rhs));
        }
        Words links={0,token,2,2*M};
        for(unsigned i=0;i<2*M;i++)links.push_back(i);
        auto filtered=pipe.request(9,links);
        unsigned at=0;
        for(unsigned i=0;i<2*M;i++){
            unsigned ids[4];float scores[4];
            auto used=routes18::filter(route,nullptr,i/2,i&1,ids,scores);
            assert(at<filtered.size() && filtered[at++]==used && at+2*used<=filtered.size());
            for(unsigned j=0;j<used;j++){
                assert(filtered[at++]==ids[j]);
                assert(filtered[at++]==bits(scores[j]));
            }
        }
        assert(at==filtered.size());
        ++passes;
    };
    for(unsigned i=0;i<32;i++){
        unsigned edge=i*131%(M*2);
        compare(0,edge,20+i,2.f+i);
        compare(13,UINT_MAX,0,0);
        compare(10000,UINT_MAX,0,0);
        compare(10000,edge,0,50.f);
    }
    // Same 528 directed links locally and over the wire. Include allocations,
    // serialization and replies, exclude setup, never time a running game.
    LARGE_INTEGER hz;
    QueryPerformanceFrequency(&hz);
    Words reference;
    for(unsigned i=0;i<2*M;i++){
        unsigned ids[4];float scores[4];
        unsigned n=routes18::filter(route,nullptr,i/2,i&1,ids,scores);
        reference.push_back(n);
        for(unsigned j=0;j<n;j++)reference.insert(reference.end(),{ids[j],bits(scores[j])});
    }
    double timing[3][31]={};
    for(unsigned run=0;run<33;run++){
        for(unsigned j=0;j<3;j++){
            unsigned mode=(run+j)%3;
            LARGE_INTEGER begin,end;
            QueryPerformanceCounter(&begin);
            Words answer;
            answer.reserve(reference.size());
            if(!mode){
                for(unsigned i=0;i<2*M;i++){
                    unsigned ids[4];float scores[4];
                    unsigned n=routes18::filter(route,nullptr,i/2,i&1,ids,scores);
                    answer.push_back(n);
                    for(unsigned k=0;k<n;k++)answer.insert(answer.end(),{ids[k],bits(scores[k])});
                }
            }else{
                unsigned chunk=mode==1?1:2*M;
                for(unsigned i=0;i<2*M;i+=chunk){
                    Words msg={0,token,2,chunk};
                    msg.reserve(4+chunk);
                    for(unsigned k=0;k<chunk;k++)msg.push_back(i+k);
                    auto result=pipe.request(9,msg);
                    answer.insert(answer.end(),result.begin(),result.end());
                }
            }
            QueryPerformanceCounter(&end);
            assert(answer==reference);
            if(run>=2)timing[mode][run-2]=double(end.QuadPart-begin.QuadPart)*1000.0/double(hz.QuadPart);
        }
    }
    for(unsigned mode=0;mode<3;mode++){
        auto t=timing[mode];
        std::sort(t,t+31);
        fprintf(stderr,"BENCH 528 filtered links %s median=%.4f ms p95=%.4f ms\n",
            mode==0?"x86":mode==1?"single":"batch",t[15],t[29]);
    }
    // Time the work worth moving: two complete propagation waves in a
    // resident pool, no full graph/vehicle copy per wave. Compare all
    // resulting costs separately from these compact timed replies.
    for(unsigned run=0;run<33;run++){
        unsigned edge=(run*47)%(2*M),i=edge/2,d=edge&1;
        for(unsigned demand:{11u,0u}){
            for(unsigned j=0;j<2;j++){
                unsigned mode=(j+run)%2;
                LARGE_INTEGER begin,end;
                QueryPerformanceCounter(&begin);
                if(!mode){
                    put(lists[d]+20*i,demand);
                    assert(routes18::solve(route,roads[i].ends[d^1],i,d));
                    routes18::frontier(route,nullptr,10000);
                    assert(heap->begin==heap->end);
                }else{
                    auto v=pipe.request(3,{0,token,2,10000,1,0,edge,bits(travel[d][i]),demand});
                    assert(v.size()==2 && !v[1]);
                }
                QueryPerformanceCounter(&end);
                if(run>=2){
                    if(demand)timing[mode][run-2]=0;
                    timing[mode][run-2]+=double(end.QuadPart-begin.QuadPart)*1000.0/double(hz.QuadPart);
                }
            }
            compare(0,UINT_MAX,0,0);
        }
    }
    for(unsigned mode=0;mode<2;mode++){
        auto t=timing[mode];
        std::sort(t,t+31);
        fprintf(stderr,"BENCH demand add/remove %s median=%.4f ms p95=%.4f ms\n",
            mode?"AMD64 pipe":"x86",t[15],t[29]);
    }
    InterlockedExchangePointer(&sdkTerrain,nullptr);
    fprintf(stderr,"PASS x86 vs AMD64 %u steps, %u exact g/rhs pairs, 2-4 exits, edits, budget, removal\n",passes,passes*2*M);
}
static void lanes(Pipe& pipe){
    auto stateFrame=[&](float x){
        Words body={1,2,3,bits(200)};
        for(unsigned i=0;i<3;i++)body.insert(body.end(),{0,bits(1)});
        body.insert(body.end(),{1,bits(.3f),bits(x)});
        assert(pipe.request(4,body).empty());
    };
    stateFrame(1.5f);
    auto plan=[&](unsigned op,unsigned generation,unsigned mask){
        return pipe.request(5,{generation,2,1,3,8,2,1,mask,op})[0];
    };
    auto token=pipe.seq;
    assert(plan(0,token,7)==0 && plan(1,token,7)==0);
    stateFrame(1.f);
    pipe.request(5,{token,2,0},true);
    assert(plan(1,pipe.seq-1,7)==2);
    stateFrame(1.5f);
    token=pipe.seq;
    Words batch={token,2,700000};
    batch.reserve(3+6*700000);
    for(unsigned i=0;i<700000;i++)batch.insert(batch.end(),{42,i,2,1,7,0});
    auto planned=pipe.request(5,batch);
    // selectLane uses a strict > 8 m test. One reservation leaves an
    // exact 8 m tie, so only the third car moves to the other lane.
    assert(planned.size()==700000 && planned[0]==0 && planned[1]==0 && planned[2]==2);
    unsigned reservations[3]={};
    for(auto lane:planned){
        float scores[]={200.f,0.3f*200.f-8.f,200.f};
        for(unsigned i=0;i<3;i++)scores[i]-=8.f*reservations[i];
        unsigned best=1;
        for(unsigned i=0;i<3;i++)if(scores[i]>scores[best]+8.f)best=i;
        assert(lane==best);
        ++reservations[best];
    }
    for(unsigned i=0;i<700000;i++)batch[8+6*i]=1;
    assert(pipe.request(5,batch)==planned);
    fprintf(stderr,"PASS 700000 synthetic 64-bit vehicle identities, reserve/consume, split lanes and stale frame\n");
}
static void large(Pipe& pipe){
    constexpr unsigned M=262144,farSlot=256;
    Words world={M,M+1,farSlot+1,32<<20,0};
    for(unsigned i=0;i<M;i++){
        unsigned a=2*i,b=a+1;
        world.insert(world.end(),{i,i+1,i?a-1:a,i+1<M?b+1:b,0});
    }
    for(unsigned i=0;i<=M;i++)world.insert(world.end(),{i?2*i-1:0,0});
    auto old=pipe.epoch++;
    assert(pipe.request(1,world)==Words{64});
    pipe.request(7,{},true,old);
    Words pool={0};
    pool.reserve(1+6*M);
    for(unsigned i=0;i<M;i++)pool.insert(pool.end(),{bits(1),0,1,bits(1),0,0});
    pool[2+6*(M-1)]=5;
    auto open=[&](unsigned slot,unsigned demand){
        pool[0]=slot;pool[2+6*(M-1)]=demand;
        auto info=pipe.request(2,pool);
        assert(info.size()==3 && info[0]==0 && info[1]==(slot==farSlot?1u:0u) && info[2]==1);
        return pipe.seq;
    };
    auto a=open(0,5),b=open(farSlot,17);
    pool[0]=1;pipe.request(2,pool,true);
    auto check=[&](unsigned slot,unsigned token,unsigned demand,unsigned used){
        auto v=pipe.request(3,{slot,token,2,M,0,3,0,1,2*M-2});
        assert(v.size()==8 && v[0]==used && v[1]==0 && v[2]==bits(float(2*(M-1)-demand)));
        assert(v[4]==bits(FLT_MAX) && v[6]==bits(-float(demand)));
    };
    // A valid destination is not selectable before propagation.
    assert(pipe.request(8,{farSlot,b,2,1,2,1,2*M-2,2,0,1}).empty());
    check(0,a,5,M);check(farSlot,b,17,M);check(0,a,5,0);
    assert(pipe.request(8,{farSlot,b,2,0})==Words{2*M-2});
    pipe.request(8,{farSlot,b,2,1,2,1,0,1,2},true);
    assert(pipe.request(8,{farSlot,b,2,0})==Words{2*M-2});
    assert(pipe.request(8,{0,a,2,0}).empty());
    pipe.request(6,{farSlot,b,2});
    auto c=open(farSlot,29);
    pipe.request(3,{farSlot,b,2,M,0,0},true);
    pipe.request(6,{farSlot,b,2},true);
    check(farSlot,c,29,M);
    assert(pipe.request(8,{farSlot,c,2,0}).empty());
    pipe.request(7,{});
    pipe.request(3,{0,a,2,M,0,0},true);
    fprintf(stderr,"PASS 262144 roads, two directional pools 4294967296 bytes apart, decommit/reuse, budget, old epoch, unload\n");
}
}
static int runTraffic64Replay(){
    replay64::Pipe pipe;
    replay64::differential(pipe);
    replay64::lanes(pipe);
    replay64::large(pipe);
    return 0;
}
