#pragma once
#include <psapi.h>
#pragma comment(lib,"psapi.lib")
namespace saveViewTest {
// Only in the independent x86 harness, in a fresh process. The first cold
// open owns a compressed copy, plus a fixed amount of validation scratch.
// Compare peak commit rather than the final working set after buffers drop.
static SIZE_T peakCommit(){
    PROCESS_MEMORY_COUNTERS m={};
    assert(GetProcessMemoryInfo(GetCurrentProcess(),&m,sizeof(m)));
    return m.PeakPagefileUsage;
}
static unsigned nativeReads;
struct Reader {
    static HANDLE handle(Byte* f){return reinterpret_cast<HANDLE>(word(f+4));}
    static bool __fastcall open(Byte* f,void*,unsigned,unsigned,unsigned,unsigned){
        auto h=CreateFileW(reinterpret_cast<wchar_t*>(f+8),GENERIC_READ,FILE_SHARE_READ,
            nullptr,OPEN_EXISTING,FILE_ATTRIBUTE_NORMAL,nullptr);
        sim16::put(f+4,h);
        return h!=INVALID_HANDLE_VALUE;
    }
    static bool __fastcall close(Byte* f,void*){return CloseHandle(handle(f))!=0;}
    static bool __fastcall seek(Byte* f,void*,int at,unsigned mode){
        LARGE_INTEGER delta={};delta.QuadPart=at;
        return SetFilePointerEx(handle(f),delta,nullptr,mode)!=0;
    }
    static unsigned __fastcall tell(Byte* f,void*,unsigned mode){
        LARGE_INTEGER zero={},nativePosition={};
        assert(SetFilePointerEx(handle(f),zero,&nativePosition,FILE_CURRENT));
        return mode==0?nativePosition.LowPart:mode==2?nativePosition.LowPart-GetFileSize(handle(f),nullptr):0;
    }
    static unsigned __fastcall read(Byte* f,void*,Byte* dst,unsigned n){
        ++nativeReads;DWORD got=0;
        assert(ReadFile(handle(f),dst,n,&got,nullptr));
        return got;
    }
};
static void bindReader(){
    loadtest::mock(files::open,Reader::open);loadtest::mock(files::close,Reader::close);
    loadtest::mock(files::seek,Reader::seek);loadtest::mock(files::read,Reader::read);
    loadtest::mock(files::tell,Reader::tell);
}
// Reuse one FileStream across the 32 MiB decoded-size boundary. A native
// read must neither borrow the last snapshot nor leave its cursor behind.
static void mixed(const wchar_t* nativeFile,const wchar_t* cachedFile,bool large=false){
    bindReader();
    Byte f[0x22c]={};
    for(unsigned cycle=0;cycle<8;cycle++){
        for(auto path:{nativeFile,cachedFile}){
            bool cache=large || path==cachedFile;
            sim16::put(f+4,UINT_MAX);sim16::put(f+0x214,1u);
            assert(!wcscpy_s(reinterpret_cast<wchar_t*>(f+8),260,path));
            const bool cold=large && !cycle && path==nativeFile;
            auto baseline=cold?peakCommit():0;
            assert(files::begin(f,nullptr,1,0,1,0));
            auto s=files::find(f);
            if(cache && (!s || !s->archive.data)){
                sdk_va::Headroom h{};
                sdk_va::queryHeadroom(&h);
                fprintf(stderr,"snapshot unavailable result=%d free_va=%u ram=%u max_block=%u MiB\n",
                    s?int(s->archive.result):-1,h.availVirtualMiB,h.availPhysMiB,unsigned(h.largestFree>>20));
            }
            assert(s && bool(s->archive.data)==cache && files::SaveView::readers==int(cache));
            if(cold){
                const auto growth=peakCommit()-baseline;
                printf("cold snapshot compressed=%u decoded=%u peak_commit_delta=%u bytes\n",
                    s->archive.length,s->archive.decodedSize,unsigned(growth));
                assert(growth<=s->archive.length+(4u<<20));
            }
            assert(Reader::tell(f,nullptr,0)==0);
            unsigned length=GetFileSize(Reader::handle(f),nullptr),before=nativeReads;
            Bytes expected(length),got(length);
            std::ifstream raw(path,std::ios::binary);
            assert(raw.read(reinterpret_cast<char*>(expected.data()),length));
            if(large && cycle==0 && path==nativeFile){
                files::SaveView fallback;
                assert(!fallback.attach(Reader::handle(f),length,511,1024,true));
                assert(fallback.result==load42::SnapshotMemory);
                assert(!fallback.attach(Reader::handle(f),length,512,1023,true));
                assert(fallback.result==load42::SnapshotMemory);
                got=expected;
                sim16::put(got.data()+length-4,(64u<<20)+1);
                assert(!fallback.acquire(got.data(),length,true));
                assert(fallback.result==load42::SnapshotSize);
                got=expected;
                got[length-8]^=1;
                assert(!fallback.acquire(got.data(),length,true));
                assert(fallback.result==load42::SnapshotInvalid);
                assert(files::SaveView::readers==1 && !fallback.data);
                memset(got.data(),0,length);
                puts("PASS EA43 low headroom, decoded ceiling, damaged gzip CRC and borrowed snapshot");
            }
            assert(files::consume(f,nullptr,got.data(),length)==length && expected==got);
            assert(files::reposition(f,nullptr,-32,2));
            assert(files::consume(f,nullptr,got.data(),32)==32);
            assert(!memcmp(got.data(),expected.data()+length-32,32));
            assert((nativeReads==before)==cache);
            assert(files::end(f,nullptr) && !files::find(f) && !files::SaveView::readers);
        }
    }
    puts("PASS SDK35 8 native/cached save cycles, exact bytes, cursor, slot and reader release");
}
static void check(const wchar_t* a,const wchar_t* b){
    using files::SaveView;
    bindReader();
    assert(!SaveView::supported(262143,512) && !SaveView::supported(262144,255));
    assert(!SaveView::supported(SaveView::maxBytes+1,512));
    Byte bad[]={0x1f,0x8b,0x08,0x04};
    assert(!SaveView::validHeader(bad));
    bad[3]=0;bad[2]=1;
    assert(!SaveView::validHeader(bad));
    Byte f[0x22c]={};
    assert(!SaveView::supported(262144,512,511));
    auto started=std::chrono::steady_clock::now();
    unsigned pass=0;
    for(auto path:{a,b,a}){
        started=std::chrono::steady_clock::now();
        sim16::put(f+4,UINT_MAX);sim16::put(f+0x214,1u);
        assert(!wcscpy_s(reinterpret_cast<wchar_t*>(f+8),260,path));
        assert(files::begin(f,nullptr,1,0,1,0));
        auto entry=files::find(f);
        assert(entry && entry->archive.data && SaveView::readers==1);
        auto us=std::chrono::duration_cast<std::chrono::microseconds>(std::chrono::steady_clock::now()-started).count();
        printf("PASS verified compressed source %u open %lldus (not interactive time)\n",pass,us);
        if(pass==2)assert(entry->archive.owner==SaveView::slots && SaveView::victim==0);
        ++pass;
        auto h=Reader::handle(f);
        unsigned length=GetFileSize(h,nullptr);
        assert(length==entry->archive.length);
        SaveView other,overflow;
        assert(other.attach(h,length,512) && other.data==entry->archive.data);
        assert(!overflow.attach(h,length,512) && SaveView::readers==2);
        other.release();
        std::ifstream in(path,std::ios::binary);
        Bytes expected(length),got(length+1,0xcc);
        assert(in.read(reinterpret_cast<char*>(expected.data()),length));
        unsigned i=0;
        for(unsigned step:{1u,4096u,262143u,65536u,1048576u}){
            unsigned want=(std::min)(length-i,step);
            assert(files::consume(f,nullptr,got.data()+i,(std::min)(length-i+1,step))==want);
            i+=want;
            assert(files::position(f,nullptr,0)==i && files::position(f,nullptr,2)==i-length);
        }
        while(i<length){
            unsigned want=(std::min)(length-i,65536u);
            assert(files::consume(f,nullptr,got.data()+i,want)==want);i+=want;
        }
        assert(got[length]==0xcc && !memcmp(got.data(),expected.data(),length));
        assert(!files::consume(f,nullptr,got.data(),1));
        for(unsigned j=0;j<512;j++){
            unsigned at=(j*65537u)%(length-31);
            assert(files::reposition(f,nullptr,int(at),0));
            assert(files::consume(f,nullptr,got.data(),31)==31);
            assert(!memcmp(got.data(),expected.data()+at,31));
        }
        assert(files::reposition(f,nullptr,-32,2) && files::reposition(f,nullptr,1,1));
        assert(files::consume(f,nullptr,got.data(),32)==31);
        assert(!memcmp(got.data(),expected.data()+length-31,31));
        assert(Reader::tell(f,nullptr,0)==0);
        // Seeking past EOF is valid natively. Restore the real cursor,
        // retire the mapping and verify a normal read on the same file.
        unsigned prior=nativeReads;
        assert(files::reposition(f,nullptr,1,1) && !entry->archive.data);
        assert(files::position(f,nullptr,0)==length+1);
        assert(files::reposition(f,nullptr,0,0));
        assert(files::consume(f,nullptr,got.data(),32)==32 && nativeReads==prior+1);
        assert(!memcmp(got.data(),expected.data(),32));
        assert(files::end(f,nullptr) && !files::find(f) && !SaveView::readers);
        sim16::put(f+4,UINT_MAX);
        assert(files::begin(f,nullptr,1,0,1,0) && SaveView::readers==1);
        assert(files::end(f,nullptr) && !SaveView::readers);
    }
    SaveView corrupt;
    auto& cached=SaveView::slots[0];
    Bytes changed(cached.bytes,cached.bytes+cached.size);
    auto first=SaveView::slots[0].bytes,second=SaveView::slots[1].bytes;
    unsigned priorVictim=SaveView::victim;
    auto trailer=changed.data()+changed.size()-4;
    unsigned original=word(trailer);
    for(unsigned oversize:{SaveView::maxDecoded+1,49996182u,UINT_MAX}){
        sim16::put(trailer,oversize);
        assert(!corrupt.acquire(changed.data(),unsigned(changed.size())));
        assert(SaveView::slots[0].bytes==first && SaveView::slots[1].bytes==second &&
               SaveView::victim==priorVictim && !SaveView::readers);
    }
    assert(!corrupt.acquire(nullptr,0) && !corrupt.acquire(changed.data(),3));
    sim16::put(trailer,original);
    changed[changed.size()-8]^=1;
    assert(!corrupt.acquire(changed.data(),unsigned(changed.size())) && !SaveView::readers);
    changed[changed.size()-8]^=1;
    assert(!corrupt.acquire(changed.data(),unsigned(changed.size()-1)) && !SaveView::readers);
    changed.push_back(0);
    assert(!corrupt.acquire(changed.data(),unsigned(changed.size())) && !SaveView::readers);
    changed.pop_back();
    assert(corrupt.acquire(changed.data(),unsigned(changed.size())));
    SaveView low;
    assert(!low.attach(INVALID_HANDLE_VALUE,262144,128));
    assert(!memcmp(corrupt.data,changed.data(),changed.size()));
    corrupt.release();
    assert(!low.attach(INVALID_HANDLE_VALUE,262144,512,511));
    for(auto& item:SaveView::slots)assert(!item.users && !item.bytes);
    puts("PASS verified EcoGame cold/warm, concurrent share, CRC, truncation, trailing byte and pressure trim");
    puts("PASS A-B-A read-only save views, complete bytes, 1536 random ranges, EOF, pressure, close and native fallback");
}
}
