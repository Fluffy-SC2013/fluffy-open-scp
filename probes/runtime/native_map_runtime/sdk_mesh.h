#pragma once
// The retail generators own their allocations, prop registrations and
// material bindings. Only the local tier may restore groups. Cross-load
// reuse requires current material bindings and never writes game pointers.
namespace mesh {
extern "C" unsigned sdk_mesh_revision();
static uint64_t binding(){
    return (uint64_t(sdk_mesh_revision())<<32)|unsigned(InterlockedCompareExchange(&meshEpoch,0,0));
}
using Generator=void (__thiscall *)(Byte*);
#ifdef OPENSCP_SKYLINE_MEMORY
// Bound the extra owner-local copies per generation across all load jobs.
// Count replacements against the same allowance. Never refund a failed
// insert into a later epoch, and never flush a newer owner's cache.
struct CopyBudget {
    SRWLOCK lock=SRWLOCK_INIT;
    uint64_t epoch=0;
    unsigned used=0;
    static constexpr unsigned limit=4u<<20;
    bool admit(uint64_t id,unsigned bytes){
        if(bytes>limit || !TryAcquireSRWLockExclusive(&lock))return false;
        bool ok=false;
        if(id==binding()){
            if(epoch!=id){epoch=id;used=0;}
            if(bytes<=limit-used){used+=bytes;ok=true;}
        }
        ReleaseSRWLockExclusive(&lock);
        return ok;
    }
};
static CopyBudget copies;
#endif
static Generator path,intersection;
struct Span {Byte* ptr; unsigned size;};
struct Geometry {uint64_t epoch;unsigned id,kind;Span key,parts[3];};
static_assert(sizeof(Geometry)==48);
extern "C" bool sdk_mesh_bound(Geometry*,bool,unsigned);
extern "C" bool sdk_mesh_reload(Geometry*,bool);
struct Vector {Byte* first;Byte* end;Byte* limit;unsigned allocator;};
static_assert(sizeof(Vector)==16);
static bool valid(const Vector& v,unsigned stride,unsigned cap){
    unsigned a=unsigned(v.first),b=unsigned(v.end),c=unsigned(v.limit);
    return a<=b && b<=c && c-a<=cap && (b-a)%stride==0 && (a || !c);
}
using KeyBuffer=sdk_va::ScratchArray<Byte>;
static void push(KeyBuffer& key,const void* data,unsigned n){
    auto p=static_cast<const Byte*>(data);
    if(n)key.insert(key.end(),p,p+n);
}
static bool nested(KeyBuffer& key,Byte* address,unsigned stride){
    Vector v;
    memcpy(&v,address,sizeof(v));
    if(!valid(v,stride,1<<20))return false;
    unsigned len=unsigned(v.end)-unsigned(v.first);
    if(key.size()+len+4>2<<20)return false;
    push(key,&len,4);push(key,v.first,len);
    return true;
}
static KeyBuffer& localKey(){
    static thread_local KeyBuffer key;
    return key;
}
static bool transfer(Byte* obj,bool junction,unsigned phase,uint64_t epoch,bool store,bool localOnly){
    auto vec=reinterpret_cast<Vector*>(obj+0x10);
    if(!valid(vec[0],56,6<<20) || !valid(vec[1],2,2<<20) ||
       !valid(vec[2],88,440) || vec[2].first!=obj+0x44)return false;
    Geometry io={};
    io.epoch=epoch;io.id=unsigned(obj);io.kind=junction;
    // Synchronous buffer-only bridge calls do not retain this key. Reuse
    // scratch between adjacent roads, cap the capacity retained by each job.
    auto& key=localKey();
#ifdef OPENSCP_SKYLINE_MEMORY
    struct Trim {
        KeyBuffer& buffer;
        ~Trim(){if(buffer.capacity()>=65536)KeyBuffer{}.swap(buffer);}
    } trim{key};
#else
    if(key.capacity()>65536)KeyBuffer{}.swap(key);
#endif
    key.clear();
    key.reserve(junction?12000:2048);
    push(key,&phase,4);
    push(key,obj,16);
    const auto allocStart=key.size();
    bool reusable=true;
    for(unsigned i=0;i<3;i++){
        auto& v=vec[i];
        if(!v.first)return false;
        // Allocation identity must match, including the native allocator.
        push(key,&v.first,4);push(key,&v.limit,8);
        io.parts[i]={v.first,unsigned(store?v.end:v.limit)-unsigned(v.first)};
    }
    const auto allocEnd=key.size();
    if(junction){
        push(key,obj+0x200,0x2a98-0x200);
        if(!nested(key,obj+0x2944,12))return false;
    }else{
        push(key,obj+0x200,0x3ed-0x200);
        // Attached props and all four sub-vectors stay registered in the
        // current prop manager. A cleared/replaced list forces native replay.
        Vector props;
        memcpy(&props,obj+0x314,sizeof(props));
        if(!valid(props,0x5c,0x5c*4096) || !nested(key,obj+0x314,0x5c))return false;
        reusable=props.first==props.end;
        for(Byte* p=props.first;p!=props.end;p+=0x5c){
            for(unsigned off:{0x18u,0x28u,0x38u,0x48u})
                if(!nested(key,p+off,off==0x28?0x88:1))return false;
        }
        if(!nested(key,obj+0x3cc,1) || !nested(key,obj+0x3dc,1))return false;
    }
    io.key={key.data(),key.size()};
    const unsigned groups=unsigned(vec[2].end)-unsigned(vec[2].first);
#ifdef OPENSCP_SKYLINE_MEMORY
    const unsigned bytes=io.key.size+io.parts[0].size+io.parts[1].size+groups;
    const bool local=(!store || copies.admit(epoch,bytes)) && sdk_mesh_bound(&io,store,groups);
#else
    const bool local=sdk_mesh_bound(&io,store,groups);
#endif
    if(!store && local){
        for(unsigned i=0;i<3;i++)vec[i].end=vec[i].first+io.parts[i].size;
        return true;
    }
    // A new owner must already have its own bindings. A fresh, empty
    // object or a road with registered props still needs native generation.
    if(localOnly || !reusable || !groups)return local;
    key.erase(key.begin()+allocStart,key.begin()+allocEnd);
    const unsigned context[]={io.kind,unsigned(InterlockedCompareExchange(&meshMap,0,0)),
        unsigned(InterlockedCompareExchange(&meshScale,0,0)),groups};
    push(key,context,sizeof(context));
    push(key,vec[2].first,groups);
    io.key={key.data(),key.size()};
    if(!sdk_mesh_reload(&io,store))return local;
    if(!store){
        for(unsigned i=0;i<2;i++)vec[i].end=vec[i].first+io.parts[i].size;
    }
    return true;
}
static bool attempt(Byte* obj,bool junction,unsigned phase,uint64_t epoch,bool store,bool localOnly=false){
    try{return transfer(obj,junction,phase,epoch,store,localOnly);}
    catch(const std::bad_alloc&){return false;}
}
static void generate(Byte* obj,bool junction,Generator original){
    if(!inSdkCity())return original(obj);
    unsigned phase=retail::loadPhase();
    if(!phase || phase>7)return original(obj);
    if(!meshLive)InterlockedExchange(&meshLive,1);
    load42::Scope geometryWork(load42::Mesh);
    // The initial fill creates the native material groups. An identical
    // fresh owner cannot consume a reload record without those groups.
    // Keep same-owner reuse, but only seed the cross-owner/disk tier when
    // this invocation already had bindings before calling the generator.
    const bool unbound=word(obj+0x30)==word(obj+0x34);
#ifdef OPENSCP_SKYLINE_MEMORY
    if(authoredMapActive() && unbound)return original(obj);
#endif
    const auto epoch=binding();
    if(attempt(obj,junction,phase,epoch,false)){geometryWork.hit=true;return;}
    original(obj);
#ifdef OPENSCP_SKYLINE_MEMORY
    if(authoredMapActive() || sdk_va::streaming.tight())return;
#endif
    if(inSdkCity() && phase==retail::loadPhase() &&
       epoch==binding())
        attempt(obj,junction,phase,epoch,true,unbound);
}
static void __fastcall road(Byte* obj,void*){generate(obj,false,path);}
static void __fastcall junction(Byte* obj,void*){generate(obj,true,intersection);}
}
