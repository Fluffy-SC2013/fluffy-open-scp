#pragma once
// cGraphicsGame::Update calls UpdateCameraCollision once. The latter is a
// visibility-only sweep, guarded by app bool 0x0dc886d4. Keep the default
// for unknown builds and never touch the pick, frustum or physics methods.
namespace photoCamera {
constexpr unsigned call=0x28c43a;
static bool matches(const Byte* b){
    return !memcmp(b+call-2,"\x8b\xce\xe8\x41\xc8\xff\xff\xd9\x44\x24\x34\x51\x8b\xce\xd9\x1c\x24",17) &&
        !memcmp(b+0x288c80,"\x81\xec\xd8\x00\x00\x00\x55\x8b\xe9",9) &&
        !memcmp(b+0x288c9d,"\x68\xd4\x86\xc8\x0d\xff\xd0\x85\xc0",9) &&
        !memcmp(b+0x288cb8,"\x80\x38\x00\x0f\x84\x67\x05\x00\x00",9) &&
        !memcmp(b+0x288ce3,"\x68\xa4\x89\xc8\x0d\xff\xd2",7) &&
        !memcmp(b+0x289228,"\x5d\x81\xc4\xd8\x00\x00\x00\xc3",8);
}
static void prepareVisibility(Byte* b){
    if(!matches(b))return;
    // No arguments, no return value. Disable for the whole session so
    // no previously hidden model can be stranded on an in-flight toggle.
    Byte* site=b+call;
    patches.push_back({site,Bytes(site,site+5),Bytes(5,0x90)});
}
}
