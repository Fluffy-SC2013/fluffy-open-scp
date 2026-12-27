#pragma once
// Lightweight x86 virtual-address headroom queries and admission guards for
// D3D9On12, in-process Vulkan resolve, large EGB decode, and texture TTL.
#include <windows.h>
#include <algorithm>
#include <cstdlib>

namespace sdk_va {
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

inline bool queryHeadroom(Headroom* out) noexcept {
    if (!out) return false;
    *out = {};
    MEMORYSTATUSEX st = {};
    st.dwLength = sizeof(st);
    if (!GlobalMemoryStatusEx(&st)) return false;
    out->availVirtualMiB = unsigned(st.ullAvailVirtual >> 20);
    out->availPhysMiB = unsigned(st.ullAvailPhys >> 20);
    out->totalFree = static_cast<SIZE_T>(
        (std::min)(st.ullAvailVirtual, static_cast<DWORDLONG>(SIZE_MAX)));
    SYSTEM_INFO si = {};
    GetSystemInfo(&si);
    const uintptr_t limit = reinterpret_cast<uintptr_t>(si.lpMaximumApplicationAddress);
    uintptr_t addr = reinterpret_cast<uintptr_t>(si.lpMinimumApplicationAddress);
    SIZE_T best = 0;
    MEMORY_BASIC_INFORMATION mbi = {};
    while (addr < limit &&
           VirtualQuery(reinterpret_cast<LPCVOID>(addr), &mbi, sizeof(mbi)) == sizeof(mbi)) {
        if (mbi.State == MEM_FREE && mbi.RegionSize > best) best = mbi.RegionSize;
        if (!mbi.RegionSize || mbi.RegionSize > limit - addr) break;
        addr += mbi.RegionSize;
    }
    out->largestFree = best;
    return true;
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

inline bool admitVulkanResolve(const Headroom& h, UINT width, UINT height,
                               UINT64 sharedBytes, bool disabled) noexcept {
    if (disabled || !width || !height || width > 8192u || height > 8192u || !sharedBytes)
        return false;
    if constexpr (sizeof(void*) == 4) {
        if ((width > 4096u || height > 4096u) && !envFlag("OPENSCP_VK_ALLOW_8K_BACKBUFFER"))
            return false;
        const unsigned minVa = envRange("OPENSCP_VK_MIN_VA_MB", 512u, 128u, 3072u);
        if (h.availVirtualMiB < minVa) return false;
        const UINT64 needed = sharedBytes + (64ull << 20);
        const SIZE_T minContig = needed > (128ull << 20)
            ? static_cast<SIZE_T>((std::min)(needed, static_cast<UINT64>(SIZE_MAX)))
            : SIZE_T(128u << 20);
        if (h.largestFree < minContig) return false;
    }
    return true;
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
    // A 32..64 MiB decoded EGB requires a contiguous ~64 MiB Vec plus compressed
    // buffers and allocator headroom. Reject early when VA is heavily fragmented.
    return largestFreeBytes >= (SIZE_T(128u) << 20);
}
} // namespace sdk_va
