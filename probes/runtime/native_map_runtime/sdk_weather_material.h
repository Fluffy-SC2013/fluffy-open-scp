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
// The only SM3 pass reading sunSky.mDynamicWeather is the depth
// atmosphere composite. Work in metres in this pass, before the game's
// own transmittance, so neither the HUD nor foreground get a flat veil.
template<unsigned N,unsigned C,unsigned B>
static bool compose(const DWORD* body,DWORD (&target)[N],const DWORD (&cloudConstants)[C],
                    const DWORD (&cloudBody)[B]){
    auto out=target;
    // 64 follows the depth unpack, 169 follows (1-T), 299 precedes the
    // retail xyY->XYZ rcp(r1.y). Keep the retail sky scattering intact,
    // guard r1.y against 0 (which produces 0*+INF=NaN on strict IEEE-754
    // D3D9On12 drivers and wipes out r31.rgb via 0*NaN+r31), and composite
    // the extra layer in front: RGB = L + T_layer * RGB_native, A = T_layer * T_native.
    constexpr DWORD guardY[]={0x0300000b,0x80020001,0x80550001,0xa0aa0008}; // max r1.y, r1.y, c8.z (1/1024)
    constexpr DWORD transmit[]={0x03000005,0x80010000,0x80000000,0x80ff001f};
    constexpr DWORD color[]={
        0x04000004,0x80270800,0x80000000,0x80e40001,0x80e4001f,D3DSIO_END};
    static_assert(1+C+318+B+_countof(guardY)+
                  2*_countof(transmit)+_countof(color)<=N);
    auto emit=[&](const DWORD* p,size_t words){memcpy(out,p,words*4);out+=words;};
    *out++=0xffff0300;
    emit(cloudConstants,C);
    emit(body,64);
    emit(cloudBody,B);
    emit(body+64,169-64);
    emit(transmit,_countof(transmit));
    emit(body+169,299-169);
    emit(guardY,_countof(guardY));
    emit(body+299,318-299);
    emit(transmit,_countof(transmit));
    emit(color,_countof(color));
    return true;
}

template<unsigned N>
static bool fog(const DWORD* body,unsigned n,DWORD (&target)[N]){
    constexpr Program atmosphere[]={{323,0xac9128143a45bc3cULL}};
    if(!match(body,n,atmosphere))return false;
#ifdef OPENSCP_SCENE111
    // Both packed and aligned city shaders reach this exact identity.
    // Keep individual weather sessions and other quality levels unchanged.
    if(!sdkSelectedMaterials() && sdkFacadeTier()==3){
        #include "sdk_sky.inl"
        return compose(body,target,cloudConstants,cloudBody);
    }
#endif
    #include "sdk_clouds.inl"
    return compose(body,target,cloudConstants,cloudBody);
}

