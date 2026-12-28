#pragma once
// Keep only compressed EA input, never decoded game objects, handles or
// graphics resources. Two slots including borrowers, 16 MiB total. Compare
// all bytes on reopen even when a replacement preserves the file timestamp.
extern "C" bool sdk_snapshot_supported(const Byte*,unsigned);
extern "C" bool sdk_snapshot_large(const Byte*,unsigned);
struct SaveView {
    load42::Metric result=load42::SnapshotIo;
    unsigned decodedSize=0;
    bool reused=false;
    bool reject(load42::Metric why){result=why;return false;}
    static constexpr unsigned maxBytes=8u<<20;
    // Same decoded limit as sdk-map-bridge/src/snapshot.rs. Only a
    // rejection hint: small or wrapped ISIZE never bypasses Save::validate_gzip.
    static constexpr unsigned maxDecoded=32u<<20;
    struct Snapshot {Byte* bytes;unsigned size,users;bool stale;};
    static inline Snapshot slots[2]={};
    static inline SRWLOCK guard=SRWLOCK_INIT;
    static inline unsigned victim=0;
    static inline volatile LONG readers=0;
    Snapshot* owner=nullptr;
    const Byte* data=nullptr;
    unsigned length=0,at=0;
    static bool supported(unsigned size,unsigned available,unsigned ram=1024){
        return size>=262144 && size<=maxBytes && available>=256 && ram>=512;
    }
    static void discard(Snapshot& entry){
        if(entry.bytes)VirtualFree(entry.bytes,0,MEM_RELEASE);
        entry={};
    }
    static void trim(){
        AcquireSRWLockExclusive(&guard);
        for(auto& item:slots){
            if(!item.users)discard(item);
            else item.stale=true;
        }
        ReleaseSRWLockExclusive(&guard);
    }
    static bool validHeader(const Byte* p){return word(p)==0x00088b1f;}
    static bool transfer(const Byte* src,Byte* dst,unsigned size,bool compare){
        __try{
            for(unsigned offset=0;offset<size;){
                unsigned n=(std::min)(size-offset,262144u);
                if(compare){
                    if(memcmp(src+offset,dst+offset,n))return false;
                }else memcpy(dst+offset,src+offset,n);
                offset+=n;
            }
            return true;
        }__except(GetExceptionCode()==EXCEPTION_IN_PAGE_ERROR ?
                   EXCEPTION_EXECUTE_HANDLER:EXCEPTION_CONTINUE_SEARCH){return false;}
    }
    void release(){
        if(!owner)return;
        AcquireSRWLockExclusive(&guard);
        auto* slot=owner;
        owner=nullptr;data=nullptr;length=at=0;
        if(!--slot->users && slot->stale)discard(*slot);
        InterlockedDecrement(&readers);
        ReleaseSRWLockExclusive(&guard);
    }
    bool acquire(const Byte* source,unsigned size,bool large=false){
        // An EA snapshot contains one gzip member. Decline oversized
        // sources before evicting a borrowed city's neighbour or inflating
        // the source just to fall back to the native stream.
        unsigned decoded=0;
        if(!source || size<18 || size>maxBytes ||
           !transfer(source+size-4,reinterpret_cast<Byte*>(&decoded),4,false))return reject(load42::SnapshotIo);
        decodedSize=decoded;
        if(decoded>maxDecoded){
            if(decoded>(64u<<20))return reject(load42::SnapshotSize);
            if(!large)return reject(load42::SnapshotMemory);
        }
        result=load42::SnapshotBusy;
        // No file reads, allocations or validation while holding guard.
        if(InterlockedIncrement(&readers)>2){
            InterlockedDecrement(&readers);return false;
        }
        for(auto& item:slots){
            AcquireSRWLockExclusive(&guard);
            bool candidate=item.size==size;
            if(candidate)++item.users;
            ReleaseSRWLockExclusive(&guard);
            if(!candidate)continue;
            if(transfer(source,item.bytes,size,true)){
                owner=&item;data=item.bytes;length=size;reused=true;return true;
            }
            AcquireSRWLockExclusive(&guard);
            --item.users;
            ReleaseSRWLockExclusive(&guard);
        }
        AcquireSRWLockExclusive(&guard);
        // A failed validation can leave a hole opposite the nominal
        // victim. Fill it first so a good city survives the next open.
        unsigned index=slots[victim].users?1-victim:victim;
        if(!slots[1-index].users && !slots[1-index].bytes && slots[index].bytes)
            index=1-index;
        auto& item=slots[index];
        if(item.users){
            ReleaseSRWLockExclusive(&guard);
            InterlockedDecrement(&readers);return false;
        }
        discard(item);
        item.users=1;victim=1-index;
        ReleaseSRWLockExclusive(&guard);
        auto bytes=static_cast<Byte*>(VirtualAlloc(nullptr,size,MEM_COMMIT|MEM_RESERVE|MEM_TOP_DOWN,PAGE_READWRITE));
        bool ok=false;
        if(!bytes)result=load42::SnapshotMemory;
        else if(!transfer(source,bytes,size,false))result=load42::SnapshotIo;
        else if(!validHeader(bytes))result=load42::SnapshotFormat;
        else{
            result=load42::SnapshotInvalid;
            ok=decoded>maxDecoded?sdk_snapshot_large(bytes,size):sdk_snapshot_supported(bytes,size);
        }
        AcquireSRWLockExclusive(&guard);
        if(ok){
            item.bytes=bytes;item.size=size;
            owner=&item;data=bytes;length=size;
        }else{
            if(bytes)VirtualFree(bytes,0,MEM_RELEASE);
            item.users=0;InterlockedDecrement(&readers);
        }
        ReleaseSRWLockExclusive(&guard);
        return ok;
    }
    bool attach(HANDLE source,unsigned size,unsigned available,unsigned ram=1024,
                bool allowLarge=false){
        result=load42::SnapshotIo;decodedSize=0;reused=false;
        if(data)return reject(load42::SnapshotBusy);
        if(!supported(size,available,ram)){
            if(available<256 || ram<512)trim();
            return reject(size<262144?load42::SnapshotSmall:size>maxBytes?load42::SnapshotSize:load42::SnapshotMemory);
        }
        LARGE_INTEGER zero={},pos={};
        if(!SetFilePointerEx(source,zero,&pos,FILE_CURRENT) || pos.QuadPart)return false;
        HANDLE mapping=CreateFileMappingW(source,nullptr,PAGE_READONLY,0,0,nullptr);
        if(!mapping)return false;
        auto view=static_cast<const Byte*>(MapViewOfFile(mapping,FILE_MAP_READ,0,0,size));
        CloseHandle(mapping);
        if(!view)return false;
        // Extra headroom AND contiguous VA are required for the native loader.
        // SDK validation retains only the compressed member.
        SIZE_T largestFree=0;
        if(allowLarge){
            unsigned decoded=0;
            if(transfer(view+size-4,reinterpret_cast<Byte*>(&decoded),4,false) &&
               decoded>maxDecoded && decoded<=(64u<<20)){
                sdk_va::Headroom headroom{};
                if(sdk_va::queryHeadroom(&headroom)){
                    available=(std::min)(available,headroom.availVirtualMiB);
                    ram=(std::min)(ram,headroom.availPhysMiB);
                    largestFree=headroom.largestFree;
                }
            }
        }
        const bool canLarge=allowLarge && sdk_va::canDecodeLargeSnapshot(available,ram,largestFree);
        bool ok=acquire(view,size,canLarge);
        UnmapViewOfFile(view);
        return ok;
    }
    bool move(int offset,unsigned origin){
        if(origin>2)return false;
        const long long next=static_cast<long long>(origin==2?length:origin==1?at:0)+offset;
        if(next<0 || next>length)return false;
        at=unsigned(next);
        return true;
    }
    bool copy(Byte* dst,unsigned n){
        memcpy(dst,data+at,n);at+=n;return true;
    }
};
