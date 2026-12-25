#pragma once
namespace compositionTest {
static unsigned ends,begins,draws,originals,webThread;
static bool loseOnce;
static Byte web[0x158],viewer[0x2b4],camera[0x58],renderer[48],stats[8],materials[2];
static void __fastcall end(Byte* v,void*){
    assert(v==viewer && GetCurrentThreadId()==webThread);++ends;
}
static bool __fastcall begin(Byte* v,void*){
    assert(v==viewer && GetCurrentThreadId()==webThread);++begins;
    if(!loseOnce)return true;
    loseOnce=false;
    return false;
}
static void __fastcall draw(Byte* r,void*,Byte* v,Byte* s,Byte* material){
    assert(r==renderer && v==viewer && s==stats && material==materials+web[0x68]);
    assert(word(r+8)!=word(r+12));
    end(v,nullptr);++draws;
    begin(v,nullptr);
    sim16::put(r+12,word(r+8));sim16::put(r+28,word(r+24));
}
static void __fastcall original(Byte* w,void*,Byte* v,Byte* s,unsigned flags){
    assert(w==web && v==viewer && s==stats && flags==0x1234 && GetCurrentThreadId()==webThread);
    ++originals;
}
static void check(){
    loadtest::mock(webComposition::end,end);loadtest::mock(webComposition::begin,begin);
    loadtest::mock(webComposition::draw,draw);loadtest::mock(webComposition::original,original);
    webThread=GetCurrentThreadId();
    auto frame=[](){webComposition::render(web,nullptr,viewer,stats,0x1234);};
    sim16::put(viewer+0x2a4,&camera[0]);sim16::put(camera+0x40,1u);
    sim16::put(web+0x4c,materials+0);sim16::put(web+0x50,materials+1);
    frame(); // menu
    InterlockedExchangePointer(&sdkTerrain,state);
    frame(); // inactive
    web[0x3c]=1;frame(); // software
    sim16::put(web+0x154,&renderer[0]);
    sim16::put(camera+0x40,0u);frame(); // no target
    sim16::put(camera+0x50,1u);
    assert(originals==4);
    frame();assert(ends==1 && begins==1 && !draws);
    loseOnce=true;frame();assert(ends==2 && begins==3 && !loseOnce);
    Byte commands[84]={},points[264]={};
    commands[12]=1;
    sim16::put(renderer+8,commands+0);sim16::put(renderer+24,points+0);
    for(unsigned i=0;i<256;i++){
        web[0x68]=Byte(i&1);
        sim16::put(renderer+12,commands+(i%3?84:28));
        sim16::put(renderer+28,points+(i%3?264:0));
        frame();
        assert(word(renderer+12)==word(renderer+8) && word(renderer+28)==word(renderer+24));
        frame(); // no repeat composition
    }
    assert(draws==256 && ends==514 && begins==515 && originals==4);
    sim16::put(renderer+28,points+44);frame();
    sim16::put(renderer+12,commands+3);frame();
    assert(originals==6);
    sim16::put(renderer+12,commands+28);
    sim16::put(renderer+28,points+0);
    sceneDevice::lost();frame();assert(originals==7 && draws==256);
    sceneDevice::restored();frame();assert(draws==257);
    InterlockedExchangePointer(&sdkTerrain,nullptr);
    puts("PASS EA WebKit hardware 256 lists and 256 idle frames, clear-only, 2D/3D, target loss and software fallback");
}
static void verify(Byte* base,bool enabled){
    assert(webComposition::matches(base));
    for(unsigned at:{0x964d1cu,0x635709u,0x6442b5u,0x6444f5u,0x37cf0u,0x3a370u,0x39080u}){
        base[at]^=1;assert(!webComposition::matches(base));base[at]^=1;
    }
    unsigned found=0;
    for(auto& p:patches)if(p.site==base+0x6356d0){
        assert(p.after.size()==7 && p.after[0]==0xe9);
        assert(unsigned(p.site)+5+word(p.after.data()+1)==unsigned(webComposition::render));
        ++found;
    }
    assert(found==unsigned(enabled));
    if(enabled){
        assert(unsigned(webComposition::draw)==unsigned(base+0x6442a0));
        assert(unsigned(webComposition::end)==unsigned(base+0x37cf0));
        assert(unsigned(webComposition::begin)==unsigned(base+0x3a370));
    }
    puts("PASS EA WebKit viewer handoff, native composition and seven mismatch guards");
}
}
