#pragma once
// Inside draw::managed. The retail 0x2F4E681C reader fills a 2048-square
// raster one level at a time (EA RVA 0xFD860). Fault the next top level
// while the caller fills the current raster. No game, device or live image
// pointer is passed to the pool, and a miss never waits for a worker.
struct NextRaster {
    static constexpr UINT edge=2048,levels=12,bytes=edge*edge*4;
    static constexpr UINT total=(bytes*4-4)/3;
    struct Image {
        HANDLE file=nullptr;
        BYTE* top=nullptr;
        void release(){
            if(top)UnmapViewOfFile(top);
            if(file)CloseHandle(file);
            top=nullptr;
            file=nullptr;
        }
    };
    SRWLOCK guard=SRWLOCK_INIT;
    bool running=false;
    bool cancel=false;
    Image ready;
    std::atomic<DWORD> deadline{0};

    static bool room(){
        sdk_va::Headroom h{};
        return !sdk_va::streaming.tight() && sdk_va::queryTotals(&h) &&
               h.availVirtualMiB>=768 && h.availPhysMiB>=1024;
    }
    static void CALLBACK populate(PTP_CALLBACK_INSTANCE,void* ptr){
        auto& self=*static_cast<NextRaster*>(ptr);
        Image tmp;
        if(room()){
            tmp.file=CreateFileMappingW(INVALID_HANDLE_VALUE,nullptr,PAGE_READWRITE,0,total,nullptr);
            if(tmp.file)tmp.top=static_cast<BYTE*>(MapViewOfFile(tmp.file,FILE_MAP_WRITE,0,0,bytes));
            if(tmp.top){
                volatile BYTE* data=tmp.top;
                for(UINT i=0;i<bytes;i+=4096)data[i]=0;
            }
        }
        {
            Guard hold(self.guard);
            if(!self.cancel && tmp.top){self.ready=tmp;tmp={};}
            self.running=false;
        }
        tmp.release();
    }
    void drop(DWORD expected=0){
        Image old;
        {
            Guard hold(guard);
            if(expected && deadline.load()!=expected)return;
            cancel=true;
            old=ready;
            ready={};
            deadline.store(0);
        }
        old.release();
    }
    void expire(){
        const auto due=deadline.load(std::memory_order_relaxed);
        if(due && (LONG(GetTickCount()-due)>=0 || sdk_va::streaming.tight()))drop(due);
    }
    // A null destination just primes the first page on a loading frame.
    BYTE* prepare(HANDLE* file=nullptr){
        if(!room()){drop();return nullptr;}
        Image image;
        {
            Guard hold(guard);
            if(running || (!file && ready.top))return nullptr;
            image=ready;
            ready={};
            cancel=false;
            deadline.store((GetTickCount()+1000u)|1u);
            running=TrySubmitThreadpoolCallback(populate,this,nullptr)!=FALSE;
        }
        if(image.top && file){CloseHandle(*file);*file=image.file;}
        return image.top;
    }
};
static NextRaster nextRaster;
