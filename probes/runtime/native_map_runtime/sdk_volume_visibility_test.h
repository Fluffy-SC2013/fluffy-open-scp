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
static void __fastcall groups(Byte*,void*,unsigned,unsigned,Byte**,void* stats){
    draw(4,1,2,0,8,3,0,36,4,0,2,stats);
}
static void check(){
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
    InterlockedExchangePointer(&sdkTerrain,prior);
    game=nullptr;graphics=nullptr;
    puts("PASS EA unit AO 2K/8K whole group, mixed distances, clip plane, async, missing slot, loss and bounds");
}
static void verify(Byte* base,bool enabled){
    assert(matches(base));
    for(unsigned at:{0x926464u,0x2382a1u,0x2ffdd0u,0x2fec70u,0x2ff390u,0x373e0u,0x38420u,0xa7850u}){
        base[at]^=1;assert(!matches(base));base[at]^=1;
    }
    assert(target(base+0x2ff808)==base+0x373e0);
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
