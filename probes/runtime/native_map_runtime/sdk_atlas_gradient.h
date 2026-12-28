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
// Verify scratch temp registers r26..r28 are unreferenced by the source shader.
static bool scratchFree(const DWORD* src,unsigned n){
    for(unsigned i=1;i+1<n;){
        const DWORD op=src[i];
        const unsigned count=(op>>24)&15u;
        if(i+1+count>=n)return false;
        const unsigned opcode=op&0xffffu;
        if(opcode!=0x001fu && opcode!=0x0051u && opcode!=0xfffeu){
            for(unsigned k=1;k<=count;++k){
                const DWORD tok=src[i+k];
                const unsigned regType=((tok>>28)&7u)|((tok>>8)&0x18u);
                const unsigned regNum=tok&0x7ffu;
                if(regType==0u && regNum>=26u && regNum<=28u)return false;
            }
        }
        i+=1+count;
    }
    return true;
}
static unsigned gradient(const DWORD* src,unsigned n,DWORD (&dst)[2048]){
    if(n<14 || n>2031 || src[0]!=0xffff0300 || src[n-1]!=0xffff)return 0;
    if(!scratchFree(src,n))return 0;
    unsigned j=1,rewrote=0;
    dst[0]=src[0];
    for(unsigned i=1;i<n;){
        if(src[i]==0x02000013 && i+12<n){
            const bool first=same(src+i,n-i,direct),second=same(src+i,n-i,wall);
            if(first || second || same(src+i,n-i,panel)){
                const unsigned reads=first?(same(src+i+12,n-i-12,other)?2:1):(second?1:2);
                const unsigned prefix=first?8u:12u;
                const unsigned at=i+prefix;
                const unsigned tail=at+4u*reads;
                const unsigned emit=prefix+(first?7u:0u)+6u+6u*reads;
                if(tail>=n || j+emit+(n-tail)>2048u)return 0;
                memcpy(dst+j,src+i,prefix*4u);
                j+=prefix;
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
                i=tail;
                ++rewrote;
                continue;
            }
        }
        const unsigned step=(src[i]==0xffffu)?1u:(1u+((src[i]>>24)&15u));
        if(i+step>n || j+step>2048u)return 0;
        memcpy(dst+j,src+i,step*4u);
        i+=step;j+=step;
    }
    return rewrote?j:0;
}
}
