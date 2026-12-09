// roadMaskPS samples both the road centre and shoulder via slot 730.
// Only replace the fallback MOV. The preceding JNE skips it for an explicit
// renderer binding. surface() replays the original MOV outside the active city.
alignas(16) static const float roadFlattening8K[4] = {1.f, 0.f, 1.f/8192.f, 0.5f};
static Byte* roadFallbackSite() {
    return unique("68 DA 02 00 00 E8 ?? ?? ?? ?? 83 C4 04 85 C0 75 05 "
                  "B8 ?? ?? ?? ?? 8B 4C 24 0C 8B 54 24 08 51 8B 4C 24 08 52 51 50") + 17;
}
static void prepareRoadFlattening() {
    Byte* site = roadFallbackSite();
    const auto address = reinterpret_cast<uint32_t>(roadFlattening8K);
    surface(site, 5, {0xb8, Byte(address), Byte(address >> 8),
                      Byte(address >> 16), Byte(address >> 24)});
}
