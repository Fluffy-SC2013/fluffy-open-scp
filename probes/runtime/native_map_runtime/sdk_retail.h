#pragma once
#include <xmmintrin.h>
#include <float.h>
#include <atomic>
#include <chrono>
#include <intrin.h>

// Retail Win32 adapter. The SDK only borrows numeric buffers for one call.
namespace retail {
// Accept standard SSE RN-even, all exceptions masked, DAZ=0, with either
// FTZ=0 (0x1f80, Win32 default) or FTZ=1 (0x9f80, EA SimCity startup 0x44e6e9).
static inline bool supportedMxcsr(unsigned mx){return (mx&0x7fc0u)==0x1f80u;}
static inline unsigned mxcsrFtzBit(unsigned mx){return mx&0x8000u;}
struct Window { Byte data[65536]; unsigned start, end; };
static_assert(sizeof(Window)==65544 && sizeof(void*)==4);
extern "C" unsigned sdk_take_decoded(Window*,Byte*,unsigned);
extern "C" void sdk_completion_finish(unsigned);
extern "C" unsigned sdk_completion_budget(unsigned,unsigned);
extern "C" bool sdk_curve8(const unsigned*,float*,bool);
extern "C" bool sdk_clip_xy(const float*,const float*,const float*,unsigned,float*,float*,unsigned*);

static bool (__thiscall *openStream)(Byte*,void*);
static bool (__thiscall *closeStream)(Byte*);
static unsigned (__thiscall *readStream)(Byte*,Byte*,unsigned);
static void (__thiscall *pump)(void*,unsigned);
static Byte* (__cdecl *ui)();
static void (__cdecl *curve)(const float*,float,float,float*,float*,int);
static bool (__cdecl *contains)(const float*,int,const float*);
static bool (__cdecl *segment)(const float*,const float*,const float*,int,float*,float*,unsigned*);

// As with z_stream, a stream has a single owner at any instant. It can
// migrate between jobs. Never hold the registry lock across native I/O.
struct Stream {
    std::atomic<Byte*> owner{nullptr};
    bool eof;
    unsigned refill;
    Window w;
};
static Stream slots[16];
static SRWLOCK registry=SRWLOCK_INIT;
// Bind only at open. An existing menu stream must not switch to read-ahead
// mid-record. Keep unread bytes if a job outlives the terrain that opened it.
enum class Action { Find, Release, Bind };
static Stream* lookup(Byte* self,Action action) {
    // An opened stream is exclusively consumed by its owner. A release
    // store publishes initialized windows to jobs migrating across threads.
    // Only bind/release writers need to serialize slot selection.
    if(action==Action::Find) {
        // The address is stable, ownership is not. Recheck on every hit
        // so closing or migrating the stream cannot reuse a stale cursor.
        static thread_local Stream* last=nullptr;
        if(last && last->owner.load(std::memory_order_acquire)==self)return last;
        for(auto& s:slots)
            if(s.owner.load(std::memory_order_acquire)==self){last=&s;return last;}
        return nullptr;
    }
    AcquireSRWLockExclusive(&registry);
    Stream* found=nullptr;
    Stream* empty=nullptr;
    for(auto& s:slots) {
        if(s.owner==self){found=&s;break;}
        if(!s.owner && !empty)empty=&s;
    }
    if(action==Action::Bind && !found)found=empty;
    if(found && action!=Action::Find) {
        found->refill=4096;
        found->eof=false;
        found->w.start=found->w.end=0;
        found->owner.store(action==Action::Bind?self:nullptr,std::memory_order_release);
    }
    ReleaseSRWLockExclusive(&registry);
    return found;
}
static bool eaLoading;
static bool __fastcall begin(Byte* self,void*,void* source) {
    lookup(self,Action::Release);
    const auto loadingActive=[](){
        if(inSdkCity())return true;
        if(!eaLoading || !ui)return false;
        Byte* state=ui();
        return state && (word(state+0x78)!=0 ||
            (load42::enabled && state[0x76]!=0));
    };
    const bool shouldBind=loadingActive();
    const LONG receipt=ReadAcquire(&load42::generation);
    const auto start=receipt?load42::now():0;
    bool opened=openStream(self,source);
    const bool bound=opened && shouldBind && loadingActive() && lookup(self,Action::Bind);
    if(receipt){
        load42::Lock hold;
        if(receipt==load42::generation){
            ++load42::extra[load42::StreamOpen];
            ++load42::extra[!opened?load42::OpenFailure:bound?load42::Bound:load42::Missed];
            if(bound && !load42::words[load42::World])++load42::extra[load42::Early];
            load42::extra[load42::OpenTicks]+=load42::now()-start;
        }
    }
    return opened;
}
static bool readU32Fast(Byte* self,unsigned& out) {
    if(!self[0x14])return false;
    auto s=lookup(self,Action::Find);
    if(!s)return false;
    auto& w=s->w;
    if(w.start>w.end || w.end-w.start<4u)return false;
    memcpy(&out,w.data+w.start,4);
    w.start+=4u;
    if(w.start==w.end && s->eof)self[0x15]=1;
    return true;
}
static bool __fastcall finish(Byte* self,void*) {
    lookup(self,Action::Release);
    return closeStream(self);
}
static unsigned __fastcall read(Byte* self,void*,Byte* dst,unsigned n) {
    if(!self[0x14] || !n || !dst)return readStream(self,dst,n);
    auto s=lookup(self,Action::Find);
    if(!s)return readStream(self,dst,n);
    auto& w=s->w;
    // L02B O3: avoid an FFI call for the common four-byte scalar.
    // Keep byte order conversion in the game's reader above this stream.
    if(w.start<=w.end && w.end-w.start>=n){
        if(n==4)memcpy(dst,w.data+w.start,4);
        else memcpy(dst,w.data+w.start,n);
        w.start+=n;
        if(w.start==w.end && s->eof)self[0x15]=1;
        return n;
    }
    unsigned done=0;
    while(done<n) {
        if(w.start==w.end) {
            if(s->eof)break;
            if(n-done>=32768) {
                load42::Scope inflateWork(load42::Inflate);
                unsigned got=readStream(self,dst+done,n-done);
                if(got<=n-done)inflateWork.units=got;else load42::add(load42::StreamErrors);
                s->eof=self[0x15]!=0;
                return got==UINT_MAX?got:done+got;
            }
            // Native inflate retains ownership of compressed input and CRC.
            // Small metadata streams often close after one read. Grow only
            // after consuming the preceding window. Large reads go direct.
            unsigned request=(std::max)(s->refill,n-done);
            unsigned got;
            {
                load42::Scope inflateWork(load42::Inflate);
                got=readStream(self,w.data,request);
                if(got<=request)inflateWork.units=got;else load42::add(load42::StreamErrors);
            }
            if(got>request)return UINT_MAX;
            // Once sequential demand is established, use the full L02B
            // 64 KiB refill. Short metadata streams keep their small first read.
            s->refill=65536;
            s->eof=self[0x15]!=0;
            if(!got)break;
            w.start=0;w.end=got;
            self[0x15]=0; // expose EOF only when the consumer catches up
        }
        unsigned copied=sdk_take_decoded(&w,dst+done,n-done);
        if(!copied)return UINT_MAX;
        done+=copied;
        if(w.start==w.end && s->eof)self[0x15]=1;
    }
    return done;
}
#include "sdk_frame.h"
static void __fastcall complete(void* self,void*,unsigned budget) {
    bool frame=_ReturnAddress()==frameReturn;
    if(frame)frameThread=true;
    if(!inSdkCity() || publishing || updating)return pump(self,budget);
    Byte* state=ui();
    unsigned phase=0;
    if(state)memcpy(&phase,state+0x78,sizeof(phase));
    if(state && frame && load42::enabled)load42::phase(phase,state[0x76]!=0,false);
    load42::Segment completion(load42::Completion,frame);
    if(frame && budget && sdk_load_round(phase,0,0,0))
        return publishFrame(self,phase,budget);
    if(frame && !phase)releaseMeshes();
    unsigned slice=sdk_completion_budget(phase,budget);
    if(!budget || (phase!=2 && phase!=6))return pump(self,budget);
    DWORD started=GetTickCount();
    pump(self,slice);
    sdk_completion_finish(GetTickCount()-started);
}
static bool separate(const void* a,unsigned na,const void* b,unsigned nb) {
    auto x=uintptr_t(a),y=uintptr_t(b);
    return x<y ? y-x>=na : x-y>=nb;
}
static void __cdecl sample(const float* p,float length,float offset,float* dist,float* bend,int n) {
    if(!inSdkCity() || n!=8 || !p || !dist || !bend || !separate(dist,32,bend,32) ||
       !separate(p,48,dist,32) || !separate(p,48,bend,32))
        return curve(p,length,offset,dist,bend,n);
    unsigned key[15]={};
    memcpy(key,p,48);memcpy(key+12,&length,4);memcpy(key+13,&offset,4);
    unsigned short cw;
    __asm fnstcw cw
    key[14]=(unsigned(cw)<<16)|(_mm_getcsr()&0xffc0);
    float values[16]={};
    if(sdk_curve8(key,values,false)) {
        memcpy(dist,values,32);memcpy(bend,values+8,32);
        return;
    }
    curve(p,length,offset,dist,bend,n);
    memcpy(values,dist,32);memcpy(values+8,bend,32);
    sdk_curve8(key,values,true);
}
static bool valid(const void* p) {return p && !(uintptr_t(p)&3);}
// Repeat the last triangle vertex in lane 3. This adds a zero-length
// edge at the end without touching a seventh float or renumbering hits.
static __m128 lastPair(const float* poly,int n){
    if(n==4)return _mm_loadu_ps(poly+4);
    auto last=_mm_loadl_pi(_mm_setzero_ps(),reinterpret_cast<const __m64*>(poly+4));
    return _mm_movelh_ps(last,last);
}
// Four directed edges in the order (3,0),(0,1),(1,2),(2,3).
// Mask non-crossing lanes before arithmetic, keeping the scalar predicate
// and its exact subtract, multiply, divide, add sequence for the others.
static bool insideQuad(const float* poly,const float* point,int n=4){
    const auto a=_mm_loadu_ps(poly),b=lastPair(poly,n);
    const auto x=_mm_shuffle_ps(a,b,_MM_SHUFFLE(2,0,2,0));
    const auto y=_mm_shuffle_ps(a,b,_MM_SHUFFLE(3,1,3,1));
    const auto lastY=_mm_shuffle_ps(y,y,_MM_SHUFFLE(2,1,0,3));
    const auto py=_mm_set1_ps(point[1]);
    const auto hit=_mm_or_ps(_mm_and_ps(_mm_cmple_ps(y,py),_mm_cmpgt_ps(lastY,py)),
                             _mm_and_ps(_mm_cmple_ps(lastY,py),_mm_cmpgt_ps(y,py)));
    if(!_mm_movemask_ps(hit))return false;
    const auto lastX=_mm_shuffle_ps(x,x,_MM_SHUFFLE(2,1,0,3));
    const auto u=_mm_and_ps(hit,x),v=_mm_and_ps(hit,y);
    const auto dx=_mm_sub_ps(_mm_and_ps(hit,lastX),u);
    const auto dy=_mm_sub_ps(_mm_and_ps(hit,py),v);
    const auto divisor=_mm_or_ps(_mm_sub_ps(_mm_and_ps(hit,lastY),v),
                                 _mm_andnot_ps(hit,_mm_set1_ps(1.f)));
    const auto ray=_mm_add_ps(_mm_div_ps(_mm_mul_ps(dx,dy),divisor),u);
    unsigned bits=unsigned(_mm_movemask_ps(_mm_and_ps(hit,_mm_cmpgt_ps(ray,_mm_set1_ps(point[0])))));
    return ((0x6996u>>bits)&1)!=0;
}
static bool __cdecl inside(const float* poly,int n,const float* a) {
    if(n<3 || n>65536 || !valid(poly) || !valid(a))return contains(poly,n,a);
    // Only the stateless numeric operations are safe before terrainInit.
    const bool city=inSdkCity();
    if(n<=4 && ((city && n==4) || (eaLoading && ReadAcquire(&load42::generation))) &&
       supportedMxcsr(_mm_getcsr()))return insideQuad(poly,a,n);
    if(!city)return contains(poly,n,a);
    return sdk_clip_xy(a,nullptr,poly,n,nullptr,nullptr,nullptr);
}
// segment_xy, four edges at once. Fold in winding order: even a rejected
// segment exposes the partial interval, and equal hits keep the first edge.
static bool clipQuad(const float* a,const float* b,const float* poly,float* lo,float* hi,unsigned* edge,int n=4){
    *lo=0.f;
    if(a[0]==b[0] && a[1]==b[1]){
        *hi=0.f;
        return insideQuad(poly,a,n);
    }
    *hi=1.f;
    const auto p=_mm_loadu_ps(poly),q=lastPair(poly,n);
    const auto x=_mm_shuffle_ps(p,q,_MM_SHUFFLE(2,0,2,0));
    const auto y=_mm_shuffle_ps(p,q,_MM_SHUFFLE(3,1,3,1));
    const auto u=_mm_sub_ps(_mm_shuffle_ps(x,x,_MM_SHUFFLE(2,1,0,3)),x);
    const auto v=_mm_sub_ps(_mm_shuffle_ps(y,y,_MM_SHUFFLE(2,1,0,3)),y);
    const auto eps=_mm_set1_ps(1.f/65536.f);
    const auto skip=_mm_cmplt_ps(_mm_add_ps(_mm_mul_ps(v,v),_mm_mul_ps(u,u)),eps);
    const auto dx=_mm_set1_ps(b[0]-a[0]),dy=_mm_set1_ps(b[1]-a[1]);
    const auto sign=_mm_set1_ps(-0.f);
    const auto den=_mm_xor_ps(sign,_mm_sub_ps(_mm_mul_ps(dy,u),_mm_mul_ps(v,dx)));
    const auto num=_mm_sub_ps(_mm_mul_ps(_mm_sub_ps(_mm_set1_ps(a[1]),y),u),
                             _mm_mul_ps(v,_mm_sub_ps(_mm_set1_ps(a[0]),x)));
    const auto parallel=_mm_cmplt_ps(_mm_andnot_ps(sign,den),eps);
    const auto inactive=_mm_or_ps(skip,parallel);
    const auto divisor=_mm_or_ps(_mm_andnot_ps(inactive,den),_mm_and_ps(inactive,_mm_set1_ps(1.f)));
    alignas(16) float hits[4];
    _mm_store_ps(hits,_mm_div_ps(_mm_andnot_ps(inactive,num),divisor));
    const int reject=_mm_movemask_ps(_mm_andnot_ps(skip,_mm_and_ps(parallel,_mm_cmplt_ps(num,_mm_setzero_ps()))));
    const int entering=_mm_movemask_ps(_mm_cmplt_ps(den,_mm_setzero_ps()));
    const int omit=_mm_movemask_ps(inactive);
    for(unsigned i=0;i<4;++i){
        const int bit=1<<i;
        if(reject&bit)return false;
        if(omit&bit)continue;
        if(entering&bit){
            if(hits[i]>*lo){*lo=hits[i];*edge=i;}
        }else if(hits[i]<*hi)*hi=hits[i];
        if(*lo>*hi)return false;
    }
    return true;
}
static bool __cdecl clip(const float* a,const float* b,const float* poly,int n,float* lo,float* hi,unsigned* edge) {
    const bool packed=(n==3 || n==4) && eaLoading && ReadAcquire(&load42::generation) &&
                      supportedMxcsr(_mm_getcsr());
    bool ok=(packed || inSdkCity()) && n>=3 && n<=65536 && valid(a) && valid(b) && valid(poly);
    for(const void* out:{static_cast<void*>(lo),static_cast<void*>(hi),static_cast<void*>(edge)})
        ok=ok && valid(out) && separate(out,4,a,8) && separate(out,4,b,8) && separate(out,4,poly,n*8);
    if(!ok || lo==hi || !separate(lo,4,edge,4) || !separate(hi,4,edge,4))
        return segment(a,b,poly,n,lo,hi,edge);
    if(packed)return clipQuad(a,b,poly,lo,hi,edge,n);
    return sdk_clip_xy(a,b,poly,n,lo,hi,edge);
}
}
