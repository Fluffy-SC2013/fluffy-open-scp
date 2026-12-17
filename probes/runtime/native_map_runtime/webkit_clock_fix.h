// EAWebKit clock fix: SimCity (2013) main-menu and city-load stalls of 0-512 s.
//
// EAWebKit's WTF::currentTime returns max(lastTime, appTimeCallback()) and stores the result in
// lastTime. SimCity's callback raises x87 precision to 64 bits, reads GetSystemTimeAsFileTime,
// restores the caller's precision and only then computes ft * 1e-7 - 11644473600. Direct3D 9
// leaves the main thread at 24-bit precision, so the result moves in 1024 s steps. In the upper
// half of a step it rounds into the future, lastTime latches that value and every EAWebKit timer,
// including the menu and city-load timers, waits up to 512 s for real time to catch up.
//
// The callback is copied to a private page with the arithmetic moved before the precision restore;
// the result crosses the restore call as a double in memory. Only EAWebKit's callback pointer (one
// aligned dword) is swapped; neither image's code is written. A lastTime already latched ahead of
// real time is put back. Every instruction layout and operand is verified first and anything else
// is refused with no write. An identical copy installed by another tool is left alone. Stopping
// the worker puts the stock pointer back; the page is never freed (a game thread may hold the old
// pointer).
#include <emmintrin.h>

static void refreshStatus();

