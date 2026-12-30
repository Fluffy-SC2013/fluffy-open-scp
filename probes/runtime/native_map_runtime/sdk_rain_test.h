#pragma once
// Independent SDK harness. Read the actual SimCity_App collections as data.
namespace rainTest {
static float scalar(const Byte* p){
    unsigned bits=_byteswap_ulong(word(p));
    float v;
    memcpy(&v,&bits,4);
    return v;
}
static void check(const Bytes& stock,Bytes out,unsigned size,bool low){
    // Independent allowlist of edited floats. Restore those spans, then
    // compare everything else including materials, audio, rates and padding.
    assert(out!=stock);
    const auto drops=out.data()+102527;
    assert(scalar(drops+60)<420 && scalar(drops+64)>420);
    assert(scalar(drops+100)==(low?300.f:1000.f));
    assert(scalar(drops+268)>0 && scalar(drops+272)>0);
    assert(scalar(drops+166)==0 && scalar(drops+182)==0);
    assert(scalar(drops+320)==0 && scalar(drops+356)==0);
    assert(scalar(out.data()+102086+126)==(low?300.f:100.f));
    assert(scalar(out.data()+102086+170)==(low?.32f:.40f));
    assert(scalar(out.data()+101196+194)<scalar(out.data()+101641+194));
    auto restore=[&](unsigned start,unsigned count){
        for(unsigned i=0;i<count;++i){
            const unsigned at=start+i*4;
            const float value=scalar(out.data()+at);
            assert(value>0 && value!=scalar(stock.data()+at));
            if(at>=102527+320 || (at>=102527+166 && at<=102527+202))assert(value<1);
            memcpy(out.data()+at,stock.data()+at,4);
        }
    };
    for(unsigned base:{101196u,101641u}){restore(base+194,3);restore(base+268,1);}
    restore(102086+170,2);restore(102086+190,3);
    restore(102527+60,2);restore(102527+126,2);restore(102527+170,3);
    restore(102527+194,3);restore(102527+268,2);restore(102527+296,1);
    restore(102527+324,8);
    assert(out==stock);
    for(unsigned at:{0u,102527u,size-1}){
        out=stock;out[at]^=1;
        rain::atmosphere(out.data(),size);
        out[at]^=1;
        assert(out==stock);
    }
}
static int replay(const wchar_t* path){
    std::ifstream file(path,std::ios::binary);
    auto read=[&](unsigned offset,unsigned n){
        Bytes result(n);
        file.seekg(offset);
        file.read(reinterpret_cast<char*>(result.data()),n);
        assert(file.good());
        return result;
    };
    const auto header=read(0,96);
    const auto count=word(header.data()+36);
    assert(8ull+28ull*count==word(header.data()+44));
    const auto index=read(word(header.data()+64),8+28*count);
    assert(word(index.data())==4);
    unsigned tiers=0,other=0;
    for(unsigned i=0;i<count;++i){
        const auto e=index.data()+8+28*i;
        if(word(e)!=0xea5118b0)continue;
        const auto group=word(e+4),id=word(e+8);
        const unsigned n=word(e+16)&0x7fffffff,size=word(e+20);
        assert(n>6 && size && size<2000000 && (word(e+24)&65535)==65535);
        const auto packed=read(word(e+12),n);
        const auto p=packed.data();
        Bytes stock(size+16,0xaa),out=stock;
        assert(rain::decode(p,n,nullptr,0,0)==size);
        assert(rain::decode(p,n,out.data(),size-1,0)==UINT_MAX && out==stock);
        assert(refpack::decompress(p,n,stock.data(),size,0)==size);
        assert(rain::decode(p,n,out.data(),size,0)==size);
        if(id==0x622b9cd7 && group-0x40804300u<3){
            check(stock,out,size,group==0x40804300);
            const auto first=out;
            rain::atmosphere(out.data(),size);
            assert(first==out);
            tiers|=1u<<(group-0x40804300u);
        }else{assert(stock==out);++other;}
    }
    assert(tiers==7 && other==6);
    puts("PASS rain: 3 native tiers, 4 emitters, 34 floats, 6 untouched collections, modified assets and decode guards");
    return 0;
}
}
