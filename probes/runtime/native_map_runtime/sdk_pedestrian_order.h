#pragma once
#ifdef OPENSCP_TRAFFIC64
// The two local sorts inside EA's fidelity update. Keep the actual budget,
// movement, reattachment and transaction decisions with the native owner.
namespace pedestrian49 {
using Sort=void(__cdecl*)(Byte*,Byte*,unsigned);
static Sort rankNative,restoreNative;
extern "C" unsigned sdk_pedestrian_order(Byte*,unsigned,Sort,unsigned,unsigned*);

static bool matches(const Byte* base){
    auto digest=[&](unsigned begin,unsigned end){
        unsigned h=2166136261u;
        for(unsigned i=begin;i<end;i++)h=(h^base[i])*16777619u;
        return h;
    };
    return digest(0x346480,0x3469b0)==0x29ac18e0 &&
           digest(0x344a30,0x344b70)==0xf630c831 &&
           digest(0x342950,0x342a50)==0x9ba5c9d9 &&
           digest(0x3371f0,0x337410)==0x349a1e50 &&
           digest(0x340680,0x340800)==0xbbeab7f7;
}

template<bool Rank>
static void __cdecl order(Byte* first,Byte* last,unsigned compare){
    auto native=Rank?rankNative:restoreNative;
    auto frame=traffic37::settlement::activeUpdate;
    auto bytes=unsigned(last)-unsigned(first);
    if(!frame || frame->phase!=traffic37::settlement::Walking ||
       !first || unsigned(last)<unsigned(first) || (bytes&15) || !retail::supportedMxcsr(_mm_getcsr()))
        return native(first,last,compare);
    const unsigned n=bytes/16;
    auto begin=load42::now();
    unsigned context[6]={frame->ordinal,city12::routeEpoch()};
    auto status=sdk_pedestrian_order(first,n,Rank?native:nullptr,compare,context);
    for(unsigned i=0;i<4;i++)frame->walking[12+i]+=context[2+i];
    if(!status)native(first,last,compare);
    auto ticks=load42::now()-begin;
    auto stats=frame->walking+(Rank?0:5);
    ++stats[0];stats[1]+=n;stats[3]+=ticks;
    if(status==2){++stats[2];stats[4]+=ticks;}
}
}
#endif
