#pragma once
#include <atomic>

#include <cmath>
// Only numeric, city-scoped values cross from Swarm to the scene.
namespace rainSky {
struct Weights {float cover,mist,wet,clearing,flash;};
struct Frame {
    unsigned epoch,device;
    Weights value;
};
inline std::atomic<Frame> latest{Frame{}};
inline Weights read(unsigned epoch,unsigned device){
    Frame f=latest.load(std::memory_order_acquire);
    if((device&1) || f.epoch!=epoch || f.device!=device)return {};
    return f.value;
}

// Rain_Drops has distance keys at 1, 200, 800, 1000, 1200, 2000,
// 3000. The rain sheets in the last band should barely shade the city.
inline float intensity(unsigned lod,float lerp){
    constexpr float strength[]={1.f,1.f,.96f,.86f,.71f,.36f,0.f};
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
    float untilFlash;
    unsigned strikes;
    // Cloud illumination follows sustained local rain. Leave bolts and
    // sound to the game's effect graph. One soft decay per distant strike.
    void storm(float peak,float dt){
        weights.flash=approach(weights.flash,0,dt/.42f);
        if(peak<.52f){untilFlash=0;return;}
        if(untilFlash<=0)untilFlash=2.25f;
        untilFlash-=dt;
        if(untilFlash>0)return;
        weights.flash=peak;
        untilFlash=7.f+float((++strikes*2654435769u)>>28)*.45f;
    }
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
        storm(peak,dt);
        weights.cover=approach(weights.cover,peak,dt/(peak>weights.cover?2.8f:4.5f));
        weights.mist=approach(weights.mist,peak*peak,dt/(peak*peak>weights.mist?3.8f:6.f));
        // Asphalt fills more slowly than cloud cover, and dries well
        // after the rain veil clears. Distant sheets never wet the camera.
        const float local=peak>.22f?(peak-.22f)/.78f:0.f;
        weights.wet=approach(weights.wet,local,dt/(local>weights.wet?5.f:36.f));
        // Store the strength of the last shower. Direct sun must come
        // back before the short warm break in the clouds is visible.
        weights.clearing=peak>0?0:approach(weights.clearing,0,dt/15);
        if(peak==0 && weights.cover>weights.clearing)weights.clearing=weights.cover;
        if(!weights.cover && !weights.mist && !weights.wet && !weights.clearing)owner=0;
        latest.store({city,generation,weights},std::memory_order_release);
    }
};

// FindSunDirectionFromTime uses x=sin(pi*solarHour/12)*cos(declination).
// The low sun in the west must not cause a second dawn. At night the game
// folds elevations below -0.3 back above the horizon, so taper before 0.3.
inline float smooth(float v){
    return v<=0?0:v>=1?1:v*v*(3-2*v);
}
inline float dawn(float east,float z){
    return smooth((east-.28f)*3.f)*smooth((z+.24f)/.24f)*(1-smooth(z/.29f));
}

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
// Approximate a 6000 K to 5000 K shift below 30 degrees. X is positive
// at sunrise. Use the game's light energy too, as Z can fold at night.
inline float goldenHour(const float* sunDir){
    return smooth(1-2*sunDir[2])*smooth((sunDir[9]-.08f)/.54f);
}
inline const float* adjust(const float* input,unsigned count,Weights w,float* copy,bool directional=false){
    if(!directional && !w.cover && !w.mist && !w.clearing && count<5)return input;
    bool changed=false;
    auto edit=[&](unsigned at){
        if(!changed)memcpy(copy,input,count*4*sizeof(float));
        changed=true;
        return copy+4*at;
    };
    for(unsigned i=0;i<count;++i){
        const float* p=input+4*i;
        if(count-i>=3 && sun(p)){
            bool full=count-i>=5 && atmosphere(p+16);
            float lowFog=full?dawn(p[0],p[2])*(1-w.mist):0;
            const float warm=directional?goldenHour(p)*(1-w.cover):0;
            if(!warm && !lowFog && !w.cover && !w.clearing)continue;
            // Fade toward blue-grey in daylight. Preserve the native
            // exposure and leave emissive windows and night lights alone.
            float day=p[2]<=0?0:p[2]>=.3f?1:p[2]/.3f;
            float shade=w.cover*(.18f+.82f*day);
            float* q=edit(i);
            q[6]*=1-.22f*shade;
            q[8]*=1-.54f*shade;
            q[9]*=1-.47f*shade;
            q[10]*=1-.37f*shade;
            if(warm){
                // Tint direct light only, before lightning. Leave native
                // exposure, shadow matrices and solar disc angle intact.
                q[8]*=1+warm*(.075f-.025f*p[0]);
                q[9]*=1-.012f*warm;
                q[10]*=1-.17f*warm;
            }
            q[6]+=w.flash*.24f;
            q[8]+=w.flash*.48f;
            q[9]+=w.flash*.56f;
            q[10]+=w.flash*.7f;
            float clear=w.clearing*day*(1-w.cover);
            q[8]*=1+.12f*clear;
            q[9]*=1+.065f*clear;
            if(full){
                q[16]+=.042f*lowFog;
                q[17]+=.34f*lowFog; // confine mist to the ground
                q[12]*=1+.05f*clear;
                q[13]*=1+.08f*clear;
                q[12]*=1-.18f*shade;
                q[13]*=1-.28f*shade;
            }
        }else if(w.mist && atmosphere(p)){
            // Keep the native pollution / time of day modulation. Raise
            // low-altitude scattering without flattening the foreground.
            float* q=edit(i);
            q[0]+=w.mist*(.055f+.34f*p[0]);
            q[1]-=.13f*p[1]*w.mist;
        }
    }
    return changed?copy:input;
}
}
