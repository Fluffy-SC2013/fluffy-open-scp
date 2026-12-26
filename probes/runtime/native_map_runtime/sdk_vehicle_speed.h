#pragma once
// Inside vehicles30::motion48. Only numbers cross the existing mailbox.
// Post-task speeds are consumed by value, never by stale agent identity.
enum SpeedMetric:U {
    Attempts,Applied,Sent,Done,Rejected,Late,Rows,CaptureTime,PollTime,WorkerTime,CopyTime,RevisedMotion
};
static void (__thiscall *agentInfo)(Byte*,Byte*,Byte*);
static bool speedMatches(const Byte* base){
    auto digest=[&](U start,U end){
        U h=2166136261u;
        for(U i=start;i<end;i++)h=(h^base[i])*16777619u;
        return h;
    };
    return digest(0x31db30,0x31dc03)==0xb1a22f3b &&
           digest(0x333ad1,0x333b33)==0x5e809729 &&
           digest(0x335a6c,0x335d8a)==0x588f5b4d &&
           word(base+0x926ba4)==0x83e5a0;
}
static U speedSlot(const U* p){
    return ((p[0]*31u+p[1]*17u+p[2]*7u+p[3])*2654435761u)>>19;
}
static void refresh(Frame& f,Tick* stats){
    f.refreshed=true;
    if(!f.valid() || !f.cache->count || word(f.obj+0x29c)!=f.dt)return;
    auto& m=*f.cache;
    traffic37::Access access;
    auto session=access.s;
    if(!session || session->memory->ledger.ordinal!=m.ordinal)return;
    auto& msg=session->memory->motion;
    if(ReadAcquire(&msg.state)!=2 || msg.seq!=m.seq || msg.epoch!=f.epoch ||
       msg.cars!=m.count || msg.dt!=f.dt || msg.ftz!=f.ftz)return;
    auto start=now();
    U n=0;
    for(U i=0;i<m.count;i++){
        auto& row=m.velocity[i];
        auto agent=lookup(f.obj,row.key);
        if(!agent)continue;
        const float v=real(agent+0x15c),goal=real(agent+0x160);
        if(v==goal || !(v>=0.f && v<=500.f && goal>=0.f && goal<=500.f))continue;
        const float accel=real(agent+0x34),brake=real(agent+0x168);
        if(!(accel>=0.f && accel<=500.f && brake>=0.f && brake<=500.f))continue;
        auto p=msg.input+6*n++;
        p[0]=row.edge;p[1]=i;
        row.params[0]=word(agent+0x15c);row.params[1]=word(agent+0x160);
        row.params[2]=word(agent+0x34);row.params[3]=word(agent+0x168);
        memcpy(p+2,row.params,16);
    }
    if(n){
        msg.reset=2;msg.words=6*n;msg.cars=n;
        ++stats[Sent];stats[Rows]+=n;
        f.posted=now();f.pending=n;
        InterlockedExchange(&msg.state,1);
        SetEvent(session->wake.value);
    }
    stats[CaptureTime]+=now()-start;
}
// No second wait. Continue the stock update until a complete reply is
// available. Reacquire the mapping each time, never keep it across calls.
static void collect(Frame& f,Tick* stats){
    auto begin=now();
    auto& m=*f.cache;
    traffic37::Access access;
    auto session=access.s;
    if(!session || session->memory->ledger.ordinal!=m.ordinal){
        stats[PollTime]+=now()-begin;
        return;
    }
    auto& msg=session->memory->motion;
    auto state=ReadAcquire(&msg.state);
    auto received=now();
    stats[PollTime]+=received-begin;
    if(state==1)return;
    const U n=f.pending;f.pending=0;
    if(state!=2 || msg.reset!=2 || msg.seq!=m.seq || msg.epoch!=f.epoch ||
       msg.cars!=n || msg.dt!=f.dt || msg.ftz!=f.ftz || msg.started<f.posted ||
       msg.finished<msg.started || msg.finished>received || !f.valid()){
        ++stats[Rejected];m.rebase=true;return;
    }
    ++stats[Done];stats[WorkerTime]+=msg.finished-msg.started;
    memset(m.fast,0,sizeof(m.fast));
    memset(m.corrections,0,m.count*sizeof(U));
    for(U k=0;k<n;k++){
        U i=msg.input[k*6+1];
        if(i>=m.count)continue;
        auto& row=m.velocity[i];
        auto output=msg.output[k];
        row.speed=output[0];
        m.fast[speedSlot(row.params)]=i+1;
        if(m.out[i][1]!=output[1]){
            m.corrections[i]=1;
            memcpy(m.out[i]+1,output+1,12);
        }
    }
    f.ready=true;
    stats[CopyTime]+=now()-received;
}
static __declspec(noinline) void __fastcall integrate(Byte* obj,void*,Byte* agent,Byte* transaction){
    auto f=current;
    auto update=traffic37::settlement::activeUpdate;
    if(f && update && obj==f->obj){
        auto stats=update->velocity;
        ++stats[Attempts];
        if(!f->refreshed)refresh(*f,stats);
        else if(f->pending && !(++f->poll&15))collect(*f,stats);
        if(f->ready && f->valid() && f->dt==word(obj+0x29c)){
            U input[]={word(agent+0x15c),word(agent+0x160),word(agent+0x34),word(agent+0x168)};
            auto& m=*f->cache;
            U pos=m.fast[speedSlot(input)];
            if(pos && !memcmp(m.velocity[pos-1].params,input,sizeof(input))){
                const U speed=m.velocity[pos-1].speed;
                // 71DB30..71DC02. Leave stationary timer/replan paths and
                // all subsequent near-stop and junction handling to retail.
                if(speed>=0x00800000u && speed<=0x43fa0000u){
                    sim16::put(transaction+0x58,real(transaction+0x58)+real(obj+0x29c));
                    sim16::put(agent+0x15c,speed);
                    sim16::put(agent+0x180,5.f);
                    sim16::put(agent+0x184,0.f);
                    ++stats[Applied];return;
                }
            }
        }
    }
    agentInfo(obj,agent,transaction);
}
// 733ADA passes the manager in ECX. The near-stop path at 733B2E reuses
// that receiver without reloading it. Both exits of retail 71DB30 preserve
// ECX, whereas a C++ fastcall can clobber it even in its epilogue.
static __declspec(naked) void __stdcall integrateRetail(Byte*,Byte*){
    __asm {
        push ecx
        push dword ptr [esp+12] // transaction
        push dword ptr [esp+12] // agent
        call integrate
        pop ecx
        ret 8
    }
}
