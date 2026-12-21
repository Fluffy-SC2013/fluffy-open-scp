// Slot 730 has both a default and explicit renderer values. Preserve the
// expansion multiplier and change only the known stock world-to-UV scale.
alignas(16) static const float roadVectors[][4] = {
    {1.f,0.f,1.f/8192.f,0.5f}, {2.f,0.f,1.f/8192.f,0.5f}, {4.f,0.f,1.f/8192.f,0.5f}
};
static const float* __fastcall selectRoadVector(const float* value) {
    if (!authoredMapActive()) return value;
    static volatile LONG seen;
    if (!value) {
        if (!(seen&8) && !(InterlockedOr(&seen,8)&8)) log("road: 8K default slot 730");
        return roadVectors[0];
    }
    if (value[1]!=0.f || value[2]!=1.f/2048.f || value[3]!=0.5f) return value;
    for (const auto& row : roadVectors) if (row[0]==value[0]) {
        const LONG bit = static_cast<LONG>(row[0]);
        if (!(seen&bit) && !(InterlockedOr(&seen,bit)&bit))
            log(bit==1 ? "road: 8K explicit x1" : bit==2 ? "road: 8K explicit x2" : "road: 8K explicit x4");
        return row;
    }
    return value;
}
static Byte* roadFallbackSite() {
    return unique("68 DA 02 00 00 E8 ?? ?? ?? ?? 83 C4 04 85 C0 75 05 "
                  "B8 ?? ?? ?? ?? 8B 4C 24 0C 8B 54 24 08 51 8B 4C 24 08 52 51 50","road.slot730") + 17;
}
static void prepareRoadFlattening() {
    Byte* site = roadFallbackSite()-4;
    Byte* dest = codeMemory+codeUsed;
    // EAX is the optional renderer value. The next two MOVs reload ECX/EDX.
    Bytes body = {0x8b,0xc8};
    branch(body,dest,reinterpret_cast<Byte*>(selectRoadVector),0xe8);
    body.insert(body.end(),site,site+9); // original test / jne / fallback MOV
    branch(body,dest,site+9);
    patch(site,9,emit(body));
}
