#pragma once
// The retail generators own their allocations, prop registrations and
// material bindings. Reuse the CPU mesh only inside the same live owner,
// city and load phase. Never deserialize game pointers into a new object.
namespace mesh {
using Generator=void (__thiscall *)(Byte*);
static Generator path,intersection;
struct Span {Byte* ptr; unsigned size;};
struct Geometry {uint64_t epoch;unsigned id,kind;Span key,parts[3];};
static_assert(sizeof(Geometry)==48);
extern "C" bool sdk_mesh_io(Geometry*,bool);
struct Vector {Byte* first;Byte* end;Byte* limit;unsigned allocator;};
static_assert(sizeof(Vector)==16);
static bool valid(const Vector& v,unsigned stride,unsigned cap){
    unsigned a=unsigned(v.first),b=unsigned(v.end),c=unsigned(v.limit);
    return a<=b && b<=c && c-a<=cap && (b-a)%stride==0 && (a || !c);
}
static void push(Bytes& key,const void* data,unsigned n){
    auto p=static_cast<const Byte*>(data);
    if(n)key.insert(key.end(),p,p+n);
}
static bool nested(Bytes& key,Byte* address,unsigned stride){
    Vector v;
    memcpy(&v,address,sizeof(v));
    if(!valid(v,stride,1<<20))return false;
    unsigned len=unsigned(v.end)-unsigned(v.first);
    if(key.size()+len+4>2<<20)return false;
    push(key,&len,4);push(key,v.first,len);
    return true;
}
static bool transfer(Byte* obj,bool junction,unsigned phase,unsigned epoch,bool store){
    auto vec=reinterpret_cast<Vector*>(obj+0x10);
    if(!valid(vec[0],56,6<<20) || !valid(vec[1],2,2<<20) ||
       !valid(vec[2],88,440) || vec[2].first!=obj+0x44)return false;
    Geometry io={};
    io.epoch=epoch;io.id=unsigned(obj);io.kind=junction;
    Bytes key;
    key.reserve(junction?12000:2048);
    push(key,&phase,4);
    push(key,obj,16);
    for(unsigned i=0;i<3;i++){
        auto& v=vec[i];
        if(!v.first)return false;
        // Allocation identity must match, including the native allocator.
        push(key,&v.first,4);push(key,&v.limit,8);
        io.parts[i]={v.first,unsigned(store?v.end:v.limit)-unsigned(v.first)};
    }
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
        for(Byte* p=props.first;p!=props.end;p+=0x5c){
            for(unsigned off:{0x18u,0x28u,0x38u,0x48u})
                if(!nested(key,p+off,off==0x28?0x88:1))return false;
        }
        if(!nested(key,obj+0x3cc,1) || !nested(key,obj+0x3dc,1))return false;
    }
    io.key={key.data(),key.size()};
    if(!sdk_mesh_io(&io,store))return false;
    if(!store)for(unsigned i=0;i<3;i++)vec[i].end=vec[i].first+io.parts[i].size;
    return true;
}
static bool attempt(Byte* obj,bool junction,unsigned phase,unsigned epoch,bool store){
    try{return transfer(obj,junction,phase,epoch,store);}
    catch(const std::bad_alloc&){return false;}
}
static void generate(Byte* obj,bool junction,Generator original){
    if(!inSdkCity())return original(obj);
    unsigned phase=retail::loadPhase();
    if(!phase || phase>7)return original(obj);
    InterlockedExchange(&meshLive,1);
    unsigned epoch=unsigned(InterlockedCompareExchange(&meshEpoch,0,0));
    if(attempt(obj,junction,phase,epoch,false))return;
    original(obj);
    if(inSdkCity() && phase==retail::loadPhase() &&
       epoch==unsigned(InterlockedCompareExchange(&meshEpoch,0,0)))
        attempt(obj,junction,phase,epoch,true);
}
static void __fastcall road(Byte* obj,void*){generate(obj,false,path);}
static void __fastcall junction(Byte* obj,void*){generate(obj,true,intersection);}
}
