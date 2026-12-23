#pragma once
// Both windows belong to one exclusive, read-only EA FileStream. Do not
// virtualize a writable or write-shared file, even for a short read.
namespace files {
extern "C" unsigned sdk_file_window();
extern "C" unsigned sdk_file_offset(unsigned,unsigned,unsigned);
using File=Byte*;
static bool (__thiscall *open)(File,unsigned,unsigned,unsigned,unsigned);
static bool (__thiscall *close)(File);
static unsigned (__thiscall *read)(File,Byte*,unsigned);
static unsigned (__thiscall *tell)(File,unsigned);
static bool (__thiscall *seek)(File,int,unsigned);
struct Slot {
    std::atomic<File> owner{nullptr};
    unsigned handle=0,start=0,size=0,cursor=0;
    Byte* data=nullptr;
    Byte* previous=nullptr;
    unsigned priorStart=0,priorSize=0;
    // With two cached windows, the kernel cursor can remain at the
    // other window's end until the next uncached read.
    bool deferred=false;
};
// L02 has 512 stream indices. Keep metadata separate from the Win32
// payload budget. Only streams actually doing small reads need a window.
static Slot slots[512];
static SRWLOCK poolLock=SRWLOCK_INIT;
static Byte* freeWindows[64];
static unsigned allocated,freeCount;
static Slot& slot(File file,unsigned probe=0){
    unsigned hash=unsigned(file)>>3;
    return slots[((hash^(hash>>9)^(hash>>18))+probe)&511];
}
static Slot* find(File file){
    for(unsigned i=0;i<8;++i){
        auto& s=slot(file,i);
        if(s.owner.load(std::memory_order_acquire)==file)
            return s.handle==word(file+4)?&s:nullptr;
    }
    return nullptr;
}
// Native FileStream calls on the same object are serialized by its owner.
// Publish only initialized metadata. Never evict an unread virtual cursor.
static Slot* bind(File file){
    AcquireSRWLockExclusive(&poolLock);
    Slot* result=nullptr;
    for(unsigned i=0;i<8;++i){
        auto& s=slot(file,i);
        if(s.owner.load(std::memory_order_relaxed))continue;
        s.handle=word(file+4);
        s.start=s.size=s.cursor=0;s.deferred=false;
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
        s.data=static_cast<Byte*>(VirtualAlloc(nullptr,cap,MEM_COMMIT|MEM_RESERVE,PAGE_READWRITE));
        if(s.data)++allocated;
    }
    ReleaseSRWLockExclusive(&poolLock);
    return s.data!=nullptr;
}
static void detach(File file){
    AcquireSRWLockExclusive(&poolLock);
    for(unsigned i=0;i<8;++i){
        auto& s=slot(file,i);
        if(s.owner.load(std::memory_order_relaxed)!=file)continue;
        if(s.data)freeWindows[freeCount++]=s.data;
        if(s.previous)freeWindows[freeCount++]=s.previous;
        s.previous=nullptr;s.priorSize=0;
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
        BY_HANDLE_FILE_INFORMATION meta{};
        if(GetFileInformationByHandle(h,&meta)){
            const unsigned identity[]={meta.dwVolumeSerialNumber,meta.nFileIndexHigh,
                meta.nFileIndexLow,meta.ftLastWriteTime.dwHighDateTime,
                meta.ftLastWriteTime.dwLowDateTime,meta.nFileSizeLow};
            sdk_mesh_source(name,unsigned(wcslen(name)),identity);
        }else sdk_mesh_source(nullptr,0,nullptr);
    }
    bind(file);
    return true;
}
static bool __fastcall end(File file,void*){
    detach(file);
    return close(file);
}
static unsigned __fastcall position(File file,void*,unsigned origin){
    auto s=find(file);
    if(!s || !s->size)return tell(file,origin);
    if(origin==0)return s->start+s->cursor;
    unsigned raw=tell(file,origin);
    const unsigned physicalEnd=s->deferred?s->priorStart+s->priorSize:s->start+s->size;
    return origin==2?raw+s->start+s->cursor-physicalEnd:raw;
}
static bool __fastcall reposition(File file,void*,int offset,unsigned origin){
    auto s=find(file);
    // A direct payload read or EOF can leave only the index window.
    // Its absolute positions are still valid on this exclusive handle.
    // Relative seeks with no active window must use the native cursor.
    if(!s || (!s->size && (origin!=0 || !s->priorSize)))return seek(file,offset,origin);
    if(origin<2){
        long long at=offset;
        if(origin==1)at+=s->start+s->cursor;
        if(at>=0 && at<=INT_MAX){
            auto index=sdk_file_offset(s->start,s->size,unsigned(at));
            if(s->size && index!=UINT_MAX){s->cursor=index;return true;}
            if(s->previous && unsigned(at)>=s->priorStart &&
               unsigned(at)-s->priorStart<s->priorSize){
                // An index/payload ping-pong needs no kernel seeks. A direct
                // read has no tracked end, so synchronize it immediately.
                if(!s->size && !seek(file,int(s->priorStart+s->priorSize),0))return false;
                s->deferred=s->size && !s->deferred;
                std::swap(s->data,s->previous);
                std::swap(s->start,s->priorStart);
                std::swap(s->size,s->priorSize);
                s->cursor=unsigned(at)-s->start;
                return true;
            }
            offset=int(at);origin=0;
        }else if(origin==1){
            // Restore physical position before forwarding out-of-range seeks.
            if(!seek(file,int(s->start+s->cursor),0))return false;
            s->size=s->cursor=0;s->deferred=false;
        }
    }
    if(!seek(file,offset,origin))return false;
    s->deferred=false;
    // Preserve a displaced index window for metadata/payload alternation.
    // Borrow from the same bounded pool, never allocate on sequential reads.
    if(s->size){
        if(!s->previous){
            Slot spare;
            if(acquireWindow(spare,sdk_file_window()))s->previous=spare.data;
        }
        if(s->previous){
            s->priorStart=s->start;s->priorSize=s->size;
            std::swap(s->data,s->previous);
        }
    }
    s->size=s->cursor=0;
    return true;
}
static unsigned __fastcall consume(File file,void*,Byte* dst,unsigned n){
    auto s=find(file);
    if(!s || !n)return read(file,dst,n);
    if(!dst)return UINT_MAX;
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
    unsigned next=s->size?s->start+s->size:UINT_MAX;
    // Consume the contiguous prefix of the second read-only window.
    // Keep the physical cursor at the active window end, even at EOF.
    if(s->previous && next>=s->priorStart && next-s->priorStart<s->priorSize &&
       (s->deferred || seek(file,int(s->priorStart+s->priorSize),0))){
        s->deferred=false;
        std::swap(s->data,s->previous);
        std::swap(s->start,s->priorStart);
        std::swap(s->size,s->priorSize);
        s->cursor=next-s->start;
        const unsigned cached=(std::min)(n-done,s->size-s->cursor);
        memcpy(dst+done,s->data+s->cursor,cached);
        s->cursor+=cached;
        done+=cached;
        if(done==n)return n;
        next=s->start+s->size;
    }
    if(s->deferred){
        if(!seek(file,int(next),0))return done?done:UINT_MAX;
        s->deferred=false;
    }
    s->size=s->cursor=0;
    unsigned cap=sdk_file_window();
    if(n-done<cap && acquireWindow(*s,cap)){
        unsigned start=next==UINT_MAX?tell(file,0):next;
        if(start<=INT_MAX-cap){
            unsigned got=read(file,s->data,cap);
            if(got>cap)return UINT_MAX;
            s->start=start;s->size=got;
            s->cursor=(std::min)(got,n-done);
            memcpy(dst+done,s->data,s->cursor);
            return done+s->cursor;
        }
    }
    unsigned got=read(file,dst+done,n-done);
    return got==UINT_MAX?got:done+got;
}
}
