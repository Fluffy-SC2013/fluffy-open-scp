// The native PointSampleOriginalHeight caller still flattens y*256+x.
// Authored 8192 m F0 images contain 1024x1024 samples; return y*4 to that
// particular caller, guarded by its resolved resource type AND environment.
static volatile LONG heightQueries;
static int heightPixel(float world) {
    float uv=(world*(1.0f/4096.0f))*0.5f+0.5f;
    if(!(uv>0))return 0; // also reject NaN before float-to-int conversion
    if(uv>=1)return 1023;
    return static_cast<int>(uv*1023.0f+0.5f);
}
static void __cdecl originalHeightCoordinates(const float* point,int* x,int* y) {
    *x=heightPixel(point[0]);*y=heightPixel(point[1])*4;
    if(!heightQueries && !InterlockedCompareExchange(&heightQueries,1,0))log("height: selected F0 sampled with 1024-column stride");
}
static void prepareHeightSampling() {
    Byte* call=unique("E8 ?? ?? ?? ?? 8B 4C 24 48 F3 0F 10 0D ?? ?? ?? ?? C1 E1 08 03 4C 24 18 83 C4 0C 0F B7 04 4E","height.sample");
    Byte* stock=target(call);
    expect(stock,{0x8b,0x44,0x24,0x04,0xf3,0x0f,0x10,0x10,0xf3,0x0f,0x10,0x58,0x04});
    expect(stock+0x34,{0xf3,0x0f,0x10,0x1d});
    Byte* maximum=reinterpret_cast<Byte*>(word(stock+0x38));
    if(!inImage(maximum,4)||word(maximum)!=0x437f0000)throw std::runtime_error("height sampler is not the 256-column contract");
    // Confirm the resource key placement before applying stack-relative guards.
    expect(call-0x83,{0xb9,0xf0,0x21,0xe4,0x03});
    expect(call-0x5d,{0x89,0x44,0x24,0x28,0x89,0x4c,0x24,0x24});
    Byte* destination=codeMemory+codeUsed;
    Bytes body={0x9c,0x83,0x3d};put(body,uint32_t(&active));body.push_back(1);
    std::vector<size_t> skips;
    auto skip=[&](){body.push_back(0x75);skips.push_back(body.size());body.push_back(0);};
    skip();append(body,{0x81,0x7c,0x24,0x38});put(body,0x03e421f0);skip();
    // Preserve eax and flags. Pushing eax moves the resource group to esp+0x40.
    append(body,{0x50,0xa1});put(body,uint32_t(&environment));
    append(body,{0x39,0x44,0x24,0x40,0x58});skip();
    body.push_back(0x9d);branch(body,destination,reinterpret_cast<Byte*>(originalHeightCoordinates));
    size_t fallback=body.size();body.push_back(0x9d);branch(body,destination,stock);
    for(auto offset:skips)body[offset]=Byte(fallback-offset-1);
    Byte* entry=emit(body);Bytes replacement;branch(replacement,call,entry,0xe8);
    patches.push_back({call,Bytes(call,call+5),replacement});
}
