#pragma once
#include <atomic>
#include <cmath>

// SC::cGraphicsGame already combines wind speed and heading in Swarm's
// global XY vector. The particle solver uses it directly for smoke / rain.
namespace cityWind {
struct Field {unsigned epoch,device;float x,y;bool moving;};
inline std::atomic<Field> field{Field{}};
inline void publish(unsigned epoch,unsigned device,float x,float y,bool moving){
    if(!(x*x+y*y<=151.f*151.f))x=y=0;
    field.store({epoch,device,x,y,moving},std::memory_order_release);
}
struct Motion {
    unsigned epoch,device;
    double last,clock,driftX,driftY;
    float x,y;
    void step(Field f,double now){
        if(epoch!=f.epoch || device!=f.device || now<last){
            *this={f.epoch,f.device,now};
        }
        // A loading hitch must not teleport the cloud deck back to its origin.
        if(now-last>.5)last=now;
        const double dt=now-last;
        last=now;
        if(!f.moving)return;
        clock+=dt;
        // Saturate visual bend before the simulation's highest wind speeds.
        const float scale=1.f/(3.5f+std::sqrt(f.x*f.x+f.y*f.y));
        const float blend=float(dt/(.45+dt));
        x+=(f.x*scale-x)*blend;
        y+=(f.y*scale-y)*blend;
        driftX+=x*dt*1.4;
        driftY+=y*dt*1.4;
    }
    void trees(float* out) const{
        const float bend=.72f+.67f*float(std::sin(clock*1.82))+.24f*float(std::sin(clock*3.21));
        const float flutter=.53f*float(std::sin(clock*2.64));
        out[0]=x*bend;out[1]=y*bend;
        out[2]=x*flutter;out[3]=y*flutter;
    }
    void waves(float* out) const{
        // Project wind drift into the two swell directions and shared crosswind.
        // Changing the wind cannot reset the existing dispersion clock.
        constexpr double k[][2]={{.023,.012},{.056,-.025},{-.005,.009}};
        for(unsigned i=0;i<3;++i){
            const double v=out[i]+(driftX*k[i][0]+driftY*k[i][1])/1024.;
            out[i]=float(v-std::floor(v));
        }
    }
};
inline thread_local Motion motion{};
inline thread_local bool active;
inline void begin(unsigned epoch,unsigned device){
    auto f=field.load(std::memory_order_acquire);
    LARGE_INTEGER now{},hz{};
    active=f.epoch==epoch && f.device==device && !(device&1) &&
        QueryPerformanceFrequency(&hz) && QueryPerformanceCounter(&now);
    if(active)motion.step(f,double(now.QuadPart)/double(hz.QuadPart));
}
}
