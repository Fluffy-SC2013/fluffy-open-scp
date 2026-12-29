#pragma once
// SP::cD3D9_Player consumes a variable-length stream. Collapse adjacent
// successful overwrites only. Every other opcode (including Draw, Clear,
// user jobs and playback end) is a barrier. No COM pointer escapes.
namespace postCommands {
using Play=LONG(__thiscall*)(Byte*);
static Play blit,targetSet,depthSet;
static bool valid(unsigned op,const unsigned* w,unsigned n){
    if(op==20)return n==2 && w[0]<4 && (w[0] || w[1]);
    if(op==21)return n==1;
    if(op!=18 || n<5 || !w[0] || w[n-1]>2)return false;
    // In EA each null rectangle is just one word. A present rectangle
    // has a -1 tag and four coordinates. Other retail versions differ.
    unsigned i=1;
    auto rect=[&](){
        if(i>=n)return false;
        unsigned tag=w[i++];
        if(!tag)return true;
        if(tag!=UINT_MAX || n-i<4)return false;
        i+=4;return true;
    };
    if(!rect() || i>=n || !w[i] || w[i]==w[0])return false;
    ++i;
    return rect() && i==n-1;
}
template<unsigned op> static LONG __fastcall play(Byte* player,void*){
    auto invoke=op==18?blit:op==20?targetSet:depthSet;
    if(!inSdkCity() || (sceneDevice::current()&1))return invoke(player);
    const unsigned generation=sceneDevice::current(),epoch=city12::epoch();
    auto buf=reinterpret_cast<Byte*>(word(player));
    const unsigned start=word(buf),from=word(buf+4),end=word(buf+8);
    // All three matched handlers return the device HRESULT unchanged in EAX.
    LONG result=invoke(player);
    if(result || !inSdkCity() || word(player)!=unsigned(buf) || word(buf)!=start ||
       word(buf+8)!=end || generation!=sceneDevice::current() || epoch!=city12::epoch())return result;
    unsigned cursor=word(buf+4);
    if(!start || ((start|from|end|cursor)&3) || from<=start || cursor<=from ||
       cursor>end || end-start>0x7fffffffu || word(buf+12)!=end-start+4)return result;
    const unsigned payload=cursor-from;
    const auto packet=reinterpret_cast<const unsigned*>(from-4);
    if(payload>52 || packet[0]!=op || !valid(op,packet+1,payload/4))return result;
    const unsigned bytes=payload+4;
    while(end-cursor>=bytes && word(reinterpret_cast<const Byte*>(cursor))==op &&
          !memcmp(packet,reinterpret_cast<const void*>(cursor),bytes))cursor+=bytes;
    memcpy(buf+4,&cursor,4);
    return result;
}
static bool matches(const Byte* base){
    auto dig=[&](unsigned rva,unsigned n,unsigned expected){
        unsigned h=2166136261u;
        for(unsigned i=0;i<n;i++)h=(h^base[rva+i])*16777619u;
        return h==expected;
    };
    return word(base+0x9e5680)==0x47a7a0 && word(base+0x9e5688)==0x47a880 &&
        word(base+0x9e568c)==0x47a8b0 && dig(0x7a520,0x42,0xd2240a1f) &&
        dig(0x4c3e0,0x170,0xfead85d0) && dig(0x4c620,0x76,0xa85f53e6) &&
        dig(0x7a7a0,0x81,0x52c1e6c8) && dig(0x7a880,0x21,0xc0c746cc) &&
        dig(0x7a8b0,0x1f,0x40f2078f);
}
}
