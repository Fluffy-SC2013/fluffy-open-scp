#pragma once
// Included in files. Map only the compressed source for the lifetime
// of an exclusive reader. EA remains the owner of inflate, CRC, game
// version checks and creation of the interactive city.
struct SaveView {
    static constexpr unsigned maxBytes=8u<<20;
    static inline volatile LONG readers=0;
    const Byte* data=nullptr;
    unsigned length=0,at=0;
    static bool supported(unsigned size,unsigned available){
        return size>=262144 && size<=maxBytes && available>=256;
    }
    static bool validHeader(const Byte* p){
        __try{
            // The two EA samples use gzip deflate, no optional fields.
            return word(p)==0x00088b1f;
        }__except(GetExceptionCode()==EXCEPTION_IN_PAGE_ERROR ?
                   EXCEPTION_EXECUTE_HANDLER:EXCEPTION_CONTINUE_SEARCH){return false;}
    }
    void release(){
        if(!data)return;
        UnmapViewOfFile(data);
        data=nullptr;length=at=0;
        InterlockedDecrement(&readers);
    }
    bool attach(HANDLE source,unsigned size,unsigned available){
        if(data || !supported(size,available))return false;
        if(InterlockedIncrement(&readers)>2){
            InterlockedDecrement(&readers);return false;
        }
        LARGE_INTEGER zero={},pos={};
        if(SetFilePointerEx(source,zero,&pos,FILE_CURRENT) && !pos.QuadPart){
            HANDLE mapping=CreateFileMappingW(source,nullptr,PAGE_READONLY,0,0,nullptr);
            if(mapping){
                data=static_cast<const Byte*>(MapViewOfFile(mapping,FILE_MAP_READ,0,0,size));
                CloseHandle(mapping);
            }
        }
        if(!data){InterlockedDecrement(&readers);return false;}
        if(!validHeader(data)){release();return false;}
        length=size;at=0;
        return true;
    }
    bool move(int offset,unsigned origin){
        if(origin>2)return false;
        const long long next=static_cast<long long>(origin==2?length:origin==1?at:0)+offset;
        if(next<0 || next>length)return false;
        at=unsigned(next);
        return true;
    }
    bool copy(Byte* dst,unsigned n){
        // The caller retries with native ReadFile at the previous offset
        // on storage faults. Do not swallow unrelated access violations.
        __try{memcpy(dst,data+at,n);}
        __except(GetExceptionCode()==EXCEPTION_IN_PAGE_ERROR ?
                 EXCEPTION_EXECUTE_HANDLER:EXCEPTION_CONTINUE_SEARCH){return false;}
        at+=n;
        return true;
    }
};
