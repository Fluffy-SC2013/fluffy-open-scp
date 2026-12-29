#pragma once
// Lightweight x86 virtual-address headroom queries and admission guards for
// D3D9On12, in-process Vulkan resolve, large EGB decode, and texture TTL.
#include <windows.h>
#include <algorithm>
#include <cstdlib>
#include <memory>
#include <vector>

namespace sdk_va {
#ifdef OPENSCP_SKYLINE_MEMORY
// Large render scratch must return the reservation, even if the process
// heap would keep its high-water mark. Only SDK-owned arrays use this.
template<class T> struct ScratchAllocator {
    using value_type=T;
    ScratchAllocator() noexcept=default;
    template<class U> ScratchAllocator(const ScratchAllocator<U>&) noexcept {}
    T* allocate(size_t count){
        if(count>SIZE_MAX/sizeof(T))throw std::bad_alloc();
        size_t bytes=count*sizeof(T);
        if(bytes<65536)return std::allocator<T>{}.allocate(count);
        void* p=VirtualAlloc(nullptr,bytes,MEM_RESERVE|MEM_COMMIT|MEM_TOP_DOWN,PAGE_READWRITE);
        if(!p)throw std::bad_alloc();
        return static_cast<T*>(p);
    }
    void deallocate(T* p,size_t count) noexcept {
        if(count*sizeof(T)<65536)std::allocator<T>{}.deallocate(p,count);
        else VirtualFree(p,0,MEM_RELEASE);
    }
    template<class U> bool operator==(const ScratchAllocator<U>&)const noexcept{return true;}
    template<class U> bool operator!=(const ScratchAllocator<U>&)const noexcept{return false;}
};
template<class T> using ScratchArray=std::vector<T,ScratchAllocator<T>>;
#else
template<class T> using ScratchArray=std::vector<T>;
#endif
struct Headroom {
    SIZE_T totalFree = 0;
    SIZE_T largestFree = 0;
    unsigned availVirtualMiB = 0;
    unsigned availPhysMiB = 0;
};

inline bool envFlag(const char* name) noexcept {
    char buf[16] = {};
    DWORD n = GetEnvironmentVariableA(name, buf, sizeof(buf));
    if (!n || n >= sizeof(buf)) return false;
    return buf[0] == '1' || buf[0] == 'y' || buf[0] == 'Y' || buf[0] == 't' || buf[0] == 'T';
}

inline unsigned envRange(const char* name, unsigned fallback, unsigned lo, unsigned hi) noexcept {
    char buf[32] = {};
    DWORD n = GetEnvironmentVariableA(name, buf, sizeof(buf));
    if (!n || n >= sizeof(buf)) return fallback;
    char* end = nullptr;
    unsigned long v = strtoul(buf, &end, 10);
    if (end == buf || *end != '\0') return fallback;
    return unsigned((std::min)(static_cast<unsigned long>(hi),
                               (std::max)(static_cast<unsigned long>(lo), v)));
}

inline bool queryTotals(Headroom* out) noexcept {
    if (!out) return false;
    *out = {};
    MEMORYSTATUSEX st = {};
    st.dwLength = sizeof(st);
    if (!GlobalMemoryStatusEx(&st)) return false;
    out->availVirtualMiB = unsigned(st.ullAvailVirtual >> 20);
    out->availPhysMiB = unsigned(st.ullAvailPhys >> 20);
    out->totalFree = static_cast<SIZE_T>(
        (std::min)(st.ullAvailVirtual, static_cast<DWORDLONG>(SIZE_MAX)));
    return true;
}

// Admission only needs one sufficiently large free interval. Keep the full
// maximum for the save decoder and callers reporting exact headroom.
inline SIZE_T findFreeInterval(SIZE_T sufficient) noexcept {
    SYSTEM_INFO si = {};
    GetSystemInfo(&si);
    const uintptr_t limit = reinterpret_cast<uintptr_t>(si.lpMaximumApplicationAddress);
    uintptr_t addr = reinterpret_cast<uintptr_t>(si.lpMinimumApplicationAddress);
    SIZE_T best = 0;
    MEMORY_BASIC_INFORMATION mbi = {};
    while (addr < limit &&
           VirtualQuery(reinterpret_cast<LPCVOID>(addr), &mbi, sizeof(mbi)) == sizeof(mbi)) {
        if (mbi.State == MEM_FREE && mbi.RegionSize > best) {
            best = mbi.RegionSize;
            if (best >= sufficient) break;
        }
        if (!mbi.RegionSize || mbi.RegionSize > limit - addr) break;
        addr += mbi.RegionSize;
    }
    return best;
}

inline bool queryHeadroom(Headroom* out) noexcept {
    if (!queryTotals(out)) return false;
    out->largestFree = findFreeInterval(SIZE_MAX);
    return true;
}

// Resolve admission asks whether one interval fits, never for an exact
// maximum. Every candidate starting at cursor or later that could finish
// before the next region boundary must cover cursor+need-1. If that page
// is free, verify the last possible start with one contiguous-region query.
// This skips thousands of small allocations in a fragmented x86 city.
template<class Query>
inline bool fitsInterval(uintptr_t cursor,uintptr_t last,SIZE_T need,Query query) noexcept {
    if(!need)return false;
    while(cursor<=last && need-1<=last-cursor){
        const uintptr_t probe=cursor+(need-1);
        uintptr_t end=0;
        bool freePage=false;
        if(!query(probe,end,freePage) || end<probe || end>last)return false;
        if(freePage){
            const uintptr_t start=end-(need-1);
            uintptr_t through=0;
            bool available=false;
            if(!query(start,through,available))return false;
            if(available && through>=end)return true;
        }
        if(end==last)break;
        cursor=end+1;
    }
    return false;
}
inline SIZE_T resolveInterval(SIZE_T need) noexcept {
    SYSTEM_INFO si{};
    GetSystemInfo(&si);
    const auto first=reinterpret_cast<uintptr_t>(si.lpMinimumApplicationAddress);
    const auto last=reinterpret_cast<uintptr_t>(si.lpMaximumApplicationAddress);
    return fitsInterval(first,last,need,[last](uintptr_t at,uintptr_t& end,bool& available){
        MEMORY_BASIC_INFORMATION mbi{};
        if(VirtualQuery(reinterpret_cast<LPCVOID>(at),&mbi,sizeof(mbi))!=sizeof(mbi) ||
           !mbi.RegionSize)return false;
        const auto base=reinterpret_cast<uintptr_t>(mbi.BaseAddress);
        end=base+(std::min)(uintptr_t(mbi.RegionSize-1),last-base);
        available=mbi.State==MEM_FREE;
        return true;
    })?need:0;
}

inline bool admit9On12(const Headroom& h, bool disabled) noexcept {
    if (disabled) return false;
    if constexpr (sizeof(void*) == 4) {
        const unsigned minVa = envRange("OPENSCP_9ON12_MIN_VA_MB", 768u, 128u, 3072u);
        const unsigned minContig = envRange("OPENSCP_9ON12_MIN_CONTIG_MB", 256u, 64u, 2048u);
        if (h.availVirtualMiB < minVa) return false;
        if (h.largestFree < (SIZE_T(minContig) << 20)) return false;
    }
    return true;
}

inline bool canUse9On12() noexcept {
    if (envFlag("OPENSCP_DISABLE_9ON12") || envFlag("OPENSCP_DISABLE_VULKAN")) return false;
    Headroom h{};
    if (!queryHeadroom(&h)) return false;
    return admit9On12(h, false);
}

template<class Largest>
inline bool checkResolve(unsigned availableMiB, UINT width, UINT height,
                         UINT64 sharedBytes, bool disabled, Largest largest) noexcept {
    if (disabled || !width || !height || width > 8192u || height > 8192u || !sharedBytes)
        return false;
    if constexpr (sizeof(void*) == 4) {
        if ((width > 4096u || height > 4096u) && !envFlag("OPENSCP_VK_ALLOW_8K_BACKBUFFER"))
            return false;
        const unsigned minVa = envRange("OPENSCP_VK_MIN_VA_MB", 512u, 128u, 3072u);
        if (availableMiB < minVa) return false;
        const UINT64 needed = sharedBytes + (64ull << 20);
        const SIZE_T minContig = needed > (128ull << 20)
            ? static_cast<SIZE_T>((std::min)(needed, static_cast<UINT64>(SIZE_MAX)))
            : SIZE_T(128u << 20);
        if (largest(minContig) < minContig) return false;
    }
    return true;
}

inline bool admitVulkanResolve(const Headroom& h, UINT width, UINT height,
                               UINT64 sharedBytes, bool disabled) noexcept {
    return checkResolve(h.availVirtualMiB,width,height,sharedBytes,disabled,
                        [&](SIZE_T){return h.largestFree;});
}

#ifdef OPENSCP_SKYLINE_MEMORY
// UI completion does not mean that the first city frame has become resident.
// Only defer speculative work. The original texture ring and uncovered pages
// must always make progress. No VirtualQuery walk inside the texture mutex.
struct StreamingBudget {
    bool limited=false;
    ULONGLONG next=0;
    bool refresh(ULONGLONG now, unsigned availableMiB) noexcept {
        // One extra 128 MiB allocation above the normal 512 MiB reserve
        // before re-opening the extra slots, to avoid oscillating at the edge.
        limited=availableMiB<(limited?640u:512u);
        next=now+100;
        return limited;
    }
    bool tight() noexcept {
        const auto now=GetTickCount64();
        if(now<next)return limited;
        MEMORYSTATUSEX st={};
        st.dwLength=sizeof(st);
        return refresh(now,GlobalMemoryStatusEx(&st)?unsigned(st.ullAvailVirtual>>20):0u);
    }
};
inline thread_local StreamingBudget streaming;
#endif

inline bool canDecodeLargeSnapshot(unsigned availVirtualMiB, unsigned availPhysMiB,
                                   SIZE_T largestFreeBytes) noexcept {
    if (availVirtualMiB < 512u || availPhysMiB < 1024u) return false;
    // Keep the same reserve for the native loader even though validation now
    // streams the decoded bytes. Reject early when VA is heavily fragmented.
    return largestFreeBytes >= (SIZE_T(128u) << 20);
}
} // namespace sdk_va
