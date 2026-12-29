#pragma once
// SP::cModelInstanceLODSet::Update, EA C14D50. Only the two verified
// callers can enter this path. Reserve/growth stays entirely with EA.
// Worker jobs see numeric snapshots, never game objects or D3D handles.
namespace scene {
constexpr unsigned empty=0x3fffffff,limit=262144;
struct Policy {
    float eye[3],cullSq,lodSq,cuts[4];
    unsigned splits,levels;
};
struct Point {float xyzs[4];};
static_assert(sizeof(Policy)==44 && sizeof(Point)==16);
extern "C" bool sdk_instance_lod(const Policy*,const Point*,Byte*,unsigned);
using Update=void(__thiscall*)(Byte*,const float*,float,float);
using Publish=void(__thiscall*)(Byte*);
static Update stock;
static Publish publish;
static void stabilize(const Policy&,const Policy&,const Point*,Byte*,unsigned);
struct Slice {
    const Policy* policy;
    const Point* points;
    Byte* out;
    unsigned n,mode;
    bool ok;
    const Policy* previous;
    unsigned retained;
    void run(){
        auto prior=_mm_getcsr();
        _mm_setcsr(mode);
        ok=sdk_instance_lod(policy,points,out,n);
        if(ok && previous && retained)stabilize(*policy,*previous,points,out,retained);
        _mm_setcsr(prior);
    }
    static void CALLBACK execute(PTP_CALLBACK_INSTANCE,void* ctx,PTP_WORK){
        static_cast<Slice*>(ctx)->run();
    }
};
static bool classify(const Policy& policy,const Point* points,Byte* out,unsigned n,unsigned lanes,
                     const Policy* previous=nullptr,unsigned retained=0){
    if(retained>n)return false;
    if(!n)return true;
    lanes=(std::min)(n,(std::min)(4u,lanes));
    if(lanes<2){
        if(!sdk_instance_lod(&policy,points,out,n))return false;
        if(previous && retained)stabilize(policy,*previous,points,out,retained);
        return true;
    }
    Slice jobs[4]={};
    PTP_WORK work[4]={};
    for(unsigned k=0;k<lanes;++k){
        unsigned start=n*k/lanes,end=n*(k+1)/lanes;
        jobs[k]={&policy,points+start,out+start,end-start,_mm_getcsr(),false,previous,
                 start<retained?(std::min)(retained,end)-start:0};
        if(k){
            work[k]=CreateThreadpoolWork(Slice::execute,jobs+k,nullptr);
            if(work[k])SubmitThreadpoolWork(work[k]);
        }
    }
    jobs[0].run();
    bool ok=jobs[0].ok;
    for(unsigned k=1;k<lanes;++k){
        if(work[k]){
            WaitForThreadpoolWorkCallbacks(work[k],FALSE);
            CloseThreadpoolWork(work[k]);
        }else jobs[k].run();
        ok=ok && jobs[k].ok;
    }
    return ok;
}
struct Range {
    Byte* begin;
    unsigned size,capacity;
    bool load(Byte* field,unsigned stride){
        unsigned lo=word(field),end=word(field+4),hi=word(field+8);
        if((!lo && hi) || (lo&3) || lo>end || end>hi ||
           (end-lo)%stride || (hi-lo)%stride)return false;
        begin=reinterpret_cast<Byte*>(lo);
        size=(end-lo)/stride;
        capacity=(hi-lo)/stride;
        return true;
    }
};
struct Model {
    Range transforms,colors;
    unsigned used;
};
// Retain one view per model set, never an instance or a transform.
// A slot recycled at the same address is evaluated at its current pose
// against both eyes, so it cannot inherit the old occupant's selection.
struct LastView {
    unsigned set,rows,revision,device;
    Policy policy;
};
static LastView& lastView(Byte* set){
    static thread_local LastView views[512];
    return views[((unsigned(set)>>4)*0x9e3779b9u)>>23];
}
static float distanceSq(const Policy& p,const Point& pt){
    const float x=p.eye[0]-pt.xyzs[0],y=p.eye[1]-pt.xyzs[1],z=p.eye[2]-pt.xyzs[2];
    return (y*y+z*z)+x*x;
}
static bool moved(const LastView& old,Byte* set,Byte* rows,unsigned revision,unsigned device,const Policy& p){
    const auto& prev=old.policy;
    if(!p.splits || old.set!=unsigned(set) || old.rows!=unsigned(rows) ||
       old.revision!=revision || old.device!=device || prev.levels!=p.levels ||
       prev.splits!=p.splits || prev.cullSq!=p.cullSq || memcmp(prev.cuts,p.cuts,sizeof(p.cuts)) ||
       (prev.lodSq==p.lodSq && !memcmp(prev.eye,p.eye,12)) ||
       !(p.lodSq>0 && prev.lodSq>0))return false;
    return true;
}
static void stabilize(const Policy& p,const Policy& prev,const Point* pts,Byte* levels,unsigned retained){
    // One update of hysteresis only on a retreat across one adjacent
    // split. Both samples must lie within one scaled model unit of it.
    // Approaches, culling, large jumps and immediate/overlay draws retain
    // EA's decision. Keep the original material and publication order.
    auto adjust=[&](unsigned i){
        unsigned level=levels[i];
        if(!level || level>=p.levels || level>p.splits)return;
        float s=pts[i].xyzs[3];
        if(!(s>0 && std::isfinite(s)))return;
        float cut=p.cuts[level-1],now=distanceSq(p,pts[i])*p.lodSq;
        float extent=s*s*p.lodSq;
        if(!(cut>extent && now>=cut && (now-cut)*(now-cut)<=4*cut*extent))return;
        float before=distanceSq(prev,pts[i]);
        float prior=before*prev.lodSq;
        if(before<prev.cullSq && prior<cut && (level==1 || prior>=p.cuts[level-2]) &&
           (cut-prior)*(cut-prior)<=4*prior*(s*s*prev.lodSq))levels[i]=Byte(level-1);
    };
    // Most instances on the 8 km map are culled or well away from a
    // split. Test four distance envelopes together, then visit only
    // candidates with the original scalar previous-view checks.
    unsigned i=0;
    const auto zero=_mm_setzero_si128();
    const auto upper=_mm_set1_epi8(char((std::min)(p.splits+1,p.levels)));
    for(;i+16<=retained;i+=16){
        const auto ids=_mm_loadu_si128(reinterpret_cast<const __m128i*>(levels+i));
        const auto inRange=_mm_and_si128(_mm_cmpgt_epi8(ids,zero),_mm_cmpgt_epi8(upper,ids));
        const unsigned valid=unsigned(_mm_movemask_epi8(inRange));
        unsigned mask=valid;
        while(mask){
            unsigned long lane;
            _BitScanForward(&lane,mask);
            const auto start=i+(lane&~3u);
            mask&=~(15u<<(lane&~3u));
            auto x=_mm_loadu_ps(pts[start].xyzs),y=_mm_loadu_ps(pts[start+1].xyzs);
            auto z=_mm_loadu_ps(pts[start+2].xyzs),s=_mm_loadu_ps(pts[start+3].xyzs);
            _MM_TRANSPOSE4_PS(x,y,z,s);
            auto square=[](float eye,__m128 coord){
                auto delta=_mm_sub_ps(_mm_set1_ps(eye),coord);
                return _mm_mul_ps(delta,delta);
            };
            auto distance=_mm_add_ps(_mm_add_ps(square(p.eye[1],y),square(p.eye[2],z)),square(p.eye[0],x));
            auto scale=_mm_set1_ps(p.lodSq);
            auto now=_mm_mul_ps(distance,scale);
            auto extent=_mm_mul_ps(_mm_mul_ps(s,s),scale);
            auto at=[&](unsigned offset){return p.cuts[(levels[start+offset]-1u)&3u];};
            auto cut=_mm_setr_ps(at(0),at(1),at(2),at(3));
            auto delta=_mm_sub_ps(now,cut);
            auto band=_mm_mul_ps(_mm_mul_ps(_mm_set1_ps(4.f),cut),extent);
            unsigned candidates=unsigned(_mm_movemask_ps(_mm_cmple_ps(_mm_mul_ps(delta,delta),band)));
            candidates&=valid>>(lane&~3u);
            while(candidates){
                unsigned long idx;
                _BitScanForward(&idx,candidates);
                adjust(start+idx);
                candidates&=candidates-1;
            }
        }
    }
    for(;i<retained;i++)adjust(i);
}
struct Snapshot {
    sdk_va::ScratchArray<Point> points;
    sdk_va::ScratchArray<unsigned> slots;
    sdk_va::ScratchArray<Byte> levels;
    bool busy=false;
    bool reserve(unsigned count){
        if(busy || count>limit)return false;
        try{
            if(points.size()<count)points.resize(count);
            if(slots.size()<count)slots.resize(count);
            if(levels.size()<count)levels.resize(count);
        }catch(const std::bad_alloc&){return false;}
        return true;
    }
};
static void setEnd(Byte* range,Byte* end){memcpy(range+4,&end,4);}
static float scalar(const Byte* p){float x;memcpy(&x,p,4);return x;}
static unsigned parallelism(unsigned n){
    // Thread-pool dispatch outweighed the vector kernel on small sets.
    if(n<65536)return 1;
    SYSTEM_INFO info={};GetSystemInfo(&info);
    return info.dwNumberOfProcessors>=8 && n>=131072?4:info.dwNumberOfProcessors>=4?2:1;
}
using Classify=decltype(&classify);
static bool update(Byte* set,const float* eye,float cull,float lod,Snapshot& snap,
                   Classify classifyPoints=classify){
    auto city=ReadPointerAcquire(&sdkTerrain);
    if(!city || !eye || snap.busy || (_mm_getcsr()&0x7f80)!=0x1f80)return false;
    const unsigned version=city12::epoch(),device=sceneDevice::current();
    if(device&1)return false;
    Policy p={};
    p.levels=word(set+0x188);p.splits=word(set+0x190);
    if(!p.levels || p.levels>4 || p.splits>4)return false;
    Range rows{},colors{},now{},tints{};
    if(!rows.load(set+0x198,60) || !now.load(set+0x1c8,56) ||
       rows.size>limit || now.size>limit-rows.size || rows.size+now.size<256)return false;
    const unsigned first=word(set+0x1a8);
    if(first!=empty && first>=rows.size)return false;
    const bool rgba=word(set+0x1c0)!=empty;
    if(rgba && (!colors.load(set+0x1b0,20) || !tints.load(set+0x1d8,16) ||
                tints.size<now.size))return false;
    Model models[4]={};
    for(unsigned k=0;k<p.levels;k++){
        auto base=set+96*k;
        if(!models[k].transforms.load(base+0x18,56) ||
           !models[k].colors.load(base+0x28,16))return false;
    }
    if(!snap.reserve(rows.size+now.size))return false;
    snap.busy=true;
    struct Scope {bool& busy;~Scope(){busy=false;}} guard{snap.busy};
    memcpy(p.eye,eye,12);
    float distance=scalar(set+0x194);
    p.cullSq=((distance*distance)*cull)*cull;
    p.lodSq=lod*lod;
    if(p.splits){
        auto cuts=reinterpret_cast<const Byte*>(word(set+0x18c));
        if(!cuts)return false;
        for(unsigned i=0;i<p.splits;++i){
            const float cut=scalar(cuts+4*i);
            p.cuts[i]=cut*cut;
        }
    }
    if(first==empty && !now.size)return false;
    unsigned count=0,occupied=0;
    // Retained slots have a free bit and an enabled bit. Immediate
    // transforms have neither filter and follow all retained instances.
    for(unsigned i=first;i<rows.size;++i){
        auto row=rows.begin+i*60;
        const unsigned tag=word(row);
        if(tag&0x80000000u){
            if(i==first || ((tag&0x40000000u) && i+1!=rows.size))return false;
            continue;
        }
        if((tag&0x40000000u) && i+1!=rows.size)return false;
        ++occupied;
        if(!(row[4]&4))continue;
        if(rgba && i>=colors.size)return false;
        snap.slots[count]=i;
        memcpy(&snap.points[count++],row+8,16);
    }
    // EA reserves for every occupied slot, even if disabled or culled.
    // A miss must not change either destination vector or its capacity.
    for(unsigned k=0;k<p.levels;k++)
        if(models[k].transforms.capacity<occupied+now.size ||
           models[k].colors.capacity<occupied+now.size)return false;
    const unsigned retained=count;
    for(unsigned i=0;i<now.size;i++)memcpy(&snap.points[count++],now.begin+56*i+4,16);
    // Share only copied numeric inputs. The workers classify and stabilize
    // disjoint slices; immediate instances have no previous-view correction.
    auto& history=lastView(set);
    const auto old=history;
    const auto previous=moved(old,set,rows.begin,version,device,p)?&old.policy:nullptr;
    if(!classifyPoints(p,snap.points.data(),snap.levels.data(),count,parallelism(count),previous,retained) ||
       city!=ReadPointerAcquire(&sdkTerrain) || version!=city12::epoch() ||
       device!=sceneDevice::current())return false;
    history={unsigned(set),unsigned(rows.begin),version,device,p};
    // Publish only on the original caller, in slot order, keeping the
    // transform revision and RGBA attached to the same instance.
    auto emit=[&](unsigned i){
        const unsigned level=snap.levels[i];
        auto& model=models[level];
        bool live=i<retained;
        unsigned at=live?snap.slots[i]:i-retained;
        const Byte* pose=live?rows.begin+60*at+4:now.begin+56*at;
        memcpy(model.transforms.begin+56*model.used,pose,56);
        if(rgba){
            const Byte* color=live?colors.begin+20*at+4:tints.begin+16*at;
            memcpy(model.colors.begin+16*model.used,color,16);
        }
        ++model.used;
    };
    // Skip whole groups of culled rows. Walk mixed masks in ascending
    // slot order, retaining the unchecked straight run for dense blocks.
    unsigned i=0;
    const auto limitLevel=_mm_set1_epi8(char(p.levels-1));
    for(;i+16<=count;i+=16){
        const auto ids=_mm_loadu_si128(reinterpret_cast<const __m128i*>(snap.levels.data()+i));
        unsigned visible=unsigned(_mm_movemask_epi8(_mm_cmpeq_epi8(_mm_max_epu8(ids,limitLevel),limitLevel)));
        if(visible==65535u){
            for(unsigned j=0;j<16;j++)emit(i+j);
        }else while(visible){
            unsigned long bit;
            _BitScanForward(&bit,visible);
            emit(i+bit);
            visible&=visible-1;
        }
    }
    for(;i<count;i++)if(snap.levels[i]<p.levels)emit(i);
    for(unsigned k=0;k<p.levels;k++){
        auto& m=models[k];
        setEnd(set+96*k+0x18,m.transforms.begin+56*m.used);
        setEnd(set+96*k+0x28,rgba?m.colors.begin+16*m.used:m.colors.begin);
    }
    setEnd(set+0x1c8,now.begin);
    setEnd(set+0x1d8,reinterpret_cast<Byte*>(word(set+0x1d8)));
    for(unsigned k=0;k<p.levels;k++)publish(set+8+96*k);
    return true;
}
static Snapshot& localSnapshot(){
    static thread_local Snapshot scratch;
    return scratch;
}
static void __fastcall submit(Byte* set,void*,const float* eye,float cull,float lod){
    auto& scratch=localSnapshot();
    if(!update(set,eye,cull,lod,scratch)){
        lastView(set)={};
        stock(set,eye,cull,lod);
    }
}
static bool matches(const Byte* base){
    auto digest=[&](unsigned start,unsigned length){
        unsigned h=2166136261u;
        for(unsigned i=0;i<length;i++)h=(h^base[start+i])*16777619u;
        return h;
    };
    return digest(0x814d50,0x79d)==0x6c827d63 && digest(0x812ed0,0x34)==0xfefedee1 &&
           digest(0xb9550,0x65)==0xdb82b3f9 && digest(0x27faf2,0x49)==0xd4a75281 &&
           digest(0x4443b0,0x49)==0xde8f4251;
}
static void prepare(){
    if(!matches(image))return;
    stock=reinterpret_cast<Update>(image+0x814d50);
    publish=reinterpret_cast<Publish>(image+0x812f90);
    for(unsigned rva:{0x27fb24u,0x4443e9u}){
        auto site=image+rva;
        Bytes body;
        branch(body,site,reinterpret_cast<Byte*>(submit),0xe8);
        patches.push_back({site,Bytes(site,site+5),body});
    }
}
}
