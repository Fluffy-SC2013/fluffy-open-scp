#pragma once
namespace verifySimRules {
using namespace simRules;
static unsigned misses;
static void __fastcall fallbackMap(Byte*,void*,const Byte*,Byte**){++misses;}
static void __fastcall fallbackPipe(Byte*,void*,float){++misses;}
static int __fastcall fallbackMood(Byte*,void*,const Byte*,int){++misses;return -2;}
static int __fastcall fallbackIndex(Byte*,void*,unsigned){++misses;return -3;}
static void span(Byte* p,void* data,unsigned bytes){
    simRules::Range v{unsigned(data),unsigned(data)+bytes,unsigned(data)+bytes};
    memcpy(p,&v,sizeof(v));
}
static void check(){
    auto savedMap=nativeMap;
    auto savedPipe=nativePipe;
    auto savedMood=nativeMood;
    auto savedIndex=nativeIndex;
    auto fm=&fallbackMap;auto fp=&fallbackPipe;auto ft=&fallbackMood;auto fr=&fallbackIndex;
    memcpy(&nativeMap,&fm,4);memcpy(&nativeMood,&ft,4);
    memcpy(&nativePipe,&fp,4);memcpy(&nativeIndex,&fr,4);
    Byte m[48]={},second[48]={};
    auto previous=InterlockedExchangePointer(&sdkTerrain,m);
    unsigned data[]={0,0,0,0},other[]={7,7,7,7};
    unsigned testOps[]={1,0,1u<<30,2,7,0};
    unsigned descriptor[]={2,unsigned(testOps)};
    auto rule=reinterpret_cast<Byte*>(descriptor);
    Byte* layers[]={m,second};
    for(auto layer:layers){
        sim16::put(layer+4,INT_MAX);sim16::put(layer+8,2u);sim16::put(layer+12,2u);
        sim16::put(layer+0x28,UINT_MAX);
    }
    sim16::put(second+4,7u);span(m+16,data,16);span(second+16,other,16);
    misses=0;
    mapRule(m,nullptr,rule,layers);
    assert(!misses && word(m+32)==0 && word(m+36)==1 && !word(m+40));
    assert(word(second+32)==unsigned(-28) && word(second+36)==UINT_MAX && !word(second+40));
    for(unsigned i=0;i<4;++i)assert(data[i]==1u<<30 && !other[i]);
    layers[1]=m;mapRule(m,nullptr,rule,layers);
    layers[1]=second;sim16::put(second+12,1u);mapRule(m,nullptr,rule,layers);
    descriptor[0]=3;mapRule(m,nullptr,rule,layers);
    assert(misses==3 && !word(m+40) && word(m+36)==1);
    Byte scripts[0xb0]={};unsigned vt[23]={},entries[]={7,1,9,2,9,3};
    vt[22]=unsigned(nativeIndex);
    sim16::put(scripts,unsigned(vt));span(scripts+0x90,entries,sizeof(entries));
    assert(localIndex(scripts,9)==2 && localIndex(scripts,8)==-1);
    entries[3]=81;assert(localIndex(scripts,9)==81);
    entries[0]=9;assert(localIndex(scripts,9)==1);
    span(scripts+0x90,nullptr,0);assert(localIndex(scripts,9)==-1);
    nativeIndex=nullptr;assert(localIndex(scripts,7)==-3 && misses==4);
    Byte ped[0xe0]={},roads[0xb0]={},segment[80]={},attach[4]={},flags[72]={};
    sim16::put(ped+0xdc,unsigned(roads));span(roads+0xa0,segment,80);
    span(segment+0x28,flags,72);sim16::put(attach,0.5f);
    for(unsigned i=0;i<3;i++)sim16::put(flags+24*i+12,1.f);
    sim16::put(flags+4,1349573165u);sim16::put(flags+28,0xea357d4cu);
    assert(mood(ped,nullptr,attach,0)==1);
    sim16::put(flags+4,0x9e705c66u);assert(mood(ped,nullptr,attach,0)==2);
    sim16::put(attach,1.f);assert(!mood(ped,nullptr,attach,0));
    span(segment+0x28,flags,24);
    sim16::put(attach,0.5f);
    assert(mood(ped,nullptr,attach,0)==3);
    sim16::put(attach,0x7fc00000u);
    assert(!mood(ped,nullptr,attach,0));
    span(segment+0x28,nullptr,0);
    assert(!mood(ped,nullptr,attach,0));
    assert(mood(ped,nullptr,attach,1)==-2 && misses==5);
    Byte network[0xd4]={},points[67*24]={},pair[8]={};
    span(network+0xc4,points,sizeof(points));
    for(unsigned i=0;i<67;++i){
        if(i)span(points+(i-1)*24+4,nullptr,0);
        span(points+i*24+4,pair,8);
        sim16::put(pair+4,1.f);
        simRules::pipe(network,nullptr,0.05f);
        assert(position(pair+4)==1.f+0.05f*0.15000001f);
    }
    span(points+4,pair,8);span(points+66*24+4,pair,4);
    sim16::put(pair+4,1.f);simRules::pipe(network,nullptr,0.05f);
    assert(misses==6 && position(pair+4)==1.f);
    InterlockedExchangePointer(&sdkTerrain,nullptr);
    simRules::pipe(network,nullptr,0.05f);
    assert(mood(ped,nullptr,attach,0)==-2 && misses==8);
    InterlockedExchangePointer(&sdkTerrain,previous);
    nativeMap=savedMap;nativePipe=savedPipe;nativeMood=savedMood;nativeIndex=savedIndex;
    puts("PASS EA rule adapters: 64-bit totals, aliases, live ID reload, open intervals, pipe edits and fallback");
}

static unsigned verify(Byte* base,bool enabled){
    assert(matches(base,false) && matches(base,true));
    for(unsigned at:{0x214210u,0x213fb0u,0x214050u,0x2182cbu,0x207007u,0x20722bu,0x920cf8u,0x1f8060u,0xa9d20u}){
        base[at]^=1;assert(!matches(base,false));base[at]^=1;
    }
    for(unsigned at:{0x347c87u,0x347e18u,0x362563u,0x359c10u,0x339ec0u,0x92728cu}){
        base[at]^=1;assert(!matches(base,true));base[at]^=1;
    }
    unsigned total=0;
    auto site=[&](unsigned at,unsigned dest,unsigned size,unsigned skip,bool expected){
        unsigned seen=0;
        for(auto& p:patches)if(p.site==base+at){
            assert(p.before==Bytes(base+at,base+at+size) && p.after.size()==size);
            assert(p.after[skip]==0xe8 && unsigned(p.site)+skip+5+word(p.after.data()+skip+1)==dest);
            if(skip){
                auto prefix=at==0x207007?"\x03\xc7\x8b\x10":"\x8b\x10\x8b\xcd";
                assert(!memcmp(p.after.data(),prefix,4));
            }
            for(unsigned i=skip+5;i<size;++i)assert(p.after[i]==0x90);
            ++seen;
        }
        assert(seen==unsigned(expected));total+=seen;
    };
    site(0x2182cb,unsigned(mapRule),5,0,enabled);
    site(0x207007,unsigned(localIndex),12,4,enabled);
    site(0x20722b,unsigned(localIndex),13,4,enabled);
    site(0x347c87,unsigned(mood),5,0,enabled && !trafficMode::bypass);
    site(0x347e18,unsigned(mood),5,0,enabled && !trafficMode::bypass);
    site(0x362563,unsigned(simRules::pipe),5,0,enabled && !trafficMode::bypass);
    return total;
}
}
