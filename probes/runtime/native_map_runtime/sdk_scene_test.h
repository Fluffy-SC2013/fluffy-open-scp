#pragma once
namespace sceneTest {
static unsigned publications,misses,threadId;
static Byte* expectedSet;
static void __fastcall finish(Byte* set,void*){
    assert(threadId==GetCurrentThreadId() && set==expectedSet+8+96*publications);
    assert(word(expectedSet+0x1c8)==word(expectedSet+0x1cc));
    assert(word(expectedSet+0x1d8)==word(expectedSet+0x1dc));
    ++publications;
}
static void __fastcall fallback(Byte* set,void*,const float*,float,float){
    assert(set==expectedSet && threadId==GetCurrentThreadId());
    ++misses;
}
static void range(Byte* field,Bytes& array,unsigned end){
    sim16::put(field,array.data());
    sim16::put(field+4,array.data()+end);
    sim16::put(field+8,array.data()+array.size());
}
static void zoom(){
    Byte key[4]={},rows[4]={};
    for(float span:{2048.f,8192.f}){
        float at=span*.5f;
        scene::Point sample={{at,0,0,1}};
        scene::Policy p={{},span*span,1,{at*at,0,0,0},1,2};
        scene::lastView(key)={};
        unsigned swapped=0,last=0;
        auto run=[&](float shift,unsigned expected,unsigned epoch=1,unsigned device=2){
            p.eye[0]=shift;
            Byte level;
            auto& history=scene::lastView(key);
            const auto prior=scene::moved(history,key,rows,epoch,device,p)?&history.policy:nullptr;
            assert(scene::classify(p,&sample,&level,1,1,prior,1));
            history={unsigned(key),unsigned(rows),epoch,device,p};
            assert(level==expected);
            swapped+=unsigned(last!=level);last=level;
        };
        for(unsigned i=0;i<32;i++){run(.125f,0);run(-.125f,0);}
        assert(!swapped);
        run(-.125f,1);run(.125f,0);run(-4,1);run(at,0);run(-span,255);
        run(.125f,0);run(-.125f,1,2);run(.125f,0);run(-.125f,1,1,4);
        sample.xyzs[3]=0;run(.125f,0);run(-.125f,1);
    }
    puts("PASS 2K/8K retained LOD 63 alternating crossings to 0 switches, retreat, near, cull, jump, city and device");
}
// Keep the scalar decision independent of the SIMD envelope. Compare
// every result including skipped rows, shard tails and immediate slots.
static void movingEye(){
    constexpr unsigned n=65539;
    std::vector<scene::Point> samples(n);
    Bytes scalar(n),parallel(n);
    unsigned seed=17,changes=0;
    auto random=[&](){seed=seed*1664525u+1013904223u;return seed>>8;};
    for(unsigned pass=0;pass<12;++pass){
        const unsigned splits=1+pass%4,levels=(std::min)(4u,splits+1);
        scene::Policy p={{4096,4096,0},4096*4096,1,{256,4096,65536,4194304},splits,levels};
        scene::Policy prev=p;
        prev.eye[0]+=0.25f;
        if(pass%2)prev.lodSq=.999f;
        for(unsigned i=0;i<n;i++){
            float x=float(random()%8192);
            if(i%3)x=4096.f+float(16u<<(2*(i%4)))+float(int(random()%33)-16)/64.f;
            float scale=float(random()%512)/32.f;
            if(i%101==0)scale=NAN;
            if(i%173==0)x=INFINITY;
            samples[i]={{x,4096,0,scale}};
        }
        const unsigned retained=n-(pass*4097);
        assert(scene::classify(p,samples.data(),scalar.data(),n,1));
        for(unsigned i=0;i<retained;i++){
            const unsigned k=scalar[i];
            if(!k || k>=levels || k>splits)continue;
            const float s=samples[i].xyzs[3];
            if(!(s>0 && std::isfinite(s)))continue;
            const float cut=p.cuts[k-1],now=scene::distanceSq(p,samples[i])*p.lodSq;
            const float extent=s*s*p.lodSq;
            if(!(cut>extent && now>=cut && (now-cut)*(now-cut)<=4*cut*extent))continue;
            const float before=scene::distanceSq(prev,samples[i]),prior=before*prev.lodSq;
            if(before<prev.cullSq && prior<cut && (k==1 || prior>=p.cuts[k-2]) &&
               (cut-prior)*(cut-prior)<=4*prior*(s*s*prev.lodSq)){--scalar[i];++changes;}
        }
        for(unsigned lanes:{1u,2u,4u}){
            assert(scene::classify(p,samples.data(),parallel.data(),n,lanes,&prev,retained));
            assert(parallel==scalar);
        }
    }
    assert(changes);
    puts("PASS moving eye 65539 x 12 layouts, exact serial/parallel split crossings, immediate tails");
}
static void check(){
    zoom();
    movingEye();
    loadtest::mock(scene::publish,finish);
    loadtest::mock(scene::stock,fallback);
    threadId=GetCurrentThreadId();
    constexpr unsigned n=145001,m=12203,total=n+m;
    Byte model[0x200]={};
    expectedSet=model;
    Bytes retained(n*60),colors(n*20),immediate(m*56),tints(m*16);
    Bytes poses[4],rgb[4];
    float splits[]={10.f,20.f,40.f,80.f};
    sim16::put(model+0x18c,splits);
    sim16::put(model+0x194,100.f);
    sim16::put(model+0x1a8,0u);
    range(model+0x198,retained,n*60);
    range(model+0x1b0,colors,n*20);
    for(unsigned k=0;k<4;k++){
        poses[k].resize(56*total,0xcc);
        rgb[k].resize(16*total,0xcc);
        range(model+96*k+0x18,poses[k],0);
        range(model+96*k+0x28,rgb[k],0);
    }
    float eye[3]={};
    for(unsigned i=0;i<total;++i){
        bool live=i<n;
        auto p=live?retained.data()+60*i+4:immediate.data()+56*(i-n);
        auto c=live?colors.data()+20*i+4:tints.data()+16*(i-n);
        if(live)sim16::put(p-4,i+1==n?0xc0000000u:i%13==3?0x80000000u:0u);
        sim16::put(p,(i<<16)|(live && i%11?4u:0u));
        sim16::put(p+4,float(i%111));
        sim16::put(p+8,i%2?0.f:float(i%19));
        sim16::put(p+12,i%3?0.f:float(i%37));
        sim16::put(p+52,float(i));sim16::put(c,float(i));
        sim16::put(c+8,float(i%2));
    }
    InterlockedExchangePointer(&sdkTerrain,state);
    for(unsigned pass=0;pass<10;pass++){
        unsigned cuts=pass%5,levels=(std::min)(4u,cuts+1);
        bool rgba=pass>=5;
        float scale=pass%2?1.f:0.75f;
        eye[0]=pass%2?0.f:13.f;
        sim16::put(model+0x188,levels);
        sim16::put(model+0x190,cuts);
        sim16::put(model+0x1c0,rgba?0u:scene::empty);
        range(model+0x1c8,immediate,m*56);
        range(model+0x1d8,tints,m*16);
        publications=0;
        scene::submit(model,nullptr,eye,1.f,scale);
        assert(publications==levels && !misses);
        unsigned used[4]={};
        for(unsigned i=0;i<total;++i){
            bool live=i<n;
            auto p=live?retained.data()+60*i+4:immediate.data()+56*(i-n);
            if(live && (int(word(p-4))<0 || !(p[0]&4)))continue;
            float x=eye[0]-scene::scalar(p+4),y=-scene::scalar(p+8),z=-scene::scalar(p+12);
            float dist=cuts?(y*y+z*z)+x*x:(x*x+z*z)+y*y;
            if(dist>=10000.f)continue;
            unsigned k=cuts;
            while(k && dist*(scale*scale)<splits[k-1]*splits[k-1])--k;
            if(k>=levels)continue;
            assert(!memcmp(poses[k].data()+56*used[k],p,56));
            auto c=live?colors.data()+20*i+4:tints.data()+16*(i-n);
            if(rgba)assert(!memcmp(rgb[k].data()+16*used[k],c,16));
            ++used[k];
        }
        for(unsigned k=0;k<levels;k++){
            assert(word(model+96*k+0x1c)==unsigned(poses[k].data()+56*used[k]));
            assert(word(model+96*k+0x2c)==unsigned(rgb[k].data()+16*(rgba?used[k]:0)));
        }
    }
    assert(scene::parallelism(32768)==1);
    // A caller losing its city between snapshot and dispatch cannot
    // commit any output or clear pending immediate instances.
    range(model+0x1c8,immediate,m*56);range(model+0x1d8,tints,m*16);
    scene::Snapshot snap;
    auto stale=[](const scene::Policy& policy,const scene::Point* points,Byte* out,unsigned size,unsigned lanes,
                  const scene::Policy* prev,unsigned live){
        assert(size>=131072 && lanes==scene::parallelism(size));
        bool done=scene::classify(policy,points,out,size,lanes,prev,live);
        InterlockedIncrement(&meshEpoch);
        return done;
    };
    auto saved=Bytes(model,model+sizeof(model));
    poses[0][0]=0xab;
    assert(!scene::update(model,eye,1,1,snap,stale));
    assert(!memcmp(model,saved.data(),sizeof(model)) && poses[0][0]==0xab && !snap.busy);
    auto reset=[](const scene::Policy& policy,const scene::Point* points,Byte* out,unsigned size,unsigned lanes,
                  const scene::Policy* prev,unsigned live){
        bool done=scene::classify(policy,points,out,size,lanes,prev,live);
        sceneDevice::lost();
        sceneDevice::restored();
        return done;
    };
    assert(!scene::update(model,eye,1,1,snap,reset));
    sceneDevice::lost();
    assert(!scene::update(model,eye,1,1,snap));
    assert(!memcmp(model,saved.data(),sizeof(model)) && poses[0][0]==0xab && !snap.busy);
    sceneDevice::restored();
    puts("PASS device loss and reset during visibility preparation reject stale output before publication");
    // A growth request must reach the native owner with all vectors intact.
    range(model+0x1c8,immediate,m*56);range(model+0x1d8,tints,m*16);
    sim16::put(model+0x20,poses[0].data());
    auto before=Bytes(model,model+sizeof(model));
    scene::submit(model,nullptr,eye,1,1);
    assert(misses==1 && !memcmp(before.data(),model,sizeof(model)));
    sim16::put(model+0x190,5u);
    scene::submit(model,nullptr,eye,1,1);
    assert(misses==2);
    InterlockedExchangePointer(&sdkTerrain,nullptr);
    scene::submit(model,nullptr,eye,1,1);
    assert(misses==3);
    scene::Policy policy={{},10000,1,{100,400,1600,6400},4,4};
    std::vector<scene::Point> samples(total);
    for(unsigned i=0;i<total;++i)samples[i].xyzs[0]=float(i%112);
    Bytes serial(total),parallel(total);
    assert(scene::classify(policy,samples.data(),serial.data(),total,1));
    for(unsigned workers:{2u,4u}){
        assert(scene::classify(policy,samples.data(),parallel.data(),total,workers));
        assert(serial==parallel);
    }
    puts("PASS EA instance LOD 157204 inputs x 10 layouts, 1/2/4 lanes, holes, immediate, RGBA, order, fallback");
}
static void verify(Byte* base,bool enabled){
    assert(scene::matches(base));
    for(unsigned rva:{0x814d50u,0x812ed0u,0xb9550u,0x27fb24u,0x4443e9u}){
        base[rva]^=1;assert(!scene::matches(base));base[rva]^=1;
    }
    for(unsigned at:{0x27fb24u,0x4443e9u}){
        assert(base[at]==0xe8 && target(base+at)==base+0x814d50);
        unsigned found=0;
        for(const auto& p:patches)if(p.site==base+at){
            assert(p.after.size()==5 && p.after[0]==0xe8);
            assert(unsigned(p.site)+5+word(p.after.data()+1)==unsigned(scene::submit));
            ++found;
        }
        assert(found==unsigned(enabled));
    }
    if(enabled)assert(unsigned(scene::publish)==unsigned(base+0x812f90));
    puts("PASS EA scene both callers, five mismatch guards and native model publisher");
}
}