// The retail atmosphere bytecode can start at offsets 1 or 2 mod 4
// in a shader collection. Read the header and instruction boundaries
// bytewise under tryMaterial's guard. Do not relax any other material.
static unsigned packedFog(const BYTE* code,DWORD (&out)[2048],DWORD (&layer)[2048]){
    auto read=[code](unsigned index){
        DWORD word;
        memcpy(&word,code+index*sizeof(word),sizeof(word));
        return word;
    };
    if(read(0)!=0xffff0300)return 0;
    unsigned first=1;
    for(;;){
        const DWORD word=read(first);
        if((word&0xffff)!=D3DSIO_COMMENT)break;
        first+=1+((word>>16)&0x7fff);
        if(first>65536)return 0;
    }
    constexpr unsigned words=323;
    for(unsigned i=0;i<words;){
        const DWORD word=read(first+i);
        if(word==D3DSIO_END){
            if(i!=words-1)return 0;
            out[0]=0xffff0300;
            memcpy(out+1,code+first*sizeof(DWORD),words*sizeof(DWORD));
            return fog(out+1,words,layer)?words+1:0;
        }
        i+=1+((word>>24)&15);
    }
    return 0;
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
    // Immediately before the half vector, the unnormalized view and
    // reciprocal length are still live. Keep a grazing reflection even
    // when the dry asphalt specular map is black. c215.w scales the
    // response by wetness. No new texture samples or geometry passes.
    unsigned atView=0;
    while(atView+5<n && !(body[atView]==0x04000004 &&
          body[atView+3]==0x81ff0000 && body[atView+4]==0xa0e40007))
        atView+=1+((body[atView]>>24)&15);
    if(atView+5>=n)return 0;
    const DWORD fresnel[]={
        0x03000005,0x80010009,body[atView+2]-0x003a0000,0x80ff0000, // view.z
        0x03000002,0x80110009,0xa00000d8,0x8c000009,               // 1-abs(z)
        0x03000005,0x80010009,0x80000009,0xa0ff00d7};
    auto insertView=[&](unsigned count){
        auto at=out+1+atView;
        memmove(at+_countof(fresnel),at,(count-atView-1)*4);
        memcpy(at,fresnel,sizeof(fresnel));
        count+=unsigned(_countof(fresnel));
        constexpr DWORD one[]={0x05000051,0xa00f00d8,0x3f800000,0,0,0};
        memmove(out+1+_countof(one),out+1,(count-1)*4);
        memcpy(out+1,one,sizeof(one));
        return count+unsigned(_countof(one));
    };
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
            0x04000004,0x80270001,0x80e40001,0x80000009,0x80e40001,
            0x04000004,0x80270001,0x80e40001,0xa00000d7,0x80e40001,
            0x03000005,0x80280008,0x80ff0000,0xa05500d7,
            0x04000004,0x80270001,0x80ff0008,sun,0x80e40001,
            0x04000004,0x80270001,0x80ff0006,0xa0aa00d7,0x80e40001,
            0x04000004,0x80270001,0x80e40006,0xa0ff00d7,0x80e40001};
        const unsigned words=lights?29:19;
        out[0]=0xffff0300;
        memcpy(out+1,body,i*4);
        memcpy(out+1+i,gloss,words*4);
        memcpy(out+1+i+words,body+i,(n-i)*4);
        return insertView(n+words+1);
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
        0x04000004,0x80270008,0x80e40001,0x80000009,0x80e40008,  // sky reflection
        0x03000005,0x80280008,0x80ff0000,0xa05500d7,             // direct glint
        0x04000004,0x80270008,0x80ff0008,body[at-2],0x80e40008,
        0x04000004,0x80270008,0x80ff0006,0xa0aa00d7,0x80e40008,
        0x04000004,0x80270800,0x80e40006,0xa0ff00d7,0x80e40008};
    const unsigned words=lights?33:23;
    memcpy(dst,mix,words*4);
    if(!lights)dst[19]=0x80270800;
    memcpy(dst+words,body+at+4,4*(n-at-4));
    return insertView(n+1+words-4);
}

// Retail standard / forest color/depth vertex programs. r3 is the tree's original
// world-space position. Bend only the upper corners before projecting,
// leaving the ground anchor, UVs, shadow data and EA depth fix intact.
static unsigned forest(const DWORD* code,DWORD* out){
    constexpr Program trees[]={
        {243,0xeb157db2fa64d55cULL},{257,0x2e8e1863315aab49ULL},
        {263,0xd51793e8117895b2ULL},{277,0xc65e10a254962d64ULL},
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
    const bool standard=n<=277;
    const DWORD world=standard?0xa0e400c5u:0xa0e400cdu;
    unsigned at=0;
    while(at+12<n && !(body[at]==0x03000009 && body[at+3]==world))
        at+=1+((body[at]>>24)&15);
    if(at+12>=n)return 0;
    for(unsigned i=0;i<3;++i)if(body[at+4*i+2]!=0x80e40003)return 0;
    // Standard trees use their world X as a seed and r0.y as corner
    // height. Forest trees already carry a random seed. c255 carries
    // base bend XY and secondary sway XY. r10 is unused by these programs.
    const DWORD bend[]={
        0x02000013,0x8008000a,standard?0x80000003u:0x90000001u,
        0x04000004,0x8003000a,0xa0ee00ff,0x80ff000a,0xa0e400ff,  // mad r10.xy,c255.zwzw,r10.w,c255
        0x04000004,0x8003000a,0x80e4000a,standard?0x80550000u:n<400?0x80aa0001u:0x80550002u,0x80e40003,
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
