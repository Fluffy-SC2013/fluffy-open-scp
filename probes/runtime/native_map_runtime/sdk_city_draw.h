#pragma once
#include "sdk_quad_upload.h"
namespace city12 {
// cGlobalShadowRenderer::update. Reuse only unchanged projection inputs.
// The engine still owns the pass, shadow texture, and constant publication.
extern "C" unsigned sdk_shadow_period(unsigned);
using Shadow=void(__thiscall*)(Byte*,Byte*,unsigned,unsigned,unsigned,unsigned);
static Shadow shadowStock;
static void (__cdecl *publish)(unsigned,Byte*,unsigned);
static Byte* shadowMatrix;
// 79EEDF gets the viewport from the input viewer. 79F3EF converts
// argument five (cascade section) to a float and publishes it at +90.
static bool shadowLayout(const Byte* base){
    auto digest=[&](unsigned start,unsigned length){
        unsigned hash=2166136261u;
        for(unsigned i=0;i<length;++i)hash=(hash^base[start+i])*16777619u;
        return hash;
    };
    return digest(0x39eb40,0x901)==0x2b0b7775 && digest(0x380e0,0x3c)==0xb74d78fc &&
           digest(0x37d80,10)==0xbbf31a8f && digest(0x392b0,0x1bb)==0xf15a28ed &&
           digest(0x39e3a0,0x18)==0x5b044767 && digest(0x3ac40,0x2ab)==0x23317246 &&
           digest(0x38540,0x6c)==0xf7cc9d88;
}

// Per-cascade shadow precision (B1) and main-camera caster-culling decoupling (B2):
// - Retail Ultra sets numShadowCascades=3, selecting [256, 512, 2048] m and skipping
//   the built-in 128 m cascade, while BeginRender hardcodes D3DRS_DEPTHBIAS=0.001 and
//   SLOPESCALEDEPTHBIAS=2.0 (1.73..13.8 m world bias at low sun).
// - cSimpleMeshWorld::Update (0x81e820) culls instances outside MAIN_CAMERA frustum
//   before RebuildDrawSet, dropping up-sun off-screen shadow casters on pure rotation.
namespace shadowTune {
extern "C" unsigned sdkFacadeTier();
constexpr unsigned cascadeCountCall=0x2643b3;
constexpr unsigned detailLayerCall=0x264531;
constexpr unsigned beginRenderEntry=0x39e3c0;
constexpr unsigned meshFrustumCall=0x41e8a4;
constexpr float casterKeepRadius=512.f;

static thread_local float activeRadius=0.f;
static thread_local unsigned activeIndex=0;

using CascadeCountFn=int(__thiscall*)(Byte*,unsigned);
using RenderManagerFn=Byte*(__cdecl*)();
using BeginRenderFn=void(__thiscall*)(Byte*,unsigned,unsigned,unsigned);
using FrustumSphereFn=unsigned(__thiscall*)(Byte*,const float*,float);

static CascadeCountFn stockCascadeCount=nullptr;
static RenderManagerFn stockRenderManager=nullptr;
static BeginRenderFn stockBeginRender=nullptr;
static FrustumSphereFn stockFrustumSphere=nullptr;
static Byte* retailImage=nullptr;

struct BiasPair { float depthBias; float slopeBias; };
static inline BiasPair biasForRadius(float radius){
    if(radius<=160.f)return {0.00025f,1.10f}; // C0: 128 m (zFar=512 m)
    if(radius<=320.f)return {0.00030f,1.35f}; // C1: 256 m (zFar=1024 m)
    if(radius<=768.f)return {0.00040f,1.60f}; // C2: 512 m (zFar=2048 m)
    return {0.00060f,1.85f};                  // C3: 2048 m (zFar=8192 m)
}

static bool matches(const Byte* base){
    auto digest=[&](unsigned start,unsigned length){
        unsigned hash=2166136261u;
        for(unsigned i=0;i<length;++i)hash=(hash^base[start+i])*16777619u;
        return hash;
    };
    return digest(0x2643a4,0x192)==0x3162fc44u &&
           digest(beginRenderEntry,0xb9)==0xcb21c252u &&
           digest(0x41e820,0xa7)==0x0c010029u &&
           base[cascadeCountCall]==0xe8 && target(const_cast<Byte*>(base+cascadeCountCall))==base+0x009090 &&
           base[detailLayerCall]==0xe8 && target(const_cast<Byte*>(base+detailLayerCall))==base+0x005cd0 &&
           base[meshFrustumCall]==0xe8 && target(const_cast<Byte*>(base+meshFrustumCall))==base+0x0ac290;
}

static int __fastcall cascadeCount(Byte* cfg,void*,unsigned propId){
    const int n=stockCascadeCount(cfg,propId);
    if(propId==0x0dd9de09u && n==3 && inSdkCity() && sdkFacadeTier()==3 &&
       !sdk_va::envFlag("OPENSCP_DISABLE_SHADOW_TUNING"))
        return 4;
    return n;
}

static Byte* __cdecl enableDetailShadow(){
    Byte* rm=stockRenderManager();
    // With 4 cascades [128, 256, 512, 2048], keep detail shadow sub-layer
    // 0xb1e9e2d6 active on C1 (256 m) as well as C0 (128 m).
    if(rm && inSdkCity() && sdkFacadeTier()==3 &&
       !sdk_va::envFlag("OPENSCP_DISABLE_SHADOW_TUNING") &&
       activeIndex>0 && activeRadius>0.f && activeRadius<=260.f){
        auto vtbl=reinterpret_cast<void**>(word(rm));
        if(vtbl){
            using EnableLayerFn=void(__thiscall*)(Byte*,unsigned,unsigned);
            auto enableLayer=reinterpret_cast<EnableLayerFn>(vtbl[0x90/4]);
            if(enableLayer)enableLayer(rm,0xb1e9e2d6u,1u);
        }
    }
    return rm;
}

static void __fastcall beginRender(Byte* self,void*,unsigned p0,unsigned p1,unsigned p2){
    stockBeginRender(self,p0,p1,p2);
    if(!retailImage || !inSdkCity() || sdkFacadeTier()!=3 ||
       sdk_va::envFlag("OPENSCP_DISABLE_SHADOW_TUNING") || !(activeRadius>0.f))return;
    const auto pair=biasForRadius(activeRadius);
    DWORD depthBits=0,slopeBits=0;
    memcpy(&depthBits,&pair.depthBias,4);
    memcpy(&slopeBits,&pair.slopeBias,4);
    // Retail shadow render-state shadow cache: RS 195 (0xe6809c), RS 175 (0xe6804c),
    // dirty mask word (0xe680ec, bits 0x10000100).
    auto* dirty=reinterpret_cast<DWORD*>(retailImage+0xa680ec);
    auto* slope=reinterpret_cast<DWORD*>(retailImage+0xa6804c);
    auto* depth=reinterpret_cast<DWORD*>(retailImage+0xa6809c);
    *dirty|=0x10000100u;
    *slope=slopeBits;
    *depth=depthBits;
}

static inline bool keepShadowCaster(const float camPos[3],const float center[3],float radius){
    const float dx=center[0]-camPos[0],dy=center[1]-camPos[1],dz=center[2]-camPos[2];
    const float limit=casterKeepRadius+(radius>0.f?radius:0.f);
    return dx*dx+dy*dy+dz*dz<=limit*limit;
}

static unsigned __fastcall meshFrustumKeep(Byte* frustum,void*,const float* center,float radius){
    unsigned res=stockFrustumSphere(frustum,center,radius);
    if((res&0x40u) && frustum && center && inSdkCity() && sdkFacadeTier()==3 &&
       !sdk_va::envFlag("OPENSCP_DISABLE_SHADOW_TUNING")){
        // cSimpleMeshWorld::Update passes frustum = MAIN_CAMERA + 0x180;
        // MAIN_CAMERA + 0x30 (frustum - 0x150) is world eye position (verified at 0x438540).
        const auto* camPos=reinterpret_cast<const float*>(frustum-0x150);
        if(keepShadowCaster(camPos,center,radius))res&=~0x40u;
    }
    return res;
}

static void prepare(Byte* base){
    if(!base || !matches(base))return;
    retailImage=base;
    stockCascadeCount=reinterpret_cast<CascadeCountFn>(base+0x009090);
    stockRenderManager=reinterpret_cast<RenderManagerFn>(base+0x005cd0);
    stockFrustumSphere=reinterpret_cast<FrustumSphereFn>(base+0x0ac290);
    auto patchCall=[&](unsigned offset,void* fn){
        auto site=base+offset;
        Bytes code;
        branch(code,site,reinterpret_cast<Byte*>(fn),0xe8);
        patches.push_back({site,Bytes(site,site+5),code});
    };
    patchCall(cascadeCountCall,reinterpret_cast<void*>(&cascadeCount));
    patchCall(detailLayerCall,reinterpret_cast<void*>(&enableDetailShadow));
    patchCall(meshFrustumCall,reinterpret_cast<void*>(&meshFrustumKeep));
    auto entry=base+beginRenderEntry;
    expect(entry,{0x83,0xec,0x10,0x83,0x79,0x4c,0x00});
    stockBeginRender=reinterpret_cast<BeginRenderFn>(trampoline(entry,7));
    patch(entry,7,reinterpret_cast<Byte*>(beginRender));
}
}

struct ShadowKey {
    unsigned renderer,view,epoch,params[4],viewport,device;
    Byte camera[64],settings[28],direction[12],matrix[64],projection[64],published[20];
    Byte inverse[64],clipRect[20],frustum[44];
    // 79E3A0 -> 43AC40 also transfers the view, render attachments and
    // auxiliary clip parameters. A camera can keep its address on resize.
    Byte source[0x44],attachments[0x88],output[0x44],basis[64],targets[0x90];

};
static void __fastcall shadow(Byte* obj,void*,Byte* view,unsigned a,unsigned b,unsigned c,unsigned d){
    float radius=0.f;
    memcpy(&radius,&c,4);
    shadowTune::activeRadius=radius;
    shadowTune::activeIndex=d;
    struct Slot { ShadowKey saved; unsigned left; };
    struct Owner { unsigned renderer; Slot sections[4]; };
    static thread_local Owner owners[4];
    static thread_local unsigned next;
    auto camera=reinterpret_cast<Byte*>(word(obj+0x4c));
    const unsigned device=sceneDevice::current();
    auto viewport=view && camera && d<4 && !(device&1) && inSdkCity()
        ?reinterpret_cast<Byte*>(word(view+0x2a4)):nullptr;
    unsigned width=viewport?word(viewport+0x80)&65535:0;
    unsigned height=viewport?word(viewport+0x84)&65535:0;
    if(!width || !height){
        for(auto& item:owners)for(auto& slot:item.sections)slot.left=0;
        return shadowStock(obj,view,a,b,c,d);
    }
    Owner* group=nullptr;
    for(auto& item:owners)if(item.renderer==unsigned(obj)){group=&item;break;}
    if(!group){
        group=&owners[next++%4];
        group->renderer=unsigned(obj);
        for(auto& slot:group->sections)slot.left=0;
    }
    auto& entry=group->sections[d];
    auto& saved=entry.saved;
    auto& left=entry.left;
    ShadowKey key={unsigned(obj),unsigned(view),epoch(),{a,b,c,d},unsigned(viewport),device};
    memcpy(key.camera,view,64);
    memcpy(key.inverse,view+0x100,64);
    memcpy(key.clipRect,viewport+0x74,20);
    memcpy(key.direction,obj+0x19c,12);
    memcpy(key.source,view+0x270,sizeof(key.source));
    memcpy(key.attachments,viewport,sizeof(key.attachments));
    auto outputs=[&](){
        memcpy(key.settings,obj+0x44,28);
        memcpy(key.output,camera+0x270,sizeof(key.output));
        memcpy(key.basis,camera,sizeof(key.basis));
        auto port=reinterpret_cast<Byte*>(word(camera+0x2a4));
        if(port)memcpy(key.targets,port,sizeof(key.targets));
        else memset(key.targets,0,sizeof(key.targets));
        memcpy(key.matrix,shadowMatrix,64);
        memcpy(key.projection,camera+0xc0,64);
        memcpy(key.published,obj+0x80,20);
        memcpy(key.frustum,obj+0x124,44);
    };
    outputs();
    if(left && !memcmp(&key,&saved,sizeof(key))){
        --left;
        publish(0x223,obj+0x80,1);
        return;
    }
    // Re-phase all four sections after motion or an auxiliary target
    // change. A changed key always refreshes immediately, including slow
    // pans and a one-bit change of sun direction. Auxiliary cadence is 1.
    const bool restart=memcmp(&key,&saved,sizeof(key))!=0;
    left=0;
    shadowStock(obj,view,a,b,c,d);
    if(unsigned(camera)!=word(obj+0x4c))return;
    // A non-first section consumes the previous frustum and near corner.
    // Never treat its new output as if it were the preceding input.
    if(!(a&255) && (memcmp(key.frustum,obj+0x124,16) ||
                   memcmp(key.frustum+32,obj+0x144,12)))return;
    outputs();
    saved=key;
    const unsigned period=sdk_shadow_period((std::max)(width,height));
    const unsigned offset=restart?(unsigned(group-owners)+d)%4:0;
    left=period>offset?period-offset-1:0;
}

struct Particle {
    float xyz[3],size;
    unsigned color;
    float angle;
    uint64_t mask;
    int previous;
};
struct Batch {unsigned* dst;unsigned count;};
struct Job {
    float* pos;float* axis;float* size;unsigned* color;
    float scale;unsigned bins,reserved,total,cursor;
    float* thresholds;int previous;int* ids;
    uint64_t* masks;unsigned pad;uint64_t remaining,filter;
    unsigned stride,blocks;
};
static_assert(sizeof(Particle)==40 && sizeof(Job)==0x50 && offsetof(Job,remaining)==0x38);
extern "C" unsigned sdk_particle_group(Particle*,unsigned,const int*,unsigned*,unsigned);
static_assert(sizeof(Batch)==8 && offsetof(Batch,count)==4);
extern "C" unsigned sdk_particle_spans(Particle*,unsigned,const int*,const Batch*,unsigned,unsigned);
static bool (__thiscall *particleStock)(Byte*,void*);
static float direction(const Job& j,unsigned i){
    float x=j.axis[3*i],y=j.axis[3*i+1];
    float t=y/(y*y+x*x+0.00001f)+1.f;
    if(x<0)t=-t;
    unsigned low=0,high=j.bins;
    while(low<high){
        unsigned mid=low+(high-low)/2;
        if(t>j.thresholds[mid])low=mid+1;else high=mid;
    }
    return low==j.bins?0.f:float(low);
}
// For the common 15 sorted boundaries the four binary-search decisions
// are exactly the count of thresholds strictly below t. Use overlapping
// loads so even the final vector stays within the 15-element array.
static bool orderedBins(const Job& j){
    if(j.bins!=15 || j.total-j.cursor<32)return false;
    for(unsigned i=1;i<15;i++)if(!(j.thresholds[i-1]<=j.thresholds[i]))return false;
    return true;
}
static float direction15(const Job& j,unsigned i){
    float x=j.axis[3*i],y=j.axis[3*i+1];
    float t=y/(y*y+x*x+0.00001f)+1.f;
    if(x<0)t=-t;
    auto sample=_mm_set1_ps(t);
    auto mask=[&](unsigned at){
        return unsigned(_mm_movemask_ps(_mm_cmplt_ps(_mm_loadu_ps(j.thresholds+at),sample)));
    };
    unsigned below=mask(0)|(mask(4)<<4)|(mask(8)<<8)|(mask(11)<<11);
    unsigned long first;
    _BitScanForward(&first,~below);
    return first==15?0.f:float(first);
}
// Count only until the current destination is full. Never gather a
// following source past the last writable quad, even on a split mask.
static unsigned reserveQuads(uint64_t mask,unsigned room){
    while(mask && room){mask&=mask-1;--room;}
    return room;
}
static bool particles(Job& j,Batch* batches){
    if(!j.blocks || j.blocks>1024 || j.stride!=36 || j.cursor>j.total || j.total>1048576 ||
       !j.pos || !j.axis || !j.size || !j.color || !j.thresholds || !j.ids || !j.masks ||
       !j.bins || j.bins>1024 || (unsigned(j.ids)&3))return false;
    unsigned room=0,limit=0;
    for(unsigned b=0;b<j.blocks;++b){
        if(!batches[b].dst || (unsigned(batches[b].dst)&3) || batches[b].count>2046)return false;
        room+=batches[b].count;
        if(batches[b].count)limit=b+1;
    }
    const bool sorted=orderedBins(j);
    unsigned block=0,offset=0;
    while(room && j.cursor<j.total){
        while(offset==batches[block].count){++block;offset=0;}
        // A filtered run should not build a group of zero masks or
        // read any position, orientation or colour data.
        if(!j.remaining){
            unsigned skip=1;
            while(skip<j.total-j.cursor && !(j.masks[skip]&j.filter))++skip;
            j.pos+=3*skip;j.axis+=3*skip;j.size+=skip;j.color+=skip;
            j.masks+=skip;j.cursor+=skip;j.previous=-1;
            if(j.cursor==j.total)break;
            j.remaining=*j.masks&j.filter;
        }
        Particle group[32];
        unsigned count=0,space=room;
        while(count<32 && space && j.cursor+count<j.total){
            const unsigned i=count++;
            const auto mask=i?(j.masks[i]&j.filter):j.remaining;
            auto& p=group[i];
            p.mask=mask;
            if(!mask){p={};continue;}
            memcpy(p.xyz,j.pos+3*i,12);
            p.size=j.size[i]*j.scale;p.color=j.color[i];
            p.angle=sorted?direction15(j,i):direction(j,i);p.previous=i?-1:j.previous;
            space=reserveQuads(mask,space);
        }
        // Only the tail of a group crossing a lock needs scatter. Do
        // not assume consecutive GPU mappings are one writable range.
        auto& span=batches[block];
        unsigned capacity=span.count-offset;
        const unsigned result=room-space<=capacity
            ?sdk_particle_group(group,count,j.ids,span.dst+offset*36,capacity)
            :sdk_particle_spans(group,count,j.ids,batches+block,limit-block,offset);
        unsigned advance=result>>16,used=result&0xffff;
        room-=used;
        offset+=used;
        while(offset>batches[block].count){
            offset-=batches[block].count;
            ++block;
        }
        j.pos+=3*advance;j.axis+=3*advance;j.size+=advance;
        j.color+=advance;j.masks+=advance;j.cursor+=advance;
        if(advance<count){
            j.previous=group[advance].previous;j.remaining=group[advance].mask;
            continue;
        }
        j.previous=-1;
        j.remaining=j.cursor<j.total?(*j.masks&j.filter):0;
    }
    for(;block<limit;++block,offset=0){
        const auto& span=batches[block];
        if(offset<span.count)memset(span.dst+offset*36,0,(span.count-offset)*144);
    }
    return true;
}
// The bridge accepts at most 2046 quads per span. Subdivide a single
// larger mapping without locking again or crossing a GPU allocation.
static bool mappedParticles(Job& j,Batch* mappings){
    if(!j.blocks || j.blocks>1024)return false;
    unsigned spans=0;
    for(unsigned i=0;i<j.blocks;i++){
        if(mappings[i].count>quadUpload::capacity || !mappings[i].dst)return false;
        spans+=1+unsigned(mappings[i].count>quadUpload::span);
    }
    if(spans==j.blocks)return particles(j,mappings);
    if(spans>1024)return false;
    Batch slices[1024];
    unsigned used=0;
    for(unsigned i=0;i<j.blocks;i++){
        const auto& m=mappings[i];
        unsigned n=(std::min)(m.count,quadUpload::span);
        slices[used++]={m.dst,n};
        if(n<m.count)slices[used++]={m.dst+n*36,m.count-n};
    }
    const unsigned blocks=j.blocks;
    j.blocks=used;
    bool ok=particles(j,slices);
    j.blocks=blocks;
    return ok;
}
static bool __fastcall batch(Byte* self,void*,void* argument){
    auto j=reinterpret_cast<Job*>(self+16);
    if(!inSdkCity() || !mappedParticles(*j,reinterpret_cast<Batch*>(j+1)))
        return particleStock(self,argument);
    return true;
}
}
