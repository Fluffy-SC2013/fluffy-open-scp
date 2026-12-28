#pragma once
// Called only for SDK-matched material bytecode. In the reduced building
// LODs the first fetch uses derivatives of frac(uv)*scale+offset. A seam
// moving across a pixel quad looks like a whole atlas cell per pixel.
// Keep the wrapped address and supply the continuous gradient, as in the
// high-detail texldd path. Preserve masks, samplers, alpha and light reads.
namespace atlas {
constexpr DWORD direct[]={
    0x02000013,0x802f0000,0x90e40001, // frc_pp r0,v1
    0x04000004,0x80230000,0x80e40000,0x90e40005,0x90ee0005,
    0x03000042,0x802f0001,0x80e40000,0xa0e40800
};
constexpr DWORD wall[]={
    0x02000013,0x800f0001,0x90e40000,
    0x04000004,0x800c0000,0x80440001,0x80440000,0x80e40000,
    0x03000005,0x80030000,0x80e40000,0x90e40000,
    0x03000042,0x800f0002,0x80ee0000,0xa0e40801
};
constexpr DWORD panel[]={
    0x02000013,0x800f0003,0x90e40000,
    0x04000004,0x800c0002,0x80440003,0x80440002,0x80e40002,
    0x03000005,0x80030002,0x80e40002,0x90e40000,
    0x03000042,0x800f0004,0x80ee0002,0xa0e40801,
    0x03000042,0x802f0005,0x80ee0002,0xa0e40803
};
constexpr DWORD other[]={0x03000042,0x802f0002,0x80e40000,0xa0e40802};
template<size_t N> static bool same(const DWORD* input,unsigned n,const DWORD (&pattern)[N]){
    return n>=N && !memcmp(input,pattern,sizeof(pattern));
}
static unsigned gradient(const DWORD* src,unsigned n,DWORD (&dst)[2048]){
    if(n<14 || n>2031 || src[0]!=0xffff0300 || src[n-1]!=0xffff)return 0;
    for(unsigned i=1;i+12<n;i+=1+((src[i]>>24)&15)){
        if(src[i]!=0x02000013)continue;
        const bool first=same(src+i,n-i,direct),second=same(src+i,n-i,wall);
        if(!first && !second && !same(src+i,n-i,panel))continue;
        const unsigned reads=first?(same(src+i+12,n-i-12,other)?2:1):(second?1:2);
        const unsigned at=i+(first?8:12);
        const unsigned tail=at+4*reads;
        if(tail>=n)return 0;
        memcpy(dst,src,at*4);
        unsigned j=at;
        if(first){
            // One interpolator read port. Stage v1 before multiplying by v5.
            const DWORD scaled[]={0x02000001,0x8003001a,0x90e40001,0x03000005,0x8003001a,0x80e4001a,0x90e40005};
            memcpy(dst+j,scaled,sizeof(scaled));j+=7;
        }
        const DWORD uv=first?0x8044001au:second?0x80440000u:0x80440002u;
        const DWORD derivatives[]={0x0200005b,0x8003001b,uv,0x0200005c,0x8003001c,uv};
        memcpy(dst+j,derivatives,sizeof(derivatives));j+=6;
        for(unsigned k=at;k<tail;k+=4){
            const DWORD fetch[]={0x0500005d,src[k+1],src[k+2],src[k+3],0x8044001b,0x8044001c};
            memcpy(dst+j,fetch,sizeof(fetch));j+=6;
        }
        memcpy(dst+j,src+tail,(n-tail)*4);
        return j+n-tail;
    }
    return 0;
}
}
