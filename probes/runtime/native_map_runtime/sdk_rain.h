#pragma once
#include <bcrypt.h>
#pragma comment(lib,"bcrypt.lib")

// Both 40E1C000:ABA3E948 and 61F0C000:1DD0FA88 are type 12 rain clouds.
// Their 02A907B5 effects A10671B0 and C13BFD38 own Swarm visuals 109
// and 111. Keep all four emitters in the moving, native weather volume.
namespace rain {
static bool original(Byte* data,unsigned size){
    // SimCity_App EA5118B0:40804300/01/02:622B9CD7. Only these three
    // unmodified v2 collections have the layout below. Never tune a mod
    // or a partial decode, even if it contains the same particle records.
    if(!data || (size!=1173215 && size!=1181826) ||
       memcmp(data,"\x00\x04\x00\x01\x00\x02",6))return false;
    BCRYPT_ALG_HANDLE alg=nullptr;
    if(BCryptOpenAlgorithmProvider(&alg,BCRYPT_SHA256_ALGORITHM,nullptr,0)<0)return false;
    Byte hash[32]={};
    const auto rc=BCryptHash(alg,nullptr,0,data,size,hash,sizeof(hash));
    BCryptCloseAlgorithmProvider(alg,0);
    if(rc<0)return false;
    char hex[65]={};
    for(unsigned i=0;i<32;++i)sprintf_s(hex+2*i,3,"%02x",unsigned(hash[i]));
    if(size==1173215)return !strcmp(hex,"8a65e35480bb8d8cc8e78e81f7aaabaa11c450220304995afb44c22eda3e7ee6");
    return !strcmp(hex,"517f4e00c3289cfe7774e64addb213c18d25dcc7e2a1623b32f02c4906c61189") ||
           !strcmp(hex,"56854e1b1736daa0e3c1257befd9317b7d2a6639f8ce061eb6850803b854a55a");
}

// Big-endian Swarm v2 floats, including unaligned curve keys. Offsets
// relative to each component follow sc-properties/swarm_particle.rs.
static void keys(Byte* p,std::initializer_list<float> values){
    for(float v:values){
        unsigned bits;
        memcpy(&bits,&v,4);
        bits=_byteswap_ulong(bits);
        memcpy(p,&bits,4);
        p+=4;
    }
}
// Visual 111 already starts 110 with the close rain (LOD 1..4).
// Its first record is a zero-scale placeholder model. Use the native
// Weather_Lightning child there, leaving the adjacent rain sound intact.
// Copy 113's complete neutral block, then change the type and BE index
// to nest 113 itself. No collection / array sizes or exported IDs move.
static void lightning(Byte* data,unsigned size){
    const unsigned shift=size==1173215?0:545;
    Byte* slot=data+826242+shift;
    memcpy(slot,data+827482+shift,109);
    slot[0]=0; // visual
    slot[108]=113; // 113 -> meta 8 -> 112 (light, screen, two particles)

    // Use Swarm's random emit delay and retrigger, not a screen timer.
    // Stagger newly visible cells and distribute flashes within the cloud.
    Byte* meta=data+624387;
    keys(meta+8,{.55f,.9f,0.f,3.5f,7.f,1.f,8.f});
    keys(meta+68,{-110.f,-110.f,140.f,110.f,110.f,260.f});
}
static void atmosphere(Byte* data,unsigned size){
    if(!original(data,size))return;
    lightning(data,size);
    // E345D710 / visual 67 / smoke 149. Use the same native horizontal
    // wind as rain 201. Keep the buoyancy, drag and lifetime of the plume.
    keys(data+78027+300,{1.75f});
    auto base=data+101196;  // 198, lower cloud
    auto crown=data+101641; // 199, upper cloud
    auto veil=data+102086;  // 200, distant rain sheets
    auto drops=data+102527; // 201, camera-aligned looping rain

    // A cool underside, lighter top and differential wind across the deck.
    keys(base+194,{.19f,.225f,.27f});
    keys(crown+194,{.42f,.465f,.51f});
    keys(base+268,{.32f});
    keys(crown+268,{.18f});

    // The low tier already has 300-unit sheets instead of 100. Keep
    // its budget and soften the larger overlapping billboards.
    if(size==1173215)keys(veil+170,{.32f,.235f});
    else keys(veil+170,{.40f,.29f});
    keys(veil+190,{.76f,.85f,.94f});

    // GenerateQuadInfo scales the projected streak by speed / stretch.
    // Vary the fall and width while limiting long bright tails. The
    // loop-box envelope and life curve both stay transparent at the ends.
    keys(drops+60,{330.f,455.f});
    keys(drops+126,{.54f,.32f});
    keys(drops+170,{.67f,.49f,.23f});
    keys(drops+194,{.77f,.875f,.98f});
    keys(drops+268,{1.6f,175.f}); // native global wind, gravity
    keys(drops+296,{14.f});
    keys(drops+324,{.13f,.32f,.55f,.61f,.54f,.39f,.23f,.11f});
}

// EA preload already decodes this collection here. Keep the codec and
// its length/error contract independent of the rendering profile.
static unsigned __stdcall decode(const Byte* src,unsigned bytes,Byte* dst,unsigned cap,unsigned flags){
    const unsigned size=refpack::decompress(src,bytes,dst,cap,flags);
    if(dst && (size==1173215 || size==1181826))atmosphere(dst,size);
    return size;
}
}
