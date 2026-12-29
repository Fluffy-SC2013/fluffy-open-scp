#pragma once
// Synthetic single-owner objects; no game code is executed.
namespace loadtest {
template<class Fn,class Mock>
static void mock(Fn& dst,Mock src){
    static_assert(sizeof(dst)==sizeof(src));
    memcpy(&dst,&src,sizeof(src));
}
static unsigned physical,reads,tells,seeks;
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
    ++seeks;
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
    const unsigned warmSeeks=seeks;
    for(int k=0;k<50;++k){
        assert(files::reposition(file,nullptr,128,0));
        assert(files::consume(file,nullptr,out,4)==4 && out[0]==128);
        assert(files::position(file,nullptr,2)==132u-270000);
        assert(files::reposition(file,nullptr,265000,0));
        assert(files::consume(file,nullptr,out,4)==4 && out[0]==Byte(265000u&255));
    }
    assert(reads==2 && seeks==warmSeeks);
    puts("PASS 100 warm index/payload switches, zero additional native reads or seeks");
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
// Read an existing package through two independent handles. Only the
// adapter handle is buffered. Do not open the package for writing.
static void packageReplay(const wchar_t* path){
    auto openInput=[&](){
        HANDLE h=CreateFileW(path,GENERIC_READ,FILE_SHARE_READ,nullptr,OPEN_EXISTING,0,nullptr);
        assert(h!=INVALID_HANDLE_VALUE);
        return h;
    };
    static HANDLE actual;
    static unsigned moves,fetches;
    actual=openInput();
    HANDLE reference=openInput();
    struct Native {
        static bool __fastcall seek(Byte*,void*,int at,unsigned mode){
            ++moves;
            LARGE_INTEGER off={};off.QuadPart=at;
            return SetFilePointerEx(actual,off,nullptr,mode)!=0;
        }
        static unsigned __fastcall tell(Byte*,void*,unsigned mode){
            LARGE_INTEGER off={},cur={},len={};
            assert(SetFilePointerEx(actual,off,&cur,FILE_CURRENT) && GetFileSizeEx(actual,&len));
            return mode==2?cur.LowPart-len.LowPart:cur.LowPart;
        }
        static unsigned __fastcall read(Byte*,void*,Byte* data,unsigned n){
            ++fetches;
            DWORD got=0;
            assert(ReadFile(actual,data,n,&got,nullptr));
            return got;
        }
    };
    mock(files::seek,Native::seek);mock(files::tell,Native::tell);mock(files::read,Native::read);
    Byte f[0x22c]={};sim16::put(f+4,unsigned(actual));
    DWORD size=GetFileSize(actual,nullptr);
    assert(files::bind(f,size));
    assert(size>1024*1024 && size<INT_MAX);
    Bytes expected(280000),got(280000);
    auto check=[&](int at,unsigned n,unsigned mode){
        LARGE_INTEGER off={},cur={};off.QuadPart=at;
        assert(SetFilePointerEx(reference,off,&cur,mode));
        assert(files::reposition(f,nullptr,at,mode));
        DWORD bytes=0;
        assert(ReadFile(reference,expected.data(),n,&bytes,nullptr));
        assert(files::consume(f,nullptr,got.data(),n)==bytes);
        assert(!memcmp(expected.data(),got.data(),bytes));
        assert(files::position(f,nullptr,0)==cur.LowPart+bytes);
        assert(files::position(f,nullptr,2)==cur.LowPart+bytes-size);
    };
    check(0,4,0);check(int(size-262144),4,0);
    assert(moves==2 && fetches==2);
    for(unsigned i=0;i<1024;i++){
        check(int((i*211)%200000),16,0);
        check(int(size-262144+(i*101)%220000),32,0);
    }
    assert(moves==2 && fetches==2);
    // Visit the index between payloads. Reading the active window's
    // exact end is sequential and deliberately reuses its storage.
    check(262144,8,0);check(int(size-262144),8,0);check(524288,8,0);
    assert(moves==4 && fetches==4);
    const int bases[]={0,262144,524288,int(size-262144)};
    for(unsigned k=0;k<1024;++k){
        for(int base:bases)check(base+int((k*313)%220000),24,0);
        check(262140,280000,0);
        check(-279999,12,1);
    }
    assert(moves==4 && fetches==4);
    puts("PASS real package 6144 warm reads across four ranges, including three-window spans, no extra native reads or seeks");
    check(262133,48,0);check(-24,12,1);check(1000000,280000,0);
    check(-17,512,2);check(0,1,1);
    unsigned seed=137;
    for(unsigned i=0;i<256;++i){
        seed=seed*1664525u+1013904223u;
        check(int(seed%size),1+(seed>>20),0);
    }
    auto s=files::find(f);
    assert(s && s->index.begin>=96);
    const unsigned index=s->index.begin;
    check(int(index),36,0);
    assert(s->index.known);
    for(unsigned i=0;i<32;++i)check(int(1048576+i*524288),44,0);
    unsigned afterBurst=fetches;
    check(int(index),36,0);
    assert(fetches==afterBurst);
    files::detach(f);
    assert(files::bind(f,size) && !files::find(f)->index.known);
    check(int(index),36,0);
    assert(fetches==afterBurst+1);
    // Remount cold and read the entire index sequentially. In the
    // 17512-entry base package this crosses the 256 KiB window in the
    // middle of an entry. A payload burst must not evict either half.
    files::detach(f);
    assert(files::bind(f,size));
    check(0,96,0);
    auto& table=files::find(f)->index;
    const unsigned bytes=table.end-table.begin;
    assert(table.begin==index && bytes>36 && bytes<=2*files::sdk_file_window());
    check(int(index),8,0);
    for(unsigned at=8;at<bytes;at+=28)check(0,28,1);
    for(unsigned i=0;i<32;++i)check(int(1048576+i*524288),44,0);
    afterBurst=fetches;
    for(unsigned at=bytes;at>8;at-=28)check(int(index+at-28),28,0);
    check(int(index),8,0);
    fprintf(stderr,"DBPF %u entries, reverse traversal after displacement: %u extra reads\n",
            (bytes-8)/28,fetches-afterBurst);
    assert(fetches==afterBurst);
    files::detach(f);CloseHandle(actual);CloseHandle(reference);
    puts("PASS DBPF v3 index survives 32 displaced payloads, same handle remount rereads bytes");
    puts("PASS real package 2048 warm switches (0 seeks, 0 reads on buffered handle), 261 cross-window, direct, random and EOF comparisons");
}
// Reuse the exact same object and simulated handle after each close.
// Delta 1 changes bytes in place; delta 2 redirects just one TGI.
// The adapter must deliver even malformed data unchanged to EA.
static void remountDeltas(){
    constexpr unsigned first=96,second=300000,redirect=600000,index=910000;
    static Bytes source(index+64);
    static unsigned at;
    struct Source {
        static bool __fastcall seek(Byte*,void*,int offset,unsigned origin){
            long long next=origin==2?unsigned(source.size()):origin==1?at:0;
            next+=offset;
            if(next<0 || next>int(source.size()))return false;
            at=unsigned(next);
            return true;
        }
        static unsigned __fastcall tell(Byte*,void*,unsigned origin){
            return origin==2?at-unsigned(source.size()):origin==1?0:at;
        }
        static unsigned __fastcall read(Byte*,void*,Byte* dst,unsigned n){
            n=(std::min)(n,unsigned(source.size())-at);
            memcpy(dst,source.data()+at,n);at+=n;return n;
        }
    };
    mock(files::read,Source::read);mock(files::tell,Source::tell);mock(files::seek,Source::seek);
    const unsigned header[]={0x46504244,3,0,0,0,0,0,0,0,2,0,64,0,0,0,3,index};
    const unsigned entries[]={4,0,1,0,1,first,0x80000020,32,0x10000,
                                 1,0,2,second,0x80000020,32,0x10000};
    memcpy(source.data(),header,sizeof(header));
    memcpy(source.data()+index,entries,sizeof(entries));
    memset(source.data()+first,0x11,32);
    memset(source.data()+second,0x22,32);
    memset(source.data()+redirect,0x33,32);
    Byte file[0x22c]={},out[96]={};
    for(unsigned variant=0;variant<6;variant++){
        if(variant==1)source[second+7]^=0x55;
        if(variant==2)sim16::put(source.data()+index+48,redirect);
        if(variant==3)source[index]=0xff;
        if(variant==4){source[index]=4;source[4]=9;}
        if(variant==5){source[4]=3;sim16::put(source.data()+64,UINT_MAX);}
        at=0;
        auto slot=files::bind(file,unsigned(source.size()));
        assert(slot && !slot->index.known);
        auto check=[&](unsigned offset,unsigned n){
            assert(files::reposition(file,nullptr,int(offset),0));
            assert(files::consume(file,nullptr,out,n)==n);
            assert(!memcmp(out,source.data()+offset,n));
            assert(files::position(file,nullptr,0)==offset+n);
        };
        check(0,96);check(index,64);
        assert(slot->index.known==(variant<3));
        const unsigned changed=word(out+48);
        assert(changed==(variant<2?second:redirect));
        for(unsigned k=0;k<64;k++){
            check(changed,32);check(index,64);check(first,32);
        }
        files::detach(file);
    }
    puts("PASS DBPF same-handle deltas, changed bytes and offsets, corrupt flags, version and wrap");
}
static void indexVersions(){
    unsigned h[26]={};
    h[0]=0x46504244;h[1]=3;h[9]=1;h[11]=36;h[15]=3;h[16]=96;h[24]=4;
    files::Window w{0,sizeof(h),reinterpret_cast<Byte*>(h)};
    files::IndexRange idx{132};idx.observe(w);
    assert(idx.known && idx.begin==96 && idx.end==132 && idx.containsHeader(w));
    for(unsigned field:{0u,1u,2u,9u,11u,15u,16u,24u}){
        auto saved=h[field];
        h[field]=UINT_MAX;
        idx.observe(w);
        assert(!idx.known && !idx.containsHeader(w));
        h[field]=saved;
        idx.observe(w);
        assert(idx.known);
    }
    files::IndexRange shortFile{131},other{};
    shortFile.observe(w);other.observe(w);
    assert(!shortFile.known && !other.known);
    puts("PASS DBPF unknown version, bad count, offset wrap, truncation and unsupported index shape use ordinary eviction");
}
static void terrainReads(){
    // Sparse input: only the DBPF metadata is materialized. Simulate the
    // native 512-byte header read followed by the rest of a single page.
    constexpr unsigned count=341,eco=65556,height=131092;
    constexpr unsigned first=400000,second=first+count*eco+128,index=second+count*height;
    constexpr unsigned bytes=8+28*count*2;
    static unsigned table[bytes/4]={4,0};
    static unsigned at,asked;
    for(unsigned i=0;i<2*count;i++){
        const unsigned size=i<count?eco:height;
        const unsigned offset=i<count?first+i*eco:second+(i-count)*height;
        const unsigned row[]={i<count?0x03e421edu:0x03e421f0u,77,i,offset,0x80000000u|size,size,0x10000};
        memcpy(table+2+i*7,row,sizeof(row));
    }
    struct Source {
        static bool __fastcall seek(Byte*,void*,int offset,unsigned origin){
            assert(!origin && offset>=0);at=unsigned(offset);return true;
        }
        static unsigned __fastcall tell(Byte*,void*,unsigned origin){
            assert(!origin);return at;
        }
        static unsigned __fastcall read(Byte*,void*,Byte* dst,unsigned n){
            asked=n;n=(std::min)(n,index+bytes-at);
            if(at==index)memcpy(dst,table,n);
            else if(!at){
                const unsigned header[]={0x46504244,3,0,0,0,0,0,0,0,2*count,0,bytes,0,0,0,3,index};
                memset(dst,0,n);memcpy(dst,header,sizeof(header));
            }else for(unsigned i=0;i<n;++i)dst[i]=Byte(at+i);
            at+=n;return n;
        }
    };
    mock(files::read,Source::read);mock(files::tell,Source::tell);mock(files::seek,Source::seek);
    Byte file[0x22c]={};
    Bytes out(height+1);
    const unsigned cap=files::sdk_file_window();
    auto mount=[&](){
        auto s=files::bind(file,index+bytes);
        assert(s && !s->index.eco && !s->index.height);
        assert(files::reposition(file,nullptr,0,0) && files::consume(file,nullptr,out.data(),96)==96);
        assert(files::reposition(file,nullptr,index,0) && files::consume(file,nullptr,out.data(),8)==8);
        assert(s->index.known);
        return s;
    };
    auto s=mount();
    assert(s->index.eco==first && s->index.height==second);
    auto check=[&](unsigned start,unsigned n,unsigned expected){
        asked=0;
        assert(files::reposition(file,nullptr,int(start),0));
        assert(files::consume(file,nullptr,out.data(),n)==n && asked==expected);
        assert(files::position(file,nullptr,0)==start+n);
        for(unsigned j=0;j<n;++j)assert(out[j]==Byte(start+j));
    };
    check(second+height,512,height);
    check(second+height+512,height-512,0);
    check(first,eco,eco);
    check(first+eco,eco+1,cap);
    check(second+12*height+1,512,cap);
    check(second+(count-1)*height,height,height);
    files::detach(file);
    // An unsupported codec, size, group or non-monotone offset in either
    // run disables both hints on remount, including on the same file object.
    for(unsigned field:{1u,3u,4u,5u,6u}){
        unsigned& v=table[2+7*count+field];
        v^=1;
        auto fallback=mount();
        assert(!fallback->index.eco && !fallback->index.height);
        check(first,512,cap);
        files::detach(file);
        v^=1;
    }
    puts("PASS DBPF raw terrain paired windows, split and spanning reads, malformed or remounted index fallback");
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
#ifdef OPENSCP_SKYLINE_MEMORY
    auto used=files::bind(owners[0]);
    assert(used && files::acquireWindow(*used,files::sdk_file_window()));
    *used->data=0x55;
    files::releaseIdle(false);
    assert(files::allocated==1 && !files::freeCount && *used->data==0x55);
    files::detach(owners[0]);
    files::releaseIdle(false);
    assert(!files::allocated && !files::freeCount);
    puts("PASS release 64 idle windows, preserve active stream through trim");
    const auto savedRoom=sdk_va::streaming;
    const auto later=GetTickCount64()+10000;
    sdk_va::streaming.refresh(later,1024);
    const unsigned page=files::sdk_file_window();
    Byte* releasedPages[48]={};
    for(unsigned j=0;j<16;++j){
        auto heldFile=files::bind(owners[j],page*12);
        assert(heldFile && files::acquireWindow(*heldFile,page));
        for(unsigned k=0;k<3;++k){
            heldFile->start=k*page;heldFile->size=page;
            releasedPages[3*j+k]=heldFile->data;
            files::park(*heldFile);
        }
        heldFile->start=3*page;heldFile->size=page;heldFile->cursor=109;
        *heldFile->data=Byte(j);
    }
    assert(files::allocated==64);
    files::releaseHistory();
    assert(files::allocated==16);
    MEMORY_BASIC_INFORMATION info={};
    for(auto p:releasedPages)assert(VirtualQuery(p,&info,sizeof(info)) && info.State==MEM_FREE);
    for(unsigned j=0;j<16;++j){
        auto heldFile=files::find(owners[j]);
        assert(heldFile && heldFile->cursor==109 && *heldFile->data==Byte(j));
        files::detach(owners[j]);
    }
    files::releaseIdle(false);
    printf("PASS city GC: %u history bytes released, 16 active cursors preserved\n",48*page);
    auto pkg=files::bind(owners[0],page*12);
    assert(pkg && files::acquireWindow(*pkg,page));
    pkg->index={page*12,page,2*page+64,true};
    for(unsigned j=0;j<3;++j){
        pkg->start=(j+1)*page;pkg->size=page;*pkg->data=Byte(j+1);
        files::park(*pkg);
    }
    assert(files::allocated==4);
    pkg->start=6*page;pkg->size=page;*pkg->data=6;
    {
        files::HistoryUse borrowed(*pkg);
        files::releaseHistory();
        assert(files::allocated==4 && *pkg->containing(page)->data==1);
    }
    sdk_va::streaming.refresh(later,511);
    files::park(*pkg);
    assert(files::allocated==3 && *pkg->data==6 && !pkg->containing(3*page));
    assert(*pkg->containing(page)->data==1 && *pkg->containing(2*page)->data==2);
    sdk_va::streaming.refresh(later,1024);
    const auto priorActive=InterlockedExchange(&active,1);
    const auto priorLoad=InterlockedExchange(&load42::generation,42);
    files::park(*pkg);
    assert(files::allocated==3 && *pkg->data==6 && pkg->containing(page) && pkg->containing(2*page));
    InterlockedExchange(&load42::generation,priorLoad);
    InterlockedExchange(&active,priorActive);
    sdk_va::streaming.refresh(later,511);
    pkg->index.known=false;
    files::park(*pkg);
    assert(files::allocated==1 && !pkg->containing(page) && *pkg->data==6);
    sdk_va::streaming.refresh(later,1024);
    files::park(*pkg);
    assert(files::allocated==2);
    pkg->start=7*page;pkg->size=page;pkg->cursor=109;
    *pkg->data=7;
    files::releaseHistory();
    assert(files::allocated==1 && !pkg->containing(6*page) && *pkg->data==7 && pkg->cursor==109);
    files::detach(owners[0]);files::releaseIdle(false);
    sdk_va::streaming=savedRoom;
    assert(!files::allocated && !files::freeCount);
    puts("PASS pressure releases only displaced package payloads and preserves both index windows");
#endif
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
    assert(textures::extraLimit(2,20)==12 && textures::extraLimit(7,20)==0);
    textures::feed(ring,mgr,textures::extraLimit(6,20));
#ifdef OPENSCP_SKYLINE_MEMORY
    assert(head==queue && !textures::mask(ring));
    textures::feed(ring,mgr,12);
    assert(head==queue+12 && textures::mask(ring)==4095);
    textures::feed(ring,mgr,textures::extraLimit(6,8));
    assert(head==queue+12 && !textures::mask(ring));
#else
    assert(head==queue+12 && textures::mask(ring)==4095);
#endif
    textures::clear(ring);
    head=queue;
    textures::feed(ring,mgr,textures::sdk_texture_budget(0,20));
    assert(head==queue+4 && textures::mask(ring)==15);
#ifdef OPENSCP_SKYLINE_MEMORY
    const auto enabled=load42::enabled;
    const auto ready=InterlockedExchange(&load42::frameReady,0);
    load42::enabled=true;
    InterlockedExchange(&active,1);
    textures::feed(ring,mgr,12);
    assert(head==queue+4 && !textures::mask(ring));
    InterlockedExchange(&load42::frameReady,1);
    auto& room=sdk_va::streaming;
    const auto savedRoom=room;
    room={};
    const auto later=GetTickCount64()+10000;
    assert(!room.refresh(later,512) && room.refresh(later,511));
    assert(room.refresh(later,76) && room.refresh(later,639));
    textures::feed(ring,mgr,textures::sdk_texture_budget(0,20));
    assert(head==queue+4 && !textures::mask(ring));
    assert(!room.refresh(later,640));
    textures::feed(ring,mgr,textures::sdk_texture_budget(0,20));
    assert(head==queue+8 && textures::mask(ring)==15);
    assert(room.refresh(later,74));
    textures::feed(ring,mgr,12);
    assert(head==queue+8 && !textures::mask(ring));
    InterlockedExchange(&active,0);
    textures::feed(ring,mgr,12);
    assert(head==queue+8 && !textures::mask(ring));
    assert(!room.refresh(later,640));
    textures::feed(ring,mgr,4);
    assert(head==queue+12 && textures::mask(ring)==15);
    room=savedRoom;
    puts("PASS 8K post-UI pressure: 74 MiB drains existing jobs, no dequeue, 640 MiB resumes");
    InterlockedExchange(&active,0);
    InterlockedExchange(&load42::frameReady,ready);
    load42::enabled=enabled;
    puts("PASS 8K drains extra texture jobs without refill until UI return");
#endif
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
#ifdef OPENSCP_SKYLINE_MEMORY
    mesh::CopyBudget trial;
    const auto id=mesh::binding();
    assert(!trial.admit(id,trial.limit+1) && !trial.admit(id+1,1));
    assert(trial.admit(id,trial.limit-8) && trial.admit(id,8) && !trial.admit(id,1));
    InterlockedIncrement(&meshEpoch);
    assert(trial.admit(mesh::binding(),32) && !trial.admit(id,8) && trial.used==32);
    puts("PASS owner-local geometry 4 MiB limit, oversize, exact boundary, new city and stale writer");
    {
        Bytes block(1u<<20);
        mesh::Vector repeated{block.data(),block.data()+block.size(),block.data()+block.size(),0};
        // Two valid spans exceed the 2 MiB cumulative limit including
        // headers. Rejection must release the large partial key.
        alignas(8) Byte road[0x500]={},v[56]={},idx[2]={};
        auto vec=reinterpret_cast<mesh::Vector*>(road+16);
        vec[0]={v,v,v+56,0};vec[1]={idx,idx,idx+2,0};
        vec[2]={road+0x44,road+0x44,road+0x44+88,0};
        memcpy(road+0x3cc,&repeated,sizeof(repeated));
        memcpy(road+0x3dc,&repeated,sizeof(repeated));
        assert(!mesh::attempt(road,false,6,mesh::binding(),false));
        assert(!mesh::localKey().capacity());
    }
#endif
    InterlockedExchangePointer(&sdkTerrain,state);
    state[0x78]=7;
    mesh::Generator original;
    mock(original,generate);
    for(bool junction:{true,false}){
        alignas(8) Byte obj[0x2b00]={},v[168]={},idx[6]={};
        auto vec=reinterpret_cast<mesh::Vector*>(obj+16);
        vec[0]={v,v,v+168,0};vec[1]={idx,idx,idx+6,0};
        vec[2]={obj+0x44,obj+0x44,obj+0x44+88,0};
#ifdef OPENSCP_SKYLINE_MEMORY
        InterlockedExchange(&active,1);
        builds=0;
        mesh::generate(obj,junction,original);
        for(int i=0;i<3;i++){vec[i].end=vec[i].first;vec[i].first[0]=0;}
        mesh::generate(obj,junction,original);
        assert(builds==2 && v[0]==10 && idx[0]==0 && obj[0x44]==12);
        for(int i=0;i<3;i++){vec[i].end=vec[i].first;vec[i].first[0]=0;}
        releaseMeshes();
        InterlockedExchange(&active,0);
#endif
        builds=0;
        mesh::generate(obj,junction,original);
        for(int i=0;i<3;i++){vec[i].end=vec[i].first;vec[i].first[0]=0;}
        mesh::generate(obj,junction,original);
        assert(builds==1 && v[0]==10 && idx[0]==0 && obj[0x44]==12);
        // Fresh bindings are local only. Even with matching materials,
        // a new owner must generate once before the reload tier is seeded.
        releaseMeshes();
        v[0]=77;
        assert(!mesh::attempt(obj,junction,7,mesh::binding(),false) && v[0]==77);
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
#ifdef OPENSCP_SKYLINE_MEMORY
        InterlockedExchange(&active,1);
#endif
        mesh::generate(other,junction,original);
        assert(builds==2 && v2[0]==10 && dst[1].end==i2+6);
#ifdef OPENSCP_SKYLINE_MEMORY
        InterlockedExchange(&active,0);
#endif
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
        printf("CASE mesh_%s 8 %u\n",junction?"junction":"road",builds);
        state[0x78]=0;
        mesh::generate(obj,junction,original);
        assert(builds==6);
        state[0x78]=7;
        mesh::generate(obj,junction,original);
        const unsigned baseline=builds;
        obj[0x44]=19;
        v[0]=77;
        assert(!mesh::attempt(obj,junction,7,mesh::binding(),false));
        assert(v[0]==77 && obj[0x44]==19);
        mesh::generate(obj,junction,original);
        assert(builds==baseline+1 && obj[0x44]==12);
    }
    releaseMeshes();
    InterlockedExchangePointer(&sdkTerrain,nullptr);
}
}
static void loadTests(){
    loadtest::indexVersions();loadtest::streams();loadtest::remountDeltas();loadtest::terrainReads();
    loadtest::windowBudget();loadtest::slots();loadtest::meshes();
    puts("PASS SDK26 bound materials, duplicate texture heads, contiguous dual window, interactive texture budget, cross-load meshes, pooled windows, seek/EOF, overflow slots/backpressure, path and junction mesh restore/invalidation");
}
