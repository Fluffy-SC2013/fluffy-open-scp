#pragma once
// Included inside contour. The retail tree impostor normal texture stores
// z pre-multiplied by coverage. A filtered fringe can have z > w or zero
// coverage. Only the tree decoder may use this correction, never picking,
// people, traffic, unpremultiplied low tiers or general depth programs.
namespace treeRelief {
struct Program {unsigned long long hash;unsigned count,rcp;};
// 0469A3F7:40212004, unique SM3 bodies in quality tiers 2 and 3.
static constexpr Program programs[]={
    {0xc5ce8795b9d6e437ULL,302,93}, // 2-269
    {0x9addf102326396b3ULL,306,177}, // 2-270
    {0x1941d09f4c62ffd2ULL,545,164}, // 2-271
    {0x13e99aa31ba4968bULL,648,173}, // 2-272
    {0xac3a9633401810deULL,502,158}, // 2-287
    {0x0cde655a004f82a0ULL,605,167}, // 2-288
    {0x76dd2f7af0e0ea19ULL,185,90}, // 2-416
    {0x6d559813de7ec7f8ULL,255,206}, // 2-417
    {0x6af53f76307dc420ULL,232,93}, // 2-418
    {0x5dc57eba69474861ULL,320,271}, // 2-419
    {0x5b4d847e885303d7ULL,302,93}, // 3-269
    {0xd24b7851ec58b5d3ULL,306,177}, // 3-270
    {0x6a131b693e67a872ULL,545,164}, // 3-271
    {0xea55c77838c2ed60ULL,648,173}, // 3-272
    {0x49fe78b9782b2ebeULL,502,158}, // 3-287
    {0x73fc8ff45aa626c0ULL,605,167}, // 3-288
    {0x502f2c25a32d14f9ULL,185,90}, // 3-416
    {0xa82c768a110f4858ULL,255,206}, // 3-417
    {0xc79d0606c669da00ULL,232,93}, // 3-418
    {0x3b15b09aabe2cfb3ULL,320,271}, // 3-419
};
static unsigned protect(const DWORD* code,DWORD (&out)[2048],unsigned patched){
    __try{
        if(!code || (uintptr_t(code)&3) || *code!=0xffff0300)return patched;
        const DWORD* body=code+1;
        while((*body&65535)==D3DSIO_COMMENT){
            body+=1+((*body>>16)&32767);
            if(body-code>65536)return patched;
        }
        unsigned n=0;
        while(n<648 && body[n]!=D3DSIO_END)n+=1+((body[n]>>24)&15);
        ++n;
        bool candidate=false;
        for(const auto& p:programs)if(p.count==n){candidate=true;break;}
        if(!candidate)return patched;
        unsigned long long hash=14695981039346656037ULL;
        auto bytes=reinterpret_cast<const BYTE*>(body);
        for(unsigned i=0;i<4*n;++i)hash=(hash^bytes[i])*1099511628211ULL;
        for(const auto& p:programs){
            if(p.count!=n || p.hash!=hash)continue;
            auto a=body+p.rcp;
            if(a[0]!=0x02000006 || a[3]!=0x04000004 ||
               (a[2]&0xffff0000)!=0x80ff0000 || a[5]!=a[2]-0x00550000)return patched;
            // The existing lighting patch can prepend DEFs. Find the same
            // instruction pair, retaining every other material instruction.
            unsigned words=patched?patched:n+1,at=1+p.rcp;
            if(words>2048-9)return patched;
            if(!patched){
                out[0]=*code;
                memcpy(out+1,body,n*4);
            }else{
                at=1;
                while(at+8<=words && memcmp(out+at,a,8*4))at+=1+((out[at]>>24)&15);
                if(at+8>words)return patched;
            }
            // The half and one constants already exist in each matched
            // program (cN.xw or cN.yw). r27 is unused in all of them.
            // cmp r27.zw, -normal.w, cN.xxxw/xyyw, normal
            // min r27.z, r27.z, r27.w
            // The original rcp/mad now see (0.5,1) at uncovered texels,
            // and the exact original pair for every 0 <= z <= w, w > 0.
            const DWORD fallback=0xa0c00000u|((a[7]&0x00550000u)?0x00100000u:0u)|(a[7]&0x7ffu);
            const DWORD fix[]={0x04000058,0x800c001b,a[2]|0x01000000u,fallback,
                               0x80e40000u|(a[2]&0x7ffu),
                               0x0300000a,0x8004001b,0x80aa001b,0x80ff001b};
            memmove(out+at+9,out+at,(words-at)*4);
            memcpy(out+at,fix,sizeof(fix));
            out[at+9+2]=0x80ff001b;
            out[at+9+5]=0x80aa001b;
            return words+9;
        }
    }__except(EXCEPTION_EXECUTE_HANDLER){return patched;}
    return patched;
}
}
