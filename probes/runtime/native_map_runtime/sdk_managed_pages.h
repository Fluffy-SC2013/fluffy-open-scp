#pragma once
// Included inside contour::draw on the system D3D9On12 path. A 2048-square
// managed RGBA chain occupies 21.34 MiB of *address space* even when evicted.
// Keep CPU bytes in an unnamed pagefile section. The last unlock releases
// the CPU views of a batch. No mip needs permanent x86 address space.
//
// SimCity-dev-ida.c:299141-299253 Raster::Lock/Unlock uses texture-level
// locks. cAtlas::CopyPixels (1070734) also reads these after initial upload.
// Only native textures cross the driver boundary.
extern "C" bool sdkCityActive();
extern "C" bool sdkCityFrameReady();
namespace managed {
using Microsoft::WRL::ComPtr;
using Texture=IDirect3DTexture9;
using Base=IDirect3DBaseTexture9;
using Read=HRESULT(WINAPI*)(Device*,DWORD,Base**);
using Update=HRESULT(WINAPI*)(Device*,Base*,Base*);
static SlotTable<Read> reads;
static SlotTable<Update> updates;

struct Guard {
    SRWLOCK& lock;
    explicit Guard(SRWLOCK& value):lock(value){AcquireSRWLockExclusive(&lock);}
    ~Guard(){ReleaseSRWLockExclusive(&lock);}
    Guard(const Guard&)=delete;
    Guard& operator=(const Guard&)=delete;
};
struct Page;
static SRWLOCK listLock=SRWLOCK_INIT;
static Page* head;
static std::atomic<const void*> pageTable;
static bool active(){return pageTable.load(std::memory_order_acquire)!=nullptr;}
static const void* tableOf(const void* p){return *reinterpret_cast<const void* const*>(p);}

// A new raster may overlap one subsequent CPU fill. Never stack that
// allowance with a burst of resident rewrites. A mixed pair drains too.
// Reset, low VA and other sizes keep the original per-upload wait.
struct RewriteBudget {
    UINT bytes=0;
    bool loading=false;
    bool drain(UINT size,bool interactive,bool raster=false){
        constexpr UINT limit=64u<<20;
        if(loading || (!interactive && (!raster || bytes)) || size>=limit-bytes){
            bytes=0;
            loading=false;
            return true;
        }
        loading=raster;
        bytes+=size;
        return false;
    }
};
static thread_local RewriteBudget rewrites;
#include "sdk_raster_staging.h"
#include "sdk_atlas_rows.h"
#include "sdk_section_upload.h"

// The top of a 2048-square raster can reuse a 2 MiB system surface
// instead of committing 16 MiB for every fill.
constexpr UINT stripRows=256;
template<class Upload>
static HRESULT submitAtlas(bool strips,Upload send){
    HRESULT hr=send(strips);
    // The first scratch surface has been released. Retry any incomplete
    // level in full, including rows already accepted by the device.
    if(strips && FAILED(hr) && hr!=D3DERR_DEVICELOST)hr=send(false);
    return hr;
}

struct Level {
    UINT width=0,height=0,offset=0;
    void* view=nullptr;
    DWORD flags=0;
    RECT box{};
    bool synced=false;
    bool watched=false;
    ChangedRows rows{};
    UINT pitch()const{return 4*width;}
    UINT size()const{return pitch()*height;}
    BYTE* map(HANDLE file){
        // Windows requires a 64 KiB aligned view offset, even for a 1x1 mip.
        const UINT skip=offset&65535u;
        view=MapViewOfFile(file,FILE_MAP_WRITE,0,offset-skip,size()+skip);
        return view?static_cast<BYTE*>(view)+skip:nullptr;
    }
    void unmap(){if(view){UnmapViewOfFile(view);view=nullptr;}}
    bool contains(const RECT* r)const{
        return !r || (r->left>=0 && r->top>=0 && r->right>r->left && r->bottom>r->top &&
                      UINT(r->right)<=width && UINT(r->bottom)<=height);
    }
    HRESULT copy(Texture* target,UINT index,HANDLE file,const RECT* part=nullptr){
        // The last writer still owns its view. Reusing it avoids mapping
        // and faulting every source page a second time on a single unlock.
        const bool borrowed=view!=nullptr;
        BYTE* data=borrowed?static_cast<BYTE*>(view)+(offset&65535u):map(file);
        if(!data)return E_OUTOFMEMORY;
        const UINT bytes=part?4u*(part->right-part->left):pitch();
        const UINT lines=part?UINT(part->bottom-part->top):height;
        if(part)data+=pitch()*part->top+4*part->left;
        D3DLOCKED_RECT lr{};
        HRESULT hr=target->LockRect(index,&lr,nullptr,0);
        if(SUCCEEDED(hr)){
            if(bytes==pitch() && bytes==UINT(lr.Pitch))memcpy(lr.pBits,data,bytes*lines);
            else for(UINT row=0;row<lines;++row)
                memcpy(static_cast<BYTE*>(lr.pBits)+row*lr.Pitch,data+row*pitch(),bytes);
            hr=target->UnlockRect(index);
        }
        if(!borrowed)unmap();
        return hr;
    }
    HRESULT transferRows(Device* d,HANDLE file,Texture* staging,IDirect3DSurface9* src,
                         IDirect3DSurface9* dst){
        // A sequential Fill still owns its view, as does the final unlock
        // of a full batch. Only remap after a prior failure or eviction.
        const bool borrowed=view!=nullptr;
        if(!borrowed && !map(file))return E_OUTOFMEMORY;
        HRESULT hr=D3D_OK;
        const UINT end=(std::min)(height,rows.end);
        const UINT right=(std::min)(width,rows.right);
        for(UINT y=rows.first;y<end;y+=stripRows){
            const UINT n=(std::min)(stripRows,end-y);
            const RECT region{LONG(rows.left),LONG(y),LONG(right),LONG(y+n)};
            hr=copy(staging,0,file,&region);
            if(FAILED(hr))break;
            const RECT area{0,0,LONG(right-rows.left),LONG(n)};
            const POINT at{LONG(rows.left),LONG(y)};
            hr=d->UpdateSurface(src,&area,dst,&at);
            if(FAILED(hr))break;
        }
        if(!borrowed)unmap();
        return hr;
    }
};

struct Page final : Texture {
    SRWLOCK lock=SRWLOCK_INIT;
    Page* next=nullptr;
    volatile LONG refs=1;
    ComPtr<Device> device;
    ComPtr<Texture> native;
    // GetTexture only needs object identity. It must never wait for a
    // different page's CPU write, upload, promotion or device call.
    std::atomic<Base*> identity{nullptr};
    std::atomic<Base*> promoting{nullptr};
    D3DFORMAT format;
    UINT count;
    Level levels[13]{};
    HANDLE file=nullptr;
    UINT dirty=0;
    UINT locks=0;
    bool grouped=false;
    bool untouched=true;
    DWORD priority=0;
    bool managed=false;
    bool bound=false;
    bool initialized=false;
    bool rewritten=false;
    ComPtr<ID3D12Heap> prepared;
#ifdef OPENSCP_SCENE84
    SectionReader reader;
#endif

