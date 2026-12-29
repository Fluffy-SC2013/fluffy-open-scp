#pragma once
// Inside draw::managed. The retail 0x2F4E681C reader fills a 2048-square
// raster one level at a time (EA RVA 0xFD860). Fault the next top level
// while the caller fills the current raster. No game, 9On12 device or live
// image pointer is passed to the pool. A miss never waits for a worker.
struct NextRaster {
    static constexpr UINT edge=2048,levels=12,bytes=edge*edge*4;
    static constexpr UINT total=(bytes*4-4)/3;
    struct Image {
        HANDLE file=nullptr;
        BYTE* top=nullptr;
        ID3D12Heap* imported=nullptr;
        void release(){
            if(imported)imported->Release();
            imported=nullptr;
            if(top)UnmapViewOfFile(top);
            if(file)CloseHandle(file);
            top=nullptr;
            file=nullptr;
        }
    };
    SRWLOCK guard=SRWLOCK_INIT;
    bool running=false;
    bool cancel=false;
    bool compact=false;
    Image ready;
    std::atomic<DWORD> deadline{0};

    static bool room(){
        sdk_va::Headroom h{};
        return !sdk_va::streaming.tight() && sdk_va::queryTotals(&h) &&
               h.availVirtualMiB>=768 && h.availPhysMiB>=1024;
    }
    static bool roomForFill(unsigned spare){
        sdk_va::Headroom h{};
        return sdk_va::queryTotals(&h) && h.availPhysMiB>=1024 &&
               h.availVirtualMiB>=288+spare;
    }
    static void CALLBACK populate(PTP_CALLBACK_INSTANCE,void* ptr){
        auto& self=*static_cast<NextRaster*>(ptr);
        Image tmp;
        const bool tight=self.compact;
        if(tight?roomForFill(16):room()){
            tmp.file=CreateFileMappingW(INVALID_HANDLE_VALUE,nullptr,PAGE_READWRITE,0,total,nullptr);
            if(tmp.file)tmp.top=static_cast<BYTE*>(MapViewOfFile(tmp.file,FILE_MAP_WRITE,0,0,bytes));
            if(tmp.top && tight && (!roomForFill(0) ||
               sdk_va::resolveInterval(32u<<20)<(32u<<20)))tmp.release();
            if(tmp.top){
                volatile BYTE* data=tmp.top;
                for(UINT i=0;i<bytes;i+=4096)data[i]=0;
#ifdef OPENSCP_SCENE84
                // Import only the blank section. The pool never borrows
                // game resources or touches a live texture/command list.
                if(tight && roomForFill(32) && TryAcquireSRWLockExclusive(&city_vk::lock)){
                    ComPtr<ID3D12CommandQueue> q;
                    if(city_vk::active && !city_vk::active->creating())q=city_vk::active->queue;
                    ReleaseSRWLockExclusive(&city_vk::lock);
                    ComPtr<ID3D12Device3> gpu;
                    if(q && SUCCEEDED(q->GetDevice(IID_PPV_ARGS(&gpu))) &&
                       SUCCEEDED(gpu->OpenExistingHeapFromFileMapping(tmp.file,IID_PPV_ARGS(&tmp.imported))) &&
                       (!roomForFill(0) || sdk_va::resolveInterval(32u<<20)<(32u<<20))){
                        tmp.imported->Release();
                        tmp.imported=nullptr;
                    }
                }
#endif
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
        if(due && (LONG(GetTickCount()-due)>=0 ||
           (sdk_va::streaming.tight() && !roomForFill(0))))drop(due);
    }
    // A null destination just primes the first page on a loading frame.
    BYTE* prepare(HANDLE* file=nullptr,ID3D12Heap** imported=nullptr){
        // At low VA only a real sequential first lock may request one
        // successor. Never prime one speculatively on the loading screen.
        const bool tight=sdk_va::streaming.tight();
        if(tight?(!file || !authoredMapActive() || !roomForFill(16)):!room()){
            drop();return nullptr;
        }
        Image image;
        {
            Guard hold(guard);
            if(running || (!file && ready.top))return nullptr;
            image=ready;
            ready={};
            cancel=false;
            compact=tight;
            deadline.store((GetTickCount()+(tight?250u:1000u))|1u);
            running=TrySubmitThreadpoolCallback(populate,this,nullptr)!=FALSE;
        }
        if(image.top && file){CloseHandle(*file);*file=image.file;}
        if(imported)*imported=image.imported;
        else if(image.imported)image.imported->Release();
        return image.top;
    }
};
static NextRaster nextRaster;
