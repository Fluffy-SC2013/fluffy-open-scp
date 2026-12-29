#pragma once
#include "sdk_terrain_frustum_test.h"
namespace bandTest {
static unsigned misses;
static bool __fastcall fallback(Byte*,void*,const Byte*,const float*,const float*,int){
    ++misses;return true;
}
static float square(float v){return v*v;}
static bool reference(float factor,float blend,float scale,int lod,const float* eye,const float* a,const float* b){
    float x=.5f*(a[0]+b[0]),y=.5f*(b[1]+a[1]),z=.5f*(a[2]+b[2]);
    float radius=sqrtf(square(y-a[1])+square(x-a[0]));
    float delta=square(z-eye[2])+square(y-eye[1])+square(x-eye[0]);
    float close=sqrtf(delta)-radius,faraway=sqrtf(delta)+radius;
    float right=std::ldexp(1.f,lod);
    float left=lod?right*.5f:0;
    float prev=lod>1?left*.5f:0;
    float high=(right+right*blend)*factor*scale;
    float low=(left-(left-prev)*blend)*factor*scale;
    return (close>0?close:0)<=high && low<(faraway>0?faraway:0);
}
static unsigned issued,passed;
static bool full;
static void __fastcall submitTile(Byte* svt,void*,unsigned lod,unsigned x,unsigned y,unsigned){
    ++passed;
    if(full || lod)return;
    auto table=reinterpret_cast<Byte*>(word(svt+0x2f0));
    auto entries=reinterpret_cast<Byte*>(word(table+8));
    auto entry=entries+16*(x+y*4);
    if(!word(entry+12)){
        sim16::put(entry+12,1u);
        ++issued;
    }
}
static void checkTiles(){
    using namespace terrainBand::tiles;
    Byte svt[0x304]={},lut[24*3]={},cells[16*16]={},root[0x48]={};
    sim16::put(svt+0x300,3u);sim16::put(svt+0x2f0,lut);
    sim16::put(svt+0x2f4,lut+sizeof(lut));
    sim16::put(lut+4,4u);sim16::put(lut+8,cells);sim16::put(lut+12,cells+sizeof(cells));
    sim16::put(root,2u);sim16::put(root+0x44,9u);
    for(unsigned i=0;i<16;++i)sim16::put(cells+16*i+8,root);
    auto old=InterlockedExchange(&active,1);
    auto terrainBefore=InterlockedExchangePointer(&sdkTerrain,svt);
    auto original=terrainBand::tiles::pending;
    loadtest::mock(terrainBand::tiles::pending,submitTile);
    load42::enabled=true;load42::retire();load42::phase(7,true,false);
    assert(!load42::refinementGeneration);
    load42::world();
    assert(load42::refinementGeneration==load42::generation);
    auto visit=[&](unsigned frame){
        for(unsigned j=0;j<16;++j)request(svt,nullptr,0,j%4,j/4,frame);
    };
    full=true;visit(99);full=false;
    assert(!issued && passed==16);
    visit(99);visit(99);
    assert(issued==2);
    load42::phase(6,true,false);
    for(unsigned j=1;j<8;++j){visit(99+j);assert(issued==2+2*j);}
    for(unsigned j=0;j<16;++j)sim16::put(cells+16*j+12,0u);
    issued=passed=0;
    visit(110);assert(issued==2);
    request(svt,nullptr,1,0,0,110);request(svt,nullptr,2,0,0,110);
    assert(passed==4);
    sim16::put(cells+16*2+8,0u);
    request(svt,nullptr,0,2,0,110);
    sim16::put(root+0x44,8u);
    request(svt,nullptr,0,3,0,110);
    sim16::put(root+0x44,9u);sim16::put(root+4,1u);
    request(svt,nullptr,0,0,1,110);
    sim16::put(root+4,0u);
    InterlockedExchange(&active,0);request(svt,nullptr,0,1,1,110);
    InterlockedExchange(&active,1);
    assert(issued==6);
    load42::phase(4,true,false);visit(110);assert(issued==16);
    assert(!load42::refinementGeneration);
    load42::retire();load42::world();
    assert(!load42::refinementGeneration);
    load42::phase(6,true,false);
    for(unsigned j=0;j<16;++j)sim16::put(cells+16*j+12,0u);
    sim16::put(cells+16*2+8,root);
    issued=0;visit(110);assert(issued==2);
#ifdef OPENSCP_SKYLINE_MEMORY
    auto& room=sdk_va::streaming;
    const auto savedRoom=room;
    assert(load42::phase(0,false,true));
    const auto later=GetTickCount64()+10000;
    assert(room.refresh(later,74));
    visit(111);visit(111);assert(issued==4);
    // Even under pressure a missing ancestor must never leave a hole.
    sim16::put(cells+16*4+8,0u);
    request(svt,nullptr,0,0,1,111);
    assert(issued==5);
    sim16::put(cells+16*4+8,root);
    visit(112);assert(issued==7);
    assert(!room.refresh(later,640));
    visit(113);assert(issued==16);
    for(unsigned j=0;j<16;++j)sim16::put(cells+16*j+12,0u);
    assert(room.refresh(later,74));
    issued=0;visit(114);assert(issued==2);
    room=savedRoom;
    puts("PASS 8K post-UI terrain pressure: 2 covered pages per frame, missing coverage immediate, full recovery");
#endif
    load42::retire();assert(!load42::refinementGeneration);
    visit(110);assert(issued==16);
    load42::enabled=false;
    terrainBand::tiles::pending=original;
    InterlockedExchange(&active,old);InterlockedExchangePointer(&sdkTerrain,terrainBefore);
    puts("PASS EA SVT 16 covered refinements over 8 frames, root, quadrants, missing coverage, pool full, stock and reveal");
}
static void check(){
    checkTiles();
    frustumTest::check();
    using namespace terrainBand;
    Bytes region(0x25180),camera(0x3b0);
    auto prior=InterlockedExchangePointer(&sdkTerrain,region.data());
    unsigned saved=_mm_getcsr();_mm_setcsr(0x1f80);
    loadtest::mock(native,fallback);
    unsigned seed=29,accepted=0;
    auto number=[&](){seed=1664525*seed+1013904223;return float(int(seed>>9)-4194304)/4194304.f;};
    for(unsigned trial=0;trial<262144;trial++){
        const auto j=trial%131072;
        if(trial==131072){
            seed=29;
            _mm_setcsr(0x9f80);
        }
        const float size=(j&1)?2048.f:8192.f;
        float a[3]={number()*size,number()*size,number()*200};
        float span=1+float((j>>2)%128);
        float b[3]={a[0]+span,a[1]+span,a[2]+100};
        float eye[3]={number()*size,number()*size,number()*1000};
        float factor=float(j%63)+1,blend=float(j%17)/32.f,scale=1.f+number()*.75f;
        int lod=int((j>>1)%15);
        sim16::put(region.data()+0x25100,factor);
        sim16::put(region.data()+0x25104,blend);
        sim16::put(region.data()+0x25170,scale);
        memcpy(camera.data()+0x3a4,eye,12);
        bool hit=selectBand(region.data(),nullptr,camera.data(),a,b,lod);
        assert(hit==reference(factor,blend,scale,lod,eye,a,b));
        accepted+=unsigned(hit);
    }
    assert(accepted && accepted<262144 && !misses);
    float a[3]={0,0,-100},b[3]={0,0,100};
    for(int lod=0;lod<30;lod++){
        Band limits=band(1,0,1,lod);
        float eye[3]={limits.minDistance,0,0};
        assert(!intersects(limits,eye,a,b));
        eye[0]=limits.maxDistance;
        assert(intersects(limits,eye,a,b));
        eye[0]=std::nextafter(eye[0],FLT_MAX);
        assert(!intersects(limits,eye,a,b));
    }
    assert(selectBand(nullptr,nullptr,nullptr,nullptr,nullptr,-1));
    assert(selectBand(nullptr,nullptr,nullptr,nullptr,nullptr,30));
    _mm_setcsr(0x3f80);
    assert(selectBand(nullptr,nullptr,nullptr,nullptr,nullptr,1));
    _mm_setcsr(0x9fc0);
    assert(selectBand(nullptr,nullptr,nullptr,nullptr,nullptr,1));
    _mm_setcsr(saved);
    InterlockedExchangePointer(&sdkTerrain,nullptr);
    assert(selectBand(nullptr,nullptr,nullptr,nullptr,nullptr,1));
    InterlockedExchangePointer(&sdkTerrain,prior);
    assert(misses==5);
    printf("PASS EA terrain bands 262144 comparisons (FTZ off/on), %u hits, 90 edge checks, 5 fallbacks\n",accepted);
}
static void verify(Byte* base,bool enabled){
    frustumTest::verify(base,enabled);
    assert(terrainBand::matches(base));
    assert(terrainBand::tiles::matches(base));
    for(unsigned at:{0x7fd678u,0x7fd7ceu,0x7fd81du,0x7fd992u,0x80b225u,0x809949u,0x8098fcu,0x809186u}){
        base[at]^=1;assert(!terrainBand::tiles::matches(base));base[at]^=1;
    }
    for(auto at:{0x7fd678u,0x7fd7ceu,0x7fd81du,0x7fd992u}){
        assert(target(base+at)==base+0x80b1f0);
        unsigned hits=0;
        for(const auto& p:patches)if(p.site==base+at){
            assert(p.after.size()==5 && p.after[0]==0xe8);
            assert(unsigned(p.site)+5+word(p.after.data()+1)==unsigned(terrainBand::tiles::request));
            ++hits;
        }
        assert(hits==unsigned(enabled && at!=0x7fd678));
    }
    for(unsigned at:{0x9852bcu,0x7f8830u,0x7f7cb0u,0x7fc9b3u,0x7fca96u}){
        base[at]^=1;assert(!terrainBand::matches(base));base[at]^=1;
    }
    for(auto at:{0x7fc9b3u,0x7fca96u}){
        assert(target(base+at)==base+0x7f8830);
        unsigned hits=0;
        for(const auto& p:patches)if(p.site==base+at){
            assert(p.after.size()==5 && p.after[0]==0xe8);
            assert(unsigned(p.site)+5+word(p.after.data()+1)==unsigned(terrainBand::selectBand));
            ++hits;
        }
        assert(hits==unsigned(enabled));
    }
}
}
