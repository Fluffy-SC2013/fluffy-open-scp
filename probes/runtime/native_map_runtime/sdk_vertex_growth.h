#pragma once
namespace vertexGrowth {
using Allocate=long(__cdecl*)(unsigned,void**,void*);
static Allocate allocate;
static long __cdecl grow(unsigned bytes,void** dest,void* bufferOwner){
    // This site is inside the original render-thread Lock. No pointer
    // escapes it. Let EA mark the entry busy and handle every error.
    if(!bufferOwner && bytes && inSdkCity() && !(sceneDevice::current()&1u)){
        const vertexPool::Entry* head=nullptr;
        memcpy(&head,image+0xa6847c,sizeof(head));
        bytes=vertexPool::request(head,bytes);
    }
    return allocate(bytes,dest,bufferOwner);
}
static bool matches(const Byte* base){
    auto digest=[&](unsigned start,unsigned length){
        unsigned h=2166136261u;
        for(unsigned i=0;i<length;i++)h=(h^base[start+i])*16777619u;
        return h;
    };
    return digest(0x73ca0,0x11a)==0xeaf60354 && digest(0x73dd0,0x82)==0xabec773e &&
           digest(0x73e60,0x17a)==0x90602dba && digest(0x74150,0xe0)==0x289fb476;
}
static void prepare(){
    if(!matches(image))return;
    allocate=reinterpret_cast<Allocate>(image+0x73ca0);
    auto site=image+0x73f51;
    Bytes body;
    branch(body,site,reinterpret_cast<Byte*>(grow),0xe8);
    patches.push_back({site,Bytes(site,site+5),body});
}
}