    Page(Device* d,Texture* gpu,D3DFORMAT fmt,UINT n):device(d),native(gpu),format(fmt),count(n){}
    ~Page(){
#ifdef OPENSCP_SCENE84
        if(reader.id)collectUpload();
#endif
        for(UINT i=0;i<2;++i){
            if(levels[i].watched)atlasRows[i].finish(false);
            else atlasRows[i].forget(&levels[i]);
        }
        for(auto& level:levels)level.unmap();
        if(file)CloseHandle(file);
    }
    bool init(UINT w,UINT h){
        UINT total=0;
        for(UINT i=0;i<count;++i){
            levels[i]={w,h,total};
            total+=levels[i].size();
            w=(std::max)(1u,w>>1);
            h=(std::max)(1u,h>>1);
        }
        file=CreateFileMappingW(INVALID_HANDLE_VALUE,nullptr,PAGE_READWRITE,0,total,nullptr);
        if(!file)return false;
        // Check that the largest lock is possible before publishing the object.
        if(!levels[0].map(file))return false;
        levels[0].unmap();
        Guard guard(listLock);
        identity.store(native.Get(),std::memory_order_release);
        pageTable.store(tableOf(this),std::memory_order_release);
        next=head;
        head=this;
        return true;
    }
    HRESULT WINAPI QueryInterface(REFIID id,void** out) override{
        if(!out)return E_POINTER;
        *out=nullptr;
        if(id!=__uuidof(IUnknown) && id!=__uuidof(IDirect3DResource9) &&
           id!=__uuidof(Base) && id!=__uuidof(Texture))return E_NOINTERFACE;
        *out=static_cast<Texture*>(this);
        AddRef();
        return S_OK;
    }
    ULONG WINAPI AddRef() override{return InterlockedIncrement(&refs);}
    ULONG WINAPI Release() override{
        {
            Guard guard(listLock);
            const LONG n=InterlockedDecrement(&refs);
            if(n)return ULONG(n);
            Page** link=&head;
            while(*link!=this)link=&(*link)->next;
            *link=next;
        }
        delete this;
        return 0;
    }
    HRESULT WINAPI GetDevice(Device** out) override{
        return out?device.CopyTo(out):D3DERR_INVALIDCALL;
    }
    D3DRESOURCETYPE WINAPI GetType() override{return D3DRTYPE_TEXTURE;}
    DWORD WINAPI GetLevelCount() override{return count;}
    HRESULT WINAPI GetLevelDesc(UINT i,D3DSURFACE_DESC* out) override{
        if(!out || i>=count)return D3DERR_INVALIDCALL;
        *out={format,D3DRTYPE_SURFACE,0,D3DPOOL_MANAGED,D3DMULTISAMPLE_NONE,0,
              levels[i].width,levels[i].height};
        return D3D_OK;
    }
    bool locked()const{return locks!=0;}
    void releaseGroup(){
        if(!grouped)return;
        for(UINT i=0;i<count;++i){
            levels[i].rows={};
            if(!(locks&(1u<<i)))levels[i].unmap();
        }
        grouped=false;
    }
    HRESULT replaceBindings(Texture* replacement){
        if(!bound || !native)return D3D_OK;
        Device* d=device.Get();
        auto read=reads.get(d);
        auto write=textures.get(d);
        DWORD changed[21]{};
        UINT n=0;
        for(DWORD i=0;i<21;++i){
            // 16 pixel samplers, displacement and four vertex samplers.
            const DWORD slot=i<16?i:D3DDMAPSAMPLER+(i-16);
            ComPtr<Base> prior;
            if(FAILED(read(d,slot,&prior)) || prior.Get()!=native.Get())continue;
            const HRESULT hr=write(d,slot,replacement);
            if(FAILED(hr)){
                while(n)write(d,changed[--n],native.Get());
                return hr;
            }
            changed[n++]=slot;
        }
        return D3D_OK;
    }
    // Nonstandard usage (a surface alias, private data or explicit LOD)
    // needs native managed semantics. Promote once and preserve all bytes.
    HRESULT promote(){
        if(managed)return D3D_OK;
        if(locked())return D3DERR_INVALIDCALL;
        ComPtr<Texture> result;
        Device* d=device.Get();
        HRESULT hr=makeTexture.get(d)(d,levels[0].width,levels[0].height,count,
                                      0,format,D3DPOOL_MANAGED,&result,nullptr);
        if(FAILED(hr))return hr;
        for(UINT i=0;i<count;++i){
            hr=levels[i].copy(result.Get(),i,file);
            if(FAILED(hr))return hr;
        }
        result->SetPriority(priority);
        // RenderWare caches texture identity. It may not call SetTexture
        // again after a surface write, so update every still-bound stage.
        promoting.store(result.Get(),std::memory_order_release);
        hr=replaceBindings(result.Get());
        if(FAILED(hr)){
            promoting.store(nullptr,std::memory_order_release);
            return hr;
        }
        native.Swap(result);
        identity.store(native.Get(),std::memory_order_release);
        promoting.store(nullptr,std::memory_order_release);
        managed=true;
        CloseHandle(file);
        file=nullptr;
        return D3D_OK;
    }
    HRESULT WINAPI GetSurfaceLevel(UINT i,IDirect3DSurface9** out) override{
        if(!out || i>=count)return D3DERR_INVALIDCALL;
        Guard guard(lock);
        const HRESULT hr=promote();
        return FAILED(hr)?hr:native->GetSurfaceLevel(i,out);
    }
    HRESULT WINAPI SetPrivateData(REFGUID key,const void* data,DWORD size,DWORD flags) override{
        {
            Guard guard(lock);
            const HRESULT hr=promote();
            if(FAILED(hr))return hr;
        }
        // A D3DSPD_IUNKNOWN callback may release another texture. Never
        // invoke it under a page lock. A promoted resource survives Reset.
        return native->SetPrivateData(key,data,size,flags);
    }
    HRESULT WINAPI GetPrivateData(REFGUID key,void* data,DWORD* size) override{
        { Guard guard(lock); if(!managed)return D3DERR_NOTFOUND; }
        return native->GetPrivateData(key,data,size);
    }
    HRESULT WINAPI FreePrivateData(REFGUID key) override{
        { Guard guard(lock); if(!managed)return D3DERR_NOTFOUND; }
        return native->FreePrivateData(key);
    }
    DWORD WINAPI SetPriority(DWORD p) override{
        Guard guard(lock);
        const DWORD old=priority;
        priority=p;
        if(native)native->SetPriority(p);
        return old;
    }
    DWORD WINAPI GetPriority() override{Guard guard(lock);return priority;}
    DWORD WINAPI SetLOD(DWORD n) override{
        Guard guard(lock);
        if((!n && !managed) || FAILED(promote()))return 0;
        return native->SetLOD(n);
    }
    DWORD WINAPI GetLOD() override{Guard guard(lock);return managed?native->GetLOD():0;}
    HRESULT WINAPI SetAutoGenFilterType(D3DTEXTUREFILTERTYPE type) override{
        Guard guard(lock);
        const HRESULT hr=promote();
        return FAILED(hr)?hr:native->SetAutoGenFilterType(type);
    }
    D3DTEXTUREFILTERTYPE WINAPI GetAutoGenFilterType() override{
        Guard guard(lock);
        return managed?native->GetAutoGenFilterType():D3DTEXF_NONE;
    }
    void WINAPI GenerateMipSubLevels() override{
        Guard guard(lock);
        if(managed)native->GenerateMipSubLevels();
    }

