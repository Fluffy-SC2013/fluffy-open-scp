#pragma once
// Direct fast paths for EA::IO::ReadLine (0x8f1640), ReadUint32 (0x8f15a0),
// and WriteUint32 (0x8f18e0) to eliminate millions of 1-byte and 4-byte
// virtual calls during city loading and saving.
#include <stdlib.h>
namespace streamFast {
static bool (__cdecl *readArrayStock)(Byte*,unsigned*,unsigned,unsigned);
static unsigned (__cdecl *readLineStock)(Byte*,char*,unsigned);
static bool (__cdecl *readU32Stock)(Byte*,unsigned*,unsigned);
static bool (__cdecl *writeU32Stock)(Byte*,const unsigned*,unsigned,unsigned);

static constexpr unsigned kVtblZlibDec=0x00d05c00u;
static constexpr unsigned kVtblBuffered=0x00d357f4u;
static constexpr unsigned kVtblMem0=0x00d2cf44u;
static constexpr unsigned kVtblMem1=0x00d3c840u;
static constexpr unsigned kVtblFile0=0x00d2f418u;
static constexpr unsigned kVtblFile1=0x00d2f840u;
static constexpr unsigned kVtblFile2=0x00d315a8u;
static constexpr unsigned kVtblFile3=0x00d3c7f0u;

static bool isFileStreamVtbl(unsigned vt){
    return vt==kVtblFile0 || vt==kVtblFile1 || vt==kVtblFile2 || vt==kVtblFile3;
}
static bool isMemStreamVtbl(unsigned vt){
    return vt==kVtblMem0 || vt==kVtblMem1;
}

static bool matches(const Byte* base){
    static const Byte rlPfx[]={0x51,0x53,0x55,0x56,0x8b,0x74,0x24,0x14};
    static const Byte r32Pfx[]={0x8b,0x4c,0x24,0x04,0x8b,0x01,0x8b,0x50,0x30};
    static const Byte w32Pfx[]={0x83,0x7c,0x24,0x10,0x01,0x53,0x56,0x57};
    return base[0x05dc38]==0xe8 && target(const_cast<Byte*>(base)+0x05dc38)==base+0x4f1640 &&
           base[0x009726]==0xe8 && target(const_cast<Byte*>(base)+0x009726)==base+0x4f15a0 &&
           base[0x1ccf9c]==0xe8 && target(const_cast<Byte*>(base)+0x1ccf9c)==base+0x4f18e0 &&
           word(base+0x905c00+0x30)==0x503a10u &&
           word(base+0x9357f4+0x30)==0x92b8b0u &&
           word(base+0x92cf44+0x30)==0x920a10u &&
           word(base+0x93c840+0x30)==0x920a10u &&
           word(base+0x92f418+0x30)==0x8e9630u &&
           word(base+0x92f840+0x30)==0x8e9630u &&
           word(base+0x9315a8+0x30)==0x8e9630u &&
           word(base+0x93c7f0+0x30)==0x8e9630u &&
           !memcmp(base+0x4f1640,rlPfx,sizeof(rlPfx)) &&
           !memcmp(base+0x4f15a0,r32Pfx,sizeof(r32Pfx)) &&
           !memcmp(base+0x4f18e0,w32Pfx,sizeof(w32Pfx));
}

// ReadInt32(array) forwards to ReadUint32(array). The scalar reader has
// the same prologue, so also pin the complete read/short-read/swap body.
static bool arrayMatches(const Byte* base){
    unsigned hash=2166136261u;
    for(unsigned i=0;i<108;++i)hash=(hash^base[0x4f14c0+i])*16777619u;
    return hash==0xc532581bu;
}
static __forceinline void swapWords(Byte* dst,const Byte* src,unsigned count){
    for(unsigned i=0;i<count;++i){
        unsigned v;
        memcpy(&v,src+4*i,4);
        v=_byteswap_ulong(v);
        memcpy(dst+4*i,&v,4);
    }
}
static bool __cdecl readArray(Byte* stream,unsigned* out,unsigned count,unsigned endian){
    if(!stream || !out || count<16 || count>UINT_MAX/4 || endian==1 ||
       word(stream)!=kVtblZlibDec || !stream[0x14] || !ReadAcquire(&load42::generation))
        return readArrayStock(stream,out,count,endian);
    auto slot=retail::lookup(stream,retail::Action::Find);
    if(!slot)return readArrayStock(stream,out,count,endian);
    auto& w=slot->w;
    const unsigned bytes=count*4;
    auto dst=reinterpret_cast<Byte*>(out);
    if(w.start<=w.end && w.end-w.start>=bytes){
        // Fuse the window copy with conversion. The private window never
        // aliases the caller's map or slot storage.
        swapWords(dst,w.data+w.start,count);
        w.start+=bytes;
        if(w.start==w.end && slot->eof)stream[0x15]=1;
        return true;
    }
    // Crossing a window can short-read. Leave the entire prefix in wire
    // order on failure, as the native single Read does.
    if(retail::read(stream,nullptr,dst,bytes)!=bytes)return false;
    swapWords(dst,dst,count);
    return true;
}

static bool readMemoryU32(Byte* stream,unsigned endian,unsigned* out){
    const unsigned pos=word(stream+0x1c);
    const unsigned size=word(stream+0x14);
    if(pos>size || size-pos<4u)return false;
    const Byte* blk=reinterpret_cast<const Byte*>(word(stream+0x04));
    if(!blk)return false;
    const Byte* data=reinterpret_cast<const Byte*>(word(blk+0x08));
    if(!data)return false;
    unsigned v=word(data+pos);
    if(endian!=1u)v=_byteswap_ulong(v);
    *out=v;
    const unsigned next=pos+4u;
    memcpy(stream+0x1c,&next,4);
    return true;
}

static bool __cdecl readU32(Byte* stream,unsigned* out,unsigned endian){
    if(!stream || !out)return readU32Stock(stream,out,endian);
    const unsigned vt=word(stream);
    if(vt==kVtblZlibDec){
        unsigned v=0;
        if(retail::readU32Fast(stream,v)){
            if(endian!=1u)v=_byteswap_ulong(v);
            *out=v;
            return true;
        }
        return readU32Stock(stream,out,endian);
    }
    if(vt==kVtblBuffered){
        if(word(stream-4u)!=0u){
            const Byte state=stream[0x54];
            if(state==3u){
                Byte* inner=stream+0x0c;
                if(isMemStreamVtbl(word(inner)) && readMemoryU32(inner,endian,out))return true;
            }else if(state==0u){
                const unsigned pos=word(stream+0x4c);
                const unsigned end=word(stream+0x50);
                if(pos<=0xfffffffbu && pos+4u<=end){
                    const unsigned winOff=word(stream+0x08);
                    if(winOff<=0xfffffdffu && pos>=winOff){
                        const unsigned rel=pos-winOff;
                        if(rel<=0x1fcu){
                            const Byte* win=reinterpret_cast<const Byte*>(word(stream+0x04));
                            if(win){
                                unsigned v=word(win+rel);
                                if(endian!=1u)v=_byteswap_ulong(v);
                                *out=v;
                                const unsigned next=pos+4u;
                                memcpy(stream+0x4c,&next,4);
                                return true;
                            }
                        }
                    }
                }
            }
        }
        return readU32Stock(stream,out,endian);
    }
    if(isMemStreamVtbl(vt)){
        if(readMemoryU32(stream,endian,out))return true;
        return readU32Stock(stream,out,endian);
    }
    if(isFileStreamVtbl(vt)){
        unsigned v=0;
        bool ok=false;
        if(files::readU32Fast(stream,v,ok)){
            if(!ok)return false;
            if(endian!=1u)v=_byteswap_ulong(v);
            *out=v;
            return true;
        }
        return readU32Stock(stream,out,endian);
    }
    return readU32Stock(stream,out,endian);
}

static unsigned __cdecl readLine(Byte* stream,char* dst,unsigned cap){
    if(stream && isFileStreamVtbl(word(stream))){
        unsigned result=0;
        if(files::readLineFast(stream,dst,cap,result))return result;
    }
    return readLineStock(stream,dst,cap);
}

static bool __cdecl writeU32(Byte* stream,const unsigned* src,unsigned count,unsigned endian){
    if(!stream || !src || endian==1u || count<2u)
        return writeU32Stock(stream,src,count,endian);
    const Byte* vtbl=reinterpret_cast<const Byte*>(word(stream));
    if(!vtbl)return writeU32Stock(stream,src,count,endian);
    using WriteFn=bool (__thiscall *)(Byte*,const void*,unsigned);
    WriteFn writeFn=reinterpret_cast<WriteFn>(word(vtbl+0x38));
    if(!writeFn)return writeU32Stock(stream,src,count,endian);
    unsigned chunk[256];
    unsigned rem=count;
    while(rem){
        const unsigned n=(std::min)(rem,256u);
        for(unsigned i=0;i<n;++i)chunk[i]=_byteswap_ulong(src[i]);
        if(!writeFn(stream,chunk,n*4u))return false;
        src+=n;
        rem-=n;
    }
    return true;
}
}
