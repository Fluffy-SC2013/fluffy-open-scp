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
    // compare everything else including materials, audio, unrelated rates and padding.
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
            if((at>=102527+320 && at<102527+356) || (at>=102527+166 && at<=102527+202))assert(value<1);
            memcpy(out.data()+at,stock.data()+at,4);
        }
    };
    for(unsigned base=75802;base<78027;base+=445){
        for(unsigned slot:{8u,12u,16u})
            assert(scalar(out.data()+base+slot)==2*scalar(stock.data()+base+slot));
        assert(scalar(out.data()+base+100)==.75f*scalar(stock.data()+base+100));
        assert(scalar(out.data()+base+178)<.25f);
        assert(!scalar(out.data()+base+174) && !scalar(out.data()+base+182));
        restore(base+8,3);
        restore(base+100,1);restore(base+178,1);restore(base+194,3);
    }
    for(unsigned i=0;i<3;++i){
        const unsigned block=808711+157*i-(low?436:0);
        const auto p=stock.data()+block;
        assert(p[59]==1 && p[60]==4 && _byteswap_ulong(word(p+61))==4);
        assert(_byteswap_ulong(word(p+153))==(i?144+i:63));
        const auto q=out.data()+block;
        assert(!scalar(p+73) && !scalar(p+85));
        assert(scalar(q+73)<scalar(q+85) && scalar(q+85)<scalar(p+97));
        assert(scalar(p+97)==(i?.2f:.3f) && scalar(p+109)==.5f);
        restore(block+73,1);
        restore(block+85,1);
    }
    for(unsigned base:{101196u,101641u}){
        assert(scalar(out.data()+base+100)==(low?4.f:13.f));
        assert(scalar(out.data()+base+178)==.81f);
        restore(base+100,1);restore(base+178,1);
    }
    auto fade=[&](unsigned first,unsigned peak,unsigned count){
        assert(scalar(out.data()+first-4)==0 && scalar(out.data()+first+count*4)==0);
        for(unsigned i=0;i<count;++i){
            const auto p=out.data()+first+i*4;
            assert(scalar(p)<1 && (i<=peak?scalar(p)>scalar(p-4):scalar(p)<scalar(p-4)));
        }
        restore(first,count);
    };
    fade(78027+174,2,10);restore(78027+226,3);
    for(unsigned base:{203159u,203668u}){
        assert(scalar(out.data()+base+134)<scalar(stock.data()+base+134));
        assert(scalar(out.data()+base+142)>scalar(stock.data()+base+142));
        assert(scalar(out.data()+base+234)<scalar(out.data()+base+258));
        restore(base+134,4);fade(base+190,1,8);restore(base+234,9);restore(base+270,3);
    }
    for(unsigned base:{204177u,204662u}){fade(base+178,0,2);restore(base+198,12);}
    fade(205147+194,2,16);restore(205147+270,9);
    for(unsigned base:{101196u,101641u}){restore(base+194,3);restore(base+268,1);}
    restore(102086+170,2);restore(102086+190,3);
    restore(102527+60,2);restore(102527+126,2);restore(102527+170,3);
    restore(102527+194,3);restore(102527+268,2);restore(102527+296,1);
    restore(102527+324,8);
    assert(scalar(stock.data()+78027+300)==1.5f);
    assert(scalar(out.data()+78027+300)==1.75f);
    restore(78027+300,1);
    const unsigned shift=low?0:545;
    const unsigned slot=826242+shift,source=827482+shift;
    assert(stock[slot]==8 && scalar(stock.data()+slot+7)==0);
    assert(out[slot]==0 && _byteswap_ulong(word(out.data()+slot+105))==113);
    assert(out[source]==2 && _byteswap_ulong(word(out.data()+source+105))==8);
    assert(!memcmp(out.data()+slot+1,stock.data()+source+1,104));
    assert(!memcmp(out.data()+slot+109,stock.data()+slot+109,109)); // sound 62
    assert(out[826706+shift]==0 && out[826706+shift+108]==110);
    for(unsigned i=0;i<4;++i){
        const unsigned block=826997+shift+109*i;
        constexpr unsigned types[]={10,9,1,1},indices[]={9,1,202,203};
        assert(out[block]==types[i] && out[block+108]==indices[i]);
    }
    memcpy(out.data()+slot,stock.data()+slot,109);
    const unsigned meta=624387;
    auto span=[&](unsigned offset,std::initializer_list<float> values){
        for(float v:values){
            assert(scalar(out.data()+meta+offset)==v);
            memcpy(out.data()+meta+offset,stock.data()+meta+offset,4);
            offset+=4;
        }
    };
    span(8,{.55f,.9f,0.f,3.5f,7.f,1.f,8.f});
    span(68,{-110.f,-110.f,140.f,110.f,110.f,260.f});
    assert(out==stock);
    for(unsigned at:{0u,102527u,size-1}){
        out=stock;out[at]^=1;
        rain::atmosphere(out.data(),size);
        out[at]^=1;
        assert(out==stock);
    }
}
static void linkWeather(){
    using namespace rainSky;
    auto clocks=std::make_unique<swarm::Clocks>();
    Byte world[96]={},rain[0x180]={},stats[76]={};
    sim16::put(world+0x14,1u);sim16::put(world+0x18,2u);
    sim16::put(rain+0x14,0xc13bfd38u);sim16::put(rain+0x1c,0x0200006fu);
    sim16::put(rain+0x24,1u);sim16::put(rain+0x44,1u);
    sim16::put(rain+0x140,0x1000u);sim16::put(rain+0x144,0x1058u);
    const float dt=.125f;
    auto p=swarm::begin(*clocks,world,dt,stats,8,2);
    auto step=[&](float t){
        clocks->sky.advance(8,2,p.previous,p.current,p.peak,t);
        p=swarm::begin(*clocks,world,dt,stats,8,2);
        return read(8,2);
    };
    auto group=[&](){assert(swarm::split(&p,0x693c8a,rain,dt,stats)==dt);};
    sim16::put(rain+0x14,0x12345678u);group();assert(!p.peak);
    sim16::put(rain+0x14,0xc13bfd38u);sim16::put(rain+0x28,2u);group();assert(!p.peak);
    sim16::put(rain+0x28,0u);
    assert(!swarm::split(&p,0x693cae,rain,0,stats) && !p.peak);
    sim16::put(rain+0x14,UINT_MAX);sim16::put(rain+0x18,UINT_MAX);
    group();assert(!p.peak);
    sim16::put(rain+0x4c,1.f);sim16::put(rain+0x50,200.f);
    sim16::put(rain+0x144,0x1000u);
    assert(swarm::split(&p,0x693cae,rain,dt,stats)==dt && p.peak==1);
    p.peak=0;
    sim16::put(rain+0x1c,0x0200006du);
    group();assert(!p.peak);
    sim16::put(rain+0x14,0xa10671b0u);sim16::put(rain+0x18,0u);
    group();assert(p.peak>.7f && p.peak<1);
    sim16::put(rain+0x1c,0x0200006fu);sim16::put(rain+0x14,0xc13bfd38u);
    sim16::put(rain+0x144,0x1058u);
    assert(!intensity(0,0) && !intensity(7,0) && !intensity(2,1.1f));
    assert(intensity(4,.5f)<intensity(3,1) && intensity(4,.5f)>intensity(5,0));
    group();sim16::put(rain+0x44,5u);group();assert(p.peak==1);
    auto first=step(dt);assert(first.cover>first.mist && first.mist>0);
    assert(step(0).cover==first.cover);
    sim16::put(rain+0x44,1u);
    // Run past the five-second fill before checking the longer dry tail.
    unsigned pulses=0;
    float prior=0;
    for(int i=0;i<48;++i){
        group();const float flash=step(dt).flash;
        if(flash>prior){++pulses;assert(step(0).flash==flash);}
        prior=flash;
    }
    assert(pulses==1 && !prior);
    auto wet=read(8,2);
    assert(wet.cover==1 && wet.mist==1 && wet.wet==1 && !read(9,2).cover && !read(8,4).mist);
    float sky[24]={0,0,0,1, 0,0,1,.99995703f, .25f,.3f,1,.5f,
                   2,2,2,2, .8f,1.6f,0,0, .15f,2,2.5f,.001f};
    float out[24]={};
    assert(adjust(sky,6,{},out)==sky && adjust(sky,3,wet,out)==sky);
    assert(adjust(sky,6,wet,out)==out);
    assert(out[12]<out[13] && out[13]<out[14] && out[14]<sky[14]);
    assert(out[10]<sky[10] && out[15]==sky[15] && out[16]<sky[16] && out[17]<sky[17]);
    assert(out[20]>sky[20] && out[21]<sky[21] && out[22]==sky[22] && out[23]==sky[23]);
    float day=out[12];sky[6]=-1;
    assert(adjust(sky+4,3,wet,out)==out && out[8]>day && out[8]<sky[12]);
    sky[15]=3;assert(adjust(sky+4,3,wet,out)==sky+4);
    assert(adjust(sky+20,1,wet,out)==out && out[0]>sky[20]);
    sky[23]=.01f;assert(adjust(sky,6,wet,out)==sky);
    for(int i=0;i<37;++i)step(dt);
    assert(!read(8,2).cover && read(8,2).mist>0);
    for(int i=0;i<12;++i)step(dt);
    assert(!read(8,2).mist);
    auto clearing=read(8,2);
    assert(clearing.wet>.75f && clearing.clearing>0);
    sky[6]=1;sky[15]=2;sky[23]=.001f;
    assert(adjust(sky,6,clearing,out)==out && out[12]>sky[12] && out[13]<out[12]);
    for(int i=0;i<250;++i)step(dt);
    assert(!read(8,2).wet && !read(8,2).clearing);
    sky[4]=1;sky[6]=0;
    assert(adjust(sky,6,{},out)==out && out[20]>sky[20] && out[21]>sky[21]);
    assert(dawn(1,0)>dawn(1,.15f) && !dawn(1,.3f) && !dawn(1,-.29f));
    sky[4]=-1;assert(adjust(sky,6,{},out)==sky);
    assert(!dawn(-1,0) && !dawn(0,1));
}
static unsigned __fastcall rawRead(Byte* source,void*,Byte* dst,unsigned n){
    memcpy(dst,source,n);
    return n;
}
static int replay(const wchar_t* path){
    linkWeather();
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
    unsigned tiers=0,other=0,raw=0;
    for(unsigned i=0;i<count;++i){
        const auto e=index.data()+8+28*i;
        if(word(e)!=0xea5118b0)continue;
        const auto group=word(e+4),id=word(e+8);
        const unsigned n=word(e+16)&0x7fffffff,size=word(e+20);
        if(n==size && !(word(e+24)&65535)){
            if(id!=0x622b9cd7 || group-0x40804300u>=3)continue;
            auto source=read(word(e+12),n);
            const auto before=source;
            Bytes out(n);
            loadtest::mock(files::read,rawRead);
            assert(files::consume(source.data(),nullptr,out.data(),n-1)==n-1);
            assert(!memcmp(out.data(),source.data(),n-1));
            assert(files::consume(source.data(),nullptr,out.data(),n)==n);
            assert(before==source);
            check(before,out,n,group==0x40804300);
            raw|=1u<<(group-0x40804300u);
            continue;
        }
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
    if(raw){
        assert(raw==7);
        puts("PASS raw map: three complete collections, short reads, preserved map edits, native lightning");
        return 0;
    }
    assert(tiers==7 && other==6);
    puts("PASS rain: 3 native tiers, dawn, clearing, wetness, 7 cloud emitters, 5 plumes, haze, 4 rain emitters, native lightning, sound unchanged, 6 untouched collections, modified assets and decode guards");
    return 0;
}
}
