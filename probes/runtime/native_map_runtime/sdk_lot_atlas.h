#pragma once
// 0469A3F7:40212004. Lot passes inline a separate copy of the triplanar
// colorCubeMap sampling code. Unlike the ground profiles these don't even
// multiply by the top-mip face inset (c18 holds a camera corner here).
namespace lotAtlas {
struct Layout {DWORD hash; unsigned words; unsigned at[4];};
// FNV-1a over the complete executable body including END, then the word
// offsets of the coords2D FRC/MAD pairs. No s5 overlay or s6/s15 lot UVs.
constexpr Layout layouts[]={
    // T0 477..483
    {0xc37200f8,786,{326,334}}, {0xc1981b6c,696,{183,191}},
    {0xe902d1e2,1080,{632,640}}, {0x28384c04,996,{868,876}},
    {0x33facd0e,993,{542,550}}, {0x729ca541,916,{788,796}},
    {0xa794db48,998,{547,555}},
    // T1 473..479. T2 reuses these bodies.
    {0x591d74f2,809,{332,340}}, {0xba77abb0,719,{189,197}},
    {0x63092d56,1199,{778,786}}, {0x3c31b214,1119,{991,999}},
    {0x724562d4,1115,{694,702}}, {0x524eff5b,1035,{907,915}},
    {0xe265b74f,1121,{700,708}},
    // T3 481..487. The first pair packs two independent scales in xy/zw.
    {0x0eaf4712,894,{328,408,435,443}}, {0x104b1abe,804,{185,273,300,308}},
    {0xb369e2c2,1284,{774,839,866,874}}, {0x4ac37062,1204,{987,1075,1102,1110}},
    {0xd6fc58f9,1194,{632,697,724,732}}, {0xcc7ccf86,1114,{897,985,1012,1020}},
    {0x123fa13f,1200,{638,703,730,738}}
};
struct Program {
    DWORD (&out)[2048];
    unsigned n=0;
    template<size_t N> void emit(const DWORD (&words)[N]){
        memcpy(out+n,words,sizeof(words));n+=unsigned(N);
    }
    // The four reserved temporaries and c222 are unused in these bodies.
    // Compute the footprint before wrapping. Match terrain_tiles.rs with
    // a one-texel floor for the retail 256-square faces.
    void gain(DWORD lane){
        const DWORD dst=0x8000001c|(0x10000u<<lane),src=0x8000001c|(lane*0x550000u);
        emit({0x0300000b,dst,src,0xa0ff00de, // max f^2, 1/256^2
              0x02000007,dst,src,0x02000006,dst,src,
              0x04000004,dst,src,0xa05500de,0xa0aa00de,
              0x02000006,dst,src}); // 1/(1+2*f)
    }
    bool tile(const DWORD* a){
        if(a[0]!=0x02000013 || a[3]!=0x04000004 || (a[2]&0xf0000000)!=0x80000000)return false;
        const DWORD mask=a[1]&0xf0000;
        const DWORD dx=0x8000001a|mask,dy=0x8000001b|mask;
        emit({0x0200005b,dx,a[2],0x0200005c,dy,a[2],
              0x03000005,dx,0x80e4001a,0x80e4001a,
              0x04000004,dx,0x80e4001b,0x80e4001b,0x80e4001a});
        // FRC destination lanes vary independently of the MAD destination.
        const DWORD pair=mask==0xc0000?2u:mask==0x60000?1u:0u;
        emit({0x03000002,0x8001001c,0x8000001a+pair*0x550000,0x8055001a+pair*0x550000});
        if(mask==0x70000)emit({0x03000002,0x8001001c,0x8000001c,0x80aa001a});
        if(mask==0xf0000){
            emit({0x03000002,0x8002001c,0x80aa001a,0x80ff001a});
            gain(1);
        }
        gain(0);
        // Turn 2*frac(t)-1 into 1-2*abs(2*frac(t/2)-1). Adjacent tiles
        // then meet continuously, so implicit derivatives stay local.
        const DWORD dst=a[4]&~0x00200000u,src=0x80e40000|(dst&31);
        emit({0x03000005,dx,a[2],0xa00000de,
              a[0],a[1]&~0x00200000u,0x80e4001a,
              a[3],dst,a[5],a[6],a[7],
              0x02000023,dst,src,
              0x04000004,dst,src,0xa15500de,0xa0aa00de,
              0x03000005,dst,src,mask==0xf0000?0x8050001cu:0x8000001cu});
        return true;
    }
};
static unsigned protect(const DWORD* body,unsigned n,DWORD (&out)[2048]){
    for(const auto& layout:layouts){
        if(n!=layout.words)continue;
        DWORD hash=2166136261u;
        const auto bytes=reinterpret_cast<const unsigned char*>(body);
        for(unsigned i=0;i<4*n;++i)hash=(hash^bytes[i])*16777619u;
        if(hash!=layout.hash || body[n-1]!=0xffff)return 0;
        Program p{out};
        p.emit({0xffff0300,0x05000051,0xa00f00de,0x3f000000,0x40000000,0x3f800000,0x37800000});
        unsigned pos=0;
        for(auto at:layout.at){
            if(!at)break;
            if(at<pos || at+8>=n || p.n+(n-pos)+96>2048)return 0;
            memcpy(out+p.n,body+pos,4*(at-pos));p.n+=at-pos;
            if(!p.tile(body+at))return 0;
            pos=at+8;
        }
        memcpy(out+p.n,body+pos,4*(n-pos));
        return p.n+n-pos;
    }
    return 0;
}
}
