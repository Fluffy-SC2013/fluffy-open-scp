#pragma once
namespace city12 {
// cGlobalShadowRenderer::update. Reuse only unchanged projection inputs.
// The engine still owns the pass, shadow texture, and constant publication.
extern "C" unsigned sdk_shadow_period(unsigned);
using Shadow=void(__thiscall*)(Byte*,Byte*,unsigned,unsigned,unsigned,unsigned);
static Shadow shadowStock;
static void (__cdecl *publish)(unsigned,Byte*,unsigned);
static Byte* shadowMatrix;
struct ShadowKey {
    unsigned renderer,view,epoch,params[4];
    Byte camera[64],settings[28],direction[12],matrix[64],projection[64];
};
static void __fastcall shadow(Byte* obj,void*,Byte* view,unsigned a,unsigned b,unsigned c,unsigned d){
    static thread_local ShadowKey saved;
    static thread_local unsigned left;
    auto camera=reinterpret_cast<Byte*>(word(obj+0x4c));
    if(!view || !camera || !inSdkCity() || !authoredMapActive()){
        left=0;
        return shadowStock(obj,view,a,b,c,d);
    }
    ShadowKey key={unsigned(obj),unsigned(view),epoch(),{a,b,c,d},{},{},{},{},{}};
    memcpy(key.camera,view,64);
    memcpy(key.settings,obj+0x44,28);
    memcpy(key.direction,obj+0x19c,12);
    memcpy(key.matrix,shadowMatrix,64);
    memcpy(key.projection,camera+0xc0,64);
    if(left && !memcmp(&key,&saved,sizeof(key))){
        --left;
        publish(0x223,obj+0x80,1);
        return;
    }
    left=0;
    shadowStock(obj,view,a,b,c,d);
    if(unsigned(camera)!=word(obj+0x4c))return;
    memcpy(key.settings,obj+0x44,28);
    memcpy(key.matrix,shadowMatrix,64);
    memcpy(key.projection,camera+0xc0,64);
    saved=key;
    left=sdk_shadow_period(d)-1;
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
extern "C" unsigned sdk_particle_expand(Particle*,const int*,unsigned*,unsigned);
static bool (__thiscall *particleStock)(Byte*,void*);
static float direction(const Job& j){
    float x=j.axis[0],y=j.axis[1];
    float t=y/(y*y+x*x+0.00001f)+1.f;
    if(x<0)t=-t;
    unsigned low=0,high=j.bins;
    for(unsigned i=0;i<4;i++){
        unsigned mid=(low+high)/2;
        if(t>j.thresholds[mid])low=mid+1;else high=mid;
    }
    return low==j.bins?0.f:float(low);
}
static bool particles(Job& j,Batch* batches){
    if(!j.blocks || j.blocks>1024 || j.stride!=36 || j.cursor>j.total || j.total>1048576 ||
       !j.pos || !j.axis || !j.size || !j.color || !j.thresholds || !j.ids || !j.masks ||
       !j.bins || j.bins>1024 || (unsigned(j.ids)&3))return false;
    for(unsigned b=0;b<j.blocks;++b)
        if(!batches[b].dst || (unsigned(batches[b].dst)&3) || batches[b].count>2046)return false;
    for(unsigned b=0;b<j.blocks;++b){
        auto out=batches[b].dst;
        unsigned room=batches[b].count;
        while(room && j.cursor<j.total){
            if(j.remaining){
                Particle p={{j.pos[0],j.pos[1],j.pos[2]},*j.size*j.scale,*j.color,
                            direction(j),j.remaining,j.previous};
                unsigned used=sdk_particle_expand(&p,j.ids,out,room);
                j.previous=p.previous;j.remaining=p.mask;
                room-=used;out+=used*36;
                if(j.remaining || !room)break;
            }
            j.pos+=3;j.axis+=3;++j.size;++j.color;++j.masks;
            j.previous=-1;
            if(++j.cursor<j.total)j.remaining=*j.masks&j.filter;
        }
        if(room)memset(out,0,room*144);
    }
    return true;
}
static bool __fastcall batch(Byte* self,void*,void* argument){
    auto j=reinterpret_cast<Job*>(self+16);
    if(!inSdkCity() || !particles(*j,reinterpret_cast<Batch*>(j+1)))
        return particleStock(self,argument);
    return true;
}
}
