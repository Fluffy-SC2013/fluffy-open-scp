#pragma once
// Actual synthetic cVehicleAgent rows through the normal batch builder,
// worker and movement adapters. Retail fallback is a scalar table model.
namespace fleet {
namespace v=vehicles30::motion48;
using sim16::put;
using verify13::setRange;
using load42::now;
using load42::Tick;
static float __fastcall distance(Byte* road,void*,float t,unsigned seg,unsigned dir){
    const auto c=reinterpret_cast<float*>(word(road+0xa0))+20*seg;
    if(t>=1.f)return dir?0.f:c[9];
    if(t<=0.f)return dir?c[9]:0.f;
    const unsigned i=unsigned(t*10);
    float f=(t-float(i)*.1f)*10.f;
    // 6C500D subtracts a single product for the first reverse interval.
    if(!i)return dir?c[9]-c[0]*f:c[0]*f;
    float a=c[i-1],b=c[i];
    return dir?(b-a)*(1-f)+(c[9]-b):a+(b-a)*f;
}
static void __fastcall inverse(Byte* road,void*,float d,unsigned seg,unsigned dir,float* t,float* over){
    auto c=reinterpret_cast<unsigned*>(word(road+0xa0))+20*seg;
    assert(v::inlineAdvanceCurve(c,dir,d,t,over));
}
struct Owner {
    Byte obj[0x300]={},graph[0x160]={},types[32]={};
    std::vector<Byte> paths,segments,entries,rows;
    std::vector<Byte*> buckets;
    std::vector<float> lengths;
    std::vector<unsigned> curves;
    const unsigned per;
    Owner(unsigned n,unsigned cars):paths(n*56),segments(n*76),entries(20*cars),rows(0x1e0*cars),
        buckets(cars),lengths(n),curves(20*n),per(cars/(2*n)){
        assert(per && per*2*n==cars && n<=16384);
        scale::Grid source(n);
        put(obj,0xd26b84u);put(obj+0x30,0x54abdf8cu);put(obj+0x29c,.1f);
        put(obj+0xa4,unsigned(graph));put(obj+0xdc,unsigned(graph));
        put(graph+0xa0,unsigned(curves.data()));put(graph+0x158,n);
        put(obj+0x1d4,unsigned(buckets.data()));put(obj+0x1d8,cars);
        setRange(graph,0x90,lengths.data(),4*n);setRange(obj,0x110,paths.data(),56*n);
        setRange(obj,0xa8,types,32);setRange(obj,0x21c,segments.data(),76*n);put(types+4,2u);
        for(unsigned i=0;i<n;i++){
            lengths[i]=source.curves[i].length;
            memcpy(curves.data()+20*i,source.curves[i].distances,40);
            for(unsigned lane=0;lane<2;lane++)put(segments.data()+76*i+16+4*lane,1.f);
            for(unsigned d=0;d<2;d++)
                setRange(paths.data()+56*i,24+16*d,entries.data()+20*(2*i+d)*per,20*per);
        }
        for(unsigned k=0;k<cars;k++){
            auto p=rows.data()+k*0x1e0,a=p+4;
            buckets[k]=p;put(p,k);put(a,0xd26b20u);
            a[0x1d2]=Byte(k&1);a[0x1d0]=255;
            put(a+0x9c,k/per);put(a+0x15c,float(3+k%11));put(entries.data()+k*20+16,k);
        }
    }
    void reset(unsigned round){
        for(unsigned k=0;k<buckets.size();++k){
            float t=(k%per+.25f+.01f*round)/per;
            put(entries.data()+20*k,(k/per)&1?t:1.f-t);
        }
    }
    unsigned move(){
        unsigned hash=0;
        for(unsigned k=0;k<buckets.size();++k){
            auto entry=entries.data()+20*k;
            auto a=buckets[word(entry+16)]+4;
            auto e=word(a+0x9c)&65535;
            float s=v::forward(graph,nullptr,vehicles30::real(entry),e/2,e&1);
            float t,over;
            v::advance(graph,nullptr,s+.1f*vehicles30::real(a+0x15c),e/2,e&1,&t,&over);
            assert(t>=0 && t<=1.00001f && over>=0);
            put(entry,t);hash=hash*31+word(&t)+word(&over);
        }
        return hash;
    }
};
static int queues(){
    LARGE_INTEGER freq;QueryPerformanceFrequency(&freq);
    const double us=1.e6/freq.QuadPart;
    puts("queue,round,legacy_us,indexed_us");
    for(unsigned n:{4u,16u,64u,256u,512u,1024u,2048u,4096u}){
        Owner cars(1,2*n);
        auto rows=cars.entries.data();
        for(unsigned i=0;i<16;i++){
            // Rotate the entire queue every round. A stale slot must miss.
            std::rotate(rows,rows+20,rows+20*n);
            Tick ticks[2]={};
            for(unsigned k=0;k<2;k++){
                const unsigned mode=k^(i&1);
                trafficMode::assisted=mode!=0;
                auto begin=now();
                for(unsigned j=0;j<n;j++){
                    unsigned id=UINT_MAX;
                    assert(vehicles30::vehicleId(cars.obj,cars.buckets[j]+4,0,id,j) && id==j);
                }
                ticks[mode]=now()-begin;
            }
            printf("%u,%u,%.3f,%.3f\n",n,i,us*ticks[0],us*ticks[1]);
        }
        trafficMode::assisted=true;
        unsigned id=UINT_MAX;
        assert(vehicles30::vehicleId(cars.obj,cars.buckets[1]+4,0,id,2) && id==1);
        assert(!vehicles30::vehicleId(cars.obj,cars.buckets[n]+4,0,id,n));
    }
    return 0;
}
static int run(const wchar_t* file){
    auto s=start(file);
    LARGE_INTEGER freq;QueryPerformanceFrequency(&freq);
    const double us=1.e6/freq.QuadPart;
    loadtest::mock(vehicles30::distance,distance);loadtest::mock(v::inverse,inverse);
    InterlockedExchangePointer(&sdkTerrain,state);
    trafficMode::assisted=true;
    puts("roads,cars,round,batch_us,move_us,submitted,hits,timeouts,checksum");
    for(unsigned cars:{10000u,20000u,40000u,80000u,160000u,320000u,640000u,1024000u}){
        const unsigned n=(std::min)(16000u,cars/10);
        Owner fleet(n,cars);
        v::storage.reset(new v::Mirror{});
        for(unsigned i=0;i<=32;i++){
            Tick stats[40]={};
            v::Frame f{fleet.obj,stats};
            fleet.reset(i);
            auto begin=now();
            v::submit(f);
            auto sent=now();
            v::current=&f;
            auto hash=fleet.move();
            v::current=nullptr;
            auto done=now();
            assert(stats[v::Forward]==cars && stats[v::Inverse]==cars);
            assert(stats[v::ForwardHit]==(f.cache?stats[v::SentCars]:0));
            fleet.reset(i);
            assert(hash==fleet.move());
            if(i)printf("%u,%u,%u,%.3f,%.3f,%u,%u,%u,%u\n",n,cars,i,(sent-begin)*us,(done-sent)*us,
                        unsigned(stats[v::SentCars]),unsigned(stats[v::ForwardHit]),unsigned(stats[v::Timeout]),hash);
            if(!f.cache)until([&]{return ReadAcquire(&s->memory->motion.state)!=1;});
        }
    }
    v::clear();retire();clearGraphs();
    return 0;
}
}
