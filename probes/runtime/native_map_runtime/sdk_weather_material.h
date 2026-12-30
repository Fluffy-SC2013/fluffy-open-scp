#pragma once
// Only stock 0469A3F7:40212004 SM3 programs. Hash the instructions after
// shader comments, just as for the existing tree depth correction.
namespace weatherMaterial {
extern "C" bool sdk_tree_depth(DWORD*,unsigned);
struct Program {unsigned count; unsigned long long hash;};
template<unsigned N>
static bool match(const DWORD* body,unsigned n,const Program (&list)[N]){
    for(const auto& p:list)if(p.count==n){
        unsigned long long hash=14695981039346656037ULL;
        auto bytes=reinterpret_cast<const BYTE*>(body);
        for(unsigned i=0;i<n*4;++i)hash=(hash^bytes[i])*1099511628211ULL;
        if(hash==p.hash)return true;
    }
    return false;
}
// networkRoadBasic, transition, emissive and futuristic surface passes.
// Never apply gloss to data views, previews, decals or deferred normals.
static unsigned road(const DWORD* body,unsigned n,DWORD* out){
    constexpr Program forward[]={
        {486,0x6c00bbd993fae2e8ULL},{542,0x2de5f3cde878faecULL},
        {562,0x701e311b4a4e19beULL},{455,0xd69d27c043fe6ab5ULL},
        {443,0x0e3aa4822d76f6a7ULL},{486,0xbafc9109bb11fe90ULL},
        {474,0x749018c1a99b9d28ULL}};
    constexpr Program deferred[]={
        {516,0x6766f521d196ffc0ULL},{572,0x6b7e2bbbfa7c8960ULL},
        {592,0xf96c4c8725c700d2ULL},{485,0xfcd4bee427ff3791ULL},
        {473,0xa0085a2adbaa1c57ULL}};
    const bool lights=match(body,n,deferred);
    if(!lights && !match(body,n,forward))return 0;
    // Future roads add animated emissive markings after lighting and
    // reuse r0.w for the mask. Adjust illumination before that handoff.
    if(n==542 || n==562 || n==572 || n==592){
        const DWORD sun=lights?0x80f40003u:0xa0e40009u;
        const DWORD lit[]={0x04000004,0x80270001,0x80ff0000,sun,
            lights?0x80e40001u:0x80f90002u};
        unsigned i=0;
        while(i+5<n && memcmp(body+i,lit,sizeof(lit)))i+=1+((body[i]>>24)&15);
        if(i+5>=n)return 0;
        i+=5;
        const DWORD gloss[]={
            0x04000004,0x80270001,0x80e40001,0xa00000d7,0x80e40001,
            0x03000005,0x80280008,0x80ff0000,0xa05500d7,
            0x04000004,0x80270001,0x80ff0008,sun,0x80e40001,
            0x04000004,0x80270001,0x80ff0006,0xa0aa00d7,0x80e40001,
            0x04000004,0x80270001,0x80e40006,0xa0ff00d7,0x80e40001};
        const unsigned words=lights?24:14;
        out[0]=0xffff0300;
        memcpy(out+1,body,i*4);
        memcpy(out+1+i,gloss,words*4);
        memcpy(out+1+i+words,body+i,(n-i)*4);
        return n+words+1;
    }
    const unsigned at=n-(body[n-5]==0x03000005?5:8);
    constexpr DWORD output[]={0x03000005,0x80270800,0x80e40000,0x80e40001};
    if(memcmp(body+at,output,sizeof(output)) || body[at-5]!=0x04000004)return 0;
    out[0]=0xffff0300;
    memcpy(out+1,body,4*at);
    DWORD* dst=out+1+at;
    // r0.rgb * r1.rgb is the original color. Retain specular map / normal
    // response in r0.w. Deferred lighting supplies local lamp RGB and its
    // specular channel in r6. Only RGB changes; preserve alpha and clip.
    const DWORD mix[]={
        0x03000005,0x80270008,0x80e40000,0x80e40001,             // mul r8.rgb,r0,r1
        0x04000004,0x80270008,0x80e40008,0xa00000d7,0x80e40008,  // wet diffuse
        0x03000005,0x80280008,0x80ff0000,0xa05500d7,             // direct glint
        0x04000004,0x80270008,0x80ff0008,body[at-2],0x80e40008,
        0x04000004,0x80270008,0x80ff0006,0xa0aa00d7,0x80e40008,
        0x04000004,0x80270800,0x80e40006,0xa0ff00d7,0x80e40008};
    const unsigned words=lights?28:18;
    memcpy(dst,mix,words*4);
    if(!lights)dst[14]=0x80270800;
    memcpy(dst+words,body+at+4,4*(n-at-4));
    return n+1+words-4;
}

// Retail forest color/depth vertex programs. r3 is the tree's original
// world-space position. Bend only the upper corners before projecting,
// leaving the ground anchor, UVs, shadow data and EA depth fix intact.
static unsigned forest(const DWORD* code,DWORD* out){
    constexpr Program trees[]={
        {364,0x518114e5871c8966ULL},{378,0x269dbc3ebdcdc168ULL},
        {384,0xdaf2598677de8515ULL},{405,0xd32074a25ce87888ULL},
        {419,0x51a6af1fb9ec6cdcULL},{425,0x0e2b72cd6a85c946ULL},
        {439,0x8b52b044615e6caaULL}};
    if(!code || (uintptr_t(code)&3) || code[0]!=0xfffe0300)return 0;
    const DWORD* body=code+1;
    while((*body&65535)==D3DSIO_COMMENT){
        body+=1+((*body>>16)&32767);
        if(body-code>65536)return 0;
    }
    unsigned n=0;
    while(n<439 && body[n]!=D3DSIO_END)n+=1+((body[n]>>24)&15);
    if(n>=439 || !match(body,++n,trees))return 0;
    unsigned at=0;
    while(at+12<n && !(body[at]==0x03000009 && body[at+3]==0xa0e400cd))
        at+=1+((body[at]>>24)&15);
    if(at+12>=n)return 0;
    for(unsigned i=0;i<3;++i)if(body[at+4*i+2]!=0x80e40003)return 0;
    // The native random seed distinguishes nearby crowns. c255 carries
    // base bend XY and secondary sway XY. r10 is unused by these programs.
    const DWORD bend[]={
        0x02000013,0x8008000a,0x90000001,                        // frc r10.w,v1.x
        0x04000004,0x8003000a,0xa0ee00ff,0x80ff000a,0xa0e400ff,  // mad r10.xy,c255.zwzw,r10.w,c255
        0x04000004,0x8003000a,0x80e4000a,n<400?0x80aa0001u:0x80550002u,0x80e40003,
        0x02000001,0x800c000a,0x80e40003};
    out[0]=code[0];
    memcpy(out+1,body,n*4);
    sdk_tree_depth(out+1,n);
    auto dst=out+at+1;
    memmove(dst+16,dst,4*(n-at));
    memcpy(dst,bend,sizeof(bend));
    for(unsigned i=0;i<3;++i)dst[16+4*i+2]=0x80e4000a;
    return n+17;
}
static bool tryForest(const DWORD* code,DWORD* out){
    __try{return forest(code,out)!=0;}
    __except(EXCEPTION_EXECUTE_HANDLER){return false;}
}
}
