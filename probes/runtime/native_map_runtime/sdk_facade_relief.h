#pragma once
// Retail 0469A3F7:40212004, building4 relief permutations only. Included
// inside contour. Match the whole retail body before reading register roles
// from the compiler's two-loop block. No shader compilation on the draw path.
namespace facadeRelief {
struct Profile { unsigned words; unsigned long long hash; };
static constexpr Profile profiles[]={
    {420,0xb2089cfbae1324f0ULL}, // 2-442
    {1268,0x8bc96a770bd8ea28ULL}, // 2-443
    {1148,0x66e9320faeba40a3ULL}, // 2-444
    {669,0x82eb9c590657803bULL}, // 2-447
    {445,0x3a3b3640b5aea30eULL}, // 2-448
    {1303,0xa88f6b6ae723e864ULL}, // 2-449
    {1186,0x86046f85fddef10dULL}, // 2-450
    {700,0xd545fd5397ba0c9bULL}, // 2-453
    {1233,0x9cfb3077b14b6227ULL}, // 2-459
    {1107,0x19ec793e692ef587ULL}, // 2-460
    {659,0x512e90cdcc8a2106ULL}, // 2-463
    {1268,0x2d65e1e517331b0dULL}, // 2-465
    {1151,0xd96ed73719cb960bULL}, // 2-466
    {690,0xef5649051d8cccdaULL}, // 2-469
    {420,0x83011987ed90a52dULL}, // 3-442
    {1268,0x6c5e01b3191b6aefULL}, // 3-443
    {1148,0x55b8e1b94690c939ULL}, // 3-444
    {669,0x4114ecdcd5252282ULL}, // 3-447
    {451,0xbfe3e0710717edf9ULL}, // 3-448
    {1303,0x26dee297ed5aa440ULL}, // 3-449
    {1186,0x4af9166ddcb0a379ULL}, // 3-450
    {700,0xc781aca77636a1f2ULL}, // 3-453
    {1233,0xe13f0a8822b99100ULL}, // 3-459
    {1107,0x2174880da4f70a83ULL}, // 3-460
    {659,0x3aa07fda5700a203ULL}, // 3-463
    {1268,0xa87de63b3a7f3b04ULL}, // 3-465
    {1145,0xc084c3c06e90ac3bULL}, // 3-466
    {690,0x7234d6d5d597709fULL}, // 3-469
};

static DWORD read(const BYTE* p){
    DWORD word;
    memcpy(&word,p,4);
    return word;
}
static unsigned match(const BYTE*& body){
    if(!body || read(body)!=0xffff0300)return 0;
    const BYTE* start=body;
    body+=4;
    while((read(body)&65535)==D3DSIO_COMMENT){
        body+=4*(1+((read(body)>>16)&32767));
        if(body-start>65536*4)return 0;
    }
    unsigned n=0;
    while(n<1303){
        const DWORD op=read(body+4*n);
        if(op==D3DSIO_END)break;
        n+=1+((op>>24)&15);
    }
    if(n>=1303)return 0;
    ++n;
    bool possible=false;
    for(const auto& profile:profiles)if(profile.words==n){possible=true;break;}
    if(!possible)return 0;
    unsigned long long hash=14695981039346656037ULL;
    for(unsigned i=0;i<4*n;++i)hash=(hash^body[i])*1099511628211ULL;
    for(const auto& profile:profiles)if(profile.words==n && profile.hash==hash)return n;
    return 0;
}

// ps_3_0. r20 holds the two unwrapped gradients, r21 the ray origin,
// r22 (front depth, front residual, back depth, back residual), r23 the
// midpoint and r24 the filtered shader map. c210=(0,1/2,1/96,epsilon).
// March common depth planes instead of starting a new cone step at each
// texel. Otherwise neighboring rays skip thin bars at different depths.
// dt = 1 / min(96, 8 + 256 * length(ds.xy * region.xy)). Aim for a
// texel or less on a 256-wide facade atlas until the grazing-angle cap.
// The budget grows continuously with travel. Sample t=0 through t=1
// inclusive, stopping at the first sign change. Four bisections and a
// safeguarded secant resolve the last interval without a visible staircase.
// Saturate only lookup addresses, never the returned UV. The original
// outsideTile test needs the overshoot.
static unsigned replaceLoops(const DWORD* loop,DWORD* output){
    const DWORD origin=loop[-7];                         // mov s.xy, tc
    const DWORD ray=loop[47];                            // mad s.xyz, ds, d, s
    const DWORD slope=loop[-10];                         // rcp dsRat
    const DWORD region=(loop[8]&0xff00ffff)|0x00e40000; // atlas scale.xy / offset.zw
    // Across all matched variants the tint/coverage map is two slots
    // before the depth/control map (s0/s2 or s1/s3).
    const DWORD sampler=loop[13],tint=sampler-2,result=loop[96];
    const DWORD code[]={
        0x02000001,0x80030015,origin,                    // r21.xy = tc
        0x02000001,0x80040015,0xa00000d2,
        0x02000001,0x800f0016,0xa00000d2,                // initialize both endpoints
        0x04000004,0x80080015,slope,0xa0aa00d3,0xa0ff00d3,
        0x02000006,0x80080015,0x80ff0015,
        0x0300000b,0x80080015,0x80ff0015,0xa0aa00d2,
        0x02010029,slope,0xa0ff00d2,                    // if_gt projected length, epsilon
        0x01000026,0xf0e40000,                           // rep i0
          0x04000004,0x80130018,ray,0x80aa0016,0x80e40015,
          0x04000004,0x80030018,0x80e40018,region,region|0x000a0000,
          0x0500005d,0x800f0018,0x80e40018,sampler,0x80440014,0x80ee0014,
          0x03000002,0x80080016,0x80000018,0x81aa0016, // h(t) - t
          0x0206002d,0x80ff0016,0xa00000d2,              // break_le residual, 0
          0x02000001,0x80030016,0x80ee0016,              // remember last outside point
          0x03000002,0x80140016,0x80aa0016,0x80ff0015,
        0x00000027,
        0x01000026,0xf0e40001,                           // rep i1
          0x03000002,0x80010017,0x80000016,0x80aa0016,
          0x03000005,0x80010017,0x80000017,0xa05500d2,
          0x04000004,0x80130018,ray,0x80000017,0x80e40015,
          0x04000004,0x80030018,0x80e40018,region,region|0x000a0000,
          0x0500005d,0x800f0018,0x80e40018,sampler,0x80440014,0x80ee0014,
          0x03000002,0x80020017,0x80000018,0x81000017,
          0x04000058,0x80030016,0x80550017,0x80e40017,0x80e40016,
          0x04000058,0x800c0016,0x80550017,0x80e40016,0x80440017,
        0x00000027,
        0x03000002,0x80010017,0x80550016,0x81ff0016,
        0x0300000b,0x80010017,0x80000017,0xa0ff00d2,
        0x02000006,0x80010017,0x80000017,
        0x03000005,0x80110017,0x80550016,0x80000017,
        0x04000012,0x80010018,0x80000017,0x80aa0016,0x80000016,

        0x0000002a,
        0x02000001,0x80010018,0xa00000d4,              // normal incidence skips tracing, still mask atlas seams
        0x0000002b,

        // The depth map contains data even in transparent padding. A
        // ray from solid brick must not reach recessed glass through
        // that padding. At the original wall plane, require the local
        // coordinate to be in the tile and covered (tint alpha >= 1/2).
        // r25.w is the signed coverage margin, r27.x the tile margin.
        0x04000004,0x80030019,ray,0xa00000d4,0x80e40015,
        0x03000002,0x8003001b,0x80e40019,0xa15500d2,
        0x0300000b,0x8001001b,0x8b00001b,0x8b55001b,
        0x03000002,0x8001001b,0xa05500d2,0x8100001b,
        0x04000004,0x80030019,0x80e40019,region,region|0x000a0000,
        0x0500005d,0x800f0019,0x80e40019,tint,0x80440014,0x80ee0014,

        // Check continuity up to two march steps inside the opening,
        // never beyond the hit. This also rejects isolated atlas bleed.
        0x04000004,0x8001001a,0xa0aa00d4,0x80ff0015,0xa00000d4,
        0x0300000a,0x8001001a,0x8000001a,0x80000018,
        0x04000004,0x8013001a,ray,0x8000001a,0x80e40015,
        0x03000002,0x80080019,0x80ff0019,0xa15500d2,
        0x0300000a,0x80080019,0x8000001b,0x80ff0019,

        // Clamp this second coverage read around the atlas tile center.
        // Allow mirrored tiles and collapse sub-3-texel spans to center.
        // Only the mask lookup is inset, never the returned coordinates.
        0x02000001,0x8001001c,0xa0ff00d4,
        0x03000002,0x8003001a,0x80e4001a,0xa15500d2,
        0x03000005,0x8003001a,0x80e4001a,region,
        0x04000004,0x8003001b,region|0x0b000000,0xa05500d2,0x8100001c,
        0x0300000b,0x8003001b,0x80e4001b,0xa00000d2,
        0x0300000a,0x8003001a,0x80e4001a,0x80e4001b,
        0x0300000b,0x8003001a,0x80e4001a,0x81e4001b,
        0x04000004,0x8003001b,region,0xa05500d2,region|0x000a0000,
        0x03000002,0x8003001a,0x80e4001a,0x80e4001b,
        0x0500005d,0x800f001a,0x80e4001a,tint,0x80440014,0x80ee0014,

        // Projecting trim may extend beyond its footprint. Allow one
        // quantization step of noise at wall depth before classifying
        // a hit as projecting. Reject via the original outsideTile path.
        0x03000002,0x8008001a,0x80ff001a,0xa15500d2,
        0x03000002,0x80010019,0xa05500d4,0x81000018,
        0x0300000b,0x80010019,0x80000019,0x80ff0019,
        0x0300000a,0x80010019,0x80000019,0x80ff001a,
        0x04000004,0x80070018,ray,0x80000018,0x80e40015,
        0x04000058,result,0x80000019,0x80e40018,0xa15500d2,
    };
    memcpy(output,code,sizeof(code));
    return sizeof(code)/4;
}

#ifdef OPENSCP_SCENE111
// Only called on the hash-matched relief-only programs. Both normal
// layouts pack r0.xyz into MRT1. v1.z is signed tangent-space eye depth.
// Reverse the normal for the underside without changing MRT0 or coverage.
static void orientNormal(DWORD (&out)[2048],unsigned& count){
    if(count<9 || count>2043)return;
    auto tail=out+count-9;
    if(tail[0]!=0x04000004 || tail[1]!=0x80070801 || tail[2]!=0x80e40000 ||
       tail[5]!=0x02000001 || tail[6]!=0x80080801 || tail[8]!=D3DSIO_END)return;
    const DWORD face[]={0x04000058,0x80070000,0x90aa0001,0x80e40000,0x81e40000};
    memmove(tail+5,tail,9*sizeof(DWORD));
    memcpy(tail,face,sizeof(face));
    count+=5;
}
#endif

static unsigned build(const DWORD* original,const DWORD* lit,unsigned count,DWORD (&out)[2048],
                      bool balanced=false){
    __try {
        auto body=reinterpret_cast<const BYTE*>(original);
        const unsigned words=match(body);
        if(!words)return 0;
        // Preserve existing SDK lighting when present. Two normal-only
        // passes per tier and packed streams have no prior lighting edit.
        DWORD raw[1304];
        if(!count){
            raw[0]=0xffff0300;
            memcpy(raw+1,body,4*words);
            lit=raw;
            count=words+1;
        }
        if(!lit || count<102 || count>1800 || lit[0]!=0xffff0300 || lit[count-1]!=0xffff)return 0;
        unsigned i0=0,i1=0,branch=0,loop=0;
        for(unsigned i=1;i<count-1;i+=1+((lit[i]>>24)&15)){
            if(i+((lit[i]>>24)&15)>=count-1)return 0;
            if(lit[i]==0x05000030){
                if(lit[i+1]==0xf00f0000)i0=i;
                if(lit[i+1]==0xf00f0001)i1=i;
            }
            if(lit[i]==0x02040029)branch=i; // if_lt cullDistanceSq, distSq
            if(lit[i]==0x01000026){loop=i;break;}
        }
        if(!i0 || !i1 || !branch || loop<20 || i0>=branch || i1>=branch || branch+12>=loop || loop+101>=count)return 0;
        auto p=lit+loop;
        if(p[-9]!=0x02000001 || p[10]!=0x0500005d || p[45]!=0x04000004 ||
           p[50]!=0x27 || p[66]!=0x01000026 || p[95]!=0x03000002 ||
           p[99]!=0x27 || p[100]!=0x2b)return 0;
        // Keep the existing i0/i1 registers. The closed interval needs at
        // most 97 samples. c211 = (1/4, 3/4, 256, 8).
        // c212 = (wall 23/255, front 22/255, steps, 1.5/256).
        const DWORD defs[]={0x05000051,0xa00f00d2,0,0x3f000000,0x3c2aaaab,0x35800000,
                            0x05000051,0xa00f00d3,0x3e800000,0x3f400000,0x43800000,0x41000000,
                            0x05000051,0xa00f00d4,0x3db8b8b9,0x3db0b0b1,0x40000000,0x3bc00000};
        constexpr unsigned added=sizeof(defs)/sizeof(DWORD);
        out[0]=*lit;
        memcpy(out+1,defs,sizeof(defs));
        memcpy(out+1+added,lit+1,(branch-1)*4);
        // Balanced halves the ray density and cap together. Include t=1
        // and preserve the wall-plane and atlas tests at both budgets.
        if(balanced){
            out[5]=0x3caaaaab;  // c210.z = 1/48
            out[11]=0x43000000; // c211.z = 128
        }
        out[i0+2+added]=balanced?49:97;
        out[i1+2+added]=balanced?3:4;
        // Mild detail bias (0.75 footprint at close range, 1 at the
        // existing distance cutoff). Leave base, interior and sky alone.
        const DWORD gradients[]={
            0x02000006,0x80010017,lit[branch+1],
            0x03000005,0x80110017,0x80000017,lit[branch+2],
            0x04000004,0x80010017,0x80000017,0xa00000d3,0xa05500d3,
            0x03000005,0x80030014,0x80000017,p[14],
            0x03000005,0x800c0014,0x80000017,(p[15]&0xff00ffff)|((p[15]&0x000f0000)*17)
        };
        unsigned j=branch+added;
        memcpy(out+j,gradients,sizeof(gradients));j+=sizeof(gradients)/4;
        memcpy(out+j,lit+branch,(loop-branch)*4);j+=loop-branch;
        j+=replaceLoops(p,out+j);
        unsigned topReads=0;
        DWORD topUV=0;
        for(unsigned i=loop+100;i<count;){
            const unsigned len=1+((lit[i]>>24)&15);
            if(i+len>count || j+len>2048)return 0;
            memcpy(out+j,lit+i,len*4);
            if(lit[i]==0x0500005d && lit[i+4]==p[14] && lit[i+5]==p[15]){
                if(!topReads)topUV=lit[i+2]; // first fetch after outsideTile = top tint
                if(lit[i+2]==topUV){
                    out[j+4]=0x80440014;
                    out[j+5]=0x80ee0014;
                    ++topReads;
                }
            }
            i+=len;j+=len;
        }
        return topReads==2 || topReads==3?j:0;
    }__except(EXCEPTION_EXECUTE_HANDLER){return 0;}
}
}
