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
#ifdef OPENSCP_SCENE111
// Acknowledging the key and switching a material are distinct UI states.
// A city without a matching facade must never show the green confirmation.
enum class Feedback { Off, Unavailable, Requested, Applied };
static std::atomic<Feedback> feedback{Feedback::Off};
// Streaming duplicate programs can evict the 32 comparison slots while
// the actual shader is still alive. Keep lightweight coverage identities
// separately, including normal/depth programs with no reference color.
struct Surface {Device* owner;Shader* key;};
static Surface surfaces[256];
static unsigned surfaceHand;
static void trackSurface(Device* device,Shader* shader){
    AcquireSRWLockExclusive(&lock);
    Surface* dest=nullptr;
    for(auto& item:surfaces){
        if(item.key==shader){dest=&item;break;}
        if(!item.key && !dest)dest=&item;
    }
    if(!dest)dest=&surfaces[surfaceHand++%_countof(surfaces)];
    *dest={device,shader};
    ReleaseSRWLockExclusive(&lock);
}
static bool building(Device* device,Shader* shader){
    if(!shader)return false;
    AcquireSRWLockShared(&lock);
    bool found=false;
    for(const auto& s:surfaces)if(s.key==shader && s.owner==device){found=true;break;}
    if(!found)for(const auto& e:entries)
        if(e.owner==device && e.compiled==shader){found=true;break;}
    ReleaseSRWLockShared(&lock);
    return found;
}
static void beginComparison(bool pressed,bool available){
    held=pressed && available;
    feedback=!pressed?Feedback::Off:held?Feedback::Requested:Feedback::Unavailable;
}
static void showComparison(Device* device,Feedback state,IDirect3DSurface9* source=nullptr){
    if(state==Feedback::Off)return;
    Microsoft::WRL::ComPtr<IDirect3DSurface9> back;
    if(!source){
        if(FAILED(device->GetBackBuffer(0,0,D3DBACKBUFFER_TYPE_MONO,&back)))return;
        source=back.Get();
    }
    D3DSURFACE_DESC image{};
    if(FAILED(source->GetDesc(&image)) || image.Width<64 || image.Height<64)return;
    // Paint the same LDR surface that carries the Vulkan divider. At the
    // end of the scene RT0 can already be another offscreen target. ColorFill
    // takes the destination explicitly and does not require rebinding RT0.
    const LONG center=LONG(image.Width/2),half=LONG(image.Width/6);
    const LONG h=2+LONG(image.Height/270);
    auto bar=[&](LONG radius,LONG y,LONG height,D3DCOLOR color){
        RECT rect{center-radius,y,center+radius,y+height};
        device->ColorFill(source,&rect,color);
    };
    const bool second=state==Feedback::Applied || state==Feedback::Unavailable;
    bar(half+2,h-2,second?2*h+6:h+4,0xff101820u);
    bar(half,h,h,0xffffc329u);
    if(state==Feedback::Applied)bar(half,2*h+2,h,0xff38e887u);
    if(state==Feedback::Unavailable)bar(half/2,2*h+2,h,0xffff4040u);
    // Keep the acknowledgement visible below a window border or HUD.
    // Two edge marks distinguish full-screen reference from F8's split.
    const LONG y=LONG(image.Height)/3;
    for(LONG x:{h,LONG(image.Width)-2*h}){
        RECT edge{x,y,x+h,2*y};
        device->ColorFill(source,&edge,0xffffc329u);
    }
}
#endif

static void remember(Device* owner,Shader* key,const DWORD* code,unsigned count){
    if(!key || count>2048 || (count && !code))return;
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
    if(count)memcpy(dest->words,code,count*sizeof(DWORD));
    else dest->words[0]=0;
    ReleaseSRWLockExclusive(&lock);
    if(prior)prior->Release();
}

static void discard(Shader* key,Device* trim=nullptr){
    Shader* drop[_countof(entries)];
    unsigned n=0;
    AcquireSRWLockExclusive(&lock);
#ifdef OPENSCP_SCENE111
    if(!trim)for(auto& s:surfaces)if(!key || key==s.key)s={};
#endif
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
        }else if(e.words[0]){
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