    // Resolve in descending dimensions. UpdateSurface consumes the source
    // synchronously, so its next smaller mip may reuse the same scratch
    // allocation. No staging surface is retained across resolves or Reset.
    bool interactiveAtlas()const{
        return initialized && count==12 && levels[0].width==2048 && dirty==0xfffu &&
               sdkCityActive() && sdkCityFrameReady() && !sdk_va::streaming.tight();
    }
    // A tight city used to drop all its views, fault them again and create
    // a *larger* 16 MiB staging surface. A complete write batch already
    // owns every source view. Reuse those views and only allocate 2 MiB.
    // Explicit AddDirtyRect, partial locks and reset still use full replay.
    bool batchStrips()const{
        return grouped && initialized && count==12 && levels[0].width==2048 &&
               dirty==0xfffu && sdkCityActive() && sdkCityFrameReady();
    }
    // Fit the last ten mips side by side in the existing 2048x256 strip.
    // Only level 2 needs two slices. Keep the strip immutable across the
    // eleven UpdateSurface calls so 9On12 need not rename it eleven times.
    HRESULT uploadTail(Texture* staging,IDirect3DSurface9* src){
        struct Slice { UINT mip,x,y,n; };
        Slice pieces[11]{};
        UINT x=0,num=0;
        for(UINT i=2;i<12;++i){
            const auto& m=levels[i];
            if(!m.view)return D3DERR_INVALIDCALL;
            for(UINT y=0;y<m.height;y+=stripRows){
                if(num>=_countof(pieces) || x+m.width>2048)return D3DERR_INVALIDCALL;
                pieces[num++]={i,x,y,(std::min)(stripRows,m.height-y)};
                x+=m.width;
            }
        }
        D3DLOCKED_RECT lr{};
        HRESULT hr=staging->LockRect(0,&lr,nullptr,0);
        if(FAILED(hr))return hr;
        for(UINT k=0;k<num;++k){
            const auto& s=pieces[k];
            const auto& m=levels[s.mip];
            const auto base=static_cast<const BYTE*>(m.view)+(m.offset&65535u);
            auto dst=static_cast<BYTE*>(lr.pBits)+4*s.x;
            for(UINT j=0;j<s.n;++j)
                memcpy(dst+j*lr.Pitch,base+(s.y+j)*m.pitch(),m.pitch());
        }
        hr=staging->UnlockRect(0);
        if(FAILED(hr))return hr;
        for(UINT k=0;k<num;++k){
            const auto& s=pieces[k];
            auto& m=levels[s.mip];
            ComPtr<IDirect3DSurface9> dst;
            hr=native->GetSurfaceLevel(s.mip,&dst);
            if(FAILED(hr))return hr;
            const RECT area{LONG(s.x),0,LONG(s.x+m.width),LONG(s.n)};
            const POINT at{0,LONG(s.y)};
            hr=device->UpdateSurface(src,&area,dst.Get(),&at);
            if(FAILED(hr))return hr;
            if(s.y+s.n==m.height){
                dirty&=~(1u<<s.mip);
                m.synced=true;
                m.unmap();
            }
        }
        return D3D_OK;
    }
    HRESULT upload(UINT single,bool strips=false){
        ComPtr<Texture> staging;
        ComPtr<IDirect3DSurface9> src;
        Device* d=device.Get();
        const bool packed=strips && batchStrips();
#ifdef OPENSCP_SCENE84
        // The import covers whole contiguous levels only. Region writes,
        // interleaved locks, retries and every previously bound image keep
        // the normal driver path. A completed prefix survives tail failure.
        if(strips && !bound && count==12 && levels[0].width==2048 && (dirty&1) &&
           authoredMapActive() &&
           ((packed && levels[0].rows.end==UINT_MAX && levels[1].rows.end==UINT_MAX) ||
            (single==0 && !levels[0].box.right && !initialized)) &&
           sectionUpload(d,native.Get(),file,packed?2u:1u,prepared.Get(),reader)){
            for(UINT i=0;i<(packed?2u:1u);++i){
                dirty&=~(1u<<i);
                levels[i].synced=true;
                if(grouped)levels[i].unmap();
            }
        }
#endif
        for(UINT i=0;i<count;++i)if(dirty&(1u<<i)){
            auto& mip=levels[i];
            const RECT* part=i==single && mip.synced && mip.box.right?&mip.box:nullptr;
            const UINT w=part?UINT(part->right-part->left):mip.width;
            const UINT h=part?UINT(part->bottom-part->top):mip.height;
            if(!staging){
                const UINT rows=strips?stripRows:h;
                HRESULT hr=makeTexture.get(d)(d,packed?2048u:w,rows,1,0,format,D3DPOOL_SYSTEMMEM,&staging,nullptr);
                if(FAILED(hr))return hr;
                hr=staging->GetSurfaceLevel(0,&src);
                if(FAILED(hr))return hr;
            }
            if(packed && i==2)return uploadTail(staging.Get(),src.Get());
            ComPtr<IDirect3DSurface9> dst;
            HRESULT hr=native->GetSurfaceLevel(i,&dst);
            if(FAILED(hr))return hr;
            if(strips && h>stripRows){
                hr=mip.transferRows(d,file,staging.Get(),src.Get(),dst.Get());
            }else{
                hr=mip.copy(staging.Get(),0,file,part);
                if(FAILED(hr))return hr;
                const RECT box{0,0,LONG(w),LONG(h)};
                const POINT at{part?part->left:0,part?part->top:0};
                hr=d->UpdateSurface(src.Get(),&box,dst.Get(),&at);
            }
            if(FAILED(hr))return hr;
            dirty&=~(1u<<i);
            mip.synced=true;
            if(grouped && !locked())mip.unmap();
        }
        return D3D_OK;
    }
    HRESULT resolve(){
        if(managed || (native && !dirty))return D3D_OK;
        if(locked())return D3DERR_INVALIDCALL;
        const bool restoring=!native;
        if(restoring){
            Device* d=device.Get();
            HRESULT hr=makeTexture.get(d)(d,levels[0].width,levels[0].height,count,
                                          0,format,D3DPOOL_DEFAULT,&native,nullptr);
            if(FAILED(hr))return hr;
            native->SetPriority(priority);
            identity.store(native.Get(),std::memory_order_release);
        }
        const HRESULT hr=upload(UINT_MAX);
        if(FAILED(hr))return hr;
        if(restoring)paceUpload(device.Get());
        return D3D_OK;
    }
    HRESULT bindTo(Device* d,DWORD slotIndex,TextureWrite send){
        if(device.Get()!=d)return D3DERR_INVALIDCALL;
        Guard guard(lock);
        // Native managed textures remain bindable while the atlas worker
        // holds CPU locks. cD3D9_Player::SetTexture ignores the HRESULT
        // (SimCity-dev-ida.c:365466), so refusing the bind here would leave
        // the previous draw's texture installed. Use the last GPU image.
        HRESULT hr=native && (!dirty || locked())?D3D_OK:resolve();
        if(FAILED(hr) && (hr==D3DERR_DEVICELOST || FAILED(promote())))return hr;
        hr=send(d,slotIndex,native.Get());
        if(SUCCEEDED(hr))bound=true;
        return hr;
    }
    void WINAPI PreLoad() override{
        Guard guard(lock);
        if(SUCCEEDED(resolve()))native->PreLoad();
    }
    HRESULT WINAPI LockRect(UINT i,D3DLOCKED_RECT* out,const RECT* rect,DWORD flags) override{
        if(i>=count || !out || !levels[i].contains(rect))return D3DERR_INVALIDCALL;
        Guard guard(lock);
        if(managed)return native->LockRect(i,out,rect,flags);
        auto& mip=levels[i];
        if((locks&(1u<<i)) || (flags&~(D3DLOCK_READONLY|D3DLOCK_NOSYSLOCK|D3DLOCK_NO_DIRTY_UPDATE)))
            return D3DERR_INVALIDCALL;
#ifdef OPENSCP_SCENE84
        if(!(flags&D3DLOCK_READONLY) && !reader.writable(i))return D3DERR_WASSTILLDRAWING;
#endif
        // An interleaved relock ends the burst. Never accumulate extra VA
        // as callers cycle levels with an unrelated lock held open.
        releaseGroup();
        // Only replace a pristine, anonymous backing section. An earlier
        // lock of any level (including a read) permanently ends eligibility.
        if(untouched && i==0 && count==NextRaster::levels && mip.width==NextRaster::edge &&
           !rect && !(flags&(D3DLOCK_READONLY|D3DLOCK_NO_DIRTY_UPDATE)))
            mip.view=nextRaster.prepare(&file,&prepared);
        untouched=false;
        BYTE* data=mip.view?static_cast<BYTE*>(mip.view):mip.map(file);
        if(!data)return E_OUTOFMEMORY;
        if(i<2 && !(flags&D3DLOCK_READONLY)){
            if(!rect && !(flags&D3DLOCK_NO_DIRTY_UPDATE) && initialized && mip.synced &&
               !dirty && count==12 && levels[0].width==2048 && native &&
               sdkCityActive() && sdkCityFrameReady()){
                if(auto cache=atlasRows[i].acquire(&mip,data,mip.size())){
                    data=cache;
                    mip.watched=true;
                }
            }
            if(!mip.watched)atlasRows[i].forget(&mip);
        }
        locks|=1u<<i;
        mip.flags=flags;
        mip.box=rect?*rect:RECT{};
        out->Pitch=INT(mip.pitch());
        out->pBits=rect?data+mip.pitch()*rect->top+4*rect->left:data;
        return D3D_OK;
    }
    HRESULT WINAPI UnlockRect(UINT i) override{
        if(i>=count)return D3DERR_INVALIDCALL;
        bool rewrite=false,whole=false;
        ComPtr<IDirect3DQuery9> early;
        UINT uploaded=0;
        {
            Guard guard(lock);
            if(managed)return native->UnlockRect(i);
            auto& mip=levels[i];
            if(!(locks&(1u<<i)))return D3DERR_INVALIDCALL;
            if(count>1 && locks==(1u<<count)-1 && levels[0].width==2048 && native &&
               (!sdk_va::streaming.tight() ||
                (initialized && count==12 && sdkCityActive() && sdkCityFrameReady())))grouped=true;
            locks&=~(1u<<i);
            const bool single=!dirty;
            if(mip.watched){
                const auto span=atlasRows[i].commit(static_cast<BYTE*>(mip.view),mip.size(),mip.pitch());
                mip.watched=false;
                if(grouped && mip.synced && !(dirty&(1u<<i)))mip.rows=span;
            }else if(i<2 && grouped && count==12 && initialized && mip.synced &&
                     !mip.box.right && !(mip.flags&(D3DLOCK_READONLY|D3DLOCK_NO_DIRTY_UPDATE)) &&
                     sdkCityActive() && sdkCityFrameReady()){
                atlasRows[i].prepare(mip.size(),rewritten);
            }
            if(!(mip.flags&D3DLOCK_READONLY)){
                if(mip.flags&D3DLOCK_NO_DIRTY_UPDATE)mip.synced=false;
                else dirty|=1u<<i;
            }
            // cAtlas::LockAddAllUnlock locks every mip, then releases
            // them in ascending order (1070873-1070920). The last unlock
            // can be a read lock, or a 1x1 mip, while level zero is dirty.
            if(!dirty || !native || locked()){
                if(!locked() || !native)prepared.Reset();
                if(!grouped || !native || !(dirty&(1u<<i)))mip.unmap();
                if(!locked() || !native)releaseGroup();
                return D3D_OK;
            }
            if(dirty&1u){
                rewrite=initialized;
                whole=!single || !mip.box.right || !mip.synced;
                // Charge the complete pyramid even on a single-level write.
                uploaded=levels[count-1].offset+levels[count-1].size();
            }
            // CPU ownership succeeds even if the device is lost. Retain the
            // dirty bits and retry on the next PreLoad or SetTexture.
            // A pending write (including Reset or AddDirtyRect) requires
            // the full level. Only an isolated write may use its lock box.
            // Retail raster loading fills and unlocks one level at a time.
            // Bound the scratch for the large levels on that path as well.
            // A rectangular write needs its original coordinates and pitch.
            const bool sequential=single && !mip.box.right && levels[0].width==2048 &&
                                  mip.height>stripRows && (!sdk_va::streaming.tight() ||
                                  (count==12 && !rewrite && authoredMapActive()));
            const HRESULT hr=submitAtlas(sequential || (!single && (batchStrips() || interactiveAtlas())),[&](bool strips){
                return upload(single?i:UINT_MAX,strips);
            });
            prepared.Reset();
            if(SUCCEEDED(hr) && grouped && rewrite)rewritten=true;
            // Submit the top before retiring its CPU view. The EVENT stays
            // local to this call, even if no further level ever arrives.
            if(SUCCEEDED(hr) && sequential && !i && !rewrite && count==NextRaster::levels &&
               authoredMapActive() && NextRaster::room()){
                if(!issueUpload(device.Get(),&early) ||
                   FAILED(early->GetData(nullptr,0,D3DGETDATA_FLUSH)))early.Reset();
            }
            mip.unmap();
            releaseGroup();
            if(FAILED(hr))return D3D_OK;
            if(uploaded)initialized=true;
        }
        // Pace the largest level itself, irrespective of mip write order.
        if(uploaded){
            const bool interactive=rewrite && sdkCityActive() && sdkCityFrameReady() &&
                                   !sdk_va::streaming.tight();
            const bool wait=rewrites.drain(uploaded,interactive,early && !sdk_va::streaming.tight());
            if(early){
                if(wait)waitUpload(early.Get());
            }else if(wait || (whole && levels[0].width==2048))paceUpload(device.Get(),wait);
        }
        return D3D_OK;
    }
    HRESULT WINAPI AddDirtyRect(const RECT* r) override{
        Guard guard(lock);
        if(managed)return native->AddDirtyRect(r);
        if(!levels[0].contains(r))return D3DERR_INVALIDCALL;
        for(auto& mip:levels)mip.rows={};
        dirty=(1u<<count)-1;
        return D3D_OK;
    }
};

static Page* asPage(Base* value){
    return value && tableOf(value)==pageTable.load(std::memory_order_acquire)?
        static_cast<Page*>(value):nullptr;
}
static void dropGpu(Device* d){
#ifdef OPENSCP_SCENE84
    collectUpload();
#endif
    nextRaster.drop();
    expireRows(true);
    Guard guard(listLock);
    for(Page* p=head;p;p=p->next)if(p->device.Get()==d){
        Guard hold(p->lock);
        if(!p->managed){
            p->releaseGroup();
            p->identity.store(nullptr,std::memory_order_release);
            p->native.Reset();
            p->initialized=false;
            p->rewritten=false;
            p->bound=false;
            p->dirty=(1u<<p->count)-1;
        }
    }
}
static HRESULT WINAPI getTexture(Device* d,DWORD slotIndex,Base** out){
    HRESULT hr=reads.get(d)(d,slotIndex,out);
    if(FAILED(hr) || !out || !*out || !active())return hr;
    Base* const bound=*out;
    AcquireSRWLockShared(&listLock);
    for(Page* p=head;p;p=p->next){
        if(p->promoting.load(std::memory_order_acquire)==bound ||
           p->identity.load(std::memory_order_acquire)==bound){
            p->AddRef();
            *out=p;
            break;
        }
    }
    ReleaseSRWLockShared(&listLock);
    if(bound!=*out)bound->Release();
    return hr;
}
// A managed texture is neither a SYSTEMMEM source nor a DEFAULT destination.
static HRESULT WINAPI updateTexture(Device* d,Base* src,Base* dst){
    if(asPage(src) || asPage(dst))return D3DERR_INVALIDCALL;
    return updates.get(d)(d,src,dst);
}
static bool eligible(Device* d,UINT w,UINT h,UINT levels,D3DFORMAT format,TextureWrite set){
    if(w!=h || (w!=2048 && w!=4096) || levels>13 ||
       (format!=D3DFMT_A8R8G8B8 && format!=D3DFMT_X8R8G8B8))return false;
    auto table=*reinterpret_cast<void***>(d);
    if(table[65]!=reinterpret_cast<void*>(set) ||
       table[64]!=reinterpret_cast<void*>(getTexture) ||
       table[31]!=reinterpret_cast<void*>(updateTexture))return false;
    ComPtr<IDirect3DDevice9On12> provider;
    return SUCCEEDED(d->QueryInterface(IID_PPV_ARGS(&provider)));
}
static bool create(Device* d,UINT w,UINT h,UINT n,D3DFORMAT fmt,Texture** out){
    ComPtr<Texture> gpu;
    if(FAILED(makeTexture.get(d)(d,w,h,n,0,fmt,D3DPOOL_DEFAULT,&gpu,nullptr)))return false;
    Page* page=new(std::nothrow) Page(d,gpu.Get(),fmt,gpu->GetLevelCount());
    if(!page)return false;
    if(!page->count || page->count>13 || !page->init(w,h)){delete page;return false;}
    *out=page;
    return true;
}
}
