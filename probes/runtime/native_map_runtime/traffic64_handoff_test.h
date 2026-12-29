#pragma once
#include "sdk_route_transfer.h"
// Standalone x86 process only. All regions below belong to this fixture.
// Never call VirtualFree on an EA vector or an engine allocation.
namespace handoff64 {
using namespace replay64;
constexpr unsigned roads=262144,edges=2*roads,slot=256;
constexpr unsigned page=65536/sizeof(Node);
struct View {
    Node* p;
    View(HANDLE section,unsigned first,DWORD mode){
        p=static_cast<Node*>(MapViewOfFile(section,mode,0,first*sizeof(Node),page*sizeof(Node)));
        assert(p);
    }
    ~View(){assert(UnmapViewOfFile(p));}
};
static void* region(unsigned bytes){
    void* p=VirtualAlloc(nullptr,bytes,MEM_RESERVE|MEM_COMMIT,PAGE_READWRITE);
    assert(p);
    return p;
}
static void release(void* p){
    MEMORY_BASIC_INFORMATION m={};
    assert(VirtualFree(p,0,MEM_RELEASE));
    assert(VirtualQuery(p,&m,sizeof(m)) && m.State==MEM_FREE);
}
struct Owner {
    Byte route[0x120]={},graph[0x140]={},types[24]={};
    unsigned table[4]={0,0,0,unsigned(&routes18::junctionUpdate)},stamp=0;
    std::vector<Road> links=std::vector<Road>(roads);
    std::vector<unsigned> live=Words(roads),heads=Words(roads+1);
    std::vector<unsigned short> flags=std::vector<unsigned short>(roads);
    std::vector<float> penalties=std::vector<float>(roads);
    std::vector<float> weights[2]={std::vector<float>(roads,1.f),std::vector<float>(roads,1.f)};
    Words demands[2]={Words(roads*5),Words(roads*5)};
    road_edit::Range travel[2]={};
    Node* side[2]={};
    Heap* heap=reinterpret_cast<Heap*>(route+0x58);
    Node& at(unsigned id){return side[id&1][id/2];}
    unsigned depth() const{return unsigned(heap->end-heap->begin);}
    void allocate(){
        assert(!side[0] && !side[1] && !heap->begin);
        for(unsigned d=0;d<2;++d){
            side[d]=static_cast<Node*>(region(roads*16));
            setRange(route,0xcc+d*16,side[d],roads*16);
        }
        auto q=static_cast<Node**>(region(edges*4));
        *heap={q,q,q+edges};
    }
    void detach(){
        auto q=heap->begin;
        *heap={};
        release(q);
        for(unsigned d=0;d<2;++d){
            setRange(route,0xcc+d*16,nullptr,0);
            release(side[d]);side[d]=nullptr;
        }
    }
    void init(Pipe& pipe){
        ++pipe.epoch;
        Words world={roads,roads+1,slot+1,32<<20,0};
        world.reserve(7*roads+7);
        for(unsigned i=0;i<roads;++i){
            unsigned a=i*2,b=a+1;
            auto& road=links[i];
            road.ends[0]=i;road.ends[1]=i+1;
            road.links[0]=i?a-1:a;road.links[1]=i+1<roads?b+1:b;
            world.insert(world.end(),{i,i+1,road.links[0],road.links[1],0});
        }
        for(unsigned j=0;j<=roads;++j){
            heads[j]=j?2*j-1:0;
            world.insert(world.end(),{heads[j],0});
        }
        assert(pipe.request(1,world)==Words{64});
        put(route,unsigned(table));put(route+4,unsigned(graph));put(route+0x38,1u);
        setRange(graph,0x7c,links.data(),roads*28);
        setRange(graph,0x90,penalties.data(),roads*4);
        setRange(graph,0x6c,live.data(),roads*4);setRange(graph,0xc0,&stamp,4);
        setRange(graph,0xd0,types,24);setRange(graph,0x130,heads.data(),(roads+1)*4);
        setRange(route,0xec,flags.data(),roads*2);
        allocate();
        for(unsigned d=0;d<2;++d){
            setRange(route,0xac+d*16,demands[d].data(),roads*20);
            setRange(reinterpret_cast<Byte*>(&travel[d]),0,weights[d].data(),roads*4);
            put(route+8+4*d,unsigned(&travel[d]));
            for(unsigned k=0;k<roads;++k)side[d][k]={0,-1,FLT_MAX,FLT_MAX};
        }
        InterlockedExchangePointer(&sdkTerrain,state);
        InterlockedIncrement(&meshEpoch);
        routes18::manager=verify18::owner;
        loadtest::mock(routes18::returnAllowed,allowed);
        // Deliberately include ties, both directions and an unfinished heap.
        for(unsigned k=0;k<128;++k){
            unsigned d=k&1,i=2048+4096*(k/2);
            demands[d][5*i]=9;
            assert(routes18::solve(route,i+(d^1),i,d));
        }
        routes18::frontier(route,nullptr,37);
        assert(depth()>1);
    }
    bool check(){
        return route_transfer::Source(route).inspect(roads);
    }
};
// Only a pagefile-backed handle survives migration. No mapped pointer survives.
// Topology stays fixed. Replay only acknowledged edits and budgets.
struct Step {
    unsigned id,demand,quota;
    float travel;
    void edit(Owner& o)const{
        unsigned i=id/2,d=id&1;
        bool changed=o.weights[d][i]!=travel;
        o.weights[d][i]=travel;
        o.demands[d][5*i]=demand;
        assert(routes18::solve(o.route,o.links[i].ends[d^1],i,d));
        if(changed)routes18::junctionUpdate(o.route,nullptr,o.links[i].ends[d]);
    }
};
struct Checkpoint {
    HANDLE section=nullptr;
    unsigned depth=0,epoch=0,token=0;
    std::vector<Step> journal;
    ~Checkpoint(){if(section)CloseHandle(section);}
    bool prepare(Owner& o){
        if(section || !o.check())return false;
        depth=o.depth();epoch=routeEpoch();
        section=CreateFileMappingW(INVALID_HANDLE_VALUE,nullptr,PAGE_READWRITE,0,edges*16,nullptr);
        if(!section)return false;
        for(unsigned start=0;start<edges;start+=page){
            View view(section,start,FILE_MAP_WRITE);
            for(unsigned i=0;i<page;++i)view.p[i]=o.at(start+i);
        }
        return true;
    }
    bool upload(Pipe& pipe,Owner& o,bool corrupt=false){
        route_transfer::Source source(o.route);
        if(!section || token || routeEpoch()!=epoch || !source.inspect(roads) || source.depth!=depth)return false;
        auto ack=pipe.stream(10,8+28*edges,[&]{
            unsigned info[]={slot,depth};
            pipe.transfer(true,info,sizeof(info));
            unsigned chunk[512][7];
            for(unsigned base=0;base<edges;base+=page){
                View view(section,base,FILE_MAP_READ);
                for(unsigned i=0;i<page;++i){
                    auto dst=chunk[i%512];
                    unsigned id=base+i;
                    memcpy(dst,view.p+i,16);
                    if(corrupt && !id)dst[1]=edges;
                    dst[4]=bits(o.weights[id&1][id/2]);
                    dst[5]=o.demands[id&1][5*(id/2)];
                    dst[6]=1;
                    if(i%512==511)pipe.transfer(true,chunk,sizeof(chunk));
                }
            }
        },corrupt);
        if(ack.empty())return false;
        auto cancel=[&](){
            assert(pipe.request(6,{slot,pipe.seq,2}).empty());
            return false;
        };
        if(ack!=Words{0,1,depth} || routeEpoch()!=epoch || !o.check())return cancel();
        // Covers edits to numeric fields even with the same epoch and count.
        for(unsigned start=0;start<edges;start+=page){
            View view(section,start,FILE_MAP_READ);
            for(unsigned i=0;i<page;++i)
                if(memcmp(&o.at(start+i),view.p+i,16))return cancel();
        }
        token=pipe.seq;
        o.detach();
        return true;
    }
    void restore(Owner& o){
        assert(token && section && routeEpoch()==epoch);
        o.allocate();
        o.heap->end=o.heap->begin+depth;
        for(unsigned start=0;start<edges;start+=page){
            View view(section,start,FILE_MAP_READ);
            for(unsigned i=0;i<page;++i){
                auto& v=o.at(start+i);
                v=view.p[i];
                if(v.rank!=-1){
                    assert(unsigned(v.rank)<depth && !o.heap->begin[v.rank]);
                    o.heap->begin[v.rank]=&v;
                }
            }
        }
        assert(o.check());
    }
};
}
namespace handoff64 {
static double now(){
    LARGE_INTEGER t,f;
    QueryPerformanceCounter(&t);QueryPerformanceFrequency(&f);
    return 1000.*double(t.QuadPart)/double(f.QuadPart);
}
static void report(const char* name,const double* times){
    for(unsigned i=0;i<2;++i){
        std::vector<double> samples;
        for(unsigned j=4+i;j<66;j+=2)samples.push_back(times[j]);
        std::sort(samples.begin(),samples.end());
        fprintf(stderr,"BENCH %s %u pops median=%.4f ms p95=%.4f ms\n",
            name,i?3000:1000,samples[15],samples[29]);
    }
}
static int run(){
    _set_error_mode(_OUT_TO_STDERR);
    Pipe pipe;
    Owner fixture;
    fixture.init(pipe);
    Checkpoint backup;
    fixture.flags[1]=256;assert(!backup.prepare(fixture));fixture.flags[1]=0;
    fixture.live[1]=1;assert(!backup.prepare(fixture));fixture.live[1]=0;
    setRange(fixture.route,0xdc,fixture.side[1],roads*16-16);
    assert(!backup.prepare(fixture));
    setRange(fixture.route,0xdc,fixture.side[0],roads*16);
    assert(!backup.prepare(fixture));
    setRange(fixture.route,0xdc,fixture.side[1],roads*16);
    fixture.flags[1]=1;
    route_transfer::Source source(fixture.route);
    unsigned input[3]={};
    assert(source.inspect(roads));source.inputs(2,input);
    assert(input[2]==3);
    fixture.flags[1]=0;
    fprintf(stderr,"PASS x86 source rejects one-way, dead, short and aliased directions; opposite demand policy preserved\n");
    auto h=fixture.heap;
    auto first=h->begin[0];
    h->begin[0]=h->begin[1];
    assert(!backup.prepare(fixture));
    h->begin[0]=first;
    auto started=now();
    assert(backup.prepare(fixture));
    double prep=now()-started;
    assert(!backup.upload(pipe,fixture,true) && fixture.check());
    // Same generation, numeric state changed after capture: revoke the ACK.
    auto& stale=fixture.at(0);
    auto prior=stale.g;stale.g=23;
    assert(!backup.upload(pipe,fixture) && fixture.check());
    stale.g=prior;
    started=now();
    assert(backup.upload(pipe,fixture));
    assert(!fixture.side[0] && !fixture.side[1] && !fixture.heap->begin);
    fprintf(stderr,"PASS ownership x86 MEM_FREE %u bytes, depth=%u, offset=4294967296; checkpoint=%.3f ms, handoff=%.3f ms\n",
        edges*20,backup.depth,prep,now()-started);
    double remote[66]={},local[66]={};
    unsigned remaining[66]={};
    for(unsigned i=0;i<66;++i){
        unsigned quota=i%2?3000:1000;
        Step step{(i/2*32771+501)%edges,i%2?0u:15u,quota,i%2?1.f:2.f};
        auto edit=pipe.request(3,{slot,backup.token,2,0,1,0,step.id,bits(step.travel),step.demand});
        assert(edit.size()==2 && edit[0]==0);
        started=now();
        auto result=pipe.request(12,{1,slot,backup.token,2,quota});
        remote[i]=now()-started;
        assert(result.size()==2 && result[0]==quota);
        remaining[i]=result[1];
        backup.journal.push_back(step);
    }
    report("x64 resident + pipe",remote);
    // Save a reference only for the oracle. Recovery below must work
    // without querying the worker or reading this reference.
    Checkpoint oracle;
    oracle.section=CreateFileMappingW(INVALID_HANDLE_VALUE,nullptr,PAGE_READWRITE,0,edges*16,nullptr);
    assert(oracle.section);
    auto revision=pipe.seq;
    for(unsigned start=0;start<edges;start+=page){
        auto reply=pipe.request(11,{slot,backup.token,2,revision,2,start,page});
        assert(reply.size()==1+4*page && reply[0]==remaining[65]);
        View view(oracle.section,start,FILE_MAP_WRITE);
        memcpy(view.p,reply.data()+1,page*16);
    }
    // Disconnect the real peer and require EOF before restoring local state.
    assert(CloseHandle(GetStdHandle(STD_OUTPUT_HANDLE)));
    Byte extra;
    DWORD got=0;
    assert(!ReadFile(GetStdHandle(STD_INPUT_HANDLE),&extra,1,&got,nullptr) &&
           GetLastError()==ERROR_BROKEN_PIPE);
    started=now();
    backup.restore(fixture);
    double recovered=now()-started;
    double restart=now();
    for(unsigned i=0;i<backup.journal.size();++i){
        backup.journal[i].edit(fixture);
        started=now();
        routes18::frontier(fixture.route,nullptr,int(backup.journal[i].quota));
        local[i]=now()-started;
        assert(fixture.depth()==remaining[i]);
    }
    double replayed=now()-restart;
    report("x86 owner",local);
    fprintf(stderr,"PASS 66 demand/travel edits, 33 additions and removals, stale numeric ACK revoked\n");
    assert(fixture.check());
    for(unsigned start=0;start<edges;start+=page){
        View view(oracle.section,start,FILE_MAP_READ);
        for(unsigned i=0;i<page;++i)assert(!memcmp(&fixture.at(start+i),view.p+i,16));
    }
    fprintf(stderr,"PASS EOF recovery %.3f ms + %.3f ms replay, 132000 pops, %u matching key/rank/g/rhs and ordered heap, stale pointer and rejected import retained local storage\n",recovered,replayed,edges);
    fixture.detach();
    InterlockedExchangePointer(&sdkTerrain,nullptr);
    return 0;
}
}
