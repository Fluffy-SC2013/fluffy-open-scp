#pragma once
// Independent x86 owner and real x64 worker. No game process.
namespace verify48 {
using namespace vehicles30;
namespace v=vehicles30::motion48;
// Reproduce the retail call site and capture ECX before C++ can reuse it.
using SpeedEntry=void (__stdcall *)(Byte*,Byte*);
static __declspec(naked) Byte* __cdecl invokeSpeed(SpeedEntry,Byte*,Byte*,Byte*){
    __asm {
        push edi
        mov edi,[esp+12]        // manager
        push dword ptr [esp+20] // transaction
        push dword ptr [esp+20] // agent
        mov ecx,edi
        call dword ptr [esp+16] // entry
        mov eax,ecx
        pop edi
        ret
    }
}
static unsigned fallback,stockUpdates;
static void __fastcall infoStock(Byte*,void*,Byte*,Byte*){++stockUpdates;}
static void __fastcall inverseStock(Byte*,void*,float,unsigned,unsigned,float* t,float* over){
    ++fallback;*t=-1;*over=-1;
}
static unsigned expectedLane;
static bool __fastcall permit(Byte*,void*,Byte*,Byte*,unsigned lane,unsigned,unsigned,Lane*){
    assert(lane==expectedLane);return true;
}
static void __fastcall moveLeft(Byte*,void*,Byte* a,int key,unsigned){
    assert(key==1 && a[0x1d2]==1);a[0x1d2]=0;
}
static void __fastcall moveRight(Byte*,void*,Byte* a,int key,unsigned){
    assert(key==1 && a[0x1d2]+1u==expectedLane);a[0x1d2]=Byte(expectedLane);
}
static void verifyStorage(Byte* obj,Byte* paths,Byte* entries){
    using sim16::put;
    using verify13::setRange;
    auto mirror=std::make_unique<v::Mirror>();
    auto msg=std::make_unique<v::Vehicles48>();
    auto& m=*mirror;
    assert(!m.curve.find(65535) && !m.curve.find(0));
    auto last=m.curve.ensure(65535);
    assert(last && !last->loaded && !m.curve.find(0));
    last->loaded=true;
    m.invalidateAll();
    assert(!last->loaded);
    v::Tick stats[40]={};
    v::Frame f{obj,stats};
    Byte many[512*20]={};
    for(unsigned i=0;i<512;++i)put(many+20*i,.75f);
    setRange(paths,24,many,sizeof(many));
    setRange(paths,40,entries,60);
    // Fail after both roads were encoded. The retry needs both curves and
    // all rows, even though their bytes were captured on the failed attempt.
    v::CarRows<v::Mirror::Reply>::failGrowth=true;
    assert(!v::build(f,m,*msg,1));
    v::CarRows<v::Mirror::Reply>::failGrowth=false;
    assert(!f.cache && !msg->state && !m.out.capacity && !m.curve.find(0)->loaded);
    assert(v::build(f,m,*msg,1));
    auto& b=m.active();
    assert(msg->reset==1 && msg->cars==515 && msg->links==2 && stats[v::Geometry]==2);
    assert(b.data[1].capacity==1024 && !b.data[0].capacity && m.out.capacity==1024);
    assert(b.link.find(1)->start==512 && m.velocity.data[511].edge==0 && m.velocity.data[512].edge==1);
    assert(b.data[1].data[511].value[0]==word(many) && b.data[1].data[512].value[0]==word(entries));
    b.seq=msg->seq;b.rebase=false;b.ordinal=m.curveOrdinal=1;b.epoch=m.curveEpoch=f.epoch;
    assert(v::build(f,m,*msg,1) && !msg->reset && msg->words==16);
    assert(b.data[0].capacity==1024 && b.data[0].data.get()!=b.data[1].data.get());
    assert(b.data[0].reserve(v::cars48,515) && !b.data[0].reserve(v::cars48+1,515));
    assert(!memcmp(b.data[0].data.get(),b.data[1].data.get(),515*sizeof(v::Input)));
    setRange(paths,24,entries,60);
    memset(paths+40,0,16);
    printf("PASS EA48 sparse roads, growth, OOM retry and full row limit. Mirror=%u handler=%u link=%u curve=%u\n",
           unsigned(sizeof(m)),unsigned(sizeof(b)),unsigned(sizeof(v::LinkSpan)),unsigned(sizeof(v::Curve)));
}
static void run(settlement::Update& update){
    using sim16::put;
    using verify13::setRange;
    Byte obj[0x2b0]={},graph[0x160]={},paths[56]={},types[32]={},segments[76]={};
    Byte entries[60]={},agents[3][0x1e0]={};
    float length=100,curve[20]={};
    for(unsigned j=0;j<10;j++)curve[j]=float(10*j+10);
    Byte* buckets[]={agents[0],agents[1],agents[2]};
    put(obj,0xd26b84u);put(obj+0x30,0x54abdf8cu);put(obj+0x29c,0.1f);
    put(obj+0xa4,unsigned(graph));put(obj+0xdc,unsigned(graph));
    put(graph+0xa0,unsigned(curve));put(graph+0x158,1u);
    put(obj+0x1d4,unsigned(buckets));put(obj+0x1d8,3u);
    setRange(graph,0x90,&length,4);setRange(obj,0x110,paths,56);
    setRange(obj,0xa8,types,32);setRange(obj,0x21c,segments,76);
    setRange(paths,24,entries,60);put(types+4,3u);
    for(unsigned j=0;j<3;j++){
        auto a=agents[j]+4;put(agents[j],j);put(a,0xd26b20u);
        a[0x1d2]=j==2?0:1;a[0x1d0]=255;
        put(a+0x15c,10.f);put(a+0x40,j==1?0u:2u);
        put(segments+16+4*j,1.f);put(entries+20*j+16,j);
    }
    put(entries,0.8f);put(entries+20,0.5f);put(entries+40,0.46f);
    put(segments+24,.6f); // no room to escape right yet
    verifyStorage(obj,paths,entries);
    v::storage.reset(new v::Mirror{});
    v::Frame f{obj,update.vehicles};
    v::current=&f;
    auto send=[&]{
        f.cache=nullptr;
        until([&]{
            v::submit(f);
            if(!f.cache){Sleep(1);return false;}
            return true;
        });
    };
    send();
    assert(f.cache->out.data[1][4]==0 && (f.cache->out.data[1][5]&1));
    auto oldInverse=v::inverse;loadtest::mock(v::inverse,inverseStock);
    float t=0,excess=0;
    float s=v::forward(graph,nullptr,.5f,0,0);
    assert(s==50);
    v::advance(graph,nullptr,s+1,0,0,&t,&excess);
    assert(std::fabs(t-.51f)<1e-6f && excess==0);
    auto oldCheck=check;auto oldLeft=left;auto oldRight=right;
    loadtest::mock(check,permit);loadtest::mock(left,moveLeft);loadtest::mock(right,moveRight);
    const auto& base=f.cache->active();
    auto rows=base.data[base.seq&1].data.get()+base.link.find(0)->start;
    Byte* checked[3];
    auto matches=[&]{return matchesLanes(obj,unsigned(entries),unsigned(entries+60),3,rows,checked);};
    assert(matches());
    for(unsigned i=0;i<3;++i)assert(checked[i]==agents[i]+4);
    // An unchanged lead pair cannot hide a change to the following car.
    auto tail=agents[2]+4;
    put(tail+0x15c,9.f);assert(!matches());put(tail+0x15c,10.f);
    tail[0x1d0]=1;assert(!matches());tail[0x1d0]=255;
    put(entries+40,.45f);assert(!matches());put(entries+40,.46f);
    put(entries+56,UINT_MAX);assert(!matches());put(entries+56,2u);
    assert(matches());
    put(agents[1]+4+0x40,2u);
    balance(obj,paths+24,0,0,3);
    assert(!update.vehicles[v::LaneTrials]);
    put(agents[1]+4+0x40,0u);
    balance(obj,paths+24,0,0,3);
    assert(agents[1][4+0x1d2]==1 && update.vehicles[v::Blocked]==1);
    // Left has the same rear conflict. Use the newly clear right lane
    // only after the native manager approves that specific direction.
    put(segments+24,1.f);expectedLane=2;
    send();
    assert(f.cache->out.data[1][4]==0 && (f.cache->out.data[1][5]&5)==1);
    balance(obj,paths+24,0,0,3);
    assert(agents[1][4+0x1d2]==2 && update.vehicles[v::Changes]==1);
    agents[1][4+0x1d2]=1;expectedLane=0;
    auto& msg=activeSession->memory->motion;
    send();
    if(msg.reset)send();
    assert(!msg.reset && msg.words==8);
    s=v::forward(graph,nullptr,.5f,0,0);
    // Speed changed (d=s+2 != predicted s+1), curve still valid: inline SSE 0x006C5060
    // inversion computes exact t=0.52 without calling native inverseStock or inflating InverseHit.
    const auto invHitsBefore=update.vehicles[v::InverseHit];
    v::advance(graph,nullptr,s+2,0,0,&t,&excess);
    assert(std::fabs(t-.52f)<1e-6f && excess==0.f && fallback==0 && update.vehicles[v::InverseHit]==invHitsBefore);
    // Reverse direction inline curve parity check (dir=1, d=s+2 on uniform 10..100 curve -> t=0.48).
    {
        float rt=0.f,rover=0.f;
        auto table=f.cache->curve.find(0)->curve;
        assert(v::inlineAdvanceCurve(table,1u,52.f,&rt,&rover));
        assert(std::fabs(rt-.48f)<1e-6f && rover==0.f);
        assert(v::inlineAdvanceCurve(table,0u,105.f,&rt,&rover));
        assert(rt==1.f && std::fabs(rover-5.f)<1e-6f);
        assert(v::inlineAdvanceCurve(table,1u,105.f,&rt,&rover));
        assert(rt==0.f && std::fabs(rover-5.f)<1e-6f);
        assert(!v::inlineAdvanceCurve(table,0u,-1.f,&rt,&rover));
    }
    // Mutated curve or negative d must still fall back to native inverseStock
    // (run against a scratch stats array so the EA49 replay audit keeps its exact [3, 2] count).
    {
        v::Tick scratchStats[40]={};
        auto savedStats=f.stats;
        f.stats=scratchStats;
        v::advance(graph,nullptr,-1.f,0,0,&t,&excess);
        assert(t==-1 && fallback==1);
        curve[0]+=1.f;
        v::advance(graph,nullptr,s+2,0,0,&t,&excess);
        assert(t==-1 && fallback==2);
        curve[0]-=1.f;
        f.stats=savedStats;
    }
    put(entries+40,0.3f);
    send();assert(msg.reset || msg.words==10);
    balance(obj,paths+24,0,0,3);
    assert(agents[1][4+0x1d2]==0 && update.vehicles[v::Changes]==2);
    // Existing Traffic64-50 supplies the conflict mask for every width.
    // A rear conflict blocks the only alternative on a two-lane road.
    put(types+4,2u);agents[1][4+0x1d2]=1;put(entries+40,.46f);
    send();balance(obj,paths+24,0,0,2);
    assert(agents[1][4+0x1d2]==1 && update.vehicles[v::Blocked]==2);
    put(entries+40,.3f);send();balance(obj,paths+24,0,0,2);
    assert(agents[1][4+0x1d2]==0 && update.vehicles[v::Changes]==3);
    // Lane 3's end is local. Lane 1 is occupied by the close rear car.
    put(types+4,4u);put(segments+28,1.f);put(entries+40,.46f);
    agents[0][4+0x1d2]=2;agents[1][4+0x1d2]=2;agents[2][4+0x1d2]=1;
    expectedLane=3;send();balance(obj,paths+24,0,0,4);
    assert(agents[1][4+0x1d2]==3 && update.vehicles[v::Changes]==4);
    put(types+4,3u);put(entries+40,.3f);expectedLane=0;
    agents[0][4+0x1d2]=1;agents[1][4+0x1d2]=1;agents[2][4+0x1d2]=0;
    send();
    // After the lane pass, the native task changes desired speed and brake.
    auto oldInfo=v::agentInfo;loadtest::mock(v::agentInfo,infoStock);
    Byte tx[0xb0]={};
    auto integrate=[&](Byte* car){
        auto receiver=invokeSpeed(&v::integrateRetail,obj,car,tx);
        assert(receiver==obj);
        return receiver;
    };
    auto a=agents[1]+4,b=agents[2]+4;
    // Default off-mode passes straight to native agentInfo with zero IPC.
    v::speedOverride=0;
    stockUpdates=0;
    integrate(a);
    assert(stockUpdates==1 && !f.refreshed);
    v::speedOverride=1;
    put(a+0x160,20.f);put(a+0x34,20.f);
    put(b+0x160,.25f);put(b+0x168,9.75f);
    put(b+0x40,0x11u); // near-stop path from 733ADF through 733B2E
    put(agents[0]+4+0x160,10.f);
    stockUpdates=0;
    // First call posts the work. A separate refresh before integrate
    // would test a second call whose reply might already be available.
    integrate(a);
    assert(f.pending==2 && stockUpdates==1 && !real(tx+0x58));
    stockUpdates=0;
    until([&]{v::collect(f,update.velocity);return !f.pending;});
    assert(f.ready);
    integrate(a);
    assert(real(a+0x15c)==12.f && real(tx+0x58)==.1f && real(a+0x180)==5.f && !stockUpdates);
    auto receiver=integrate(b);
    assert(real(b+0x15c)==.25f && real(tx+0x58)==.2f && !stockUpdates);
    assert(real(b+0x174)<.5f && !word(tx+0xa4) && word(receiver+0xa4)==unsigned(graph));
    s=v::forward(graph,nullptr,.5f,0,0);
    v::advance(graph,nullptr,s+1.2f,0,0,&t,&excess);
    assert(std::fabs(t-.512f)<1e-6f && !excess && fallback==2);
    put(a+0x15c,10.f);put(a+0x160,15.f);
    integrate(a);
    assert(stockUpdates==1 && real(a+0x15c)==10.f && real(tx+0x58)==.2f);
    put(a+0x160,20.f);put(obj+0x29c,.05f);
    integrate(a);
    assert(stockUpdates==2);
    // Multi-handler isolation: a second 0xD26B84 handler must not poison handler 0's delta baseline.
    put(obj+0x29c,0.1f);put(a+0x15c,10.f);put(b+0x15c,10.f);
    send();
    Byte obj2[0x2b0]={};
    memcpy(obj2,obj,sizeof(obj2));
    Byte paths2[56]={},entries2[20]={},agent2[0x1e0]={};
    Byte* buckets2[]={agent2};
    put(obj2+0x1d4,unsigned(buckets2));put(obj2+0x1d8,1u);
    setRange(obj2,0x110,paths2,56);setRange(paths2,24,entries2,20);
    put(agent2,0u);put(agent2+4,0xd26b20u);agent2[4+0x1d2]=0;agent2[4+0x1d0]=255;
    put(agent2+4+0x15c,15.f);put(entries2,0.25f);put(entries2+16,0u);
    v::Frame f2{obj2,update.vehicles};
    for(unsigned attempt=0;;++attempt){
        auto timeouts=update.vehicles[v::Timeout];
        v::current=&f2;f2.cache=nullptr;
        until([&]{v::submit(f2);if(!f2.cache){Sleep(1);return false;}return true;});
        assert(f2.handler==1 && f.handler==0);
        v::current=&f;
        send();
        if(update.vehicles[v::Timeout]==timeouts)break;
        // A genuine timeout invalidates BOTH bases. Require handler 0's
        // full reset, then exercise a fresh uninterrupted 0 -> 1 -> 0.
        assert(msg.reset==1 && msg.seq==1 && attempt<2);
        puts("EA48 verified timeout rebase, repeating handler round trip");
    }
    assert((msg.reset&0xff)==0 && (msg.reset>>8)==0 && msg.words==8);
    v::speedOverride=-1;
    v::agentInfo=oldInfo;
    check=oldCheck;left=oldLeft;right=oldRight;v::inverse=oldInverse;
    v::current=nullptr;v::storage.reset();
    puts("PASS EA48/49 multi-handler delta isolation, speed opt-in/linear-probe, movement adoption, neighbour veto and ordered lane change");
}
}
