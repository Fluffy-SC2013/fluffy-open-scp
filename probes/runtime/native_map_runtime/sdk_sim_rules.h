#pragma once
// EA Win32 simulation call sites. Only the numeric work is borrowed.
// The engine retains scheduling, ownership, capacity checks and side effects.
namespace simRules {
using city12::road_edit::range;
using city12::road_edit::Range;
using MapFn=void(__thiscall*)(Byte*,const Byte*,Byte**);
using MoodFn=int(__thiscall*)(Byte*,const Byte*,int);
using PipeFn=void(__thiscall*)(Byte*,float);
using Resolve=int(__thiscall*)(Byte*,unsigned);
static MapFn nativeMap;
static MoodFn nativeMood;
static PipeFn nativePipe;
static Resolve nativeIndex;

struct Column { unsigned data; int capacity,input,output; };
struct Span { unsigned start,count; };
static_assert(sizeof(Column)==16 && sizeof(Span)==8);
extern "C" bool sdk_rule_cells(const Column*,unsigned,unsigned,int64_t*);
extern "C" int sdk_rule_index(const Byte*,unsigned,unsigned,unsigned*);
extern "C" int sdk_rule_mood(const Byte*,unsigned,float);
extern "C" void sdk_rule_timers(const Span*,unsigned,float);

static bool cells(const Byte* mapOwner,const Byte* rule,Byte** maps){
    if(!mapOwner || !rule || !maps)return false;
    unsigned n=word(rule),ops=word(rule+4);
    if((n!=1 && n!=2 && n!=4) || ops<65536 || ops>UINT_MAX-n*12)return false;
    unsigned w=word(mapOwner+8),h=word(mapOwner+12);
    if(!w || !h || w>INT_MAX/4/h)return false;
    Column columns[4];
    for(unsigned i=0;i<n;++i){
        auto m=maps[i];
        if(!m || word(m+8)!=w || word(m+12)!=h)return false;
        Range v=range(m,16);
        if(!v.validFor(4) || v.end-v.start!=w*h*4)return false;
        for(unsigned j=0;j<i;++j)
            if(v.start<columns[j].data+w*h*4 && columns[j].data<v.end)return false;
        auto op=reinterpret_cast<const Byte*>(ops+i*12);
        columns[i]={v.start,int(word(m+4)),int(word(op+4)),int(word(op+8))};
        // EA's neg/sar/and idiom differs from max(0,input) for INT_MIN.
        if(columns[i].input==INT_MIN)return false;
    }
    int64_t delta[4];
    if(!sdk_rule_cells(columns,n,w*h,delta))return false;
    // EA 613FB0 uses ADD/ADC and tests both halves before incrementing.
    for(unsigned i=0;i<n;++i)if(delta[i]){
        uint64_t sum;
        memcpy(&sum,maps[i]+0x20,8);
        sum+=uint64_t(delta[i]);
        memcpy(maps[i]+0x20,&sum,8);
        sim16::put(maps[i]+0x28,word(maps[i]+0x28)+1);
    }
    return true;
}
static void __fastcall mapRule(Byte* mapOwner,void*,const Byte* rule,Byte** maps){
    if(!inSdkCity() || !cells(mapOwner,rule,maps))nativeMap(mapOwner,rule,maps);
}

// Replace only the two local BinRule virtual calls. Each hint is a slot
// number, never an object address, an inventory value or a script result.
static int __fastcall localIndex(Byte* scripts,unsigned key){
    auto table=reinterpret_cast<const Byte*>(word(scripts));
    auto resolve=reinterpret_cast<Resolve>(word(table+0x58));
    if(resolve!=nativeIndex || !inSdkCity())return resolve(scripts,key);
    auto v=range(scripts,0x90);
    if(!v.validFor(8) || v.end-v.start>INT_MAX)return resolve(scripts,key);
    static thread_local unsigned hints[4096];
    return sdk_rule_index(reinterpret_cast<const Byte*>(v.start),(v.end-v.start)/8,key,
                          &hints[(key*2654435769u)>>20]);
}

static float position(const Byte* p){float t;memcpy(&t,p,4);return t;}
static int __fastcall mood(Byte* self,void*,const Byte* attach,int segment){
    if(!inSdkCity() || !self || !attach || segment<0)return nativeMood(self,attach,segment);
    auto roads=reinterpret_cast<const Byte*>(word(self+0xdc));
    if(!roads)return nativeMood(self,attach,segment);
    auto segments=range(roads,0xa0);
    if(segments.start<65536 || segments.start>segments.end || segments.end>segments.limit ||
       unsigned(segment)>=(segments.end-segments.start)/80)return nativeMood(self,attach,segment);
    auto flags=range(reinterpret_cast<const Byte*>(segments.start+80u*segment),0x28);
    if(flags.start==flags.end)return 0;
    if(flags.start<65536 || flags.start>flags.end || flags.end>flags.limit || (flags.start&3))
        return nativeMood(self,attach,segment);
    auto first=reinterpret_cast<const Byte*>(flags.start);
    const float t=position(attach);
    // One flag uses the same two comparisons, in the same order as EA.
    // Avoid a bridge call and a reverse iterator for this common case.
    if(flags.end-flags.start==24 && retail::supportedMxcsr(_mm_getcsr())){
        unsigned inside=unsigned(t>position(first+8)) & unsigned(t<position(first+12));
        unsigned id=word(first+4);
        unsigned value=unsigned(id==1349573165u)+3u*(id==0x9e705c66)+2u*(id==0xea357d4c);
        return int(value*inside);
    }
    if((flags.end-flags.start)%24 || flags.end-flags.start>INT_MAX || !retail::supportedMxcsr(_mm_getcsr()))
        return nativeMood(self,attach,segment);
    return sdk_rule_mood(first,(flags.end-flags.start)/24,t);
}

// The owner can change a point's pool vector between any two calls, even
// without reallocating it. Rebuild occupancy from the current 24-byte rows.
// Compare four begin/end pairs at a time, with no load past the last pair.
static __forceinline __m128i emptyFour(const Byte* rows){
    auto pair=[](const Byte* p){
        return _mm_loadl_epi64(reinterpret_cast<const __m128i*>(p+4));
    };
    auto a=_mm_unpacklo_epi64(pair(rows),pair(rows+24));
    auto b=_mm_unpacklo_epi64(pair(rows+48),pair(rows+72));
    auto lo=_mm_castps_si128(_mm_shuffle_ps(_mm_castsi128_ps(a),_mm_castsi128_ps(b),0x88));
    auto hi=_mm_castps_si128(_mm_shuffle_ps(_mm_castsi128_ps(a),_mm_castsi128_ps(b),0xdd));
    return _mm_cmpeq_epi32(lo,hi);
}
static __forceinline unsigned occupied16(const Byte* p){
    auto a=_mm_packs_epi32(emptyFour(p),emptyFour(p+96));
    auto b=_mm_packs_epi32(emptyFour(p+192),emptyFour(p+288));
    return unsigned(_mm_movemask_epi8(_mm_packs_epi16(a,b)))^65535u;
}
static bool timers(Byte* self,float elapsed){
    auto v=range(self,0xc4);
    if(!v.validFor(24))return false;
    unsigned n=(v.end-v.start)/24;
    if(n<64 || n>1048576)return false;
    auto rows=reinterpret_cast<const Byte*>(v.start);
    unsigned dense=0;
    for(unsigned i=0;i<64;i++)dense+=word(rows+24*i+4)!=word(rows+24*i+8);
    if(dense>=48)return false;
    std::unique_ptr<Span[]> spans(new(std::nothrow) Span[n]);
    if(!spans)return false;
    unsigned used=0;
    for(unsigned i=0;i<n;i+=32){
        auto p=rows+i*24;
        unsigned mask=0;
        if(n-i>=32){
            mask=occupied16(p)|(occupied16(p+16*24)<<16);
        }else{
            for(unsigned k=0;k<n-i;++k)mask|=unsigned(word(p+k*24+4)!=word(p+k*24+8))<<k;
        }
        while(mask){
            unsigned long slot;
            _BitScanForward(&slot,mask);
            auto pool=range(p+24*slot,4);
            if(!pool.validFor(8) || pool.end-pool.start>INT_MAX)return false;
            spans[used++]={pool.start,(pool.end-pool.start)/8};
            mask&=mask-1;
        }
    }
    if(used)sdk_rule_timers(spans.get(),used,elapsed);
    return true;
}
static void __fastcall pipe(Byte* self,void*,float elapsed){
    if(!inSdkCity() || !self || !retail::supportedMxcsr(_mm_getcsr()) ||
       !_finite(elapsed) || !timers(self,elapsed))nativePipe(self,elapsed);
}

static bool matches(Byte* base,bool transport){
    auto digest=[&](unsigned begin,unsigned end){
        unsigned h=2166136261u;
        for(unsigned i=begin;i<end;i++)h=(h^base[i])*16777619u;
        return h;
    };
    auto call=[&](unsigned pos,unsigned dest){
        return base[pos]==0xe8 && target(base+pos)==base+dest;
    };
    if(transport)return call(0x347c87,0x339ec0) && call(0x347e18,0x339ec0) &&
        call(0x362563,0x359c10) && digest(0x339ec0,0x33a0b2)==0xd1649983 &&
        digest(0x359c10,0x359c80)==0x7f522f6c && word(base+0x92728c)==0x3e19999a;
    return call(0x2182cb,0x214210) && digest(0x214210,0x21432a)==0xb30e3b5f &&
        digest(0x213fb0,0x213fee)==0xfbbc0687 && digest(0x214050,0x214128)==0x144e29dd &&
        digest(0x206fe0,0x2070bb)==0x43b64a84 && digest(0x2071f0,0x20729c)==0xad4c6e9b &&
        word(base+0x920cf8)==0x5f8060 && digest(0x1f8060,0x1f80ae)==0x03c24f6d &&
        digest(0xa9d20,0xa9d5f)==0x06db1ba6;
}
static void prepare(Byte* base){
    auto replace=[&](unsigned pos,auto fn,unsigned size=5,Bytes code={}){
        auto site=base+pos;
        branch(code,site,reinterpret_cast<Byte*>(fn),0xe8);
        code.resize(size,0x90);
        patches.push_back({site,Bytes(site,site+size),code});
    };
    if(matches(base,false)){
        nativeMap=reinterpret_cast<MapFn>(base+0x214210);
        nativeIndex=reinterpret_cast<Resolve>(base+0x1f8060);
        replace(0x2182cb,mapRule);
        // Preserve the argument loads. Pass scripts and key in ECX/EDX
        // instead of pushing a key for the callee to pop.
        replace(0x207007,localIndex,12,{0x03,0xc7,0x8b,0x10}); // [eax+edi], ecx=scripts
        replace(0x20722b,localIndex,13,{0x8b,0x10,0x8b,0xcd}); // [eax], ecx=ebp
    }
    if(!trafficMode::bypass && matches(base,true)){
        nativeMood=reinterpret_cast<MoodFn>(base+0x339ec0);
        nativePipe=reinterpret_cast<PipeFn>(base+0x359c10);
        replace(0x347c87,mood);
        replace(0x347e18,mood);
        replace(0x362563,pipe);
    }
}
}
