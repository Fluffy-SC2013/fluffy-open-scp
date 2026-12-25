#pragma once
// Unit tests and detached EA contract checks for fast save-loading hooks:
//   - jobs (cJobManager worker expansion)
//   - loadAccel (UpdateLots priming, loading UI throttle, TTL freeze, 3D AO SaveToDB guard)
//   - streamFast (EA::IO::ReadLine, ReadUint32, WriteUint32)
//   - refpack (bit-exact SSE2 RefPack decompressor)
namespace loadAccelTest {

static unsigned workerCalls;
static int workerIndices[16];
static unsigned lockEnters,lockLeaves;
static bool initCalled;
static unsigned initMaskSeen;

static bool __fastcall initMock(Byte*,void*,unsigned mask,unsigned){
    initCalled=true;initMaskSeen=mask;return true;
}
static Byte* __fastcall createWorkerMock(Byte*,void*,unsigned prio,unsigned createOs,int idx){
    assert(prio==0x80000000u && createOs==1u);
    assert(workerCalls<16);
    workerIndices[workerCalls++]=idx;
    return nullptr;
}
static unsigned __fastcall lockEnterMock(Byte*,void*,const void*){++lockEnters;return 1;}
static unsigned __fastcall lockLeaveMock(Byte*,void*){++lockLeaves;return 0;}

static void testJobs(){
    loadtest::mock(jobs::initStock,initMock);
    loadtest::mock(jobs::createWorker,createWorkerMock);
    loadtest::mock(jobs::enterLock,lockEnterMock);
    loadtest::mock(jobs::leaveLock,lockLeaveMock);
    static const unsigned inf=UINT_MAX;
    jobs::infiniteWait=&inf;
    jobs::managerVtable=0x00d023e0u;
    jobs::appVtables[0]=0x00cf9730u;
    jobs::appVtables[1]=0x00cf97b4u;
    jobs::expandedManager=nullptr;
    jobs::configuredOverride=8u;

    // 1. InitWorkers upgrades stock 0x7 mask to 8 workers (0xff), leaves custom masks alone.
    Byte fakeMgr[0x200]={};
    initCalled=false;initMaskSeen=0;
    assert(jobs::initWorkers(fakeMgr,nullptr,0x7u,0));
    assert(initCalled && initMaskSeen==0xffu);
    initCalled=false;initMaskSeen=0;
    assert(jobs::initWorkers(fakeMgr,nullptr,0x3u,0));
    assert(initCalled && initMaskSeen==0x3u);

    // 2. Live expansion when InitWorkers ran before d3d9.dll attached (3 existing OS workers).
    jobs::expandedManager=nullptr;
    workerCalls=0;lockEnters=0;lockLeaves=0;
    Byte app[0x50]={},mgr[0x200]={},nodes[3][0x40]={};
    sim16::put(app,0x00cf97b4u);
    sim16::put(app+0x3c,mgr);
    sim16::put(mgr,0x00d023e0u);
    Byte* sentinel=mgr+0x190;
    // Build intrusive list: sentinel -> nodes[0] -> nodes[1] -> nodes[2] -> sentinel
    sim16::put(sentinel,nodes[0]);
    for(unsigned i=0;i<3;++i){
        sim16::put(nodes[i],i<2?nodes[i+1]:sentinel);
        sim16::put(nodes[i]+0x28,0x100u+i);
        sim16::put(nodes[i]+0x30,0x80000000u);
    }
    jobs::ensureExpanded(app);
    assert(lockEnters==1 && lockLeaves==1 && workerCalls==5);
    for(unsigned i=0;i<5;++i)assert(workerIndices[i]==int(3+i));
    // Idempotent on second call.
    jobs::ensureExpanded(app);
    assert(workerCalls==5 && lockEnters==1);
    // Disabled override (0) skips spawning.
    jobs::expandedManager=nullptr;
    jobs::configuredOverride=0u;
    jobs::ensureExpanded(app);
    assert(workerCalls==5);
    jobs::configuredOverride=UINT_MAX;
    jobs::expandedManager=nullptr;
    jobs::createWorker=nullptr;
    puts("PASS jobs worker expansion (InitWorkers mask + live CreateWorkerThread + idempotent)");
}

static Byte seenFlag83c;
static unsigned lotCalls;
static void __fastcall lotsMock(Byte* self,void*,float,float){
    ++lotCalls;
    seenFlag83c=self[0x83c];
}

static unsigned uiCalls,lastUiDt;
static void __fastcall uiMock(Byte*,void*,unsigned dt){
    ++uiCalls;lastUiDt=dt;
}

static unsigned texScanGlobal,texScanSeen,texUpdateCalls;
static void __fastcall texUpdateMock(Byte*,void*){
    ++texUpdateCalls;texScanSeen=texScanGlobal;
}

static unsigned saveDbCalls;
static bool __fastcall saveDbMock(Byte*,void*,Byte*,void*,unsigned){
    ++saveDbCalls;return true;
}

static unsigned accelClockMs;
static unsigned accelClock(){return accelClockMs;}

static void testLoadAccel(){
    // 1. UpdateLots primes +0x83c = 1 once per load and always restores original value.
    loadtest::mock(loadAccel::lots::stock,lotsMock);
    Byte cityView[0x900]={};
    cityView[0x83c]=0;
    lotCalls=0;seenFlag83c=99;
    InterlockedExchangePointer(&sdkTerrain,state);
    retail::frameThread=true;
    state[0x78]=7;
    loadAccel::lots::primedView=nullptr;loadAccel::lots::primedUi=nullptr;
    loadAccel::lots::update(cityView,nullptr,0.016f,0.016f);
    assert(lotCalls==1 && seenFlag83c==1 && cityView[0x83c]==0);
    loadAccel::lots::update(cityView,nullptr,0.016f,0.016f);
    assert(lotCalls==2 && seenFlag83c==0 && cityView[0x83c]==0);
    state[0x78]=0;
    loadAccel::lots::update(cityView,nullptr,0.016f,0.016f);
    assert(lotCalls==3 && seenFlag83c==0 && !loadAccel::lots::primedView);

    // 2. UI throttle runs only in phase 2/6, never in 0/1/3/4/5/7, and respects input & delegates.
    loadtest::mock(loadAccel::uiThrottle::stock,uiMock);
    retail::loadTime=accelClock;
    retail::yieldToInput=inputMock;
    inputQueued=false;interruptAt=UINT_MAX;
    loadAccel::uiThrottle::intervalOverride=250u;
    loadAccel::uiThrottle::lastPhase=0;
    loadAccel::uiThrottle::ticksInPhase=0;
    loadAccel::uiThrottle::accumMs=0;
    Byte uiMgr[0x90]={},mainView[0x30]={};
    Byte* views[1]={mainView};
    sim16::put(uiMgr+0x30,views);sim16::put(uiMgr+0x34,views+1);
    sim16::put(mainView+0x18,0x1234u);
    uiCalls=0;accelClockMs=1000;
    // Odd handshake phase 7 and reveal phase 4 must never skip.
    for(unsigned ph:{7u,4u,0u}){
        state[0x78]=Byte(ph);
        unsigned before=uiCalls;
        for(unsigned k=0;k<5;++k){accelClockMs+=16;loadAccel::uiThrottle::update(uiMgr,nullptr,16);}
        assert(uiCalls==before+5);
    }
    // Phase 6: first 2 ticks execute, then skipped until 250ms elapses, accumulating dt.
    state[0x78]=6;uiCalls=0;accelClockMs=2000;
    loadAccel::uiThrottle::update(uiMgr,nullptr,16);
    accelClockMs+=16;loadAccel::uiThrottle::update(uiMgr,nullptr,16);
    assert(uiCalls==2);
    for(unsigned k=0;k<10;++k){accelClockMs+=16;loadAccel::uiThrottle::update(uiMgr,nullptr,16);}
    assert(uiCalls==2);
    // Non-empty delegate queue forces immediate pass-through.
    sim16::put(uiMgr+0x74,4u);
    accelClockMs+=16;loadAccel::uiThrottle::update(uiMgr,nullptr,16);
    assert(uiCalls==3 && lastUiDt==176);
    sim16::put(uiMgr+0x74,0u);
    // Elapsed >= 250ms runs again with accumulated dt.
    accelClockMs+=16;loadAccel::uiThrottle::update(uiMgr,nullptr,16);
    assert(uiCalls==3);
    accelClockMs+=250;loadAccel::uiThrottle::update(uiMgr,nullptr,16);
    assert(uiCalls==4 && lastUiDt==32);
    // Input pending forces immediate execution.
    inputQueued=true;
    accelClockMs+=16;loadAccel::uiThrottle::update(uiMgr,nullptr,16);
    assert(uiCalls==5);
    inputQueued=false;
    loadAccel::uiThrottle::intervalOverride=UINT_MAX;
    retail::loadTime=retail::loadMillis;

    // 3. Texture TTL freeze zeroes scanPerFrame during phase 2/6 and always restores it.
    loadtest::mock(loadAccel::texTtl::stock,texUpdateMock);
    texScanGlobal=256u;texScanSeen=999u;texUpdateCalls=0;
    loadAccel::texTtl::scanPerFrame=&texScanGlobal;
    state[0x78]=6;
    loadAccel::texTtl::update(fakeManager,nullptr);
    assert(texUpdateCalls==1 && texScanSeen==0 && texScanGlobal==256u);
    state[0x78]=4;
    loadAccel::texTtl::update(fakeManager,nullptr);
    assert(texUpdateCalls==2 && texScanSeen==256u && texScanGlobal==256u);
    state[0x78]=0;
    loadAccel::texTtl::update(fakeManager,nullptr);
    assert(texUpdateCalls==3 && texScanSeen==256u && texScanGlobal==256u);
    loadAccel::texTtl::scanPerFrame=nullptr;

    // 4. 3D AO volume texture guard skips flags & 0x2000, forwards normal 2D textures.
    loadtest::mock(loadAccel::aoCacheGuard::stock,saveDbMock);
    saveDbCalls=0;
    Byte entry2d[0x30]={},entry3d[0x30]={};
    sim16::put(entry2d+0x0c,0x0008u);
    sim16::put(entry3d+0x0c,0x2008u);
    assert(loadAccel::aoCacheGuard::saveToDb(fakeManager,nullptr,entry3d+8,nullptr,0));
    assert(saveDbCalls==0);
    assert(loadAccel::aoCacheGuard::saveToDb(fakeManager,nullptr,entry2d+8,nullptr,0));
    assert(saveDbCalls==1);

    InterlockedExchangePointer(&sdkTerrain,nullptr);
    puts("PASS loadAccel lots priming, phase-2/6 UI throttle, TTL freeze, and 3D AO SaveToDB guard");
}

static unsigned fallbackRlCalls,fallbackR32Calls,fallbackW32Calls;
static unsigned __cdecl rlFallback(Byte*,char*,unsigned){++fallbackRlCalls;return 0xfffffffeu;}
static bool __cdecl r32Fallback(Byte*,unsigned*,unsigned){++fallbackR32Calls;return false;}
static bool __cdecl w32Fallback(Byte*,const unsigned*,unsigned,unsigned){++fallbackW32Calls;return false;}

static Bytes writtenStream;
static unsigned writeCalls;
static bool failWriteAtCall;
static bool __fastcall mockStreamWrite(Byte*,void*,const void* data,unsigned n){
    ++writeCalls;
    if(failWriteAtCall && writeCalls==2)return false;
    const Byte* p=static_cast<const Byte*>(data);
    writtenStream.insert(writtenStream.end(),p,p+n);
    return true;
}

static void testStreamFast(){
    loadtest::mock(streamFast::readLineStock,rlFallback);
    loadtest::mock(streamFast::readU32Stock,r32Fallback);
    loadtest::mock(streamFast::writeU32Stock,w32Fallback);

    // 1. ReadLine on buffered FileStream: LF, CRLF, bare CR, truncation, null dst, EOF.
    static const char text[]="alpha\nbeta\r\ngamma\rdelta\nlongline12345\ntail";
    static unsigned txtPos;
    struct TextSource {
        static unsigned __fastcall read(Byte*,void*,Byte* dst,unsigned n){
            const unsigned total=unsigned(sizeof(text)-1);
            unsigned take=(std::min)(n,total-txtPos);
            memcpy(dst,text+txtPos,take);txtPos+=take;return take;
        }
        static unsigned __fastcall tell(Byte*,void*,unsigned mode){
            const unsigned total=unsigned(sizeof(text)-1);
            return mode==2?txtPos-total:mode?0:txtPos;
        }
        static bool __fastcall seek(Byte*,void*,int off,unsigned mode){
            const unsigned total=unsigned(sizeof(text)-1);
            long long next=(mode==2?total:mode?txtPos:0)+off;
            if(next<0 || next>int(total))return false;
            txtPos=unsigned(next);return true;
        }
    };
    txtPos=0;
    loadtest::mock(files::read,TextSource::read);
    loadtest::mock(files::tell,TextSource::tell);
    loadtest::mock(files::seek,TextSource::seek);
    Byte fileObj[0x22c]={};
    sim16::put(fileObj,streamFast::kVtblFile0);
    assert(files::bind(fileObj));
    // Prime buffer with one small read then seek back to 0 so window is populated.
    Byte prime=0;
    assert(files::consume(fileObj,nullptr,&prime,1)==1 && prime=='a');
    assert(files::reposition(fileObj,nullptr,0,0));
    char line[32]={};
    fallbackRlCalls=0;
    assert(streamFast::readLine(fileObj,line,sizeof(line))==5 && !strcmp(line,"alpha"));
    assert(streamFast::readLine(fileObj,line,sizeof(line))==4 && !strcmp(line,"beta"));
    assert(streamFast::readLine(fileObj,line,sizeof(line))==5 && !strcmp(line,"gamma"));
    assert(streamFast::readLine(fileObj,line,sizeof(line))==5 && !strcmp(line,"delta"));
    assert(streamFast::readLine(fileObj,line,5)==13 && !strcmp(line,"long"));
    assert(streamFast::readLine(fileObj,nullptr,0)==4);
    // EOF returns 0xfffffffe and NUL-terminates dst if non-null.
    line[0]='X';
    assert(streamFast::readLine(fileObj,line,sizeof(line))==0xfffffffeu && line[0]=='\0');
    assert(fallbackRlCalls==0);

    // 2. ReadUint32 on FileStream, MemoryStream, cBufferedStream (state 0 & 3), and ZlibStream.
    assert(files::reposition(fileObj,nullptr,0,0));
    unsigned val=0;
    fallbackR32Calls=0;
    assert(streamFast::readU32(fileObj,&val,1u) && val==0x68706c61u); // "alph" LE
    assert(files::reposition(fileObj,nullptr,0,0));
    assert(streamFast::readU32(fileObj,&val,0u) && val==0x616c7068u); // "alph" BE
    files::detach(fileObj);

    Byte memPayload[8]={0x11,0x22,0x33,0x44,0x55,0x66,0x77,0x88};
    Byte memBlk[16]={};sim16::put(memBlk+8,memPayload);
    Byte memStream[0x24]={};
    sim16::put(memStream,streamFast::kVtblMem0);
    sim16::put(memStream+4,memBlk);
    sim16::put(memStream+0x14,8u);
    sim16::put(memStream+0x1c,0u);
    assert(streamFast::readU32(memStream,&val,1u) && val==0x44332211u && word(memStream+0x1c)==4u);
    assert(streamFast::readU32(memStream,&val,0u) && val==0x55667788u && word(memStream+0x1c)==8u);

    // cBufferedStream state 0 (512B window) and state 3 (embedded MemoryStream at +0x0c).
    Byte bufOuter[0x80]={};
    Byte* bufStream=bufOuter+0x10;
    sim16::put(bufStream-4,1u);
    sim16::put(bufStream,streamFast::kVtblBuffered);
    sim16::put(bufStream+4,memPayload);
    sim16::put(bufStream+8,0u);
    sim16::put(bufStream+0x4c,0u);
    sim16::put(bufStream+0x50,8u);
    bufStream[0x54]=0;
    assert(streamFast::readU32(bufStream,&val,0u) && val==0x11223344u && word(bufStream+0x4c)==4u);
    bufStream[0x54]=3;
    sim16::put(bufStream+0x0c,streamFast::kVtblMem1);
    sim16::put(bufStream+0x0c+4,memBlk);
    sim16::put(bufStream+0x0c+0x14,8u);
    sim16::put(bufStream+0x0c+0x1c,4u);
    assert(streamFast::readU32(bufStream,&val,1u) && val==0x88776655u);

    // ZlibDecompressStream direct fast path.
    memcpy(&retail::openStream,&beginPtr,sizeof(retail::openStream));
    memcpy(&retail::closeStream,&endPtr,sizeof(retail::closeStream));
    memcpy(&retail::readStream,&inflatePtr,sizeof(retail::readStream));
    InterlockedExchangePointer(&sdkTerrain,state);
    Byte zobj[32]={};sim16::put(zobj,streamFast::kVtblZlibDec);
    assert(retail::begin(zobj,nullptr,state));
    Byte zfirst[4]={};
    assert(retail::read(zobj,nullptr,zfirst,4)==4);
    assert(streamFast::readU32(zobj,&val,1u) && val==0x07060504u);
    assert(streamFast::readU32(zobj,&val,0u) && val==0x08090a0bu);
    assert(retail::finish(zobj,nullptr));
    InterlockedExchangePointer(&sdkTerrain,nullptr);
    assert(fallbackR32Calls==0);

    // 3. WriteUint32 batched big-endian byte-swap (>256 dwords + mid-stream error propagation).
    unsigned vtblMem[16]={};
    auto wfn=&mockStreamWrite;
    memcpy(&vtblMem[0x38/4],&wfn,4);
    Byte writer[16]={};sim16::put(writer,vtblMem);
    std::vector<unsigned> words(600);
    for(unsigned i=0;i<words.size();++i)words[i]=0x10203000u+i;
    writtenStream.clear();writeCalls=0;failWriteAtCall=false;
    assert(streamFast::writeU32(writer,words.data(),unsigned(words.size()),0u));
    assert(writeCalls==3 && writtenStream.size()==words.size()*4u);
    for(unsigned i=0;i<words.size();++i)
        assert(word(writtenStream.data()+i*4)==_byteswap_ulong(words[i]));
    writtenStream.clear();writeCalls=0;failWriteAtCall=true;
    assert(!streamFast::writeU32(writer,words.data(),unsigned(words.size()),0u) && writeCalls==2);
    failWriteAtCall=false;
    puts("PASS streamFast ReadLine, ReadUint32 (Zlib/Buffered/Memory/File), and WriteUint32 batching");
}

// Reference byte-by-byte RefPack decoder mirroring 0x94bef0 for differential verification.
static unsigned refpackReference(Byte* dst,const Byte* src){
    if(!src)return 0;
    const Byte* s=src;
    unsigned hdr=(unsigned(s[0])<<8)|unsigned(s[1]);s+=2;
    unsigned out=0;
    if(hdr&0x8000u){
        if(hdr&0x0100u)s+=4;
        out=(unsigned(s[0])<<24)|(unsigned(s[1])<<16)|(unsigned(s[2])<<8)|unsigned(s[3]);s+=4;
    }else{
        if(hdr&0x0100u)s+=3;
        out=(unsigned(s[0])<<16)|(unsigned(s[1])<<8)|unsigned(s[2]);s+=3;
    }
    Byte* d=dst;
    for(;;){
        Byte b0=*s++;
        if(!(b0&0x80u)){
            Byte b1=*s++;
            for(unsigned i=0;i<(b0&3u);++i)*d++=*s++;
            unsigned dist=((unsigned(b0&0x60u))<<3)+b1+1u;
            unsigned len=((b0>>2)&7u)+3u;
            const Byte* p=d-dist;
            while(len--)*d++=*p++;
        }else if(!(b0&0x40u)){
            Byte b1=*s++,b2=*s++;
            for(unsigned i=0;i<unsigned(b1>>6);++i)*d++=*s++;
            unsigned dist=((unsigned(b1&0x3fu))<<8)+b2+1u;
            unsigned len=(b0&0x3fu)+4u;
            const Byte* p=d-dist;
            while(len--)*d++=*p++;
        }else if(!(b0&0x20u)){
            Byte b1=*s++,b2=*s++,b3=*s++;
            for(unsigned i=0;i<(b0&3u);++i)*d++=*s++;
            unsigned dist=((unsigned(b0&0x10u))<<12)+(unsigned(b1)<<8)+b2+1u;
            unsigned len=((unsigned(b0&0x0cu))<<6)+b3+5u;
            const Byte* p=d-dist;
            while(len--)*d++=*p++;
        }else{
            unsigned lit=(unsigned(b0&0x1fu)+1u)<<2;
            if(lit<=0x70u){while(lit--)*d++=*s++;}
            else{unsigned tail=b0&3u;while(tail--)*d++=*s++;return out;}
        }
    }
}

static unsigned refpackFallbackCalls;
static unsigned __cdecl refpackFallback(Byte*,unsigned,const Byte*){++refpackFallbackCalls;return 0xdeadbeefu;}

static void testRefpack(){
    loadtest::mock(refpack::stock,refpackFallback);
    assert(refpack::decompress(nullptr,0,nullptr)==0u);
    // Construct a synthetic RefPack stream exercising every opcode and overlap distance (1, 2, 4, 16, 32)
    // plus long literal run (0xE7 = 32B) and trailing stop marker (0xFF = 3B).
    Bytes packed={0x10,0xfb,0x00,0x00,0x00}; // placeholder 3B out size
    // 1) Long literal run: 0xE7 => (7+1)*4 = 32 bytes
    packed.push_back(0xe7);
    for(unsigned i=0;i<32;++i)packed.push_back(Byte(0x20+i));
    // 2) 2-byte match: lit=2, dist=1 (RLE), len=10 -> b0 = ((7<<2)|2) = 0x1e, b1 = 0
    packed.push_back(0x1e);packed.push_back(0x00);packed.push_back('A');packed.push_back('B');
    // 3) 3-byte match: lit=3, dist=2 (overlapping 2B repeat), len=40 -> b0 = 0x80|(36)=0xa4, b1 = (3<<6)|0 = 0xc0, b2 = 1
    packed.push_back(0xa4);packed.push_back(0xc0);packed.push_back(0x01);
    packed.push_back('C');packed.push_back('D');packed.push_back('E');
    // 4) 3-byte match: lit=1, dist=4 (overlapping 4B), len=35 -> b0 = 0x80|31=0x9f, b1 = (1<<6)|0 = 0x40, b2 = 3
    packed.push_back(0x9f);packed.push_back(0x40);packed.push_back(0x03);packed.push_back('F');
    // 5) 4-byte match: lit=1, dist=32 (>=16 SSE2 path), len=70 -> mlen-5=65 => hi=0, b3=65; dist-1=31
    packed.push_back(0xc1);packed.push_back(0x00);packed.push_back(0x1f);packed.push_back(65);packed.push_back('G');
    // 6) Stop marker 0xFF (3 trailing literals)
    packed.push_back(0xff);packed.push_back('X');packed.push_back('Y');packed.push_back('Z');
    const unsigned expectedLen=32+(2+10)+(3+40)+(1+35)+(1+70)+3;
    packed[2]=Byte(expectedLen>>16);packed[3]=Byte(expectedLen>>8);packed[4]=Byte(expectedLen);

    Bytes refOut(expectedLen+16,0xaa),fastOut(expectedLen+16,0xaa);
    assert(refpackReference(refOut.data(),packed.data())==expectedLen);
    assert(refpack::decompress(fastOut.data(),expectedLen,packed.data())==expectedLen);
    assert(refOut==fastOut);
    // Test 4-byte large header with compressed-size field (0x91FB).
    Bytes large={0x91,0xfb,0,0,0,0,0,0,Byte(expectedLen>>8),Byte(expectedLen)};
    large.insert(large.end(),packed.begin()+5,packed.end());
    std::fill(fastOut.begin(),fastOut.end(),Byte(0xaa));
    assert(refpack::decompress(fastOut.data(),expectedLen,large.data())==expectedLen);
    assert(refOut==fastOut);
    // Capacity guard falls back cleanly when dstCap < outSize.
    refpackFallbackCalls=0;
    assert(refpack::decompress(fastOut.data(),expectedLen-1,packed.data())==0xdeadbeefu && refpackFallbackCalls==1);
    puts("PASS refpack bit-exact SSE2/RLE/overlap/large-header decode and capacity fallback");
}

static void check(){
    testJobs();
    testLoadAccel();
    testStreamFast();
    testRefpack();
}

static void verify(Byte* data,bool enabled){
    assert(jobs::matches(data));
    assert(loadAccel::lots::matches(data));
    assert(loadAccel::uiThrottle::matches(data));
    assert(loadAccel::texTtl::matches(data));
    assert(loadAccel::aoCacheGuard::matches(data));
    assert(streamFast::matches(data));
    assert(refpack::matches(data));
    auto has=[&](unsigned rva,auto handler){
        unsigned hits=0;
        for(const auto& p:patches)if(p.site==data+rva){
            assert(p.after.size()>=5 && p.after[0]==0xe9);
            assert(unsigned(p.site)+5+word(p.after.data()+1)==unsigned(handler));
            ++hits;
        }
        assert(hits==unsigned(enabled));
    };
    has(0x06f1c0,jobs::initWorkers);
    has(0x281ac0,loadAccel::lots::update);
    has(0x63ee00,loadAccel::uiThrottle::update);
    has(0x0fb4a0,loadAccel::texTtl::update);
    has(0x0f90b0,loadAccel::aoCacheGuard::saveToDb);
    has(0x4f1640,streamFast::readLine);
    has(0x4f15a0,streamFast::readU32);
    has(0x4f18e0,streamFast::writeU32);
    has(0x54bef0,refpack::decompress);
    // Tamper checks: single-byte mutation must reject each contract cleanly.
    for(unsigned at:{0x6f204u,0x70275u}){
        data[at]^=1;assert(!jobs::matches(data));data[at]^=1;
    }
    data[0x281e06]^=1;assert(!loadAccel::lots::matches(data));data[0x281e06]^=1;
    data[0x63ee1e]^=1;assert(!loadAccel::uiThrottle::matches(data));data[0x63ee1e]^=1;
    data[0x0fb579]^=1;assert(!loadAccel::texTtl::matches(data));data[0x0fb579]^=1;
    data[0x0f90c3]^=1;assert(!loadAccel::aoCacheGuard::matches(data));data[0x0f90c3]^=1;
    data[0x4f1640]^=1;assert(!streamFast::matches(data));data[0x4f1640]^=1;
    data[0x54bef0]^=1;assert(!refpack::matches(data));data[0x54bef0]^=1;
    puts("PASS load-accel 9 EA entries, handlers, and single-byte tamper rejection");
}

}
