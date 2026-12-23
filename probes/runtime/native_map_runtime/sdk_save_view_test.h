#pragma once
namespace saveViewTest {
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
static void check(const wchar_t* a,const wchar_t* b){
    using files::SaveView;
    loadtest::mock(files::open,Reader::open);loadtest::mock(files::close,Reader::close);
    loadtest::mock(files::seek,Reader::seek);loadtest::mock(files::read,Reader::read);
    loadtest::mock(files::tell,Reader::tell);
    assert(!SaveView::supported(262143,512) && !SaveView::supported(262144,255));
    assert(!SaveView::supported(SaveView::maxBytes+1,512));
    Byte bad[]={0x1f,0x8b,0x08,0x04};
    assert(!SaveView::validHeader(bad));
    bad[3]=0;bad[2]=1;
    assert(!SaveView::validHeader(bad));
    Byte f[0x22c]={};
    for(auto path:{a,b,a}){
        sim16::put(f+4,UINT_MAX);sim16::put(f+0x214,1u);
        assert(!wcscpy_s(reinterpret_cast<wchar_t*>(f+8),260,path));
        assert(files::begin(f,nullptr,1,0,1,0));
        auto entry=files::find(f);
        assert(entry && entry->archive.data && SaveView::readers==1);
        auto h=Reader::handle(f);
        unsigned length=GetFileSize(h,nullptr);
        assert(length==entry->archive.length);
        SaveView other,overflow;
        assert(!other.attach(h,length,128) && other.attach(h,length,512));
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
    puts("PASS A-B-A read-only save views, complete bytes, 1536 random ranges, EOF, pressure, close and native fallback");
}
}
