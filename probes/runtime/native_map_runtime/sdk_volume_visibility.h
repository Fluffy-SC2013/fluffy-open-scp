#pragma once
#ifdef OPENSCP_SCENE73
#include "sdk_live_input.h"
#endif
// EA cVolumeDecalManager::DrawLayer, unit AO only. The actor volumes
// have a different owner and are deliberately outside this call site.
// Keep the original sort, material counts, asynchronous requests and
// buffer uploads. Only whole draw groups may be omitted.
namespace unitAO {
using Layer=void(__thiscall*)(Byte*,unsigned,unsigned,Byte**,void*);
using Draw=void(__cdecl*)(unsigned,unsigned,unsigned,unsigned,unsigned,unsigned,
                          unsigned,unsigned,unsigned,unsigned,unsigned,void*);
static Layer nativeLayer;
static Draw nativeDraw;
using SubDraw=void(__cdecl*)(unsigned,unsigned,unsigned,void*,unsigned,unsigned);
static SubDraw nativeSub;
static const Byte* singleMatrix;
static const Byte* singleBinding;
static Byte** graphics;
struct Context {
    Byte* manager;
    Byte* viewer;
    unsigned device,epoch;
    bool single=false;
};
static thread_local Context* activeLayer;
struct Projection {
    float clip[16];
    unsigned width,height;
    bool tiny(const float* box,const float* world)const{
        // Project all eight corners, using EA 438420's column order.
        // A near-plane crossing cannot be classified by a projected box.
        if(!(box[3]>box[0] && box[4]>box[1] && box[5]>box[2]))return false;
        // Four corners per Z plane. Preserve the two matrix products and
        // their FP32 addition order. Precombining them moves edge cases
        // across the 25 pixel limit. Never read beyond the 3x4 transform.
        const auto x=_mm_setr_ps(box[0],box[3],box[0],box[3]);
        const auto y=_mm_setr_ps(box[1],box[1],box[4],box[4]);
        const auto zero=_mm_setzero_ps();
        const auto maxFloat=_mm_set1_ps(FLT_MAX);
        __m128 u0=maxFloat,v0=maxFloat;
        __m128 u1=_mm_set1_ps(-FLT_MAX),v1=u1;
        for(unsigned i:{2u,5u}){
            const auto z=_mm_set1_ps(box[i]);
            auto transform=[](const float* m,unsigned stride,__m128 a,__m128 b,__m128 c){
                auto t=_mm_mul_ps(c,_mm_set1_ps(m[2*stride]));
                t=_mm_add_ps(t,_mm_mul_ps(b,_mm_set1_ps(m[stride])));
                t=_mm_add_ps(t,_mm_mul_ps(a,_mm_set1_ps(m[0])));
                return _mm_add_ps(t,_mm_set1_ps(m[3*stride]));
            };
            const auto a=transform(world,3,x,y,z);
            const auto b=transform(world+1,3,x,y,z);
            const auto c=transform(world+2,3,x,y,z);
            const auto w=transform(clip+3,4,a,b,c);
            const auto depth=transform(clip+2,4,a,b,c);
            auto valid=_mm_and_ps(_mm_cmpgt_ps(depth,zero),_mm_cmplt_ps(depth,w));
            valid=_mm_and_ps(valid,_mm_cmple_ps(w,maxFloat));
            if(_mm_movemask_ps(valid)!=15)return false;
            const auto u=_mm_div_ps(transform(clip,4,a,b,c),w);
            const auto v=_mm_div_ps(transform(clip+1,4,a,b,c),w);
            const auto sign=_mm_set1_ps(-0.f);
            valid=_mm_and_ps(_mm_cmple_ps(_mm_andnot_ps(sign,u),maxFloat),
                             _mm_cmple_ps(_mm_andnot_ps(sign,v),maxFloat));
            if(_mm_movemask_ps(valid)!=15)return false;
            u0=_mm_min_ps(u0,u);u1=_mm_max_ps(u1,u);
            v0=_mm_min_ps(v0,v);v1=_mm_max_ps(v1,v);
        }
        auto extent=[](__m128 lo,__m128 hi){
            lo=_mm_min_ps(lo,_mm_movehl_ps(lo,lo));
            hi=_mm_max_ps(hi,_mm_movehl_ps(hi,hi));
            lo=_mm_min_ss(lo,_mm_shuffle_ps(lo,lo,0x55));
            hi=_mm_max_ss(hi,_mm_shuffle_ps(hi,hi,0x55));
            return _mm_cvtss_f32(_mm_sub_ss(hi,lo));
        };
        const float dx=extent(u0,u1)*float(width)*0.5f,dy=extent(v0,v1)*float(height)*0.5f;
        return dx>0 && dy>0 && (dx+1)*(dy+1)<25;
    }
};
static bool omit(const Context& ctx,const Byte* sceneRoot,unsigned first,unsigned count){
    using city12::road_edit::range;
    if(!sceneRoot || !count || ctx.device!=sceneDevice::current() ||
       (ctx.device&1) || ctx.epoch!=city12::epoch() || !inSdkCity())return false;
    const auto mgr=ctx.manager;
    const auto viewer=ctx.viewer;
    Projection p{};
    p.width=word(viewer+0x2ac);p.height=word(viewer+0x2b0);
    if(!p.width || !p.height)return false;
    memcpy(p.clip,viewer+0xc0,64);
    const auto stamps=range(mgr,0x34),decals=range(mgr,0x44),transforms=range(sceneRoot,0xdc);
    const unsigned sorted=word(mgr+0x50b8),limit=word(mgr+0x50c0);
    // The sort uses reserve + raw stores. Its vector end is not a count.
    if(!stamps.validFor(4) || !decals.validFor(76) || !transforms.validFor(56) ||
       !sorted || (sorted&1) || limit<sorted || first>=65535 || count>65535-first ||
       (first+count)>(limit-sorted)/2 || (first+count)>(stamps.end-stamps.start)/4)return false;
    unsigned material=0;
    float bounds[6]={};
    for(unsigned j=0;j<count;j++){
        unsigned short slot;
        memcpy(&slot,reinterpret_cast<const Byte*>(sorted+2*(first+j)),2);
        if(slot==65535 || !stamps.has(slot,4) || !decals.has(slot,76) ||
           (word(reinterpret_cast<const Byte*>(stamps.start+4*slot))&1))return false;
        const auto row=reinterpret_cast<const Byte*>(decals.start+76*slot);
        const unsigned unit=word(row+48),resource=word(row+52);
        if(!transforms.has(unit,56) || !resource || word(row+56))return false;
        if(!j){
            material=resource;
            memcpy(bounds,reinterpret_cast<const Byte*>(material)+24,sizeof(bounds));
        }else if(resource!=material)return false;
        auto pose=reinterpret_cast<const Byte*>(transforms.start+unit*56);
        const float scale=scene::scalar(pose+16);
        float world[12];
        memcpy(world,pose+20,36);
        for(unsigned i=0;i<9;i++)world[i]*=scale;
        memcpy(world+9,pose+4,12);
        if(!p.tiny(bounds,world))return false;
    }
    return true;
}
static void __cdecl draw(unsigned type,unsigned format,unsigned vb,unsigned startVertex,
    unsigned vertexCount,unsigned ib,unsigned startIndex,unsigned indexCount,unsigned instanceVB,
    unsigned first,unsigned count,void* stats){
    auto ctx=activeLayer;
    if(ctx && !ctx->single && type==4 && !startVertex && vertexCount==8 && !startIndex && indexCount==36 &&
       instanceVB && instanceVB==word(ctx->manager+0x7508) &&
       format==word(ctx->manager+0x74fc) && vb==word(ctx->manager+0x74f8) &&
       ib==word(ctx->manager+0x74f4) && omit(*ctx,*graphics,first,count))return;
    nativeDraw(type,format,vb,startVertex,vertexCount,ib,startIndex,indexCount,instanceVB,first,count,stats);
}
// The uninstanced pass reuses a box across many units. 6FF345 is
// after conversion of this unit's world matrix, before DrawSubBuffer.
// A skipped box must not suppress its siblings or terminate their buffer.
static bool smallSingle(const Context& c,const Byte* matrix){
    if(!inSdkCity() || c.epoch!=city12::epoch() || (c.device&1) ||
       c.device!=sceneDevice::current() || !matrix)return false;
    Projection p{};
    p.width=word(c.viewer+0x2ac);p.height=word(c.viewer+0x2b0);
    if(!p.width || !p.height)return false;
    memcpy(p.clip,c.viewer+0xc0,64);
    float bounds[6],world[12];
    // 6FF0EB..6FF178 publishes minimum and reciprocal extent for
    // the material shared by the current run. Round the box outwards.
    for(unsigned i=0;i<3;i++){
        const float lo=scene::scalar(c.manager+0x7548+i*4);
        const float inv=scene::scalar(c.manager+0x7558+i*4);
        if(!std::isfinite(lo) || !std::isnormal(inv) || !(inv>0))return false;
        bounds[i]=lo;
        bounds[i+3]=std::nextafter(lo+1.f/std::nextafter(inv,0.f),FLT_MAX);
    }
    for(unsigned i=0;i<4;i++)memcpy(world+3*i,matrix+16*i,12);
    return p.tiny(bounds,world);
}
static void __cdecl single(unsigned primitive,unsigned pass,unsigned texture,void* stats,unsigned a,unsigned b){
    auto c=activeLayer;
    if(c && c->single && primitive==2 && !pass && texture && !a && !b &&
       word(singleBinding)==unsigned(singleMatrix) && smallSingle(*c,singleMatrix))return;
    nativeSub(primitive,pass,texture,stats,a,b);
}
static void __fastcall layer(Byte* sub,void*,unsigned flags,unsigned id,Byte** views,void* stats){
    struct Restore {Context* old;~Restore(){activeLayer=old;}} restore{activeLayer};
    activeLayer=nullptr;
    Context c{};
    if(((flags&15)==2 || (flags&15)==1) && inSdkCity() && views && *views && !restore.old){
        c={sub-24,*views,sceneDevice::current(),city12::epoch(),(flags&15)==1};
        activeLayer=&c;
#ifdef OPENSCP_SCENE73
        // The same viewer and mUnitTransforms used by omit(). Submit
        // only as render inputs, never retain pointers past this pass.
        if(ReadAcquire(&live73::enabled) && !(c.device&1) && graphics && *graphics){
            const auto v=city12::road_edit::range(*graphics,0xdc);
            if(v.validFor(56) && v.start)
                live73::publish(c.viewer+0xc0,reinterpret_cast<const Byte*>(v.start),(v.end-v.start)/56);
        }
#endif
    }
    nativeLayer(sub,flags,id,views,stats);
}
static bool matches(const Byte* base){
    auto dig=[&](unsigned rva,unsigned n,unsigned expected){
        unsigned v=2166136261u;
        for(unsigned i=0;i<n;i++)v=(v^base[rva+i])*16777619u;
        return v==expected;
    };
    return word(base+0x926464)==0x6ffdd0 && word(base+0x2382a1)==0xfe13f0 &&
        word(base+0xa00254)==0x3f800000 && word(base+0xa00258)==0x3f800000 &&
        word(base+0xa0025c)==0x3f800000 && dig(0x2ff000,0x383,0x2a63d531) &&
        dig(0xae660,0x50,0xf5ebab8a) && dig(0x2ffdd0,0x17c,0x724231a1) && dig(0x2fec70,0x390,0x698245c7) &&
        dig(0x2ff390,0x4a7,0x24a597e0) && dig(0x373e0,0x110,0xe0ffbb1a) &&
        dig(0x38420,0x115,0x8f7afd7f) && dig(0xa7850,0x130,0x1bef7300);
}
static void prepare(){
    graphics=reinterpret_cast<Byte**>(image+0xbe13f0);
    nativeDraw=reinterpret_cast<Draw>(image+0x373e0);
    auto site=image+0x2ff808;
    Bytes code;
    branch(code,site,reinterpret_cast<Byte*>(draw),0xe8);
    patches.push_back({site,Bytes(site,site+5),code});
    nativeSub=reinterpret_cast<SubDraw>(image+0xae660);
    singleMatrix=image+0xa68240;singleBinding=image+0xa66ff4;
    site=image+0x2ff345;code.clear();
    branch(code,site,reinterpret_cast<Byte*>(single),0xe8);
    patches.push_back({site,Bytes(site,site+5),code});
}
}
