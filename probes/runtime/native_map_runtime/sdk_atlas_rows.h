#pragma once
// Inside draw::managed. A whole-level lock does not say which texels
// cAtlas actually wrote. Track stores to our own copy of the two largest
// levels of a recently updated atlas. The section remains authoritative.
// Never hold the cache lock across a game lock, driver call or page fault.
struct ChangedRows {
    UINT first=0,end=UINT_MAX;
};
struct AtlasRows {
    static constexpr UINT page=4096;
    SRWLOCK guard=SRWLOCK_INIT;
    const void* owner=nullptr;
    BYTE* image=nullptr;
    UINT capacity=0;
    void* written[NextRaster::bytes/page]{};
    bool busy=false;
    bool discard=false;
    std::atomic<DWORD> expiry{0};

    static bool room(){
        sdk_va::Headroom h{};
        return !sdk_va::streaming.tight() && sdk_va::queryTotals(&h) &&
            h.availVirtualMiB>=640 && h.availPhysMiB>=1024;
    }
    void forget(const void* key=nullptr,DWORD expected=0){
        BYTE* old=nullptr;
        {
            Guard hold(guard);
            if((key && key!=owner) || (expected && expected!=expiry.load()))return;
            if(busy){discard=true;return;}
            old=image;
            image=nullptr;
            owner=nullptr;
            expiry.store(0);
        }
        if(old)VirtualFree(old,0,MEM_RELEASE);
    }
    void expire(bool drop){
        const DWORD until=expiry.load(std::memory_order_relaxed);
        if(drop || (until && (LONG(GetTickCount()-until)>=0 || sdk_va::streaming.tight())))
            forget(nullptr,until);
    }
    void finish(bool usable){
        BYTE* old=nullptr;
        {
            Guard hold(guard);
            busy=false;
            if(usable && !discard){
                expiry.store((GetTickCount()+1000u)|1u);
            }else{
                old=image;
                image=nullptr;
                owner=nullptr;
                expiry.store(0);
            }
        }
        if(old)VirtualFree(old,0,MEM_RELEASE);
    }
    // Prepare only blank private storage. No texture object, borrowed
    // pointer, active pixels or device crosses into the pool callback.
    static void CALLBACK populate(PTP_CALLBACK_INSTANCE,void* ptr){
        auto& slot=*static_cast<AtlasRows*>(ptr);
        const UINT bytes=slot.capacity;
        BYTE* tmp=nullptr;
        if(room()){
            tmp=static_cast<BYTE*>(VirtualAlloc(nullptr,bytes,
                MEM_RESERVE|MEM_COMMIT|MEM_WRITE_WATCH|MEM_TOP_DOWN,PAGE_READWRITE));
            if(tmp){
                volatile BYTE* data=tmp;
                for(UINT i=0;i<bytes;i+=page)data[i]=0;
            }
        }
        slot.image=tmp;
        slot.finish(tmp!=nullptr);
    }
    void prepare(UINT bytes){
        if(expiry.load(std::memory_order_relaxed) || !room())return;
        Guard hold(guard);
        if(busy || image || bytes>NextRaster::bytes)return;
        capacity=bytes;
        discard=false;
        busy=TrySubmitThreadpoolCallback(populate,this,nullptr)!=FALSE;
    }
    BYTE* acquire(const void* key,const void* src,UINT bytes){
        bool seed=false;
        {
            Guard hold(guard);
            if(busy || !image || bytes!=capacity || (owner && owner!=key))return nullptr;
            seed=!owner;
            owner=key;
            busy=true;
        }
        if(room()){
            if(seed)memcpy(image,src,bytes);
            if(!ResetWriteWatch(image,bytes))return image;
        }
        finish(false);
        return nullptr;
    }
    // Copy back every written page, even if GPU upload subsequently fails.
    // Round both edges out to complete rows, including the half-row offset
    // of an odd 4 KiB page in a 2048-wide texture.
    ChangedRows commit(BYTE* dst,UINT bytes,UINT pitch){
        ULONG_PTR count=_countof(written);
        DWORD granularity=0;
        bool ok=!GetWriteWatch(0,image,bytes,written,&count,&granularity) &&
                granularity==page && count<=bytes/page;
        UINT low=bytes,high=0;
        for(ULONG_PTR i=0;ok && i<count;++i){
            const auto pos=reinterpret_cast<uintptr_t>(written[i])-reinterpret_cast<uintptr_t>(image);
            if(pos>=bytes || pos%page){ok=false;break;}
            low=(std::min)(low,UINT(pos));
            high=(std::max)(high,UINT(pos)+page);
        }
        if(!ok || count==bytes/page)memcpy(dst,image,bytes);
        else for(ULONG_PTR i=0;i<count;++i){
            auto source=static_cast<BYTE*>(written[i]);
            memcpy(dst+(source-image),source,page);
        }
        finish(ok);
        return ok?ChangedRows{low/pitch,(high+pitch-1)/pitch}:ChangedRows{};
    }
};
static AtlasRows atlasRows[2]; // Only 2048 and 1024 square RGBA, at most 20 MiB total.
static void expireRows(bool drop){
    for(auto& slot:atlasRows)slot.expire(drop);
}