namespace webkit_clock {
// SimCity's stock callback. Operands: 6 and 42 the _controlfp_s and GetSystemTimeAsFileTime import
// slots, 86 the 1e-7 scale, 92 the 11644473600 s offset between 1601 and 1970.
static const char stockLayout[] =
    "83 EC 14 56 8B 35 ?? ?? ?? ?? 6A 00 8D 44 24 08 6A 00 50 FF D6 68 00 00 03 00 6A 00 6A 00 FF D6 "
    "83 C4 18 8D 4C 24 08 51 FF 15 ?? ?? ?? ?? 8B 4C 24 04 8B 54 24 08 8B 44 24 0C 68 00 00 03 00 51 "
    "6A 00 89 54 24 1C 89 44 24 20 FF D6 DF 6C 24 1C 83 C4 0C 5E DC 0D ?? ?? ?? ?? DC 25 ?? ?? ?? ?? "
    "83 C4 14 C3";
static const unsigned stockOperands[4] = {6, 42, 86, 92};
// The corrected copy: the stock prologue, then fild/fmul/fsub at 64-bit precision, fstp to the
// stack, restore the caller's precision and fld the double back. Same operands at 6, 42, 56, 62.
static const char fixedLayout[] =
    "83 EC 14 56 8B 35 ?? ?? ?? ?? 6A 00 8D 44 24 08 6A 00 50 FF D6 68 00 00 03 00 6A 00 6A 00 FF D6 "
    "83 C4 18 8D 4C 24 08 51 FF 15 ?? ?? ?? ?? 8B 4C 24 04 DF 6C 24 08 DC 0D ?? ?? ?? ?? DC 25 ?? ?? ?? ?? "
    "DD 5C 24 08 68 00 00 03 00 51 6A 00 FF D6 DD 44 24 14 83 C4 0C 5E 83 C4 14 C3";
static const unsigned fixedOperands[4] = {6, 42, 56, 62};
// EAWebKit WTF::currentTime. Operands: 5 and 14 the callback slot, 24 the _time64 import slot,
// 45 and 68 lastTime.
static const char currentTimeLayout[] =
    "83 EC 08 83 3D ?? ?? ?? ?? 00 74 08 FF 15 ?? ?? ?? ?? EB 17 6A 00 FF 15 ?? ?? ?? ?? 89 44 24 04 "
    "89 54 24 08 DF 6C 24 04 83 C4 04 DD 05 ?? ?? ?? ?? D8 D1 DF E0 F6 C4 41 75 06 DD D9 83 C4 08 C3 "
    "DD D8 DD 15 ?? ?? ?? ?? 83 C4 08 C3";

struct Layout { int byte[128]; unsigned size; };  // -1 marks an operand byte
static Layout parse(const char* text) {
    Layout layout = {};
    while (*text && layout.size < 128) {
        if (*text == ' ') { ++text; continue; }
        char token[3] = {text[0], text[1], 0};
        layout.byte[layout.size++] = *text == '?' ? -1 : int(strtoul(token, nullptr, 16));
        text += 2;
    }
    return layout;
}
static bool matches(const Byte* code, const Layout& layout) {
    for (unsigned i = 0; i < layout.size; ++i)
        if (layout.byte[i] >= 0 && code[i] != layout.byte[i]) return false;
    return true;
}
static uint32_t load32(const Byte* p) { uint32_t value; memcpy(&value, p, 4); return value; }

// Characteristics of the section of a mapped x86 image holding [address, address+length), or 0.
static DWORD sectionFlags(const Byte* image, uint32_t address, uint32_t length) {
    if (!image) return 0;
    auto dos = reinterpret_cast<const IMAGE_DOS_HEADER*>(image);
    if (dos->e_magic != IMAGE_DOS_SIGNATURE || dos->e_lfanew <= 0 || dos->e_lfanew > 0x1000) return 0;
    auto nt = reinterpret_cast<const IMAGE_NT_HEADERS32*>(image + dos->e_lfanew);
    if (nt->Signature != IMAGE_NT_SIGNATURE || nt->FileHeader.Machine != IMAGE_FILE_MACHINE_I386) return 0;
    auto section = IMAGE_FIRST_SECTION(nt);
    for (unsigned i = 0; i < nt->FileHeader.NumberOfSections; ++i) {
        const uint32_t begin = uint32_t(uintptr_t(image)) + section[i].VirtualAddress;
        const uint32_t span = section[i].Misc.VirtualSize;
        if (address >= begin && length <= span && address - begin <= span - length)
            return section[i].Characteristics;
    }
    return 0;
}
// Committed memory whose current protection includes all of `want` (PAGE_* groups below).
static bool committed(uint32_t address, uint32_t length, DWORD want) {
    for (uint32_t at = address; length && at - address < length;) {
        MEMORY_BASIC_INFORMATION info = {};
        if (!VirtualQuery(reinterpret_cast<const void*>(uintptr_t(at)), &info, sizeof(info)) ||
            info.State != MEM_COMMIT || (info.Protect & (PAGE_GUARD | PAGE_NOACCESS)) || !(info.Protect & want))
            return false;
        at = uint32_t(uintptr_t(info.BaseAddress) + info.RegionSize);
        if (!at) break;
    }
    return length != 0;
}
static const DWORD executablePages = PAGE_EXECUTE_READ | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY;
static const DWORD writablePages = PAGE_READWRITE | PAGE_WRITECOPY | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY;

static bool constant(const Byte* host, uint32_t address, double expected) {
    if (!sectionFlags(host, address, 8)) return false;
    double value;
    memcpy(&value, reinterpret_cast<const void*>(uintptr_t(address)), 8);
    return value > expected * (1 - 1e-12) && value < expected * (1 + 1e-12);
}
// A stock or corrected callback's operands: aligned import slots and the two time constants, all
// inside the host image.
static bool operands(const Byte* host, const Byte* code, const unsigned (&at)[4], uint32_t (&out)[4]) {
    for (unsigned i = 0; i < 4; ++i) out[i] = load32(code + at[i]);
    return out[0] % 4 == 0 && out[1] % 4 == 0 && sectionFlags(host, out[0], 4) && sectionFlags(host, out[1], 4)
        && constant(host, out[2], 1e-7) && constant(host, out[3], 11644473600.0);
}
enum Kind { unknownCode, stockCode, fixedCode };
static Kind classify(const Byte* host, uint32_t callback, uint32_t (&ops)[4]) {
    const Layout stock = parse(stockLayout), fixed = parse(fixedLayout);
    const Byte* code = reinterpret_cast<const Byte*>(uintptr_t(callback));
    if ((sectionFlags(host, callback, stock.size) & IMAGE_SCN_MEM_EXECUTE)
        && committed(callback, stock.size, executablePages) && matches(code, stock)
        && operands(host, code, stockOperands, ops)) return stockCode;
    if (committed(callback, fixed.size, executablePages) && matches(code, fixed)
        && operands(host, code, fixedOperands, ops)) return fixedCode;
    return unknownCode;
}
// The corrected copy for verified stock operands. Returns its size.
static unsigned build(const uint32_t (&ops)[4], Byte (&out)[128]) {
    const Layout fixed = parse(fixedLayout);
    for (unsigned i = 0; i < fixed.size; ++i) out[i] = Byte(fixed.byte[i] < 0 ? 0 : fixed.byte[i]);
    for (unsigned i = 0; i < 4; ++i) memcpy(out + fixedOperands[i], &ops[i], 4);
    return fixed.size;
}

struct Binding { volatile LONG* slot; volatile LONGLONG* last; };
// Exactly one currentTime layout in EAWebKit's code with consistent, aligned data operands.
static const char* bind(const Byte* webkit, Binding& out) {
    const Layout layout = parse(currentTimeLayout);
    auto dos = reinterpret_cast<const IMAGE_DOS_HEADER*>(webkit);
    if (dos->e_magic != IMAGE_DOS_SIGNATURE || dos->e_lfanew <= 0 || dos->e_lfanew > 0x1000)
        return "EAWebKit image header unreadable";
    auto nt = reinterpret_cast<const IMAGE_NT_HEADERS32*>(webkit + dos->e_lfanew);
    if (nt->Signature != IMAGE_NT_SIGNATURE || nt->FileHeader.Machine != IMAGE_FILE_MACHINE_I386)
        return "EAWebKit is not an x86 image";
    const Byte* found = nullptr;
    unsigned count = 0;
    auto section = IMAGE_FIRST_SECTION(nt);
    for (unsigned i = 0; i < nt->FileHeader.NumberOfSections; ++i) {
        if (!(section[i].Characteristics & IMAGE_SCN_MEM_EXECUTE)) continue;
        const Byte* code = webkit + section[i].VirtualAddress;
        for (uint32_t at = 0; at + layout.size <= section[i].Misc.VirtualSize; ++at)
            if (code[at] == 0x83 && code[at + 1] == 0xec && code[at + 2] == 0x08 && matches(code + at, layout)) {
                found = code + at;
                ++count;
            }
    }
    if (count != 1) return count ? "ambiguous EAWebKit currentTime layout" : "unknown EAWebKit currentTime layout";
    const uint32_t slot = load32(found + 5), last = load32(found + 45);
    const DWORD kind = IMAGE_SCN_MEM_WRITE | IMAGE_SCN_MEM_EXECUTE;
    if (slot != load32(found + 14) || last != load32(found + 68) || slot % 4 || last % 8
        || (sectionFlags(webkit, slot, 4) & kind) != IMAGE_SCN_MEM_WRITE
        || (sectionFlags(webkit, last, 8) & kind) != IMAGE_SCN_MEM_WRITE
        || !sectionFlags(webkit, load32(found + 24), 4)
        || !committed(slot, 4, writablePages) || !committed(last, 8, writablePages))
        return "unexpected EAWebKit currentTime operands";
    out.slot = reinterpret_cast<volatile LONG*>(uintptr_t(slot));
    out.last = reinterpret_cast<volatile LONGLONG*>(uintptr_t(last));
    return nullptr;
}

// Seconds since 1970, in SSE2 only: independent of the calling thread's x87 precision control.
static double now() {
    FILETIME ft;
    GetSystemTimeAsFileTime(&ft);
    const ULONGLONG ticks = (ULONGLONG(ft.dwHighDateTime) << 32 | ft.dwLowDateTime) - 116444736000000000ull;
    const __m128d high = _mm_mul_sd(_mm_cvtsi32_sd(_mm_setzero_pd(), static_cast<int>(ticks >> 32)),
                                    _mm_set_sd(4294967296.0));
    const __m128d low = _mm_add_sd(_mm_cvtsi32_sd(_mm_setzero_pd(), static_cast<int>(uint32_t(ticks) ^ 0x80000000u)),
                                   _mm_set_sd(2147483648.0));
    return _mm_cvtsd_f64(_mm_mul_sd(_mm_add_sd(high, low), _mm_set_sd(1e-7)));
}
// lastTime is an aligned double that the game thread reads and writes with single 8-byte accesses.
static double loadTime(volatile LONGLONG* p) {
    const LONGLONG bits = InterlockedCompareExchange64(p, 0, 0);
    double value;
    memcpy(&value, &bits, 8);
    return value;
}
static void storeTime(volatile LONGLONG* p, double value) {
    LONGLONG bits, seen = *p;
    memcpy(&bits, &value, 8);
    for (LONGLONG old; (old = InterlockedCompareExchange64(p, bits, seen)) != seen;) seen = old;
}

enum State : LONG { off, waiting, applied, adopted, refused, stopped };
static const char* const stateNames[] = {"off", "waiting", "applied", "already-fixed", "refused", "stopped"};
static volatile LONG state = off, resets, running, stopRequested;
static const char* volatile reason = "";
static const Byte* boundImage;
static Binding bound;
static LONG page, stockCallback;  // our corrected copy and the stock callback it replaced
static const Byte* currentHost() { return reinterpret_cast<const Byte*>(GetModuleHandleW(nullptr)); }
static const Byte* currentWebkit() { return reinterpret_cast<const Byte*>(GetModuleHandleW(L"EAWebkit.dll")); }
static const Byte* (*findHost)() = currentHost;
static const Byte* (*findWebkit)() = currentWebkit;

static void transition(State next, const char* why) {
    reason = why;
    if (InterlockedExchange(&state, next) == next && !why[0]) return;
    char line[192];
    sprintf_s(line, "webkit-clock: %s%s%s", stateNames[next], why[0] ? ": " : "", why);
    log(line);
    refreshStatus();
}
static void pause(DWORD milliseconds) {
    for (DWORD left = milliseconds; left && !InterlockedCompareExchange(&stopRequested, 0, 0);) {
        const DWORD slice = left < 50 ? left : 50;
        Sleep(slice);
        left -= slice;
    }
}
static LONG install(const uint32_t (&ops)[4]) {
    Byte code[128];
    const unsigned size = build(ops, code);
    Byte* copy = static_cast<Byte*>(VirtualAlloc(nullptr, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE));
    if (!copy) return 0;
    memcpy(copy, code, size);
    DWORD old;
    if (!VirtualProtect(copy, 4096, PAGE_EXECUTE_READ, &old) || memcmp(copy, code, size)) {
        VirtualFree(copy, 0, MEM_RELEASE);  // not yet published
        return 0;
    }
    FlushInstructionCache(GetCurrentProcess(), copy, size);
    return static_cast<LONG>(uintptr_t(copy));
}
// Timers scheduled while the clock was latched are due at about latched + their delay. Let the
// clock pass latched + 1 s once so they fire, then return it to real time.
static void unlatch(volatile LONGLONG* last) {
    const double latched = loadTime(last), real = now();
    if (!(latched > real + 1.0)) return;
    storeTime(last, latched + 1.0);
    pause(400);
    storeTime(last, now());
    InterlockedIncrement(&resets);
    char line[128];
    sprintf_s(line, "webkit-clock: lastTime was %.0f s ahead of real time; reset", latched - real);
    log(line);
    refreshStatus();
}
// One pass over loaded memory. Callers guard it with SEH.
static State step(const Byte* host, const Byte* webkit) {
    if (!webkit) return State(state);  // EAWebKit not loaded yet
    if (webkit != boundImage) {
        Binding binding = {};
        if (const char* why = bind(webkit, binding)) { transition(refused, why); return refused; }
        bound = binding;
        boundImage = webkit;
    }
    const LONG current = *bound.slot;
    if (!current) return State(state);  // SimCity has not registered its callback yet
    if (!page || current != page) {
        uint32_t ops[4];
        switch (classify(host, uint32_t(current), ops)) {
        case stockCode: {
            if (stockCallback && current != stockCallback) { transition(refused, "stock callback moved"); return refused; }
            if (!page) {
                page = install(ops);
                if (!page) { transition(refused, "corrected callback page unavailable"); return refused; }
            }
            stockCallback = current;
            // One aligned dword: the game calls either the stock callback or the copy, both valid.
            if (InterlockedCompareExchange(bound.slot, page, current) != current) return State(state);
            transition(applied, state == applied ? "stock callback was put back by another component; re-applied" : "");
            break;
        }
        case fixedCode:
            if (state != adopted) transition(adopted, "corrected callback installed by another tool; nothing written");
            return adopted;
        default:
            transition(refused, "unknown callback; nothing written");
            return refused;
        }
    } else if (state != applied) {
        transition(applied, "");
    }
    unlatch(bound.last);
    return applied;
}
static State pass() {
    __try { return step(findHost(), findWebkit()); }
    __except (EXCEPTION_EXECUTE_HANDLER) { transition(refused, "inaccessible memory"); return refused; }
}
// Puts the stock callback back if our copy is still installed.
static bool restore() {
    __try { return page && bound.slot && InterlockedCompareExchange(bound.slot, stockCallback, page) == page; }
    __except (EXCEPTION_EXECUTE_HANDLER) { return false; }
}
// The worker holds a reference to this module, so the copy's owner cannot unload while it runs.
static DWORD WINAPI worker(void* module) {
    while (!InterlockedCompareExchange(&stopRequested, 0, 0)) {
        const State result = pass();
        if (result == refused) break;
        pause(result == applied || result == adopted ? 1000 : 100);
    }
    if (InterlockedCompareExchange(&stopRequested, 0, 0)) {
        if (restore()) log("webkit-clock: stock callback restored");
        transition(stopped, "");
    }
    InterlockedExchange(&running, 0);
    FreeLibraryAndExitThread(static_cast<HMODULE>(module), 0);
}
static bool start() {
    if (InterlockedCompareExchange(&running, 1, 0)) return true;
    HMODULE self = nullptr;
    if (!GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, reinterpret_cast<LPCWSTR>(stateNames), &self)) {
        InterlockedExchange(&running, 0);
        transition(off, "module reference unavailable");
        return false;
    }
    InterlockedExchange(&stopRequested, 0);
    transition(waiting, "");
    HANDLE thread = CreateThread(nullptr, 64 * 1024, worker, self, STACK_SIZE_PARAM_IS_A_RESERVATION, nullptr);
    if (!thread) {
        FreeLibrary(self);
        InterlockedExchange(&running, 0);
        transition(off, "worker thread unavailable");
        return false;
    }
    CloseHandle(thread);
    return true;
}
static void stop() { InterlockedExchange(&stopRequested, 1); }
}
