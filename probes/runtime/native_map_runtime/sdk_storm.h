#pragma once
#include <atomic>

// EA89. The existing Swarm pass owns the clock. Send only two normalized
// weights to the D3D scene, never an effect, world or shader pointer.
namespace rainSky {
struct Weights {float cover,mist;};
struct Frame {
    unsigned epoch;
    unsigned short device;
    unsigned char cover,mist;
};
inline std::atomic<Frame> latest{Frame{}};
inline Weights read(unsigned epoch,unsigned device){
    Frame f=latest.load(std::memory_order_acquire);
    if((device&1) || f.epoch!=epoch || f.device!=static_cast<unsigned short>(device))return {};
    return {f.cover/255.f,f.mist/255.f};
}

// Rain_Drops has distance keys at 1, 200, 800, 1000, 1200, 2000,
// 3000. The rain sheets in the last band should barely shade the city.
inline float intensity(unsigned lod,float lerp){
    constexpr float strength[]={1.f,1.f,.86f,.58f,.34f,.14f,0.f};
    if(!lod || lod>6 || !(lerp>=0 && lerp<=1))return 0;
    return strength[lod-1]+(strength[lod]-strength[lod-1])*lerp;
}
inline float approach(float value,float goal,float step){
    if(value<goal)return value+step<goal?value+step:goal;
    return value-step>goal?value-step:goal;
}
struct Envelope {
    unsigned epoch,device,owner;
    Weights weights;
    void advance(unsigned city,unsigned generation,unsigned previous,unsigned serial,
                 float peak,float dt){
        if(epoch!=city || device!=generation || serial<owner){
            *this={city,generation,0,{}};
        }
        if((generation&1) || !(dt>0 && dt<=.5f))return;
        // There may be other effects worlds per update. Only the world
        // that carried the rain can clear it. Expire a retired owner too.
        if(!peak && (!owner || (previous!=owner && serial-owner<256)))return;
        owner=serial;
        weights.cover=approach(weights.cover,peak,dt/(peak>weights.cover?2.8f:4.5f));
        weights.mist=approach(weights.mist,peak*peak,dt/(peak*peak>weights.mist?3.8f:6.f));
        if(!weights.cover && !weights.mist)owner=0;
        latest.store({city,static_cast<unsigned short>(generation),
            static_cast<unsigned char>(weights.cover*255+.5f),
            static_cast<unsigned char>(weights.mist*255+.5f)},std::memory_order_release);
    }
};

// cSunSky::FillShaderData (EA 5.6.1, RVA 7EA3EB). Identify the native
// vectors by the solar disc cosine, unit direction and reciprocal exposure.
// Weather can be uploaded separately. Its second layer stays unmodified.
inline bool sun(const float* p){
    if(p[3]!=.99995703f || !(p[7]>0 && p[11]>0))return false;
    float len=p[0]*p[0]+p[1]*p[1]+p[2]*p[2],product=p[7]*p[11];
    return len>.999f && len<1.001f && product>.999f && product<1.001f;
}
inline bool atmosphere(const float* p){
    return p[3]==.001f && p[2]==2.5f && p[0]>.02f && p[0]<.4f &&
           p[1]>=1.f && p[1]<=3.f;
}
inline const float* adjust(const float* input,unsigned count,Weights w,float* copy){
    if(!w.cover && !w.mist)return input;
    bool changed=false;
    auto edit=[&](unsigned at){
        if(!changed)memcpy(copy,input,count*4*sizeof(float));
        changed=true;
        return copy+4*at;
    };
    for(unsigned i=0;i<count;++i){
        const float* p=input+4*i;
        if(w.cover && count-i>=3 && sun(p)){
            // Fade toward blue-grey in daylight. Preserve the native
            // exposure and leave emissive windows and night lights alone.
            float day=p[2]<=0?0:p[2]>=.3f?1:p[2]/.3f;
            float shade=w.cover*(.18f+.82f*day);
            float* q=edit(i);
            q[6]*=1-.22f*shade;
            q[8]*=1-.54f*shade;
            q[9]*=1-.47f*shade;
            q[10]*=1-.37f*shade;
            if(count-i>=5 && atmosphere(p+16)){
                q[12]*=1-.18f*shade;
                q[13]*=1-.28f*shade;
            }
        }else if(w.mist && atmosphere(p)){
            // Keep the native pollution / time of day modulation. Raise
            // low-altitude scattering without flattening the foreground.
            float* q=edit(i);
            q[0]+=w.mist*(.055f+.34f*p[0]);
            q[1]*=1-.13f*w.mist;
        }
    }
    return changed?copy:input;
}
}
