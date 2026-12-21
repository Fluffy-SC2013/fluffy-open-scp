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
    bindEntry(0x103060,{0x53,0x56,0x57,0x8b,0x7c,0x24,0x10},retail::openStream,retail::begin);
    bindEntry(0x103160,{0x53,0x56,0x8b,0xf1,0x8a,0x5e,0x14},retail::readStream,retail::read);
    bindEntry(0x103210,{0x53,0x56,0x8b,0xf1,0x80,0x7e,0x15,0},retail::closeStream,retail::finish);
    bindEntry(0x016ad0,{0x83,0xec,0x20,0x56,0x6a,0},retail::pump,retail::complete);
    bindEntry(0x4b2d10,{0xf3,0x0f,0x10,0x44,0x24,0x08},retail::curve,retail::sample);
    bindEntry(0x11dcb0,{0x51,0x8b,0x4c,0x24,0x10},retail::contains,retail::inside);
    bindEntry(0x11e930,{0x0f,0x57,0xc0,0x8b,0x54,0x24,0x04},retail::segment,retail::clip);
}
