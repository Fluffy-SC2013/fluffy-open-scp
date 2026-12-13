// cTerrainHeightMap::Init, paired current height and normal RTTs.
// The input F0 has 1024 samples across 8192 m. Retail uses 256 across 2048 m.
// This does not resize the shared RenderScript control or CPU readback targets.
static unsigned __fastcall surfaceSide(const Byte* surface, unsigned normal) {
    if (!authoredMapActive() || !terrain || word(surface+0x28)!=uint32_t(terrain)
        || word(static_cast<Byte*>(terrain)+0x27a20)!=environment) return 256;
    log(normal ? "road: requesting 1024 normal RTT" : "road: requesting 1024 height RTT");
    return 1024;
}

static Byte* heightArgument() {
    return unique("53 53 6A 01 6A 01 E8 ?? ?? ?? ?? 50 68 00 01 00 00 57 E8 ?? ?? ?? ?? 8B 4E 38 83 C4 1C","surface.height")+12;
}
static Byte* normalArgument() {
    return unique("53 53 6A 01 6A 01 E8 ?? ?? ?? ?? 50 68 00 01 00 00 55 E8 ?? ?? ?? ?? 8B 4E 44 83 C4 1C","surface.normal")+12;
}
static void prepareSurfacePair() {
    Byte* height=heightArgument();
    Byte* normal=normalArgument();
    if (normal-height!=0x58 || target(height+6)!=target(normal+6))
        throw std::runtime_error("terrain texture allocation pair mismatch");
    expect(target(height+6),{0x80,0x7c,0x24,0x1c,0x00,0x56,0xbe,8,0,0,0});
    // The inherited EcoMap initializer stores data->terrainGfx in surface+28h.
    expect(height-0xb4,{0xe8});
    expect(target(height-0xb4)+0x13,{0x89,0x46,0x28});
    for (Byte* site : {height,normal}) {
        Byte* dest=codeMemory+codeUsed;
        Bytes body(site,site+5);
        // Save the original format and key registers. Replace only the pushed size.
        append(body,{0x9c,0x60,0x8b,0xce,0xba});
        put(body,site==normal ? 1u : 0u);
        branch(body,dest,reinterpret_cast<Byte*>(surfaceSide),0xe8);
        append(body,{0x89,0x44,0x24,0x24,0x61,0x9d});
        branch(body,dest,site+5);
        patch(site,5,emit(body));
    }
}
