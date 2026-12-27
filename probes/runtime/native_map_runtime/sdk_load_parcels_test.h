#pragma once
namespace parcelTest {
using namespace loadAccel::parcels;
// Reproduce the previous composition, including both clipped endpoints,
// non-monotone polygons and the final two parcel-front overrides.
static bool reference(const float* p,const float* q,float& depth){
    bool hit=false;
    depth=4194304.f;
    auto take=[&](float x,float y){
        hit=true;
        for(unsigned i:{2u,0u}){
            float dx=x-p[i],dy=y-p[i+1];
            depth=(std::min)(depth,dy*dy+dx*dx);
        }
    };
    for(unsigned i=0;i<8;i+=2)if(retail::insideQuad(p,q+i))take(q[i],q[i+1]);
    for(unsigned i=0,j=6;i<8;j=i,i+=2){
        float lo,hi;
        unsigned edge=99;
        if(retail::clipQuad(q+i,q+j,p,&lo,&hi,&edge)){
            for(float t:{lo,hi})take(q[i]+(q[j]-q[i])*t,q[i+1]+(q[j+1]-q[i+1])*t);
        }
    }
    if(retail::insideQuad(q,p) || retail::insideQuad(q,p+2)){depth=0;return true;}
    return hit;
}
static unsigned fallbacks;
static bool __fastcall fallback(Byte*,void*,const float*,int,float*){++fallbacks;return false;}
static void __fastcall fallbackSet(Byte*,void*,float,Byte*,const float*,unsigned){++fallbacks;}
static void check(){
    static Byte manager[0xb0];
    unsigned stamps[]={1,2,3,4},ids[]={0,1,2,3};
    auto parcel=reinterpret_cast<Byte*>(ids);
    float slots[4][3]={};
    sim16::put(manager+0x98,stamps);sim16::put(manager+0x9c,stamps+4);
    sim16::put(manager+0xa8,slots);sim16::put(manager+0xac,slots+4);
    zoning=[](){return manager;};
    loadtest::mock(stockPoly,fallback);loadtest::mock(stockSet,fallbackSet);
    float p[8]={},q[8]={},depth;
    load42::enabled=true;
    load42::phase(7,true,false);
    unsigned seed=123;
    auto number=[&](){seed=1664525u*seed+1013904223u;return float(int(seed>>10)-2097152)/256.f;};
    struct Hit {unsigned ref[3],flags;float d[6];};
    static_assert(sizeof(Hit)==40);
    unsigned original=_mm_getcsr();
    for(unsigned ftz:{0u,0x8000u}){
        _mm_setcsr(0x1f80|ftz);
        for(unsigned i=0;i<65536;++i){
            for(auto& v:p)v=number();
            for(auto& v:q)v=number();
            if(i%3==0)memcpy(p+6,p,8);
            if(i%5==0)memcpy(q+2,q,8);
            if(i%7==0)memcpy(q,p,16);
            if(i%11==0){p[0]=0;p[2]=1.f/256;p[3]=p[1];}
            if(i%13==0){q[3]=q[1];q[2]=q[0]+1.f/65536;}
            if(i%17==0)p[3]=p[1];
            if(i%19==0){p[0]=p[2];p[4]=p[6];}
            for(unsigned j=0;j<4;++j)memcpy(slots[j],p+2*j,8);
            float expected;
            bool found=reference(p,q,expected);
            assert(poly(parcel,nullptr,q,4,&depth)==found && !memcmp(&depth,&expected,4));
            Hit h={{1,2,3},128,{0,5,6,7,8,1048576}},ref=h;
            unsigned flags=i|1;
            float dist=float(i%10);
            for(unsigned k=0;k<6;++k){
                if(flags&(1u<<k)){ref.flags|=1u<<k;if(dist<=ref.d[k])ref.d[k]=dist;}
                if(found && expected<=ref.d[5])ref.d[5]=expected;
            }
            set(reinterpret_cast<Byte*>(&h),nullptr,dist,parcel,q,flags);
            assert(!memcmp(&ref,&h,sizeof(h)));
        }
    }
    _mm_setcsr(original);
    assert(!fallbacks);
    stamps[2]=0;poly(parcel,nullptr,q,4,&depth);stamps[2]=3;
    ids[0]=4;poly(parcel,nullptr,q,4,&depth);ids[0]=0;
    poly(parcel,nullptr,q,3,&depth);poly(parcel,nullptr,q,4,q);
    Hit h={};
    set(reinterpret_cast<Byte*>(&h),nullptr,1,parcel,q,2);
    // Use adjacent lots, separated lots and thin overlapping strips.
    unsigned sums[2]={};
    float box[]={0,0,0,16,16,16,16,0};
    auto run=[&](bool packed){
        auto start=std::chrono::steady_clock::now();
        for(unsigned i=0;i<262144;++i){
            float x=float(i%101)-50.f,y=float(i%29)-14.f;
            float other[]={x,y,x,y+20,x+12,y+20,x+12,y};
            bool hit=packed?overlap(box,other,depth):reference(box,other,depth);
            sums[packed]+=unsigned(hit)+unsigned(depth);
        }
        return std::chrono::duration_cast<std::chrono::microseconds>(std::chrono::steady_clock::now()-start).count();
    };
    auto before=run(false),after=run(true);
    assert(sums[0]==sums[1]);
    printf("PASS 131072 exact parcel and six-channel comparisons, 262144 pairs before=%lldus fused=%lldus\n",before,after);
    for(unsigned j=0;j<4;++j)memcpy(slots[j],box+2*j,8);
    sums[0]=sums[1]=0;
    auto volatile previous=&reference;
    auto channels=[&](bool packed){
        auto start=std::chrono::steady_clock::now();
        for(unsigned i=0;i<262144;++i){
            float x=float(i%23)-10.f,y=float(i%17)-8.f;
            float other[]={x,y,x,y+20,x+12,y+20,x+12,y};
            Hit out={{1,2,3},0,{10,20,30,40,50,1048576}};
            if(packed)set(reinterpret_cast<Byte*>(&out),nullptr,3,parcel,other,1);
            else{
                out.flags=1;out.d[0]=3;
                for(unsigned k=0;k<6;++k)
                    if(previous(box,other,depth) && depth<=out.d[5])out.d[5]=depth;
            }
            sums[packed]+=out.flags+unsigned(out.d[0]+out.d[5]);
        }
        return std::chrono::duration_cast<std::chrono::microseconds>(std::chrono::steady_clock::now()-start).count();
    };
    before=channels(false);after=channels(true);
    assert(sums[0]==sums[1]);
    printf("PASS bit-zero graphics overlap 1572864 to 262144 tests before=%lldus fused=%lldus\n",before,after);
    load42::retire();load42::enabled=false;
    poly(parcel,nullptr,q,4,&depth);
    assert(fallbacks==6);
}
}
