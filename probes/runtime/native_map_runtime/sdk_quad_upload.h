#pragma once
// EA SC::cImpostorRenderer::BuildVertexBufferForType allocates and locks
// once per batch. RenderParticlesForType passes exactly count*6 indices.
// Grow both sides together before the first common index buffer exists.
namespace quadUpload {
constexpr unsigned span=2046,capacity=2*span;
static_assert(4*capacity<=65536 && 6*capacity<=65535);
struct Field {unsigned rva,prior,next;};
constexpr Field fields[]={
    {0x123651,6*span,6*capacity}, // SP::cBufferDrawCommonData::Init
    {0x1236ae,4*span,4*capacity}, // final vertex, exclusive
    {0x3ef6af,span,capacity},     // compare remaining
    {0x3ef6b8,span,capacity}      // clamp the lock and published count
};
static bool matches(const Byte* base){
    auto check=[&](unsigned rva,unsigned n,unsigned expected){
        unsigned h=2166136261u;
        for(unsigned i=0;i<n;i++)h=(h^base[rva+i])*16777619u;
        return h==expected;
    };
    for(auto& f:fields)if(word(base+f.rva)!=f.prior)return false;
    // Consumers at 4AE259, 4AE2BB and 4B1FF4 use explicit ranges.
    // Leave their smaller per-draw limits and the job's conservative
    // allocation (ceil(n/2046)) intact. Only filled batches are published.
    return !word(base+0xa7b2d4) && !word(base+0xa7b2d0) &&
        check(0x123640,0x8f,0x0d095d20) && check(0x1236d0,0x26,0x6bc0131a) &&
        check(0x3ef1f0,0x633,0xb11ad484) && check(0x3ef830,0x168,0x550a6f01) &&
        check(0xae246,0xa3,0xe376105a) && check(0xb1fe0,0x40,0xe528179b) &&
        check(0x3ebf60,0x316,0x5c6308f9) && check(0x82ff0,0xad,0x3cc74dee);
}
static void prepare(){
    if(!matches(image))return;
    for(auto& f:fields){
        auto site=image+f.rva;
        Bytes bytes(4);memcpy(bytes.data(),&f.next,4);
        patches.push_back({site,Bytes(site,site+4),bytes});
    }
}
}
