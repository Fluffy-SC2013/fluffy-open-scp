#pragma once
namespace postTest {
static unsigned bytes,calls;
static LONG result;
static LONG __fastcall step(Byte* player,void*){
    auto buf=reinterpret_cast<Byte*>(word(player));
    sim16::put(buf+4,word(buf+4)+bytes);
    ++calls;return result;
}
template<unsigned op> static void exercise(std::initializer_list<unsigned> command){
    using namespace postCommands;
    std::vector<unsigned> streamWords;
    for(unsigned i=0;i<3;i++)streamWords.insert(streamWords.end(),command.begin(),command.end());
    streamWords.push_back(73);
    const unsigned n=unsigned(command.size()),first=unsigned(streamWords.data());
    bytes=4*(n-1);
    unsigned data[4]={first,first+4,first+12*n,12*n+4};
    Byte player[36]={};sim16::put(player,data+0);
    auto run=[&](unsigned expected){
        calls=0;data[1]=first+4;
        assert(play<op>(player,nullptr)==result && calls==1);
        assert(data[1]==first+expected*n*4);
    };
    run(3);
    for(unsigned i=0;i<n;i++){
        streamWords[n+i]^=1;run(1);streamWords[n+i]^=1;
    }
    result=LONG(0x88760868);run(1);result=0;
    data[2]-=4;data[3]-=4;run(2);
    ++data[3];run(1);--data[3];
    sceneDevice::lost();run(1);sceneDevice::restored();
    streamWords[n]=22;run(1);
}
static void check(){
    using namespace postCommands;
    auto prior=InterlockedExchangePointer(&sdkTerrain,state);
    loadtest::mock(blit,step);loadtest::mock(targetSet,step);loadtest::mock(depthSet,step);
    unsigned skipped=0;
    for(unsigned bits=0;bits<64;++bits){
        unsigned id=bits&1?0x226:0x225,ptr=bits&2?0xe77484:0x10;
        unsigned force=(bits>>2)&1,slot=bits&8?0xe77484:0;
        unsigned mask=bits&16?0x41:1,aggregate=bits&32?9:1;
        if(particleState::redundant(id,ptr,force,slot,mask,aggregate)){
            assert(slot==ptr && id==0x226 && force && (mask|64)==mask && (aggregate|8)==aggregate);
            ++skipped;
        }
    }
    assert(skipped==1);
    puts("PASS P05 particle 226 only already dirty same slot, 64 state combinations");
    exercise<18>({18,1,0,2,0,2});
    exercise<18>({18,1,UINT_MAX,0,0,2048,2048,2,0,1});
    exercise<18>({18,1,0,2,UINT_MAX,0,0,8192,8192,2});
    exercise<18>({18,1,UINT_MAX,0,0,4,4,2,UINT_MAX,0,0,8,8,0});
    exercise<20>({20,0,9});exercise<20>({20,3,0});exercise<21>({21,10});
    unsigned same[]={1,0,1,0,2};
    assert(!valid(18,same,5));same[2]=2;same[1]=UINT_MAX;assert(!valid(18,same,5));
    InterlockedExchangePointer(&sdkTerrain,prior);
    puts("PASS EA player adjacent copy, target and depth 21 to 7, changed rect/filter, barrier, failure, loss, truncation");
}
static void verify(Byte* base,bool enabled){
    using namespace postCommands;
    assert(particleState::matches(base));
    for(unsigned offset:{0xbd1cbu,0x2519fu}){
        base[offset]^=1;assert(!particleState::matches(base));base[offset]^=1;
    }
    unsigned bound=0;
    for(const auto& p:patches)if(p.site==base+0xbd1cb){
        assert(p.after[0]==0xe8 && unsigned(p.site)+5+word(p.after.data()+1)==unsigned(particleState::publish));
        assert(unsigned(particleState::native)==unsigned(base+0x25160));
        ++bound;
    }
    assert(bound==unsigned(enabled));
    assert(matches(base));
    for(unsigned at:{0x9e5680u,0x7a54bu,0x4c402u,0x4c647u,0x7a819u,0x7a89du,0x7a8cbu}){
        base[at]^=1;assert(!matches(base));base[at]^=1;
    }
    for(unsigned at:{0x7a7a0u,0x7a880u,0x7a8b0u}){
        unsigned hits=0;
        for(const auto& p:patches)if(p.site==base+at){
            assert(p.after[0]==0xe9 && p.after.size()==(at==0x7a7a0?6u:5u));
            auto destination=at==0x7a7a0?play<18>:at==0x7a880?play<20>:play<21>;
            assert(unsigned(p.site)+5+word(p.after.data()+1)==unsigned(destination));
            ++hits;
        }
        assert(hits==unsigned(enabled));
    }
}
}
