#pragma once
// Bit-exact SSE2-accelerated EA RefPack decompressor for 0x94bef0.
// Matches 0x94bef0 header parsing, command decoding, overlap copy semantics,
// and return value while accelerating LZ77 match and literal block copies
// without ever reading past src or writing past dst + outSize.
#include <emmintrin.h>
namespace refpack {
static unsigned (__cdecl *stock)(Byte*,unsigned,const Byte*);

static bool matches(const Byte* base){
    static const Byte pfx[]={0x8b,0x4c,0x24,0x0c,0x8b,0x54,0x24,0x04};
    return base[0x54c660]==0xe8 &&
           target(const_cast<Byte*>(base)+0x54c660)==base+0x54bef0 &&
           !memcmp(base+0x54bef0,pfx,sizeof(pfx)) &&
           base[0x54c0bf]==0xc3;
}

static __forceinline void copyLitSmall(Byte*& d,const Byte*& s,unsigned lit){
    if(lit){
        d[0]=s[0];
        if(lit>1u){
            d[1]=s[1];
            if(lit>2u)d[2]=s[2];
        }
        s+=lit;d+=lit;
    }
}

static __forceinline void copyMatchFast(Byte* d,unsigned dist,unsigned len,const Byte* safeEnd){
    const Byte* src=d-dist;
    if(dist>=16u && d+len<=safeEnd){
        _mm_storeu_si128(reinterpret_cast<__m128i*>(d),
                         _mm_loadu_si128(reinterpret_cast<const __m128i*>(src)));
        if(len>16u){
            Byte* p=d+16;
            const Byte* q=src+16;
            Byte* end=d+len;
            do{
                _mm_storeu_si128(reinterpret_cast<__m128i*>(p),
                                 _mm_loadu_si128(reinterpret_cast<const __m128i*>(q)));
                p+=16;q+=16;
            }while(p<end);
        }
        return;
    }
    if(dist>=8u && d+len<=safeEnd){
        uint64_t w;
        memcpy(&w,src,8);memcpy(d,&w,8);
        if(len>8u){
            Byte* p=d+8;
            const Byte* q=src+8;
            Byte* end=d+len;
            do{
                memcpy(&w,q,8);memcpy(p,&w,8);
                p+=8;q+=8;
            }while(p<end);
        }
        return;
    }
    if(dist==1u){
        memset(d,*src,len);
        return;
    }
    if(dist>=4u && d+len<=safeEnd){
        unsigned w;
        memcpy(&w,src,4);memcpy(d,&w,4);
        if(len>4u){
            Byte* p=d+4;
            const Byte* q=src+4;
            Byte* end=d+len;
            do{
                memcpy(&w,q,4);memcpy(p,&w,4);
                p+=4;q+=4;
            }while(p<end);
        }
        return;
    }
    while(len--)*d++=*src++;
}

static unsigned __cdecl decompress(Byte* dst,unsigned dstCap,const Byte* src){
    if(!src)return 0u;
    if(!dst)return stock(dst,dstCap,src);
    const Byte* s=src;
    const unsigned hdr=(unsigned(s[0])<<8)|unsigned(s[1]);
    s+=2;
    unsigned outSize=0u;
    if(hdr&0x8000u){
        if(hdr&0x0100u)s+=4;
        outSize=(unsigned(s[0])<<24)|(unsigned(s[1])<<16)|(unsigned(s[2])<<8)|unsigned(s[3]);
        s+=4;
    }else{
        if(hdr&0x0100u)s+=3;
        outSize=(unsigned(s[0])<<16)|(unsigned(s[1])<<8)|unsigned(s[2]);
        s+=3;
    }
    if(dstCap && outSize>dstCap)return stock(dst,dstCap,src);
    Byte* d=dst;
    const Byte* safeEnd=outSize>=16u?dst+(outSize-16u):dst;
    for(;;){
        const Byte b0=*s++;
        if(!(b0&0x80u)){
            const Byte b1=*s++;
            copyLitSmall(d,s,b0&3u);
            const unsigned dist=((unsigned(b0&0x60u))<<3)+unsigned(b1)+1u;
            const unsigned mlen=((b0>>2)&7u)+3u;
            copyMatchFast(d,dist,mlen,safeEnd);
            d+=mlen;
        }else if(!(b0&0x40u)){
            const Byte b1=*s++;
            const Byte b2=*s++;
            copyLitSmall(d,s,b1>>6);
            const unsigned dist=((unsigned(b1&0x3fu))<<8)+unsigned(b2)+1u;
            const unsigned mlen=unsigned(b0&0x3fu)+4u;
            copyMatchFast(d,dist,mlen,safeEnd);
            d+=mlen;
        }else if(!(b0&0x20u)){
            const Byte b1=*s++;
            const Byte b2=*s++;
            const Byte b3=*s++;
            copyLitSmall(d,s,b0&3u);
            const unsigned dist=((unsigned(b0&0x10u))<<12)+(unsigned(b1)<<8)+unsigned(b2)+1u;
            const unsigned mlen=((unsigned(b0&0x0cu))<<6)+unsigned(b3)+5u;
            copyMatchFast(d,dist,mlen,safeEnd);
            d+=mlen;
        }else{
            const unsigned lit=(unsigned(b0&0x1fu)+1u)<<2;
            if(lit<=0x70u){
                unsigned rem=lit;
                while(rem>=16u){
                    _mm_storeu_si128(reinterpret_cast<__m128i*>(d),
                                     _mm_loadu_si128(reinterpret_cast<const __m128i*>(s)));
                    s+=16;d+=16;rem-=16u;
                }
                while(rem>=4u){
                    unsigned w;memcpy(&w,s,4);memcpy(d,&w,4);
                    s+=4;d+=4;rem-=4u;
                }
            }else{
                copyLitSmall(d,s,b0&3u);
                return outSize;
            }
        }
    }
}
}
