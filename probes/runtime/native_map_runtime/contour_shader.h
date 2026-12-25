#pragma once
#include <cstdint>
#include <cstring>

// Only the eight distinct retail contour instruction streams plus the shared
// regionStampHeightFromControlPS stream across four quality tiers.
// Ignore leading CTAB/DBUG comments, which GetFunction may strip.
namespace contour {
using Word = unsigned long;
static_assert(sizeof(Word) == 4);

// Assembled and validated with D3DCompile (ps_3_0) for regionStampHeightFromControlPS:
// branchless, loop-free 51-slot (9 texld, 42 ALU) 2-ring axial cross on 16-bit L16
// strata heightMapRT (s0, 1024x1024 with road/lot elevations baked in), shifting 1-pixel
// TileCache border centers onto the shared geometric tile seam so interior and edge
// pixels both execute a single 9-tap pass without low-res controlMapRT crater overrides.
static constexpr Word STAMP_PS[] = {
    0xffff0300,
    0x05000051, 0xa00f0000, 0x40000000, 0x3f800000, 0x3f000000, 0x3e99999a, 0x05000051, 0xa00f0003,
    0x4459999a, 0xbf7a3d71, 0x3e4ccccd, 0x00000000, 0x05000051, 0xa00f0004, 0x43638e39, 0xbe8e38e4,
    0x00000000, 0x00000000, 0x0200001f, 0x80000005, 0x90030000, 0x0200001f, 0x80000000, 0x90031000,
    0x0200001f, 0x90000000, 0xa00f0800, 0x0200005b, 0x80030000, 0x90e40000, 0x0200005c, 0x800c0000,
    0x90440000, 0x0300000b, 0x80030001, 0x8be40000, 0x8bee0000, 0x0300000b, 0x80010002, 0x80000001,
    0x80550001, 0x04000004, 0x80110001, 0x80000002, 0xa0000003, 0xa0550003, 0x03000005, 0x80010001,
    0x80000001, 0xa0ff0000, 0x03000005, 0x800f0002, 0x80e40000, 0x80000001, 0x03000002, 0x80060001,
    0xa0000000, 0x90d01000, 0x03000002, 0x80160001, 0x80e40001, 0xa1d00002, 0x03000002, 0x80130003,
    0xa0550000, 0x91e41000, 0x03000002, 0x80060001, 0x80e40001, 0x81d00003, 0x03000005, 0x800f0003,
    0x80e40000, 0x80a50001, 0x03000002, 0x80060001, 0x80f80003, 0x80d00003, 0x04000004, 0x80060001,
    0x80e40001, 0xa0aa0000, 0x90d00000, 0x04000004, 0x800f0003, 0x80e40002, 0xa1000000, 0x80990001,
    0x04000004, 0x800f0002, 0x80e40002, 0xa0000000, 0x80990001, 0x03000042, 0x800f0004, 0x80e40003,
    0xa0e40800, 0x03000042, 0x800f0003, 0x80ee0003, 0xa0e40800, 0x02000001, 0x80020004, 0x80000003,
    0x03000042, 0x800f0003, 0x80e40002, 0xa0e40800, 0x03000042, 0x800f0002, 0x80ee0002, 0xa0e40800,
    0x02000001, 0x80080004, 0x80000002, 0x02000001, 0x80040004, 0x80000003, 0x03000042, 0x800f0002,
    0x80e90001, 0xa0e40800, 0x03000002, 0x800f0003, 0x80000002, 0x80e40004, 0x04000004, 0x800f0004,
    0x80e40000, 0x81000001, 0x80990001, 0x04000004, 0x800f0000, 0x80e40000, 0x80000001, 0x80990001,
    0x03000042, 0x800f0001, 0x80e40004, 0xa0e40800, 0x03000042, 0x800f0004, 0x80ee0004, 0xa0e40800,
    0x02000001, 0x80020001, 0x80000004, 0x03000042, 0x800f0004, 0x80e40000, 0xa0e40800, 0x03000042,
    0x800f0000, 0x80ee0000, 0xa0e40800, 0x02000001, 0x80080001, 0x80000000, 0x02000001, 0x80040001,
    0x80000004, 0x04000004, 0x800f0000, 0x80e40003, 0xa1aa0000, 0x80e40001, 0x0300000b, 0x80060002,
    0x80d00000, 0x80f80000, 0x03000002, 0x80030000, 0x80ee0001, 0x80e40001, 0x04000004, 0x80030000,
    0x80e40000, 0xa1aa0000, 0x80000002, 0x0300000b, 0x80030003, 0x80e40000, 0x80e90002, 0x0300000b,
    0x80010000, 0x80000003, 0x80550003, 0x04000004, 0x80110000, 0x80000000, 0xa0000004, 0xa0550004,
    0x0300000b, 0x80060000, 0x80d00001, 0x80f80001, 0x03000009, 0x80080000, 0x80e40001, 0xa0aa0003,
    0x04000004, 0x80080000, 0x80000002, 0xa0aa0003, 0x80ff0000, 0x0300000b, 0x80010001, 0x80550000,
    0x80aa0000, 0x0300000b, 0x80020000, 0x80000002, 0x80000001, 0x04000012, 0x80010001, 0x80000000,
    0x80550000, 0x80ff0000, 0x04000004, 0x80010800, 0x80000001, 0xa0000001, 0xa0550001, 0x02000001,
    0x800e0800, 0xa0ff0003, 0x0000ffff,
};
// The longest retail contour body is 850 words including END. Its rewrite
// adds the version, six constant words and 12 extra UV/clip words.
inline constexpr unsigned MAX_CONTOUR_WORDS = 850;
inline constexpr unsigned SHADER_WORDS = 896;
static_assert(SHADER_WORDS >= MAX_CONTOUR_WORDS + 19);
static_assert(sizeof(STAMP_PS) / sizeof(Word) == 228 && sizeof(STAMP_PS) / sizeof(Word) < SHADER_WORDS);

inline bool rewrite(const Word* code, Word (&out)[SHADER_WORDS]) {
    if (!code || *code != 0xffff0300) return false;
    const Word* start = code + 1;
    while ((*start & 65535) == 65534) {
        start += 1 + ((*start >> 16) & 32767);
        if (start - code > 65536) return false;
    }
    const Word* end = start;
    while (*end != 65535) {
        const auto opcode = *end & 65535;
        const auto length = (*end >> 24) & 15;
        const bool zeroOperand = opcode == 0 || opcode == 0x1c || opcode == 0x1d ||
                                 opcode == 0x27 || opcode == 0x2a || opcode == 0x2b || opcode == 0x2c;
        if ((!length && !zeroOperand) || end - start + length >= MAX_CONTOUR_WORDS) return false;
        end += length + 1;
    }
    ++end;
    uint64_t hash = 14695981039346656037ull;
    for (auto p = reinterpret_cast<const unsigned char*>(start);
         p != reinterpret_cast<const unsigned char*>(end); ++p)
        hash = (hash ^ *p) * 1099511628211ull;
    if (hash == 0xcd70973638f5f396ull || hash == 0x482f72ec163bf2d6ull) {
        memcpy(out, STAMP_PS, sizeof(STAMP_PS));
        return true;
    }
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
