// Mirror edgewater_native_sizing.py physicsFace and sandiego_collision_stage.py.
// The observed retail control texture is 512 wide. A 1024 face would give a
// zero readback stride. Only the active configured terrain gets the 512 face.
static unsigned __fastcall groundFace(const Byte* ground) {
    if (!authoredMapActive() || !terrain || word(ground+0x38)!=uint32_t(terrain))
        return 256;
    if (word(static_cast<Byte*>(terrain)+0x27a20)!=environment) return 256;
    log("road: selected 512 physics face for authored terrain");
    return 512;
}

static Byte* faceArguments() {
    return unique("8B 47 44 8B 48 14 6A 00 68 00 01 00 00 E8 ?? ?? ?? ?? 8B 4C 24 08 5F 64 89 0D","ground.face") + 6;
}

#ifndef OPENSCP_SDK_PRELOAD
static volatile LONG observedGrid;
static void __cdecl observeGrid(unsigned face,unsigned eco,unsigned width) {
    if (!authoredMapActive() || InterlockedExchange(&observedGrid,1)) return;
    char line[160];
    sprintf_s(line,"road: physics=%u eco=%u control=%u physics/eco=%u control/physics=%u",
              face,eco,width,eco ? face/eco : 0,face ? width/face : 0);
    log(line);
}

#endif
static void prepareGroundFace() {
    Byte* site=faceArguments();
    expect(target(site+7),{0x8b,0x44,0x24,0x04,0x56,0x8b,0xf1,0x8b,0xc8,0x0f,0xaf,0xc8});
    Byte* dest=codeMemory+codeUsed;
    Bytes body(site,site+7);
    append(body,{0x9c,0x60,0x8b,0xcf}); // pushfd, pushad, mov ecx,edi
    branch(body,dest,reinterpret_cast<Byte*>(groundFace),0xe8);
    append(body,{0x89,0x44,0x24,0x24,0x61,0x9d}); // first argument, restore
    branch(body,dest,site+7);
    patch(site,7,emit(body));

#ifndef OPENSCP_SDK_PRELOAD
    // UpdatePhysicsMap after both IDIVs. EBX=face, ECX=width, [esp+4c]=eco.
    Byte* readback=unique("8B 40 14 8B 58 0C 89 44 24 28 8B C3 99 F7 7C 24 4C 8B 4C 24 54 8B 11 8B 74 24 50 89 5C 24 18 8B F8 8B 02 0F B7 48 0C 8B C1 99 F7 FB 8B 54 24 58 89 7C 24 14","ground.readback")+44;
    expect(readback,{0x8b,0x54,0x24,0x58,0x89,0x7c,0x24,0x14});
    dest=codeMemory+codeUsed;
    body={0x9c,0x60,0x51,0xff,0x74,0x24,0x74,0x53};
    branch(body,dest,reinterpret_cast<Byte*>(observeGrid),0xe8);
    append(body,{0x83,0xc4,0x0c,0x61,0x9d});
    body.insert(body.end(),readback,readback+8);
    branch(body,dest,readback+8);
    patch(readback,8,emit(body));
#endif
}
