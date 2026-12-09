#pragma once
#include <cstdint>
#include <cstring>

// Only the eight distinct retail instruction streams across four quality tiers.
// Ignore leading CTAB/DBUG comments, which GetFunction may strip.
namespace contour {
using Word = unsigned long;
static_assert(sizeof(Word) == 4);
inline bool rewrite(const Word* code, Word (&out)[896]) {
    if (!code || *code != 0xffff0300) return false;
    const Word* start = code + 1;
    while ((*start & 65535) == 65534) {
        start += 1 + ((*start >> 16) & 32767);
        if (start - code > 65536) return false;
    }
    const Word* end = start;
    while (*end != 65535) {
        const auto length = (*end >> 24) & 15;
        if (!length || end - start + length >= 850) return false;
        end += length + 1;
    }
    ++end;
    uint64_t hash = 14695981039346656037ull;
    for (auto p = reinterpret_cast<const unsigned char*>(start);
         p != reinterpret_cast<const unsigned char*>(end); ++p)
        hash = (hash ^ *p) * 1099511628211ull;
    switch (hash) {
    case 0xf18fc733fef75a01ull: case 0xde50c47467dea56aull:
    case 0xad0fe062c26033f9ull: case 0xd1ad186445868b6aull:
    case 0x1d034fd13fafe307ull: case 0x9827b48283b2b438ull:
    case 0xbc9db92318cc764eull: case 0x1239b38dbb5ed28bull: break;
    default: return false;
    }
    // Mirror sc-map/native_8k/dataview.rs. c10.xy is the simulation grid,
    // independent of the physical resolution of sampler 6.
    constexpr Word header[] = {0xffff0300,0x05000051,0xa00f00df,0x43000000,
        0x3f000000,0xc2810000,0x41000000};
    constexpr Word original[] = {0x04000004,0x80230000,0x90ee0000,0xa0e4000a,0x80550000};
    constexpr Word uv[] = {0x02000001,0x8003001f,0xa0e4000a,0x04000004,0x8003001f,
        0x80e4001f,0xa05500df,0xa0aa00df,0x04000004,0x80230000,0x90ee0000,0xa00000df,0x80e4001f};
    constexpr Word clip[] = {0x02000001,0x8003001f,0xa0e4000a,0x04000004,0x80230000,
        0x80e4001f,0xa1ff00df,0x9be40001};
    auto dst = out;
    auto append = [&](const auto& a) { memcpy(dst, a, sizeof(a)); dst += sizeof(a)/4; };
    append(header);
    bool projected = false, clipped = false;
    for (auto p = start; p < end - 1;) {
        const auto n = 1 + ((*p >> 24) & 15);
        if (n == 5 && !memcmp(p, original, sizeof(original))) {
            if (projected) return false;
            append(uv);
            projected = true;
        } else if (*p == 0x03000002 && p[1] == 0x80230000 && p[3] == 0x9be40001) {
            if (clipped) return false;
            append(clip);
            clipped = true;
        } else {
            memcpy(dst, p, n * 4);
            dst += n;
        }
        p += n;
    }
    *dst = 65535;
    return projected && clipped;
}
}
