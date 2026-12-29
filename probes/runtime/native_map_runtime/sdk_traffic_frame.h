#pragma once
// M09. EA 68C338 is the presentation boundary. The simulation, transaction
// updates, vehicle brake callback and the volume manager stay native.
namespace trafficFrame {
using Update=void(__thiscall*)(Byte*,float);
using Submit=void(__cdecl*)(unsigned,const Byte*);
using Align=void(__cdecl*)(const float*,float*);
using Light=void(__thiscall*)(Byte*,Byte*,float);
using Source=bool(__cdecl*)(Byte*,unsigned,Byte*,unsigned);
static Source nativeSource;
using Volume=void(__thiscall*)(Byte*,const Byte*,unsigned);
static Volume nativeVolume;
static Update nativeUpdate;
static Submit nativeVehicle;
static Align nativeAlign;
static Light nativeLight;
using SimData=void(__thiscall*)(Byte*,float,float,float,unsigned,unsigned long long*,unsigned*,float*);
static SimData nativeSimData;

struct Cadence {
    double carry=0;
    unsigned generation=0;
    bool step(float dt,unsigned hz,bool reset){
        carry+=double(dt)*hz;
        if(!reset && carry<1)return false;
        carry=reset?0:carry-unsigned(carry);
        ++generation;
        return true;
    }
};
struct Heading {
    unsigned revision;
    float axis[9];
};
struct Position {float x,y,z;};
struct Sample {
    unsigned frame,stamp,model,tick;
    unsigned kind,set;
    Position before,now;
    bool repeated,bracket;
};
struct History {
    Cadence vehicles,people,lights;
    Heading headings[2][256]={};
    sdk_va::ScratchArray<Sample> slots;
    unsigned frame=0,epoch=0,device=0,tick=0;
    float rate=0,alpha=0;
    bool valid=false,effects=false;
};
struct Frame {
    History* history;
    Byte* graphics;
    Byte* game;
    bool refreshLights;
    const Byte* pending=nullptr;
    Position location{};
};
static thread_local Frame* current;
static thread_local bool inside;
// Both retail pedestrian display paths compute velocity from consecutive
// poses. A short frame can turn a tiny alternating offset into a walk.
// Check net planar progress over two frames using the retail idle threshold.
// The transaction slot is shared with vehicles but the negative kind is
// never a valid vehicle. A slot change or missing frame breaks the pair.
static bool stationary(Frame& f,unsigned index,unsigned bits,float x,float y){
    auto& h=*f.history;
    const auto list=city12::road_edit::range(f.graphics,0x1a4);
    if(!list.has(index,4))return false;
    const unsigned slot=reinterpret_cast<const unsigned*>(list.start)[index];
    if(slot>=h.slots.size())return false;
    auto stamps=city12::road_edit::range(f.game,0x165c);
    if(!stamps.has(slot,4))return false;
    unsigned stamp=reinterpret_cast<const unsigned*>(stamps.start)[slot];
    const float dt=scene::scalar(f.graphics+0x804);
    if((stamp&1) || !(dt>0 && dt<=.1f) || !std::isfinite(x) || !std::isfinite(y))return false;
    auto& s=h.slots[slot];
    const bool pair=s.frame && s.frame+1==h.frame && s.kind==UINT_MAX && s.model==bits &&
                    s.stamp==stamp && h.tick-s.tick<=1;
    Position step{x*dt,y*dt,dt};
    const auto prior=s.now;
    if(s.frame==h.frame){s.frame=0;return false;}
    s={h.frame,stamp,bits,h.tick,UINT_MAX,0,{},step,false,false};
    if(!pair)return false;
    const float dx=step.x+prior.x,dy=step.y+prior.y,time=dt+prior.z;
    return dx*dx+dy*dy<=.1f*.1f*time*time;
}
static void __fastcall gait(Byte* object,unsigned index,float x,float y,float z,unsigned bits,
                            unsigned long long* flags,unsigned* data,float* scale){
    if(current && std::isfinite(z) && stationary(*current,index,bits,x,y))x=y=z=0.f;
    nativeSimData(object,x,y,z,bits,flags,data,scale);
}
// 68B55D / 68B6CF use ESI as the index into graphics+1A4. Preserve the
// original ECX receiver and the seven stack arguments (ret 1Ch).
static __declspec(naked) void gaitRetail(){
    __asm {
        mov edx,esi
        jmp gait
    }
}
static History& history(){
    static thread_local History h;
    return h;
}

static bool finite3(const float* v){
    return std::isfinite(v[0]) && std::isfinite(v[1]) && std::isfinite(v[2]);
}
// The original helper builds exactly three basis vectors and copies the
// argument into the middle one. Use the latter as a bit-exact cache key.
// Changed directions always compute immediately, even between deadlines.
template<bool pedestrian>
static void __cdecl orient(const float* v,float* axis){
    if(!current || (_mm_getcsr()&0xffc0)!=0x1f80 || !finite3(v))
        return nativeAlign(v,axis);
    History& h=*current->history;
    const unsigned generation=(pedestrian?h.people:h.vehicles).generation;
    unsigned k=word(reinterpret_cast<const Byte*>(v)) * 0x9e3779b9u;
    k^=word(reinterpret_cast<const Byte*>(v+1))*0x85ebca6bu;
    k^=word(reinterpret_cast<const Byte*>(v+2))*0xc2b2ae35u;
    auto& item=h.headings[pedestrian?1:0][k>>24];
    if(item.revision==generation && !memcmp(v,item.axis+3,12)){
        memcpy(axis,item.axis,36);
        return;
    }
    nativeAlign(v,axis);
    if(memcmp(v,axis+3,12))return;
    memcpy(item.axis,axis,36);
    item.revision=generation;
}
static bool start(History& h,Byte* graphics,Byte* game,float dt,unsigned epoch,unsigned device,Frame& f){
    const auto stamps=city12::road_edit::range(game,0x165c);
    const unsigned tick=word(game+0x17a0);
    const float rate=scene::scalar(game+0x1798),alpha=scene::scalar(game+0x179c);
    if(!stamps.validFor(4) || !(dt>0 && dt<=0.1f && rate>0 && rate<=1000 &&
       alpha>=0 && alpha<1) || (device&1)){
        h.valid=false;
        return false;
    }
    const bool reset=!h.valid || h.epoch!=epoch || h.device!=device || rate!=h.rate ||
        tick-h.tick>1 || (tick==h.tick && alpha<h.alpha) || h.frame==UINT_MAX;
    if(reset){
        h.slots.clear();
        h.frame=0;
    }
    unsigned count=(stamps.end-stamps.start)/4;
    const unsigned bound=(std::min)(count,65536u);
    if(h.slots.size()<bound){
        try{h.slots.resize(bound);}
        catch(const std::bad_alloc&){h.valid=false;return false;}
    }
    h.epoch=epoch;h.device=device;h.valid=true;h.tick=tick;h.rate=rate;h.alpha=alpha;
    ++h.frame;
    h.vehicles.step(dt,10,reset);
    h.people.step(dt,8,reset);
    f={&h,graphics,game,h.lights.step(dt,16,reset)};
    return true;
}
static void __fastcall update(Byte* graphics,void*,float dt){
    History& h=history();
    if(!inside)h.effects=false;
    Frame f{};
    Frame* saved=current;
    bool nested=inside;
    inside=true;
    current=nullptr;
    if(!nested && inSdkCity() && word(graphics)==0xd24e54){
        auto game=reinterpret_cast<Byte*>(word(graphics+12));
        if(game && word(game)==0xd20888 && start(h,graphics,game,dt,city12::epoch(),sceneDevice::current(),f))
            current=&f;
        else h.valid=false;
    }else if(!nested)h.valid=false;
    struct Restore {
        Frame* prior;
        bool reentered;
        ~Restore(){current=prior;inside=reentered;}
    } restore{saved,nested};
    nativeUpdate(graphics,dt);
    if(!nested)h.effects=current && h.valid;
}
// Only bracket consecutive, observed simulation samples. A changing
// sub-tick pose is already animated by EA. Never extrapolate it.
static bool interpolate(Sample& s,const History& h,unsigned stamp,unsigned model,
                        unsigned kind,unsigned set,Position p,const Position& velocity,Position& result){
    if(!s.frame || s.frame+1!=h.frame || s.stamp!=stamp || s.model!=model || s.kind!=kind || s.set!=set ||
       h.tick-s.tick>1){
        s={h.frame,stamp,model,h.tick,kind,set,p,p,false,false};
        return false;
    }
    s.frame=h.frame;
    if(s.tick==h.tick){
        if(memcmp(&s.now,&p,sizeof(p))){
            s={h.frame,stamp,model,h.tick,kind,set,p,p,false,false};
            return false;
        }
        s.repeated=true;
    }else{
        const float x=(p.x-s.now.x)*h.rate,y=(p.y-s.now.y)*h.rate,z=(p.z-s.now.z)*h.rate;
        const float dot=x*velocity.x+y*velocity.y+z*velocity.z;
        // Do not blend teleports, reversals, stopped agents or large
        // turns. A normal sample travels at most one velocity step.
        const float travel=x*x+y*y+z*z;
        bool continuous=s.repeated && travel<=dot;
        if(trafficMode::assisted && s.bracket && dot>0){
            // During braking the end velocity can be less than the step's
            // average. Bound it by the preceding observed displacement.
            const float previous=((s.now.x-s.before.x)*x+(s.now.y-s.before.y)*y+
                                  (s.now.z-s.before.z)*z)*h.rate;
            continuous|=travel<=previous && std::isfinite(previous);
        }
        s.bracket=continuous && dot>0 && std::isfinite(dot);
        s.before=s.now;s.now=p;s.tick=h.tick;s.repeated=false;
    }
    if(!s.bracket)return false;
    const auto lerp=[&](float a,float b){return a+(b-a)*h.alpha;};
    result={lerp(s.before.x,p.x),lerp(s.before.y,p.y),lerp(s.before.z,p.z)};
    return true;
}
static bool sample(Frame& f,unsigned slot,const Byte* pose,Position& result){
    auto& h=*f.history;
    if(slot>=h.slots.size() || h.device!=sceneDevice::current() || h.epoch!=city12::epoch())return false;
    Byte* handler=reinterpret_cast<Byte*>(word(f.graphics+0x80c));
    if(!handler || word(handler)!=0xd26b84 || word(handler+0x30)==0xcad37bd0)return false;
    auto shared=reinterpret_cast<Byte*>(word(handler+12));
    if(!shared)return false;
    auto stamps=city12::road_edit::range(f.game,0x165c);
    auto records=city12::road_edit::range(shared,0x14);
    auto models=city12::road_edit::range(f.graphics,0x164);
    if(!stamps.has(slot,4) || !records.has(slot,92) || !models.has(slot,40))return false;
    unsigned stamp=word(reinterpret_cast<const Byte*>(stamps.start+slot*4));
    if(stamp&1)return false;
    auto record=reinterpret_cast<const Byte*>(records.start+slot*92);
    if(int(word(record+48))<0 || int(word(record+52))<0)return false;
    Position p,v;
    memcpy(&p,pose+4,12);memcpy(&v,record+72,12);
    unsigned model=word(reinterpret_cast<Byte*>(models.start+slot*40+32));
    auto& s=h.slots[slot];
    if(s.frame && s.frame==h.frame){s.frame=0;return false;}
    return interpolate(s,h,stamp,model,word(record+52),word(f.graphics+0x800),p,v,result);
}
static void __cdecl vehicle(unsigned slot,const Byte* pose){
    Position p;
    if(current)current->pending=nullptr;
    if(!current || !sample(*current,slot,pose,p))return nativeVehicle(slot,pose);
    alignas(16) Byte shown[56];
    memcpy(shown,pose,sizeof(shown));
    memcpy(shown+4,&p,sizeof(p));
    nativeVehicle(slot,shown);
    // 83C3E2 immediately forwards the stack-local transform to the
    // volume manager. Keep its contact shadow on the same visual pose.
    current->pending=pose;
    current->location=p;
}
static void __fastcall volume(Byte* manager,void*,const Byte* pose,unsigned entry){
    if(!current || !current->pending)return nativeVolume(manager,pose,entry);
    const bool paired=current->pending==pose;
    current->pending=nullptr;
    if(!paired)return nativeVolume(manager,pose,entry);
    alignas(16) Byte shown[56];
    memcpy(shown,pose,sizeof(shown));
    memcpy(shown+4,&current->location,12);
    nativeVolume(manager,shown,entry);
}
// Only the two normal model callbacks have this light path. SetTransform
// still runs every frame. A pending on/off transition or uninitialized
// light must run immediately, including on a frame between deadlines.
static void __fastcall light(Byte* object,void*,Byte* game,float dt){
    if(current && current->game==game && !current->refreshLights && dt>0 && dt<=0.125f){
        auto lights=city12::road_edit::range(object,8);
        if(lights.validFor(96)){
            for(auto p=lights.start;p<lights.end;p+=96){
                auto state=word(reinterpret_cast<Byte*>(p+84));
                if(state!=1 && state!=3)return nativeLight(object,game,dt);
            }
            return;
        }
    }
    nativeLight(object,game,dt);
}
// 68C33F is the only caller of UpdateAgentEffects, immediately after
// the transport pass. Apply the same translation delta to its temporary
// effect source. Maintain the original rotation, local offsets and timing.
static bool __cdecl source(Byte* pose,unsigned slot,Byte* game,unsigned arg){
    if(!nativeSource(pose,slot,game,arg))return false;
    auto& h=history();
    if(inside || !h.effects || slot>=h.slots.size() || !inSdkCity() ||
       h.epoch!=city12::epoch() || h.device!=sceneDevice::current() ||
       word(game)!=0xd20888 || word(game+0x17a0)!=h.tick)return true;
    const auto& s=h.slots[slot];
    if(!s.bracket || s.frame!=h.frame || s.tick!=h.tick)return true;
    auto stamps=city12::road_edit::range(game,0x165c);
    if(!stamps.has(slot,4) || word(reinterpret_cast<Byte*>(stamps.start+4*slot))!=s.stamp)return true;
    Position p;memcpy(&p,pose+4,12);
    const float back=1-h.alpha;
    p.x+=(s.before.x-s.now.x)*back;
    p.y+=(s.before.y-s.now.y)*back;
    p.z+=(s.before.z-s.now.z)*back;
    memcpy(pose+4,&p,12);
    return true;
}
static bool matches(const Byte* base){
    auto dig=[&](unsigned rva,unsigned n,unsigned expected){
        unsigned v=2166136261u;
        for(unsigned i=0;i<n;i++)v=(v^base[rva+i])*16777619u;
        return v==expected;
    };
    return transportPose::matches(base) && word(base+0x920a60)==0x5e4900 &&
           word(base+0x926ca8)==0x721bc0 && word(base+0x926ed8)==0x73da40 &&
           word(base+0x926b84+0x48)==0x83c260 &&
           dig(0x28c31e,0x26,0x460d2ea1) && dig(0x28ae40,0xabd,0x9f3b4f2c) &&
           dig(0x43c260,0x198,0x33e1b8bc) && dig(0x1e4900,0x41,0xe4395444) &&
           dig(0x321bc0,0x377,0xa7800c61) && dig(0x33da40,0x2dd,0xd2d100d2) &&
           dig(0x281400,0x7f,0xf044d581) && dig(0x2838c0,0x537,0xfa05cfd0) &&
           dig(0x2ffd80,0x50,0x06bec770) && dig(0x2ff840,0x27,0x459220be) &&
           dig(0x64adc0,0xd9,0x3557a044) && dig(0x41efb0,0x17a,0x33749165);
}
static bool gaitLayout(const Byte* base){
    unsigned h=2166136261u;
    for(unsigned i=0x37f050;i<0x37f235;i++)h=(h^base[i])*16777619u;
    return h==0x792b00ceu && base[0x28b64e]==0xe8 && base[0x28b7a4]==0xe8 &&
           word(base+0x28b64f)==0x37f050-0x28b653 && word(base+0x28b7a5)==0x37f050-0x28b7a9;
}
static void prepare(){
    if(!matches(image))return;
    nativeSource=reinterpret_cast<Source>(image+0x281400);
    nativeVolume=reinterpret_cast<Volume>(image+0x2ffd80);
    nativeUpdate=reinterpret_cast<Update>(image+0x28ae40);
    nativeVehicle=reinterpret_cast<Submit>(image+0x27fda0);
    nativeLight=reinterpret_cast<Light>(image+0x41efb0);
    nativeAlign=reinterpret_cast<Align>(image+0x64adc0);
    auto add=[](unsigned rva,Byte* dest){
        auto site=image+rva;
        Bytes code;
        branch(code,site,dest,0xe8);
        patches.push_back({site,Bytes(site,site+5),code});
    };
    add(0x2839f2,reinterpret_cast<Byte*>(source));
    add(0x43c3e2,reinterpret_cast<Byte*>(volume));
    add(0x28c338,reinterpret_cast<Byte*>(update));
    add(0x321d3a,reinterpret_cast<Byte*>(orient<false>));
    add(0x33dbda,reinterpret_cast<Byte*>(orient<true>));
    add(0x27fd82,reinterpret_cast<Byte*>(light));
    add(0x27fe43,reinterpret_cast<Byte*>(light));
    if(trafficMode::assisted && gaitLayout(image)){
        nativeSimData=reinterpret_cast<SimData>(image+0x37f050);
        add(0x28b64e,reinterpret_cast<Byte*>(gaitRetail));
        add(0x28b7a4,reinterpret_cast<Byte*>(gaitRetail));
    }
    Byte* site=image+0x28b22c;
    Bytes callback(4);
    auto fn=vehicle;
    memcpy(callback.data(),&fn,4);
    patches.push_back({site,Bytes(site,site+4),callback});
}
}
