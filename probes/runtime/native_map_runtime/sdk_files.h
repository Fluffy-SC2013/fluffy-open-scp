#pragma once
// All windows belong to one exclusive, read-only EA FileStream. Do not
// virtualize a writable or write-shared file, even for a short read.
namespace rain {static void atmosphere(Byte*,unsigned);}
namespace files {
extern "C" unsigned sdk_file_window();
extern "C" unsigned sdk_file_offset(unsigned,unsigned,unsigned);
using File=Byte*;
#include "sdk_save_view.h"
static bool (__thiscall *open)(File,unsigned,unsigned,unsigned,unsigned);
static bool (__thiscall *close)(File);
static unsigned (__thiscall *read)(File,Byte*,unsigned);
static unsigned (__thiscall *tell)(File,unsigned);
static bool (__thiscall *seek)(File,int,unsigned);
struct Window {
    unsigned start=0,size=0;
    Byte* data=nullptr;
};
// Use the verified v3.0 28-byte entry layout only for cache policy.
// EA still parses every entry and owns all validation and errors.
// Never carry an index range across a close, reopen or write-shared mount.
struct IndexRange {
    unsigned length=0,begin=0,end=0;
    bool known=false;
    // A 16x16 pyramid has 256+64+16+4+1 records. The page loader
    // alternates between two distant runs, one raw raster at a time.
    // Keep offsets only, never pointers into a window that can be evicted.
    static constexpr unsigned pages=341,ecoBytes=65536+20,heightBytes=131072+20;
    unsigned eco=0,height=0;
    void findTerrain(const Byte* table){
        if(end-begin<8+2*pages*28 || word(table+4))return;
        unsigned previous=96,lastType=0,lastGroup=0,run=0;
        unsigned first=0,group=0,second=0;
        for(unsigned i=8;i<end-begin;i+=28){
            const auto row=table+i;
            const unsigned type=word(row),g=word(row+4),at=word(row+12),packed=word(row+16);
            const unsigned size=packed&0x7fffffffu;
            if(at<previous || at>begin || size>begin-at)return;
            if(at!=previous || type!=lastType || g!=lastGroup)run=0;
            previous=at+size;lastType=type;lastGroup=g;
            const unsigned expected=type==0x03e421ed?ecoBytes:type==0x03e421f0?heightBytes:0u;
            if(!expected || packed!=(0x80000000u|expected) || word(row+20)!=expected ||
               word(row+24)!=0x10000u){run=0;continue;}
            if(++run!=pages)continue;
            if(expected==ecoBytes && !first){first=previous-pages*ecoBytes;group=g;}
            if(expected==heightBytes && first && group==g)second=previous-pages*heightBytes;
        }
        if(second){eco=first;height=second;}
    }
    unsigned readAhead(unsigned at,unsigned need,unsigned cap)const{
        if(need<=ecoBytes && ecoBytes<cap && at-eco<pages*ecoBytes && (at-eco)%ecoBytes==0)
            return ecoBytes;
        if(need<=heightBytes && heightBytes<cap && at-height<pages*heightBytes && (at-height)%heightBytes==0)
            return heightBytes;
        return cap;
    }
    void observe(const Window& w){
        if(!length)return;
        if(!w.start && w.size>=96){
            const Byte* h=w.data;
            const unsigned count=word(h+0x24),offset=word(h+0x40),bytes=word(h+0x2c);
            if(word(h)!=0x46504244 || word(h+4)!=3 || word(h+8) || word(h+0x3c)!=3 ||
               !count || offset<96 || offset>length || bytes>length-offset ||
               8ull+28ull*count!=bytes){
                begin=end=eco=height=0;known=false;
                return;
            }
            if(begin!=offset || end!=offset+bytes){eco=height=0;known=false;}
            begin=offset;end=offset+bytes;
        }
        if(begin && w.start<=begin && begin-w.start<w.size && w.size-(begin-w.start)>=8){
            const auto table=w.data+(begin-w.start);
            known=word(table)==4;
            if(!known)eco=height=0;
            else if(!eco && end-w.start<=w.size)findTerrain(table);
        }
    }
    // Pin at most the two natural pages of a verified index. A
    // partial read starting somewhere in the tail must not displace
    // a page that covers the whole tail.
    unsigned priority(const Window& w)const{
        if(!known || !w.size)return 0;
        if(containsHeader(w))return 2;
        const unsigned cap=sdk_file_window();
        return end-begin>cap && end-begin<=2*cap &&
               w.start==begin+cap && w.size>=end-w.start ? 1u:0u;
    }
    bool containsHeader(const Window& w)const{
        return known && w.start<=begin && begin-w.start<w.size && w.size-(begin-w.start)>=8;
    }
};
struct Slot : Window {
    IndexRange index;
    SaveView archive;
    LONG receipt=0;
    std::atomic<File> owner{nullptr};
    unsigned handle=0,cursor=0,physicalEnd=0;
    Window history[3];
#ifdef OPENSCP_SKYLINE_MEMORY
    SRWLOCK pages=SRWLOCK_INIT;
#endif
    // Use the most recent containing range. A direct read can leave
    // valid history without an active window or a known native cursor.
    Window* containing(unsigned at){
        for(auto& w:history)if(at>=w.start && at-w.start<w.size)return &w;
        return nullptr;
    }
    void activate(Window* w,unsigned at){
        Window hit=*w;
        while(w!=history){*w=*(w-1);--w;}
        history[0]=*this;
        static_cast<Window&>(*this)=hit;
        cursor=at-start;
    }
};
// L02 has 512 stream indices. Keep metadata separate from the Win32
// payload budget. Only streams actually doing small reads need a window.
static Slot slots[512];
static SRWLOCK poolLock=SRWLOCK_INIT;
static Byte* freeWindows[64];
static unsigned allocated,freeCount;
#ifdef OPENSCP_SKYLINE_MEMORY
// Save reads precede terrainInit, so authoredMapActive alone cannot protect
// the second city's gzip import. Retain the small cache and cold-start path.
static volatile LONG switched;
struct HistoryUse {
    Slot& slot;
    explicit HistoryUse(Slot& s):slot(s){AcquireSRWLockExclusive(&slot.pages);}
    ~HistoryUse(){ReleaseSRWLockExclusive(&slot.pages);}
    HistoryUse(const HistoryUse&)=delete;
    HistoryUse& operator=(const HistoryUse&)=delete;
};
// Both pool and slot must be held. Keep any failed release reachable.
static void discardHistory(Slot& s,bool keepIndex){
    unsigned kept=0;
    for(auto& w:s.history){
        if(!w.data)continue;
        if((!keepIndex || !s.index.priority(w)) && VirtualFree(w.data,0,MEM_RELEASE))--allocated;
        else s.history[kept++]=w;
    }
    while(kept<3)s.history[kept++]={};
}
// poolLock owns the slot registry. A stream may hold pages while it needs
// poolLock for a refill, so never block on pages during collection.
static void releaseHistory(){
    AcquireSRWLockExclusive(&poolLock);
    for(auto& s:slots){
        if(!s.owner.load(std::memory_order_relaxed) || !TryAcquireSRWLockExclusive(&s.pages))continue;
        discardHistory(s,false);
        ReleaseSRWLockExclusive(&s.pages);
    }
    ReleaseSRWLockExclusive(&poolLock);
}
static void releaseActiveIdle(){
    AcquireSRWLockExclusive(&poolLock);
    for(auto& s:slots){
        if(!s.owner.load(std::memory_order_relaxed) || !s.index.length || !TryAcquireSRWLockExclusive(&s.pages))continue;
        if(s.data && (!s.size || (s.cursor==s.size && s.physicalEnd==s.start+s.size))){
            if(VirtualFree(s.data,0,MEM_RELEASE)){
                s.data=nullptr;s.start=s.size=s.cursor=0;
                --allocated;
            }
        }
        ReleaseSRWLockExclusive(&s.pages);
    }
    ReleaseSRWLockExclusive(&poolLock);
}
static void releaseIdle(bool retired){
    if(retired)InterlockedExchange(&switched,1);
    SaveView::trim(); // skips borrowed compressed bytes
    AcquireSRWLockExclusive(&poolLock);
    while(freeCount){
        if(!VirtualFree(freeWindows[freeCount-1],0,MEM_RELEASE))break;
        freeWindows[--freeCount]=nullptr;
        --allocated;
    }
    ReleaseSRWLockExclusive(&poolLock);
}
#endif
static Slot& slot(File file,unsigned probe=0){
    unsigned hash=unsigned(file)>>3;
    return slots[((hash^(hash>>9)^(hash>>18))+probe)&511];
}
static Slot* find(File file){
    static thread_local Slot* last=nullptr;
    if(last && last->owner.load(std::memory_order_acquire)==file)
        return last->handle==word(file+4)?last:nullptr;
    for(unsigned i=0;i<8;++i){
        auto& s=slot(file,i);
        if(s.owner.load(std::memory_order_acquire)==file){
            last=&s;
            return s.handle==word(file+4)?&s:nullptr;
        }
    }
    return nullptr;
}
// Native FileStream calls on the same object are serialized by its owner.
// Publish only initialized metadata. Never evict an unread virtual cursor.
static Slot* bind(File file,unsigned packageLength=0){
    AcquireSRWLockExclusive(&poolLock);
    Slot* result=nullptr;
    for(unsigned i=0;i<8;++i){
        auto& s=slot(file,i);
        if(s.owner.load(std::memory_order_relaxed))continue;
        s.handle=word(file+4);
        s.index={packageLength};s.receipt=0;
        s.start=s.size=s.cursor=s.physicalEnd=0;
        s.owner.store(file,std::memory_order_release);
        result=&s;
        break;
    }
    ReleaseSRWLockExclusive(&poolLock);
    return result;
}
static bool acquireWindow(Slot& s,unsigned cap){
    if(s.data)return true;
    AcquireSRWLockExclusive(&poolLock);
    if(freeCount)s.data=freeWindows[--freeCount];
    else if(allocated<64 && cap<=262144){
        s.data=static_cast<Byte*>(VirtualAlloc(nullptr,cap,MEM_COMMIT|MEM_RESERVE|MEM_TOP_DOWN,PAGE_READWRITE));
        if(s.data)++allocated;
    }
    ReleaseSRWLockExclusive(&poolLock);
    return s.data!=nullptr;
}
static void trimFreeWindows(){
    AcquireSRWLockExclusive(&poolLock);
    while(freeCount){
        Byte* buf=freeWindows[--freeCount];
        freeWindows[freeCount]=nullptr;
        if(buf)VirtualFree(buf,0,MEM_RELEASE);
        if(allocated)--allocated;
    }
    ReleaseSRWLockExclusive(&poolLock);
}
static void detach(File file){
    AcquireSRWLockExclusive(&poolLock);
    for(unsigned i=0;i<8;++i){
        auto& s=slot(file,i);
        if(s.owner.load(std::memory_order_relaxed)!=file)continue;
        s.archive.release();
        auto putFree=[](Byte* buf){
            if(!buf)return;
            if(freeCount<_countof(freeWindows))freeWindows[freeCount++]=buf;
            else if(VirtualFree(buf,0,MEM_RELEASE) && allocated)--allocated;
        };
        putFree(s.data);
        for(auto& w:s.history){
            putFree(w.data);
            w={};
        }
        s.data=nullptr;
        s.owner.store(nullptr,std::memory_order_release);
        break;
    }
    ReleaseSRWLockExclusive(&poolLock);
}
static bool __fastcall begin(File file,void*,unsigned access,unsigned create,unsigned share,unsigned hints){
    if(word(file+4)!=UINT_MAX)return open(file,access,create,share,hints);
    detach(file);
    if(!open(file,access,create,share,hints))return false;
    if(access!=1)return true;
    const wchar_t* name=reinterpret_cast<const wchar_t*>(file+8);
    if(wcsnlen(name,260)==260)return true;
    const wchar_t* ext=wcsrchr(name,L'.');
    if(!ext || (_wcsicmp(ext,L".egb") && _wcsicmp(ext,L".mfs") &&
                _wcsicmp(ext,L".package")))return true;
    // A native-only save read must not inherit the previous city's key.
    const bool save=!_wcsicmp(ext,L".egb");
    HANDLE h=reinterpret_cast<HANDLE>(word(file+4));
    LARGE_INTEGER size;
    if((share&2) || word(file+0x214)!=1 || GetFileType(h)!=FILE_TYPE_DISK ||
       !GetFileSizeEx(h,&size) || size.QuadPart<=0 || size.QuadPart>INT_MAX){
        if(save)sdk_mesh_source(nullptr,0,nullptr);
        return true;
    }
    if(save){
        if(!inSdkCity())InterlockedCompareExchange(&load42::saveEntry,load42::Reading,load42::Idle);
        BY_HANDLE_FILE_INFORMATION meta{};
        if(GetFileInformationByHandle(h,&meta)){
            const unsigned identity[]={meta.dwVolumeSerialNumber,meta.nFileIndexHigh,
                meta.nFileIndexLow,meta.ftLastWriteTime.dwHighDateTime,
                meta.ftLastWriteTime.dwLowDateTime,meta.nFileSizeLow};
            sdk_mesh_source(name,unsigned(wcslen(name)),identity);
        }else sdk_mesh_source(nullptr,0,nullptr);
    }
    auto slotForFile=bind(file,!_wcsicmp(ext,L".package")?size.LowPart:0);
    if(save && !slotForFile)load42::add(load42::FileSlots);
    if(save && slotForFile){
        load42::file();
        load42::Scope snapshot(load42::File);
        snapshot.units=size.LowPart;
        slotForFile->receipt=snapshot.id;
        auto& view=slotForFile->archive;
        // Most neighbour files are smaller than the snapshot floor. Even
        // eligible files only need a VA walk for a large decoded member.
        MEMORYSTATUSEX memory={};
        memory.dwLength=sizeof(memory);
        const bool haveMemory=GlobalMemoryStatusEx(&memory)!=FALSE;
        bool large=snapshot.id!=0;
#ifdef OPENSCP_SKYLINE_MEMORY
        // On a switch, do not inflate a >32 MiB member a second time
        // for snapshot validation. Rejection keeps the original EA stream.
        large=large && !ReadAcquire(&switched) && !authoredMapActive();
#endif
        if(haveMemory)
            snapshot.hit=view.attach(h,size.LowPart,unsigned(memory.ullAvailVirtual>>20),
                                     unsigned(memory.ullAvailPhys>>20),large);
        if(snapshot.id){
            load42::Lock hold;
            if(load42::generation==snapshot.id){
                auto x=load42::extra;
                if(!snapshot.hit)++x[haveMemory?view.result:load42::SnapshotMemory];
                if(haveMemory){
                    x[load42::MaxDecodedSeen]=(std::max)(x[load42::MaxDecodedSeen],load42::Tick(view.decodedSize));
                    if(view.decodedSize>SaveView::maxDecoded){
                        ++x[load42::LargeAttempts];
                        if(snapshot.hit)++x[load42::SnapshotLarge];
                    }
                    if(snapshot.hit && view.reused)++x[load42::SnapshotReused];
                }
            }
        }
    }
    return true;
}
static bool __fastcall end(File file,void*){
    detach(file);
    return close(file);
}
static unsigned __fastcall position(File file,void*,unsigned origin){
    auto s=find(file);
    if(s && s->archive.data){
        if(origin==0)return s->archive.at;
        if(origin==2)return s->archive.at-s->archive.length;
    }
    if(!s || !s->size)return tell(file,origin);
    if(origin==0)return s->start+s->cursor;
    unsigned raw=tell(file,origin);
    return origin==2?raw+s->start+s->cursor-s->physicalEnd:raw;
}
// Retain displaced index, metadata and payload ranges. Grow only on
// nonsequential misses and never exceed the shared 64-window limit.
#ifdef OPENSCP_SKYLINE_MEMORY
// Invoked only by the stream's owner on a miss, after cursor sync.
// Returning pages to the free list would still reserve their x86 VA.
// Preserve verified DBPF index pages and never touch the active buffer.
static void trimPayloadHistory(Slot& s){
    if(!s.history[0].data)return;
    AcquireSRWLockExclusive(&poolLock);
    discardHistory(s,true);
    ReleaseSRWLockExclusive(&poolLock);
}
#endif
static void park(Slot& s){
#ifdef OPENSCP_SKYLINE_MEMORY
    if(s.index.length && ((authoredMapActive() && ReadAcquire(&load42::generation)) ||
                          sdk_va::streaming.tight())){
        trimPayloadHistory(s);
        if(!s.index.priority(s))return;
    }
#endif
    unsigned last=0;
    while(last<3 && s.history[last].size)++last;
    if(last==3)--last;
    if(!s.history[last].data){
        Slot spare;
        if(acquireWindow(spare,sdk_file_window()))s.history[last].data=spare.data;
        else if(last)--last;
        else return;
    }
    // Evict the least recent window of the lowest priority. At full
    // pressure compare the outgoing page too, including the case where
    // only one history page is available.
    if(s.index.known && s.history[last].size){
        unsigned victim=last;
        for(unsigned i=last;i;--i)
            if(s.index.priority(s.history[i-1])<s.index.priority(s.history[victim]))
                victim=i-1;
        if(s.index.priority(s.history[victim])>s.index.priority(s))return;
        last=victim;
    }
    Byte* buffer=s.history[last].data;
    for(;last;--last)s.history[last]=s.history[last-1];
    s.history[0]=s;
    s.data=buffer;
}
static bool __fastcall reposition(File file,void*,int offset,unsigned origin){
    auto s=find(file);
    if(s && s->archive.data){
        if(s->archive.move(offset,origin))return true;
        if(!seek(file,int(s->archive.at),0))return false;
        s->archive.release();
        return seek(file,offset,origin);
    }
    // A direct payload read or EOF can leave only the index window.
    // Its absolute positions are still valid on this exclusive handle.
    // Relative seeks with no active window must use the native cursor.
    if(!s || (!s->size && origin!=0))return seek(file,offset,origin);
#ifdef OPENSCP_SKYLINE_MEMORY
    HistoryUse usingHistory(*s);
#endif
    if(origin<2){
        long long at=offset;
        if(origin==1)at+=s->start+s->cursor;
        if(at>=0 && at<=INT_MAX){
            auto index=sdk_file_offset(s->start,s->size,unsigned(at));
            if(s->size && index!=UINT_MAX){s->cursor=index;return true;}
            if(auto w=s->containing(unsigned(at))){
                if(!s->size){
                    const unsigned endAt=w->start+w->size;
                    if(!seek(file,int(endAt),0))return false;
                    s->physicalEnd=endAt;
                }
                s->activate(w,unsigned(at));
                return true;
            }
            offset=int(at);origin=0;
        }else if(origin==1){
            // Restore physical position before forwarding out-of-range seeks.
            if(!seek(file,int(s->start+s->cursor),0))return false;
            s->size=s->cursor=0;
        }
    }
    if(!seek(file,offset,origin))return false;
    if(s->size)park(*s);
    s->size=s->cursor=0;
    return true;
}
// Physical FileStream refills only. Track package payloads during the
// readiness phase, never scalar reads from SDK windows.
static unsigned refill(Slot& s,File file,Byte* dst,unsigned n){
    if(s.index.length){
        const LONG epoch=ReadAcquire(&load42::sixGeneration);
        if(!epoch)return read(file,dst,n);
        auto start=load42::now();
        unsigned got=read(file,dst,n);
        auto endTick=load42::now();
        load42::Lock hold;
        if(epoch==load42::sixGeneration){
            if(got<=n)load42::batchDone(true,start,endTick,got);
            else ++load42::lotData[37];
        }
        return got;
    }
    LONG id=s.receipt;
    if(!id || id!=ReadAcquire(&load42::generation))return read(file,dst,n);
    auto start=load42::now();
    unsigned got=read(file,dst,n);
    auto duration=load42::now()-start;
    load42::Lock hold;
    if(id==load42::generation){
        ++load42::extra[load42::NativeCalls];
        load42::extra[load42::NativeTicks]+=duration;
        if(got<=n)load42::extra[load42::NativeBytes]+=got;
        else ++load42::extra[load42::NativeErrors];
    }
    return got;
}
static unsigned consumeRaw(File file,Byte* dst,unsigned n){
    auto s=find(file);
    if(!s || !n)return read(file,dst,n);
    if(!dst)return UINT_MAX;
    if(s->archive.data){
        auto& archive=s->archive;
        unsigned bytes=(std::min)(n,archive.length-archive.at);
        if(!bytes || archive.copy(dst,bytes))return bytes;
        if(!seek(file,int(archive.at),0))return UINT_MAX;
        archive.release();
        return read(file,dst,n);
    }
    unsigned available=s->size-s->cursor;
    if(n==4 && available>=4){
        memcpy(dst,s->data+s->cursor,4);
        s->cursor+=4;
        return 4;
    }
    unsigned done=(std::min)(n,available);
    if(done){
        memcpy(dst,s->data+s->cursor,done);s->cursor+=done;
        if(done==n)return done;
    }
    // The logical window end may differ from the physical position.
    // A successful external seek drops size, forcing a fresh native tell.
#ifdef OPENSCP_SKYLINE_MEMORY
    HistoryUse usingHistory(*s);
#endif
    unsigned next=s->size?s->start+s->size:UINT_MAX;
    // Each hit strictly advances next. Never overwrite a cached prefix
    // on a failed cursor synchronization.
    while(auto w=s->containing(next)){
        // Keep the native EOF position for a short final window.
        // Full cached ranges can defer seeking until an actual refill.
        unsigned endAt=w->start+w->size;
        if(w->size<sdk_file_window() && s->physicalEnd!=endAt){
            if(!seek(file,int(endAt),0))return done?done:UINT_MAX;
            s->physicalEnd=endAt;
        }
        s->activate(w,next);
        const unsigned cached=(std::min)(n-done,s->size-s->cursor);
        memcpy(dst+done,s->data+s->cursor,cached);
        s->cursor+=cached;
        done+=cached;
        if(done==n)return n;
        next=s->start+s->size;
    }
    if(s->size && s->physicalEnd!=next && !seek(file,int(next),0))
        return done?done:UINT_MAX;
    // A sequential refill normally recycles the active buffer. Keep
    // the first page when the next entry crosses the page boundary.
    if(s->index.containsHeader(*s) && next<s->index.end)park(*s);
    s->size=s->cursor=0;
    unsigned cap=sdk_file_window();
    if(n-done<cap && acquireWindow(*s,cap)){
        unsigned start=next==UINT_MAX?tell(file,0):next;
        if(start<=INT_MAX-cap){
            // Limit speculation only on exact terrain record boundaries.
            // The allocation stays full-size and a spanning read is never cut.
            if(s->index.eco && !done)cap=s->index.readAhead(start,n,cap);
            unsigned got=refill(*s,file,s->data,cap);
            if(got>cap)return UINT_MAX;
            s->start=start;s->size=got;s->physicalEnd=start+got;
            s->index.observe(*s);
            s->cursor=(std::min)(got,n-done);
            memcpy(dst+done,s->data,s->cursor);
            return done+s->cursor;
        }
    }
    unsigned got=refill(*s,file,dst+done,n-done);
    return got==UINT_MAX?got:done+got;
}
// Raw DBPF entries bypass RefPack. Only edit a complete caller-owned
// collection, never a cached page, partial read, or file on disk.
static unsigned __fastcall consume(File file,void*,Byte* dst,unsigned n){
    const unsigned got=consumeRaw(file,dst,n);
    if(got==n && (n==1173215 || n==1181826))rain::atmosphere(dst,n);
    return got;
}
static bool readU32Fast(File file,unsigned& out,bool& ok){
    auto s=find(file);
    if(!s)return false;
    if(s->archive.data){
        if(s->archive.length-s->archive.at>=4u){
            memcpy(&out,s->archive.data+s->archive.at,4);
            s->archive.at+=4u;
            ok=true;
            return true;
        }
        unsigned got=consume(file,nullptr,reinterpret_cast<Byte*>(&out),4u);
        ok=(got==4u);
        return true;
    }
    if(s->size-s->cursor>=4u){
        memcpy(&out,s->data+s->cursor,4);
        s->cursor+=4u;
        ok=true;
        return true;
    }
    unsigned got=consume(file,nullptr,reinterpret_cast<Byte*>(&out),4u);
    ok=(got==4u);
    return true;
}
// Matches EA::IO::ReadLine (0x8f1640) semantics directly over buffered FileStream windows.
static bool readLineFast(File file,char* dst,unsigned cap,unsigned& result){
    if(dst && !cap)return false;
    auto s=find(file);
    if(!s)return false;
    unsigned totalRead=0,lineLen=0;
    const unsigned writeCap=dst?cap-1u:0u;
    auto nextByte=[&](Byte& ch)->int{
        if(s->archive.data){
            if(s->archive.at>=s->archive.length)return 0;
            ch=s->archive.data[s->archive.at++];
            return 1;
        }
        if(s->cursor<s->size){
            ch=s->data[s->cursor++];
            return 1;
        }
        unsigned got=consume(file,nullptr,&ch,1u);
        if(got==UINT_MAX)return -1;
        return int(got);
    };
    auto unreadOne=[&](){
        if(s->archive.data){
            if(s->archive.at)--s->archive.at;
            return;
        }
        if(s->cursor)--s->cursor;
        else reposition(file,nullptr,-1,1u);
    };
    for(;;){
        const Byte* buf=nullptr;
        unsigned avail=0;
        if(s->archive.data){
            buf=s->archive.data+s->archive.at;
            avail=s->archive.length-s->archive.at;
        }else if(s->cursor<s->size){
            buf=s->data+s->cursor;
            avail=s->size-s->cursor;
        }
        if(avail){
            unsigned scan=0;
            while(scan<avail && buf[scan]!='\n' && buf[scan]!='\r')++scan;
            if(scan){
                if(dst && lineLen<writeCap){
                    const unsigned take=(std::min)(scan,writeCap-lineLen);
                    memcpy(dst+lineLen,buf,take);
                }
                lineLen+=scan;
                totalRead+=scan;
                if(s->archive.data)s->archive.at+=scan;
                else s->cursor+=scan;
            }
            if(scan<avail){
                const Byte eol=buf[scan];
                ++totalRead;
                if(s->archive.data)++s->archive.at;
                else ++s->cursor;
                if(eol=='\r'){
                    Byte peek=0;
                    int r=nextByte(peek);
                    if(r==1 && peek!='\n')unreadOne();
                }
                if(dst)dst[(std::min)(lineLen,writeCap)]='\0';
                result=lineLen;
                return true;
            }
            continue;
        }
        Byte ch=0;
        int r=nextByte(ch);
        if(r<=0){
            result=totalRead?lineLen:0xfffffffeu;
            if(dst)dst[(std::min)(lineLen,writeCap)]='\0';
            return true;
        }
        ++totalRead;
        if(ch=='\n' || ch=='\r'){
            if(ch=='\r'){
                Byte peek=0;
                int pr=nextByte(peek);
                if(pr==1 && peek!='\n')unreadOne();
            }
            if(dst)dst[(std::min)(lineLen,writeCap)]='\0';
            result=lineLen;
            return true;
        }
        if(dst && lineLen<writeCap)dst[lineLen]=char(ch);
        ++lineLen;
    }
}
}
