#pragma once
// The outer EA codec supplies the input size. Leave the lengthless inner
// function alone, including calls from any other consumer.
#include <emmintrin.h>
namespace refpack {
static unsigned (__stdcall *stock)(const Byte*,unsigned,Byte*,unsigned,unsigned);

static bool matches(const Byte* base){
    static const Byte pfx[]={0x8b,0x4c,0x24,0x0c,0x8b,0x54,0x24,0x04};
    static const Byte entry[]={0x56,0x8b,0x74,0x24,0x08,0x66,0x8b,0x06};
    static const Byte finish[]={0x83,0xc4,0x0c,0x5e,0xc2,0x14,0};
    return word(base+0x92f6cc)==0x94c610u &&
           !memcmp(base+0x54c610,entry,sizeof(entry)) &&
           !memcmp(base+0x54c665,finish,sizeof(finish)) &&
           base[0x54c660]==0xe8 &&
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

static unsigned __stdcall decompress(const Byte* src,unsigned bytes,Byte* dst,unsigned cap,unsigned){
    load42::Scope unpack(load42::RefPack);
    if(!src || bytes<2)return UINT_MAX;
    const unsigned hdr=(unsigned(src[0])<<8)|src[1];
    if((hdr&0x1fffu)!=0x10fbu)return UINT_MAX;
    const unsigned header=(hdr&0x8000u)?6u:5u;
    if(bytes<header)return UINT_MAX;
    unsigned size=0;
    for(unsigned i=2;i<header;++i)size=(size<<8)|src[i];
    if(!dst)return size;
    if(size>cap)return UINT_MAX;
    const Byte* s=src+header;
    bytes-=header;
    Byte* d=dst;
    const Byte* safeEnd=dst+(size>=16?size-16:0);
    unsigned left=size;
    while(bytes){
        const unsigned op=*s++;
        --bytes;
        unsigned lit=op&3u,dist=0,len=0;
        if(op<0x80){
            if(!bytes)return UINT_MAX;
            dist=((op&0x60u)<<3)+unsigned(*s++)+1u;
            --bytes;
            len=((op>>2)&7u)+3u;
        }else if(op<0xc0){
            if(bytes<2)return UINT_MAX;
            lit=s[0]>>6;
            dist=((s[0]&63u)<<8)+s[1]+1u;
            len=(op&63u)+4u;
            s+=2;bytes-=2;
        }else if(op<0xe0){
            if(bytes<3)return UINT_MAX;
            dist=((op&16u)<<12)+(unsigned(s[0])<<8)+s[1]+1u;
            len=((op&12u)<<6)+s[2]+5u;
            s+=3;bytes-=3;
        }else if(op<0xfc){
            lit=((op&31u)+1u)<<2;
        }
        if(lit>bytes || lit>left || len>left-lit || dist>size-left+lit)return UINT_MAX;
        // Like copyMatchFast, allow a short speculative suffix within
        // the declared output only. Never read past the packed input.
        if(len && bytes>=4 && left>=4){
            memcpy(d,s,4);
            s+=lit;d+=lit;
        }
        else if(lit<=3)copyLitSmall(d,s,lit);
        else {memcpy(d,s,lit);s+=lit;d+=lit;}
        bytes-=lit;
        left-=lit;
        if(op>=0xfc){if(!left)unpack.units=size;return left?UINT_MAX:size;}
        if(len){
            copyMatchFast(d,dist,len,safeEnd);
            d+=len;left-=len;
        }
    }
    return UINT_MAX;
}
}
