#pragma once
// Known immutable PR42 shaders only. Hold a reference within the active
// device scene. Per-scene residency cannot keep a device alive across
// normal teardown. CPU bytecode remains versioned by the SDK cache.
namespace draw {static bool eligible(IDirect3DDevice9*);}
namespace resident {
using Shader=IDirect3DPixelShader9;
struct Slot {
    Shader* shader;
    unsigned count;
    DWORD code[2048];
};
struct Store {
    IDirect3DDevice9* device;
    unsigned generation,live,hand;
    Slot slots[16];
};
static thread_local Store* store;
static unsigned budget(unsigned available){return available>=256?16u:available>=128?4u:0u;}
static void drop(){
    auto prior=store;
    store=nullptr;
    if(!prior)return;
    for(unsigned i=0;i<prior->live;i++)prior->slots[i].shader->Release();
    HeapFree(GetProcessHeap(),0,prior);
}
static void trim(unsigned keep){
    if(!keep){drop();return;}
    while(store && store->live>keep){
        auto shader=store->slots[--store->live].shader;
        shader->Release();
    }
}
static Shader* lookup(IDirect3DDevice9* device,const DWORD* words,unsigned count,unsigned available){
    if(!store)return nullptr;
    if(store->device!=device || store->generation!=sceneDevice::current() ||
       !draw::eligible(device)){drop();return nullptr;}
    trim(budget(available));
    if(!store || !count || count>2048)return nullptr;
    for(unsigned i=0;i<store->live;i++){
        auto& item=store->slots[i];
        if(item.count==count && !memcmp(item.code,words,count*sizeof(DWORD))){
            item.shader->AddRef();
            return item.shader;
        }
    }
    return nullptr;
}
static void keep(IDirect3DDevice9* device,Shader* shader,const DWORD* words,unsigned count,unsigned available){
    const unsigned limit=budget(available),generation=sceneDevice::current();
    if(!shader || !count || count>2048 || !limit || (generation&1) || !draw::eligible(device))return;
    if(!store){
        store=static_cast<Store*>(HeapAlloc(GetProcessHeap(),HEAP_ZERO_MEMORY,sizeof(Store)));
        if(!store)return;
        store->device=device;store->generation=generation;
    }
    if(device!=store->device || generation!=store->generation)return;
    trim(limit);
    bool full=store->live==limit;
    auto& item=store->slots[full?store->hand++%limit:store->live++];
    auto prior=full?item.shader:nullptr;
    shader->AddRef();
    item.shader=shader;item.count=count;
    memcpy(item.code,words,count*sizeof(DWORD));
    if(prior)prior->Release();
}
}
