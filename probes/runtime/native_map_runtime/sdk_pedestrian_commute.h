#pragma once
#ifdef OPENSCP_TRAFFIC64
// EA pedestrian CanDeliverTransaction. Only the first residential work
// dispatch is eligible. Never edit the shared script pool or car thresholds.
namespace commute {
struct Test { unsigned sink; float minCost,maxCost; };
static_assert(sizeof(Test)==12);
using CanDeliver=bool(__thiscall*)(Byte*,Byte*,const Byte*,int);
using StoreForRule=const Byte*(__thiscall*)(Byte*,int);
using DoAgentTest=bool(__thiscall*)(Byte*,Byte*,const Test*);
static CanDeliver original;
static DoAgentTest check;

static bool enabled(){
    wchar_t value[2]={};
    auto n=GetEnvironmentVariableW(L"OPENSCP_WALK_COMMUTE",value,2);
    return !n || (n==1 && value[0]==L'1');
}

// AEB 622B9CD7 (5.2.14). The same [0,400) test is also used for
// shopping. Require the work rule, transport, and continuation to agree.
static unsigned workSink(const Byte* rule){
    unsigned transport=word(rule+0x94),fail=word(rule+0x5c);
    switch(word(rule)){
    case 0x978b279d:case 0x978b279e:case 0x978b279f:
        return transport==0x8e375d1c && fail==0x616feaa6 ? 0x57bd78a3u : 0;
    case 0x968ea09c:case 0x968ea09f:case 0x968ea09e:
        return transport==0x8e375d1f && fail==0x2f720d77 ? 0x3c254ff6u : 0;
    case 0x45df39eb:case 0x45df39e8:case 0x45df39e9:
        return transport==0x8e375d1e && fail==0x1f4d2114 ? 0x49c6ce4du : 0;
    default:return 0;
    }
}

static bool __fastcall deliver(Byte* self,void*,Byte* unit,const Byte* rule,int index){
    const unsigned sink=workSink(rule);
    if(!sink || word(rule+4)!=0x02810000 || word(rule+0x98)!=0xe7565405 ||
       word(rule+0x4c)!=0xc8d1eeea || word(rule+0x80)!=1 || word(rule+0x7c)>INT_MAX ||
       word(rule+0x88)-word(rule+0x84)!=6*12 || !authoredMapActive())
        return original(self,unit,rule,index);

    // 83B7D0 looks up the store by rule index. For exactly one test and
    // no 0x40000000 alternative, its result is exactly DoAgentTest's.
    auto scripts=reinterpret_cast<Byte*>(word(self+0x48));
    auto table=reinterpret_cast<Byte*>(word(scripts));
    auto store=reinterpret_cast<StoreForRule>(word(table+0x40))(scripts,index);
    unsigned offset=word(rule+0x7c);
    if(!store || !word(store) || word(store+4)<word(store) ||
       word(store+4)-word(store)<offset+sizeof(Test))return original(self,unit,rule,index);
    Test local;
    memcpy(&local,reinterpret_cast<const Byte*>(word(store))+offset,sizeof(local));
    if(local.sink!=sink || local.minCost!=0.f || local.maxCost!=400.f)
        return original(self,unit,rule,index);
    // The native pool still decides capacity, attachment and path cost
    // at both segment ends. This is an exclusive cost bound, not an ETA.
    local.maxCost=2000.f;
    return check(self,unit,&local);
}

static bool matches(const Byte* base){
    auto digest=[&](unsigned begin,unsigned end){
        unsigned h=2166136261u;
        for(unsigned i=begin;i<end;i++)h=(h^base[i])*16777619u;
        return h;
    };
    return word(base+0x926dd8)==0x83b7d0 && word(base+0x926e38)==0x83d270 &&
           digest(0x43b7d0,0x43b8aa)==0xfcbcda0d && digest(0x43d270,0x43d353)==0xea0a7a96;
}

static void prepare(Byte* base){
    if(mapEnvironments.empty() || !enabled() || !matches(base))return;
    // The vehicle and pedestrian handlers share 83B7D0. Select only the
    // cTransportPedestrian virtual slot, leaving the common body intact.
    original=reinterpret_cast<CanDeliver>(base+0x43b7d0);
    check=reinterpret_cast<DoAgentTest>(base+0x43d270);
    Byte* slot=base+0x926dd8;
    Bytes replacement;
    put(replacement,unsigned(deliver));
    patches.push_back({slot,Bytes(slot,slot+4),replacement});
}
}
#endif
