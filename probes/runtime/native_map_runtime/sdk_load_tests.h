#pragma once
// Synthetic single-owner objects; no game code is executed.
namespace loadtest {
template<class Fn,class Mock>
static void mock(Fn& dst,Mock src){
    static_assert(sizeof(dst)==sizeof(src));
    memcpy(&dst,&src,sizeof(src));
}
static unsigned physical,reads,tells;
static unsigned __fastcall fileRead(Byte*,void*,Byte* dst,unsigned n){
    ++reads;
    unsigned count=(std::min)(n,270000u-physical);
    for(unsigned i=0;i<count;i++)dst[i]=Byte(physical++);
    return count;
}
static unsigned __fastcall fileTell(Byte*,void*,unsigned mode){
    if(!mode)++tells;
    return mode==2?physical-270000:mode?0:physical;
}
static bool __fastcall fileSeek(Byte*,void*,int offset,unsigned mode){
    unsigned next=(mode==2?270000:mode?physical:0)+offset;
    if(next>270000)return false;
    physical=next;
    return true;
}
static void streams(){
    mock(files::read,fileRead);
    mock(files::tell,fileTell);
    mock(files::seek,fileSeek);
    Byte file[0x22c]={},out[32]={};
    assert(files::bind(file));
    for(unsigned i=0;i<1024;i++){
        assert(files::consume(file,nullptr,out,4)==4 && out[0]==Byte(i*4));
    }
    assert(reads==1 && physical==262144);
    assert(files::position(file,nullptr,0)==4096);
    assert(files::position(file,nullptr,2)==4096u-270000);
    assert(files::reposition(file,nullptr,-4,1));
    assert(files::consume(file,nullptr,out,4)==4 && out[0]==252 && reads==1);
    assert(files::reposition(file,nullptr,262145,0));
    assert(files::consume(file,nullptr,out,4)==4 && reads==2);
    for(int k=0;k<50;++k){
        assert(files::reposition(file,nullptr,128,0));
        assert(files::consume(file,nullptr,out,4)==4 && out[0]==128);
        assert(files::reposition(file,nullptr,265000,0));
        assert(files::consume(file,nullptr,out,4)==4 && out[0]==Byte(265000u&255));
    }
    assert(reads==2);
    assert(files::reposition(file,nullptr,262140,0));
    assert(files::consume(file,nullptr,out,8)==8 && reads==3 && tells==2);
    for(unsigned i=0;i<8;i++)assert(out[i]==Byte(252+i));
    // Previous window started one byte late. The gap above required a read.
    // Prime a contiguous pair, then repeatedly span it with a scalar.
    assert(files::reposition(file,nullptr,0,0));
    assert(files::consume(file,nullptr,out,4)==4);
    const unsigned before=reads;
    for(unsigned i=1;i<4;++i){
        assert(files::reposition(file,nullptr,262144-i,0));
        assert(files::consume(file,nullptr,out,4)==4 && reads==before);
        assert(files::position(file,nullptr,0)==262148-i && physical==270000);
        for(unsigned j=0;j<4;j++)assert(out[j]==Byte(j-i));
    }
    assert(files::reposition(file,nullptr,262142,0));
    Bytes crossing(7864);
    unsigned priorReads=reads;
    assert(files::consume(file,nullptr,crossing.data(),7864)==7858);
    assert(reads==priorReads+1 && physical==270000);
    for(unsigned i=0;i<7858;++i)assert(crossing[i]==Byte(i-2));
    puts("PASS SDK30 cross-window short tail and EOF");
    assert(files::reposition(file,nullptr,-3,2));
    assert(files::consume(file,nullptr,out,32)==3 && files::consume(file,nullptr,out,1)==0);
    // A large direct read has no active window. Returning to the last
    // index page should only restore its physical cursor, never reread it.
    assert(files::reposition(file,nullptr,0,0));
    assert(files::consume(file,nullptr,out,4)==4);
    assert(files::reposition(file,nullptr,262145,0));
    Bytes payload(262144);
    assert(files::consume(file,nullptr,payload.data(),262144)==7855);
    assert(files::reposition(file,nullptr,-2,1) && physical==269998);
    const unsigned directReads=reads;
    assert(files::reposition(file,nullptr,128,0));
    assert(files::consume(file,nullptr,out,4)==4 && out[0]==128 && reads==directReads);
    assert(files::position(file,nullptr,0)==132 && physical==262144);
    files::detach(file);
    assert(!files::find(file));
}
static void windowBudget(){
    Byte owners[65][8]={};
    for(auto& f:owners)assert(files::bind(f));
    for(unsigned i=0;i<64;++i)
        assert(files::acquireWindow(*files::find(owners[i]),files::sdk_file_window()));
    auto last=files::find(owners[64]);
    assert(!files::acquireWindow(*last,files::sdk_file_window()));
    files::detach(owners[0]);
    assert(files::acquireWindow(*last,files::sdk_file_window()));
    for(auto& f:owners)files::detach(f);
    assert(files::allocated==64 && files::freeCount==64);
    Byte entries[513][8]={};
    Byte* seen[512]={};
    for(auto& f:entries){
        auto& old=seen[&files::slot(f)-files::slots];
        if(!old){old=f;continue;}
        assert(files::bind(old) && files::bind(f));
        files::detach(old);
        assert(files::find(f) && !files::find(old));
        files::detach(f);
        return;
    }
    assert(false);
}
static unsigned accepted;
static bool __fastcall submit(textures::Slot* s,void*,Byte** head){
    if(accepted==2)return false;
    ++accepted;s->texture=*head;return true;
}
static void __fastcall reset(textures::Slot* s,void*){*s={};}
static void __fastcall finish(Byte*,void*,textures::Slot* s){*s={};}
static void __fastcall force(Byte*,void*,Byte** target){
    for(auto& s:textures::extra)assert(s.texture!=*target);
}
static unsigned __fastcall status(Byte*,void*){return 1;}
static void slots(){
    Byte mgr[0x160]={},items[24]={};
    Byte* ring=mgr+0xdc;
    Byte* queue[24];
    for(unsigned i=0;i<24;i++)queue[i]=items+i;
    auto& head=*reinterpret_cast<Byte***>(ring+0x4c);
    head=queue;
    *reinterpret_cast<Byte***>(ring+0x5c)=queue+20;
    *reinterpret_cast<Byte***>(ring+0x54)=queue+24;
    *reinterpret_cast<Byte**>(ring)=mgr;
    mock(textures::submit,submit);mock(textures::reset,reset);
    mock(textures::finish,finish);mock(textures::stockForce,force);
    mock(textures::status,status);
    memcpy(ring+4,queue,4);
    textures::feed(ring,mgr,12);
    assert(!accepted && head==queue);
    memset(ring+4,0,4);
    queue[1]=queue[0];
    textures::feed(ring,mgr,12);
    assert(accepted==1 && head==queue+1 && textures::mask(ring)==1);
    textures::extra[0].job=mgr;
    queue[1]=items+1;
    textures::feed(ring,mgr,12);
    assert(head==queue+2 && textures::mask(ring)==3);
    accepted=3;
    for(auto& s:textures::extra)if(s.texture)s.job=mgr;
    textures::feed(ring,mgr,12);
    assert(head==queue+12 && textures::mask(ring)==4095);
    textures::force(ring,nullptr,queue+5);
    assert(!(textures::mask(ring)&32));
    for(auto& s:textures::extra)s.job=nullptr;
    textures::clear(ring);
    assert(!textures::mask(ring) && !textures::owner);
    head=queue;
    textures::feed(ring,mgr,textures::sdk_texture_budget(0,20));
    assert(head==queue+4 && textures::mask(ring)==15);
    textures::feed(ring,mgr,0);
    assert(!textures::mask(ring));
    textures::clear(ring);
}
static unsigned builds;
static void __fastcall generate(Byte* obj,void*){
    ++builds;
    auto vec=reinterpret_cast<mesh::Vector*>(obj+16);
    for(unsigned i=0;i<3;i++){
        vec[i].end=vec[i].limit;
        memset(vec[i].first,i==1?0:int(10+i),vec[i].end-vec[i].first);
    }
}
static void meshes(){
    InterlockedExchangePointer(&sdkTerrain,state);
    state[0x78]=7;
    mesh::Generator original;
    mock(original,generate);
    for(bool junction:{true,false}){
        alignas(8) Byte obj[0x2b00]={},v[168]={},idx[6]={};
        auto vec=reinterpret_cast<mesh::Vector*>(obj+16);
        vec[0]={v,v,v+168,0};vec[1]={idx,idx,idx+6,0};
        vec[2]={obj+0x44,obj+0x44,obj+0x44+88,0};
        builds=0;
        mesh::generate(obj,junction,original);
        for(int i=0;i<3;i++){vec[i].end=vec[i].first;vec[i].first[0]=0;}
        mesh::generate(obj,junction,original);
        assert(builds==1 && v[0]==10 && idx[0]==0 && obj[0x44]==12);
        obj[0x390]++;
        mesh::generate(obj,junction,original);
        assert(builds==2);
        releaseMeshes();
        mesh::generate(obj,junction,original);
        assert(builds==2);
        // Same geometry, different owner and backing allocations.
        alignas(8) Byte other[0x2b00]={},v2[168]={},i2[6]={};
        auto dst=reinterpret_cast<mesh::Vector*>(other+16);
        dst[0]={v2,v2,v2+168,0};dst[1]={i2,i2,i2+6,0};
        dst[2]={other+0x44,other+0x44+88,other+0x44+88,0};
        memset(other+0x44,12,88);
        other[0x390]=1;
        mesh::generate(other,junction,original);
        assert(builds==2 && v2[0]==10 && dst[1].end==i2+6);
        dst[2].first[0]=9;
        mesh::generate(other,junction,original);
        assert(builds==3);
        releaseMeshes();
        InterlockedIncrement(&meshMap);
        mesh::generate(other,junction,original);
        assert(builds==4);
        releaseMeshes();
        dst[2].end=dst[2].first;
        mesh::generate(other,junction,original);
        assert(builds==5);
        state[0x78]=0;
        mesh::generate(obj,junction,original);
        assert(builds==6);
        state[0x78]=7;
        mesh::generate(obj,junction,original);
        const unsigned baseline=builds;
        obj[0x44]=19;
        v[0]=77;
        assert(!mesh::attempt(obj,junction,7,unsigned(meshEpoch),false));
        assert(v[0]==77 && obj[0x44]==19);
        mesh::generate(obj,junction,original);
        assert(builds==baseline+1 && obj[0x44]==12);
    }
    releaseMeshes();
    InterlockedExchangePointer(&sdkTerrain,nullptr);
}
}
static void loadTests(){
    loadtest::streams();loadtest::windowBudget();loadtest::slots();loadtest::meshes();
    puts("PASS SDK26 bound materials, duplicate texture heads, contiguous dual window, interactive texture budget, cross-load meshes, pooled windows, seek/EOF, overflow slots/backpressure, path and junction mesh restore/invalidation");
}
