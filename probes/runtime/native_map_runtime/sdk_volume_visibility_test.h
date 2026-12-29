#pragma once
namespace volumeTest {
using namespace unitAO;
static unsigned draws;
static Byte* game;
static void __cdecl submit(unsigned type,unsigned format,unsigned vb,unsigned startVertex,
    unsigned vertexCount,unsigned ib,unsigned startIndex,unsigned indexCount,unsigned instanceVB,
    unsigned first,unsigned count,void* stats){
    assert(type==4 && format==1 && vb==2 && !startVertex && vertexCount==8 &&
           ib==3 && !startIndex && indexCount==36 && instanceVB==4 &&
           first==0 && count==2 && stats==game);
    ++draws;
}
static void __cdecl sub(unsigned primitive,unsigned pass,unsigned texture,void* stats,unsigned a,unsigned b){
    assert(primitive==2 && !pass && texture && !a && !b && stats==game);
    ++draws;
}
static void __fastcall one(Byte*,void*,unsigned,unsigned,Byte**,void* stats){
    single(2,0,1,stats,0,0);
}
static void __fastcall groups(Byte*,void*,unsigned,unsigned,Byte**,void* stats){
    draw(4,1,2,0,8,3,0,36,4,0,2,stats);
}

// The scalar EA78 projection is the reference, including strict near/far
// clipping, exact division, finite checks and the area boundary.
struct ScalarProjection {
    float clip[16];
    unsigned width,height;
    bool tiny(const float* box,const float* world)const{
        // Project all eight corners, using EA 438420's column order.
        // A near-plane crossing cannot be classified by a projected box.
        if(!(box[3]>box[0] && box[4]>box[1] && box[5]>box[2]))return false;
        float x0=FLT_MAX,x1=-FLT_MAX,y0=FLT_MAX,y1=-FLT_MAX;
        for(unsigned b=0;b<8;b++){
            float x=box[(b&1)?3:0],y=box[(b&2)?4:1],z=box[(b&4)?5:2];
            auto coord=[&](unsigned j){
                return ((world[6+j]*z+world[3+j]*y)+world[j]*x)+world[9+j];
            };
            float a=coord(0),c=coord(1),d=coord(2);
            auto project=[&](unsigned j){
                return ((clip[8+j]*d+clip[4+j]*c)+clip[j]*a)+clip[12+j];
            };
            float w=project(3),depth=project(2);
            if(!(w>0 && depth>0 && depth<w && std::isfinite(w)))return false;
            float u=project(0)/w,v=project(1)/w;
            if(!std::isfinite(u) || !std::isfinite(v))return false;
            x0=(std::min)(u,x0);x1=(std::max)(u,x1);
            y0=(std::min)(v,y0);y1=(std::max)(v,y1);
        }
        // Use a pixel envelope, including partially covered edge pixels.
        // Both portable profiles set RB_AO_MIN_AREA to 25 square pixels.
        const float dx=(x1-x0)*float(width)*0.5f,dy=(y1-y0)*float(height)*0.5f;
        return dx>0 && dy>0 && (dx+1)*(dy+1)<25;
    }
};


static void compareProjection(){
    Projection p={{1,0,0,0, 0,1,0,0, 0,0,0.5f,1, 0,0,0,0},2048,2048};
    ScalarProjection ref{};
    unsigned seed=20261229,accepted=0,rejected=0;
    auto random=[&](){seed=seed*1664525u+1013904223u;return float(int(seed>>16)-32768)/32768.f;};
    const float box[]={-1,-1,-1,1,1,1};
    auto check=[&](const float* world){
        memcpy(ref.clip,p.clip,sizeof(p.clip));
        ref.width=p.width;ref.height=p.height;
        bool result=ref.tiny(box,world);
        assert(p.tiny(box,world)==result);
        if(result)++accepted;else ++rejected;
    };
    for(unsigned i=0;i<65536;i++){
        p.width=i&1?8192:2048;p.height=i&2?1080:p.width;
        float world[]={random(),random(),random(),random(),random(),random(),random(),random(),random(),
                       4096*random(),4096*random(),8192*random()};
        p.clip[0]=random();p.clip[4]=random();
        p.clip[7]=random()*.1f;p.clip[11]=1.f+random()*.5f;
        if(!(i%509))world[i%12]=NAN;
        if(!(i%503))world[i%12]=INFINITY;
        check(world);
    }
    assert(accepted>1000 && rejected>1000);
    p={{1,0,0,0,0,1,0,0,0,0,0.5f,0,0,0,0,1},2048,2048};
    float world[]={1,0,0,0,1,0,0,0,.25f,0,0,1};
    const float half=1.f/512.f;
    for(float s:{std::nextafter(half,0.f),half,std::nextafter(half,1.f)}){
        world[0]=world[4]=s;
        check(world);
    }
    puts("PASS exact AO visibility over 65536 moving projections and 25px boundary");
}
static void check(){
    compareProjection();
    Bytes manager(0x7600);
    Byte viewer[0x2c0]={},root[0x110]={},poses[112]={},rows[152]={};
    unsigned stamps[2]={2,4};
    unsigned short sorted[2]={1,0};
    float box[12]={0,0,0,0,0,0,-1,-1,-1,1,1,1};
    auto mgr=manager.data();
    Byte* view=viewer;
    game=root;graphics=&game;
    nativeDraw=submit;loadtest::mock(nativeLayer,groups);
    trafficTest::rangeAt(mgr+0x34,stamps,8);trafficTest::rangeAt(mgr+0x44,rows,152);
    trafficTest::rangeAt(mgr+0x50b8,sorted,4);trafficTest::rangeAt(root+0xdc,poses,112);
    sim16::put(mgr+0x74fc,1u);sim16::put(mgr+0x74f8,2u);sim16::put(mgr+0x74f4,3u);
    sim16::put(mgr+0x7508,4u);
    for(unsigned i=0;i<2;i++){
        sim16::put(rows+76*i+48,i);sim16::put(rows+76*i+52,box+0);
        Byte* pose=poses+56*i;
        for(unsigned j:{16u,20u,36u,52u})sim16::put(pose+j,1.f);
        sim16::put(pose+12,1024.f);
    }
    float clip[16]={1,0,0,0, 0,1,0,0, 0,0,0.5f,1, 0,0,0,0};
    memcpy(viewer+0xc0,clip,64);
    auto prior=InterlockedExchangePointer(&sdkTerrain,mgr);
    auto kept=[&](unsigned flags=2){
        draws=0;
        layer(mgr+24,nullptr,flags,0,&view,root);
        assert(!activeLayer && draws<=1);
        return draws;
    };
    for(unsigned resolution:{2048u,8192u}){
        sim16::put(viewer+0x2ac,resolution);sim16::put(viewer+0x2b0,resolution);
        assert(kept()==unsigned(resolution==8192));
        assert(kept(1));
        sim16::put(poses+12,12.f);assert(kept());
        sim16::put(poses+12,.5f);assert(kept());
        sim16::put(poses+12,1024.f);
    }
    sim16::put(viewer+0x2ac,2048u);sim16::put(viewer+0x2b0,2048u);
    assert(!kept());
    ++stamps[1];assert(kept());--stamps[1];
    sorted[1]=65535;assert(kept());sorted[1]=0;
    sim16::put(rows+56,1u);assert(kept());sim16::put(rows+56,0u);
    sim16::put(rows+48,42u);assert(kept());sim16::put(rows+48,0u);
    sim16::put(poses+16,0x7fc00000u);assert(kept());sim16::put(poses+16,1.f);
    sceneDevice::lost();assert(kept());sceneDevice::restored();
    Context ctx{mgr,viewer,sceneDevice::current(),city12::epoch()};
    assert(!omit(ctx,root,UINT_MAX,1) && !omit(ctx,root,1,2));
    assert(!kept());
    assert(stamps[0]==2 && stamps[1]==4 && sorted[0]==1 && sorted[1]==0);
    float world[16]={1,0,0,0,0,1,0,0,0,0,1,0,0,0,1024,1};
    singleMatrix=reinterpret_cast<const Byte*>(world);
    unsigned binding=unsigned(singleMatrix);
    singleBinding=reinterpret_cast<const Byte*>(&binding);
    for(unsigned i=0;i<3;i++){
        sim16::put(mgr+0x7548+i*4,-1.f);
        sim16::put(mgr+0x7558+i*4,0.5f);
    }
    nativeSub=sub;loadtest::mock(nativeLayer,one);
    for(unsigned size:{2048u,8192u}){
        sim16::put(viewer+0x2ac,size);sim16::put(viewer+0x2b0,size);
        assert(kept(1)==unsigned(size==8192));
        assert(kept(2));
        world[14]=1;assert(kept(1));world[14]=1024;
        ++binding;assert(kept(1));--binding;
        sim16::put(mgr+0x7558,0.f);assert(kept(1));sim16::put(mgr+0x7558,.5f);
    }
    singleMatrix=singleBinding=nullptr;
    puts("PASS EA noninstanced AO shared material, 2K/8K, near plane, binding and extent fallback");
    InterlockedExchangePointer(&sdkTerrain,prior);
    game=nullptr;graphics=nullptr;
    puts("PASS EA unit AO 2K/8K whole group, mixed distances, clip plane, async, missing slot, loss and bounds");
}
static void verify(Byte* base,bool enabled){
    assert(matches(base));
    for(unsigned at:{0x2ff345u,0xae660u,0xa00258u,0x926464u,0x2382a1u,0x2ffdd0u,0x2fec70u,0x2ff390u,0x373e0u,0x38420u,0xa7850u}){
        base[at]^=1;assert(!matches(base));base[at]^=1;
    }
    assert(target(base+0x2ff808)==base+0x373e0);
    assert(target(base+0x2ff345)==base+0xae660);
    unsigned found=0;
    for(const auto& p:patches)if(p.site==base+0x2ff345){
        assert(p.after[0]==0xe8 && unsigned(p.site)+5+word(p.after.data()+1)==unsigned(single));
        ++found;
    }
    assert(found==unsigned(enabled));
    for(auto at:{0x2ff808u,0x2ffdd0u}){
        unsigned hits=0;
        for(const auto& p:patches)if(p.site==base+at){
            assert(p.after.size()==5 && p.after[0]==(at==0x2ff808?0xe8:0xe9));
            assert(unsigned(p.site)+5+word(p.after.data()+1)==(at==0x2ff808?unsigned(draw):unsigned(layer)));
            ++hits;
        }
        assert(hits==unsigned(enabled));
    }
}
}
