#pragma once
// EA-only hold-to-compare. Retail and enhanced programs use identical relief,
// sun and room inputs. The normal path binds the actual game-owned shader.
// The general terrain cache has 896-word slots; do not resize or evict it
// for the 24 building color passes. Retain only bytecode until requested.
namespace facadeCompare {
using Shader=IDirect3DPixelShader9;
using Device=IDirect3DDevice9;
struct Entry {
    Shader* key;
    Device* owner;
    Shader* compiled;
    DWORD words[2048];
};
static Entry entries[32];
static unsigned hand;
static SRWLOCK lock=SRWLOCK_INIT;
static thread_local bool held;

static void remember(Device* owner,Shader* key,const DWORD* code,unsigned count){
    if(!count || count>2048)return;
    AcquireSRWLockExclusive(&lock);
    Entry* dest=nullptr;
    for(auto& item:entries){
        if(item.key==key){dest=&item;break;}
        if(!item.key && !dest)dest=&item;
    }
    if(!dest)dest=&entries[hand++%_countof(entries)];
    auto prior=dest->compiled;
    dest->key=key;
    dest->owner=owner;
    dest->compiled=nullptr;
    memcpy(dest->words,code,count*sizeof(DWORD));
    ReleaseSRWLockExclusive(&lock);
    if(prior)prior->Release();
}

static void discard(Shader* key,Device* trim=nullptr){
    Shader* drop[_countof(entries)];
    unsigned n=0;
    AcquireSRWLockExclusive(&lock);
    for(auto& e:entries){
        if(!e.key || (key && key!=e.key) || (trim && trim!=e.owner))continue;
        if(e.compiled)drop[n++]=e.compiled;
        e.compiled=nullptr;
        if(!trim){e.owner=nullptr;e.key=nullptr;}
    }
    ReleaseSRWLockExclusive(&lock);
    for(unsigned i=0;i<n;++i)drop[i]->Release();
}

// Compile once on first use. Do not call D3D creation or final Release
// while holding the table lock. A reset or eviction may race creation.
static Shader* reference(Device* device,Shader* key){
    DWORD code[2048];
    bool found=false;
    Shader* result=nullptr;
    AcquireSRWLockShared(&lock);
    for(const auto& e:entries)if(e.key==key && e.owner==device){
        if(e.compiled){
            result=e.compiled;
            result->AddRef();
        }else{
            memcpy(code,e.words,sizeof(code));
            found=true;
        }
        break;
    }
    ReleaseSRWLockShared(&lock);
    if(!found)return result;
    const auto create=originalShader.get(device);
    if(!create || FAILED(create(device,code,&result)) || !result)return nullptr;
    AcquireSRWLockExclusive(&lock);
    for(auto& e:entries)if(e.key==key && e.owner==device && !e.compiled){
        result->AddRef();
        e.compiled=result;
        break;
    }
    ReleaseSRWLockExclusive(&lock);
    return result;
}
}
