#pragma once
// The engine stores the slot address in the job. Never move a submitted
// slot. There is one active texture manager. Its existing mutex serializes
// submit, publication, force and cancellation just as for inline slots.
namespace textures {
#ifdef OPENSCP_SKYLINE_MEMORY
// UpdateManagers calls the ring while holding the texture mutex, just
// before resuming mNext. Count list wraps without retaining any nodes.
struct Expiry {
    Byte* manager=nullptr;
    unsigned starts=0,goal=0,frames=0;
    void beforeScan(Byte* ring){
        if(!manager || ring!=manager+0xdc)return;
        const unsigned cursor=word(manager+0xd8);
        if(!cursor || cursor==unsigned(manager+0x60))++starts;
        // A new traversal after TTL + 1 visits confirms that even the
        // last node reached the native zero-TTL removal check.
        const auto ttl=word(manager+0xd0);
        if(ttl && ttl<=254)goal=(std::max)(goal,ttl+2);
    }
    bool incomplete()const{return starts<goal && frames<256;}
};
static thread_local Expiry expiry;
#endif
extern "C" unsigned sdk_texture_slots();
extern "C" unsigned sdk_texture_budget(unsigned,unsigned);
struct Slot { Byte* texture; Byte* job; Byte* data; Byte* resource; };
static_assert(sizeof(Slot)==16);
static Slot extra[12];
static Byte* owner;
static bool (__thiscall *submit)(Slot*,Byte**);
static unsigned (__thiscall *status)(Byte*);
static void (__thiscall *finish)(Byte*,Slot*);
static void (__thiscall *cancel)(Byte*,unsigned);
static void (__thiscall *reset)(Slot*);
static void (__thiscall *retain)(Byte*);
static void (__thiscall *release)(Byte*);
static void (__thiscall *wait)(Byte*);
static void (__thiscall *stockCancel)(Byte*);
static void (__thiscall *stockDestroy)(Byte*);
static void (__thiscall *stockForce)(Byte*,Byte**);
static unsigned (__thiscall *stockPending)(Byte*);

static unsigned mask(Byte* ring){
    unsigned bits=0;
    if(owner==ring)for(unsigned i=0;i<12;i++)if(extra[i].texture)bits|=1u<<i;
    return bits;
}
static unsigned __fastcall hasPending(Byte* mgr,void*){
    return stockPending(mgr) || mask(mgr+0xdc)!=0;
}
static void clear(Byte* ring){
    if(owner!=ring)return;
    for(auto& s:extra){
        if(s.job)cancel(s.job,1);
        if(s.texture || s.job || s.data || s.resource)reset(&s);
    }
    owner=nullptr;
}
static void __fastcall cancelAll(Byte* ring,void*){
    clear(ring);stockCancel(ring);
}
static void __fastcall destroy(Byte* ring,void*){
    clear(ring);stockDestroy(ring);
}
static void __fastcall force(Byte* ring,void*,Byte** target){
    if(ring==owner && target && *target){
        for(auto& s:extra)if(s.texture==*target){
            Byte* mgr=*reinterpret_cast<Byte**>(ring);
            Byte* job=s.job;
            if(!job)finish(mgr,&s);
            else {
                // Original synchronous handoff drops the manager lock while
                // waiting. The slot can be completed or cancelled meanwhile.
                retain(job);retain(job);
                retail::leaveTextures(mgr+0x38);
                wait(job);
                if(int(retail::enterTextures(mgr+0x38,retail::lockTimeout))>0){
                    if(owner==ring && s.job==job && s.texture==*target)finish(mgr,&s);
                }
                release(job);release(job);
            }
            break;
        }
    }
    stockForce(ring,target);
}
static bool inFlight(Byte* ring,Byte* texture){
    for(unsigned i=0;i<4;++i)
        if(word(ring+4+i*sizeof(Slot))==unsigned(texture))return true;
    for(const auto& s:extra)if(s.texture==texture)return true;
    return false;
}
static void feed(Byte* ring,Byte* mgr,unsigned budget){
    if(owner && owner!=ring)return;
    for(auto& s:extra){
        if(s.texture && (!s.job || status(s.job)-7u<=1u))finish(mgr,&s);
    }
#ifdef OPENSCP_SKYLINE_MEMORY
    // Keep the game's four inline jobs for a large map until UI return.
    // Always reap pre-existing jobs above, even across a city boundary.
    if(authoredMapActive() && !load42::canResolve())return;
    if(budget && sdk_va::streaming.tight())return;
#endif
    if(!budget || budget>12 || sdk_texture_slots()!=16)return;
    for(unsigned i=0;i<budget;i++){
        auto& s=extra[i];
        if(s.texture)continue;
        auto& head=*reinterpret_cast<Byte***>(ring+0x4c);
        // Let the native consumer release deque blocks on a 64-entry boundary.
        if(!head || unsigned(head)==word(ring+0x5c) ||
           unsigned(head)+4>=word(ring+0x54))break;
        // Leave duplicate references in FIFO order for native ownership.
        if(!*head || inFlight(ring,*head))break;
        owner=ring;
        if(!submit(&s,head))break; // full job pool: retain head for retry
        ++head;
    }
}
static unsigned extraLimit(unsigned phase,unsigned queued){
    const unsigned budget=sdk_texture_budget(phase,queued);
#ifdef OPENSCP_SKYLINE_MEMORY
    // Leave only the four native slots at peak readiness. Older SDK jobs
    // are still reaped by feed() before the zero-budget return.
    if(phase==6)return 0;
#endif
    return budget;
}
static void __fastcall drain(Byte* ring,void*){
    retail::drainTextures(ring);
#ifdef OPENSCP_SKYLINE_MEMORY
    expiry.beforeScan(ring);
#endif
    if(owner!=ring && !inSdkCity())return;
    Byte* mgr=*reinterpret_cast<Byte**>(ring);
    if(!mgr || mgr+0xdc!=ring || word(mgr)!=retail::textureVtable)return;
    unsigned phase=inSdkCity()?retail::loadPhase():0;
    const auto head=word(ring+0x4c),tail=word(ring+0x5c),limit=word(ring+0x54);
    const unsigned queued=head && tail>=head && tail<=limit?(tail-head)/4:0;
    feed(ring,mgr,inSdkCity()?extraLimit(phase,queued):0);
}
}
