#pragma once
#include <bcrypt.h>
#pragma comment(lib,"bcrypt.lib")

// Both 40E1C000:ABA3E948 and 61F0C000:1DD0FA88 are type 12 rain clouds.
// Their 02A907B5 effects A10671B0 and C13BFD38 own Swarm visuals 109
// and 111. Keep all four emitters in the moving, native weather volume.
namespace rain {
static bool original(Byte* data,unsigned size){
    // App + the two installed OpenSCP map layouts. The latter are raw,
    // with different non-weather records. Keep the full-payload guard.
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
    constexpr const char* known[]={
        "8a65e35480bb8d8cc8e78e81f7aaabaa11c450220304995afb44c22eda3e7ee6",
        "517f4e00c3289cfe7774e64addb213c18d25dcc7e2a1623b32f02c4906c61189",
        "56854e1b1736daa0e3c1257befd9317b7d2a6639f8ce061eb6850803b854a55a",
        "8623d94f3b8ae17cb216b286f30999c9bb676657bdb08239537eaf1ee9b8f1b4",
        "c0f6718ffa8261a79b99f47fc09e7bc303739fb26c487884603c1ec7cd03f635",
        "d043cb42c580b237e0ca95f129b9e1c3b08114c5555891156e0fcc89ec41a087",
        "e367907cab918ccdadebb2392aa8093c8d2df5546479563027153a76594d9fc1",
        "835dfd683364a6c32b69291e8f533ad1590426da4760d8f855b25a2d3507a252",
        "7743b5d402601ee30809b3eeb88d340b35a2f0b9aaaeec6ce3c03f3547708a46"};
    for(auto expected:known)if(!strcmp(hex,expected))return true;
    return false;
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
// Swarm visuals 63/64. Double the life range and preroll while halving
// EA100 emission rates. Preserve the mean live count and transparent ends.
// Rain visual 109 must still clear on its original weather clock.
static void clouds(Byte* data,bool low){
    constexpr float tint[][3]={
        {.76f,.805f,.865f},{.34f,.405f,.495f},{.955f,.965f,.985f},
        {.68f,.745f,.825f},{.79f,.83f,.89f}};
    for(unsigned i=0;i<5;++i){
        auto p=data+75802+i*445;
        const float life=i==2?10.f:20.f;
        keys(p+8,{life,3*life,3*life});
        keys(p+100,{i==2?2.25f:1.125f});
        keys(p+178,{i==1?.165f:.225f});
        keys(p+194,{tint[i][0],tint[i][1],tint[i][2]});
    }
    // Visual 64 nests 63, 145 and 146. Their (rate, size, alpha)
    // triples at 0 and 6000 both end in zero, regardless of emitter rate.
    // Keep the 10000/20000 keys and do not shift the visual or its children.
    // This table precedes a second low-tier omission in the rain section.
    const unsigned first=low?808275u:808711u;
    for(unsigned i=0;i<3;++i){
        Byte* lod=data+first+157*i+65;
        keys(lod+8,{i==0?.12f:.08f});
        keys(lod+20,{i==0?.23f:.16f});
    }
    // Visual 109: retain the low tier's reduced emitter budget.
    for(auto p:{data+101196,data+101641}){
        keys(p+100,{low?4.f:13.f});
        keys(p+178,{.81f});
    }
}

// Shared building effects, not the large E345D710 pollution volume.
// Preserve the wind, lift, rate, attachment and native material animation.
static void smoke(Byte* data){
    // FAF7382D and 8250D1BD: dense warm core, cool expanding tail.
    // Reduce the original 60% size spread and repeated opacity peaks.
    auto large=data+203159;
    auto smallStack=data+203668;
    for(auto stack:{large,smallStack}){
        keys(stack+146,{.31f});
        keys(stack+190,{.62f,.68f,.59f,.46f,.325f,.19f,.092f,.035f});
        keys(stack+270,{.032f,.032f,.032f});
    }
    keys(large+134,{3.2f,12.f,31.f});
    keys(smallStack+134,{2.5f,7.5f,17.f});
    keys(large+234,{.112f,.101f,.094f, .205f,.201f,.20f, .389f,.416f,.449f});
    keys(smallStack+234,{.196f,.181f,.166f, .31f,.312f,.322f, .514f,.545f,.58f});

    // Steam 97D8E40C / D242CEE8 and small chimney 895CA8F8.
    for(auto p:{data+204177,data+204662}){
        keys(p+178,{.42f,.165f});
        keys(p+198,{.84f,.88f,.93f, .76f,.804f,.85f, .685f,.73f,.785f, .57f,.62f,.685f});
    }
    auto chimney=data+205147;
    keys(chimney+194,{.19f,.48f,.635f,.61f,.55f,.49f,.426f,.36f,
                      .305f,.247f,.193f,.147f,.103f,.065f,.035f,.014f});
    keys(chimney+270,{.289f,.277f,.261f, .395f,.401f,.41f, .54f,.58f,.619f});

    auto haze=data+78027;
    keys(haze+174,{.067f,.116f,.137f,.13f,.119f,.105f,.084f,.058f,.034f,.013f});
    keys(haze+226,{.43f,.392f,.36f});
    keys(haze+300,{1.75f});
}
static void atmosphere(Byte* data,unsigned size){
    if(!original(data,size))return;
    lightning(data,size);
    clouds(data,size==1173215);
    smoke(data);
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
