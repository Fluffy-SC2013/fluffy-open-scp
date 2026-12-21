#include "sdk_retail.h"
static void prepareRetail(const IMAGE_NT_HEADERS32* nt) {
    if(nt->FileHeader.TimeDateStamp!=0x5355c38b || imageSize!=0xc6d000 ||
       nt->OptionalHeader.ImageBase!=0x400000)
        throw std::runtime_error("unsupported SDK retail image");
    expect(image+0x237320,{0xa1,0x0c,0x04,0xfe,0,0xc3});
    retail::ui=reinterpret_cast<decltype(retail::ui)>(image+0x237320);
    auto bindEntry=[](unsigned rva,std::initializer_list<Byte> prefix,auto& original,auto replacement){
        auto site=image+rva;
        expect(site,prefix);
        using Fn=std::remove_reference_t<decltype(original)>;
        original=reinterpret_cast<Fn>(trampoline(site,prefix.size()));
        patch(site,prefix.size(),reinterpret_cast<Byte*>(replacement));
    };
    // Retail profile. The matched setter publishes graphics+0x1c and
    // clears it before destruction. Do not assume offsets for other builds.
    expect(image+0x1b4fa,{0x8b,0x90,0xd0,0,0,0,0x53,0x8b,0xce,0xff,0xd2});
    expect(image+0x5d30,{0xa1,0xc4,0xef,0xe4,0,0xc3});
    expect(image+0x5d39b,{0x8b,0x4e,0x1c,0x51,0xe8});
    expect(image+0xfad23,{0x8d,0x8e,0xdc,0,0,0});
    expect(image+0xfa9a0,{0x53,0x56,0x8b,0xf1,0x57,0x8d,0x7e,4,0xbb,4,0,0,0});
    if(target(image+0x5d39f)!=image+0x5fb0 || target(image+0xfad2e)!=image+0xfa9a0 ||
       target(image+0xfacbf)!=image+0x4e8300 || target(image+0xfaf40)!=image+0x4e83c0 ||
       word(image+0x9002e4)!=UINT_MAX || word(image+0x9003b4)!=0x4faca0)
        throw std::runtime_error("unsupported texture manager");
    retail::frameReturn=image+0x1b505;
    retail::textureVtable=unsigned(image+0x9003a0);
    retail::lockTimeout=image+0x9002e4;
    retail::textureManager=reinterpret_cast<decltype(retail::textureManager)>(image+0x5d30);
    retail::enterTextures=reinterpret_cast<decltype(retail::enterTextures)>(image+0x4e8300);
    retail::leaveTextures=reinterpret_cast<decltype(retail::leaveTextures)>(image+0x4e83c0);
    retail::drainTextures=reinterpret_cast<decltype(retail::drainTextures)>(image+0xfa9a0);
    bindEntry(0x5be30,{0x55,0x8b,0xec,0x83,0xe4,0xf0},retail::graphicsUpdate,retail::graphics);
    bindEntry(0x103060,{0x53,0x56,0x57,0x8b,0x7c,0x24,0x10},retail::openStream,retail::begin);
    bindEntry(0x103160,{0x53,0x56,0x8b,0xf1,0x8a,0x5e,0x14},retail::readStream,retail::read);
    bindEntry(0x103210,{0x53,0x56,0x8b,0xf1,0x80,0x7e,0x15,0},retail::closeStream,retail::finish);
    bindEntry(0x016ad0,{0x83,0xec,0x20,0x56,0x6a,0},retail::pump,retail::complete);
    bindEntry(0x4b2d10,{0xf3,0x0f,0x10,0x44,0x24,0x08},retail::curve,retail::sample);
    bindEntry(0x11dcb0,{0x51,0x8b,0x4c,0x24,0x10},retail::contains,retail::inside);
    bindEntry(0x11e930,{0x0f,0x57,0xc0,0x8b,0x54,0x24,0x04},retail::segment,retail::clip);
}
