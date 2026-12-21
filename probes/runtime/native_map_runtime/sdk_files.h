#pragma once
// One window belongs to one exclusive, read-only EA FileStream. Do not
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
};
static Slot slots[64]; // at most 16 MiB committed in the 32-bit process
static Slot& slot(File file){
    unsigned hash=unsigned(file)>>3;
    return slots[(hash^(hash>>6)^(hash>>12))&63];
}
static Slot* find(File file){
    auto& s=slot(file);
    return s.owner.load(std::memory_order_acquire)==file && s.handle==word(file+4)?&s:nullptr;
}
static void detach(File file){
    File expected=file;
    slot(file).owner.compare_exchange_strong(expected,nullptr);
}
static bool __fastcall begin(File file,void*,unsigned access,unsigned create,unsigned share,unsigned hints){
    if(word(file+4)!=UINT_MAX)return open(file,access,create,share,hints);
    detach(file);
    if(!open(file,access,create,share,hints))return false;
    if(access!=1 || (share&2) || word(file+0x214)!=1)return true;
    const wchar_t* name=reinterpret_cast<const wchar_t*>(file+8);
    if(wcsnlen(name,260)==260)return true;
    const wchar_t* ext=wcsrchr(name,L'.');
    if(!ext || (_wcsicmp(ext,L".egb") && _wcsicmp(ext,L".mfs") &&
                _wcsicmp(ext,L".package")))return true;
    HANDLE h=reinterpret_cast<HANDLE>(word(file+4));
    LARGE_INTEGER size;
    if(GetFileType(h)!=FILE_TYPE_DISK || !GetFileSizeEx(h,&size) ||
       size.QuadPart<=0 || size.QuadPart>INT_MAX)return true;
    auto& s=slot(file);
    File empty=nullptr;
    if(!s.owner.compare_exchange_strong(empty,file))return true;
    if(!s.data)s.data=static_cast<Byte*>(VirtualAlloc(nullptr,sdk_file_window(),MEM_COMMIT|MEM_RESERVE,PAGE_READWRITE));
    if(!s.data){detach(file);return true;}
    s.handle=word(file+4);
    s.start=s.size=s.cursor=0;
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
    return origin==2?raw-(s->size-s->cursor):raw;
}
static bool __fastcall reposition(File file,void*,int offset,unsigned origin){
    auto s=find(file);
    if(!s || !s->size)return seek(file,offset,origin);
    if(origin<2){
        long long at=offset;
        if(origin==1)at+=s->start+s->cursor;
        if(at>=0 && at<=INT_MAX){
            auto index=sdk_file_offset(s->start,s->size,unsigned(at));
            if(index!=UINT_MAX){s->cursor=index;return true;}
            offset=int(at);origin=0;
        }else if(origin==1){
            // Restore physical position before forwarding out-of-range seeks.
            if(!seek(file,int(s->start+s->cursor),0))return false;
            s->size=s->cursor=0;
        }
    }
    if(!seek(file,offset,origin))return false;
    s->size=s->cursor=0;
    return true;
}
static unsigned __fastcall consume(File file,void*,Byte* dst,unsigned n){
    auto s=find(file);
    if(!s || !n)return read(file,dst,n);
    if(!dst)return UINT_MAX;
    unsigned available=s->size-s->cursor;
    unsigned done=(std::min)(n,available);
    if(done){
        memcpy(dst,s->data+s->cursor,done);s->cursor+=done;
        if(done==n)return done;
    }
    // A drained window has the same physical and logical position.
    s->size=s->cursor=0;
    unsigned cap=sdk_file_window();
    if(n-done<cap){
        unsigned start=tell(file,0);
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
