#pragma once
namespace verifyCommute {
using sim16::put;
static Byte store[8],scripts[4],owner[0x4c],unit[4],rule[0x9c];
static unsigned calls,stock,expectedSink;
static bool capacity,attached;
static float costs[2];
static const Byte* __fastcall lookup(Byte* self,void*,int index){
    assert(self==scripts && index==0x10074d);
    return store;
}
static bool __fastcall native(Byte* self,void*,Byte* u,const Byte* r,int index){
    assert(self==owner && u==unit && r==rule && index==0x10074d);
    ++stock;
    return false;
}
static bool __fastcall test(Byte* self,void*,Byte* u,const commute::Test* t){
    assert(self==owner && u==unit && t->sink==expectedSink && t->minCost==0 && t->maxCost==2000);
    ++calls;
    return capacity && attached && (costs[0]<t->maxCost || costs[1]<t->maxCost);
}
static void run(){
    if(!GetEnvironmentVariableW(L"OPENSCP_WALK_COMMUTE",nullptr,0) &&
       GetLastError()==ERROR_ENVVAR_NOT_FOUND){
        assert(commute::enabled());
        assert(SetEnvironmentVariableW(L"OPENSCP_WALK_COMMUTE",L"0") && !commute::enabled());
        assert(SetEnvironmentVariableW(L"OPENSCP_WALK_COMMUTE",L"1") && commute::enabled());
        assert(SetEnvironmentVariableW(L"OPENSCP_WALK_COMMUTE",nullptr) && commute::enabled());
    }
    struct Group {unsigned rules[3],transport,fail,sink;};
    const Group groups[]={
        {{0x978b279d,0x978b279e,0x978b279f},0x8e375d1c,0x616feaa6,0x57bd78a3},
        {{0x968ea09c,0x968ea09f,0x968ea09e},0x8e375d1f,0x2f720d77,0x3c254ff6},
        {{0x45df39eb,0x45df39e8,0x45df39e9},0x8e375d1e,0x1f4d2114,0x49c6ce4d}
    };
    auto prior=InterlockedExchange(&active,1);
    Byte table[0x44]={};
    commute::Test pool[2]={};
    put(owner+0x48,unsigned(scripts));put(scripts,unsigned(table));put(table+0x40,unsigned(lookup));
    put(store,unsigned(pool));put(store+4,unsigned(pool+2));
    put(rule+4,0x02810000u);put(rule+0x4c,0xc8d1eeeau);put(rule+0x98,0xe7565405u);
    put(rule+0x7c,12u);put(rule+0x80,1u);put(rule+0x84,100u);put(rule+0x88,172u);
    commute::original=reinterpret_cast<commute::CanDeliver>(native);
    commute::check=reinterpret_cast<commute::DoAgentTest>(test);
    auto attempt=[](bool expected,bool delegated=false){
        calls=stock=0;
        assert(commute::deliver(owner,nullptr,unit,rule,0x10074d)==expected);
        assert(calls==unsigned(!delegated) && stock==unsigned(delegated));
    };
    for(const auto& g:groups)for(auto id:g.rules){
        put(rule,id);put(rule+0x94,g.transport);put(rule+0x5c,g.fail);
        expectedSink=g.sink;
        pool[1]={g.sink,0,400};
        capacity=attached=true;
        costs[0]=2000;costs[1]=FLT_MAX;attempt(false);
        costs[1]=1999.5f;attempt(true);
        costs[0]=400;costs[1]=FLT_MAX;attempt(true);
        costs[0]=50;attempt(true);
        capacity=false;attempt(false);
        capacity=true;attached=false;attempt(false);
        assert(pool[1].maxCost==400 && pool[1].sink==g.sink && !pool[1].minCost);
    }
    for(unsigned at:{0u,4u,0x4cu,0x5cu,0x80u,0x88u,0x94u,0x98u}){
        rule[at]^=0x40;attempt(false,true);rule[at]^=0x40;
    }
    pool[1].maxCost=600;attempt(false,true);pool[1].maxCost=400;
    pool[1].minCost=1;attempt(false,true);pool[1].minCost=0;
    pool[1].sink++;attempt(false,true);pool[1].sink--;
    put(rule+0x7c,13u);attempt(false,true);put(rule+0x7c,12u);
    InterlockedExchange(&active,0);attempt(false,true);
    InterlockedExchange(&active,prior);
    commute::original=nullptr;commute::check=nullptr;
    puts("PASS commute: 9 worker rules, exclusive cost, capacity, attachment, stock and custom fallbacks");
}
}
