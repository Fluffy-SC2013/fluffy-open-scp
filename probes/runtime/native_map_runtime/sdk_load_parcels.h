#pragma once
// EA cZoningLot::UpdateOverlapperDistances -> cLotOverlapInfo::SetHitDistSq
// -> cLotParcel::PolyIntersectsParcel(points, count, depthSq).
namespace loadAccel::parcels {
static Byte* (__cdecl *zoning)();
static bool (__thiscall *stockPoly)(Byte*,const float*,int,float*);
static void (__thiscall *stockSet)(Byte*,float,Byte*,const float*,unsigned);
static bool matches(const Byte* base){
    auto body=[&](unsigned start,unsigned size,unsigned expected){
        unsigned hash=2166136261u;
        for(unsigned i=0;i<size;++i)hash=(hash^base[start+i])*16777619u;
        return hash==expected;
    };
    return body(0x4628c0,0x29d,0x3bd85f87) && body(0x45d2d0,0x9c,0xcd1ebdd5) &&
           body(0x2382e0,6,0xb65a9287) && body(0x2dbfa0,0x55,0x0fe59b38) &&
           body(0x11e550,0x1f5,0x6147a015) && body(0x11f1d0,0x1ab,0x3d59af6b) &&
           body(0x11f380,0xb4,0x2b47edf6) && word(base+0x92a14c)==0x4a800000u;
}
static constexpr float limit=4194304.f;
static __forceinline __m128 nearest(__m128 x,__m128 y,const float* parcel){
    auto distance=[&](unsigned i){
        auto u=_mm_sub_ps(x,_mm_set1_ps(parcel[i]));
        auto v=_mm_sub_ps(y,_mm_set1_ps(parcel[i+1]));
        return _mm_add_ps(_mm_mul_ps(v,v),_mm_mul_ps(u,u));
    };
    return _mm_min_ps(distance(0),distance(2));
}
static __forceinline __m128 select(__m128 mask,__m128 yes,__m128 no){
    return _mm_or_ps(_mm_and_ps(mask,yes),_mm_andnot_ps(mask,no));
}
// Unlike LineIntersectsConvexPolygon, this caller observes no partial
// interval or edge on rejection. Keep one subject segment per SIMD lane,
// walk all four parcel edges in native order, reduce only valid distances.
static bool overlap(const float* p,const float* q,float& depth){
    auto a=_mm_loadu_ps(q),b=_mm_loadu_ps(q+4);
    auto x=_mm_shuffle_ps(a,b,_MM_SHUFFLE(2,0,2,0));
    auto y=_mm_shuffle_ps(a,b,_MM_SHUFFLE(3,1,3,1));
    auto bx=_mm_shuffle_ps(x,x,_MM_SHUFFLE(2,1,0,3));
    auto by=_mm_shuffle_ps(y,y,_MM_SHUFFLE(2,1,0,3));
    auto dx=_mm_sub_ps(bx,x),dy=_mm_sub_ps(by,y);
    const auto zero=_mm_setzero_ps(),one=_mm_set1_ps(1.f);
    // Both front tests and the clipper walk the same four directed edges.
    // Reuse their endpoints, including identical ray results at equal Y.
    auto front=[&](float h,__m128& mask){
        auto py=_mm_set1_ps(h);
        mask=_mm_xor_ps(_mm_cmpgt_ps(y,py),_mm_cmpgt_ps(by,py));
        if(!_mm_movemask_ps(mask))return x;
        auto denom=select(mask,dy,one);
        return _mm_add_ps(x,_mm_div_ps(_mm_mul_ps(dx,_mm_sub_ps(py,y)),denom));
    };
    auto odd=[](__m128 mask,__m128 ray,float px){
        auto bits=_mm_movemask_ps(_mm_and_ps(mask,_mm_cmpgt_ps(ray,_mm_set1_ps(px))));
        return ((0x6996u>>bits)&1)!=0;
    };
    __m128 mask;
    auto ray=front(p[1],mask);
    if(odd(mask,ray,p[0])){depth=0;return true;}
    if(p[1]!=p[3])ray=front(p[3],mask);
    if(odd(mask,ray,p[2])){depth=0;return true;}
    const auto eps=_mm_set1_ps(1.f/65536.f);
    auto lo=zero,hi=one,inside=zero;
    // Zero-length segments contribute exactly the point test below.
    auto rejected=_mm_and_ps(_mm_cmpeq_ps(x,bx),_mm_cmpeq_ps(y,by));
    for(unsigned i=0,j=6;i<8;j=i,i+=2){
        auto u=_mm_set1_ps(p[j]-p[i]),v=_mm_set1_ps(p[j+1]-p[i+1]);
        auto sx=_mm_sub_ps(x,_mm_set1_ps(p[i])),sy=_mm_sub_ps(y,_mm_set1_ps(p[i+1]));
        auto crosses=_mm_xor_ps(_mm_cmpgt_ps(_mm_set1_ps(p[i+1]),y),
                                _mm_cmpgt_ps(_mm_set1_ps(p[j+1]),y));
        if(_mm_movemask_ps(crosses)){
            auto edgeX=_mm_set1_ps(p[i]);
            if(p[j]!=p[i])edgeX=_mm_add_ps(_mm_div_ps(_mm_mul_ps(u,sy),v),edgeX);
            inside=_mm_xor_ps(inside,_mm_and_ps(crosses,_mm_cmpgt_ps(edgeX,x)));
        }
        if(_mm_comilt_ss(_mm_add_ps(_mm_mul_ps(v,v),_mm_mul_ps(u,u)),eps))continue;
        auto den=_mm_xor_ps(_mm_set1_ps(-0.f),_mm_sub_ps(_mm_mul_ps(dy,u),_mm_mul_ps(v,dx)));
        auto num=_mm_sub_ps(_mm_mul_ps(sy,u),_mm_mul_ps(v,sx));
        auto parallel=_mm_cmplt_ps(_mm_andnot_ps(_mm_set1_ps(-0.f),den),eps);
        rejected=_mm_or_ps(rejected,_mm_and_ps(parallel,_mm_cmplt_ps(num,zero)));
        auto t=_mm_div_ps(num,select(parallel,one,den));
        lo=select(_mm_cmple_ps(den,_mm_set1_ps(-1.f/65536.f)),_mm_max_ps(t,lo),lo);
        hi=select(_mm_cmpge_ps(den,eps),_mm_min_ps(t,hi),hi);
    }
    auto clipped=_mm_andnot_ps(rejected,_mm_cmple_ps(lo,hi));
    depth=limit;
    if(!_mm_movemask_ps(_mm_or_ps(inside,clipped)))return false;
    auto best=select(inside,nearest(x,y,p),_mm_set1_ps(limit));
    auto at=[&](__m128 t){
        return nearest(_mm_add_ps(x,_mm_mul_ps(t,dx)),_mm_add_ps(y,_mm_mul_ps(t,dy)),p);
    };
    best=_mm_min_ps(best,select(clipped,_mm_min_ps(at(lo),at(hi)),_mm_set1_ps(limit)));
    best=_mm_min_ps(best,_mm_movehl_ps(best,best));
    depth=(std::min)(limit,_mm_cvtss_f32(_mm_min_ss(best,_mm_shuffle_ps(best,best,1))));
    return true;
}
static bool bounded(const float* p){
    auto valid=[](__m128 x){
        return _mm_cmple_ps(_mm_andnot_ps(_mm_set1_ps(-0.f),x),_mm_set1_ps(1048576.f));
    };
    return _mm_movemask_ps(_mm_and_ps(valid(_mm_loadu_ps(p)),valid(_mm_loadu_ps(p+4))))==15;
}
// Same current stamp and slot checks as 0x2dbfa0. Borrow only the two
// coordinates from each 12-byte point. Nothing survives the call.
static bool gather(Byte* parcel,float* p){
    auto game=zoning();
    if(!game)return false;
    auto start=word(game+0x98),end=word(game+0x9c),points=word(game+0xa8);
    if(!start || end<start || !points || word(game+0xac)<points)return false;
    unsigned count=(std::min)((end-start)/4,(word(game+0xac)-points)/12);
    for(unsigned i=0;i<4;++i){
        unsigned slot=word(parcel+4*i);
        if(slot>=count || int(word(reinterpret_cast<Byte*>(start+slot*4)))<=0)return false;
        memcpy(p+2*i,reinterpret_cast<const void*>(points+12*slot),8);
    }
    return bounded(p);
}
static bool active(){
    return ReadAcquire(&load42::generation) && retail::supportedMxcsr(_mm_getcsr());
}
static bool __fastcall poly(Byte* parcel,void*,const float* q,int n,float* depth){
    float p[8];
    if(n!=4 || !active() || !parcel || !retail::valid(depth) || !retail::valid(q) ||
       !retail::separate(depth,4,q,32) || !bounded(q) || !gather(parcel,p))
        return stockPoly(parcel,q,n,depth);
    return overlap(p,q,*depth);
}
// The graphics polygon, parcel and bit 0 are invariant over all six
// iterations at 0x45d2f4. Compute it once but preserve all six ordered
// updates, including ties and the channel 5 write on the last iteration.
static void __fastcall set(Byte* hit,void*,float dist,Byte* parcel,const float* q,unsigned flags){
    float p[8];
    if(!(flags&1) || !active() || !hit || !parcel || !retail::valid(q) ||
       !retail::separate(hit,40,q,32) || !retail::separate(hit,40,parcel,76) ||
       !bounded(q) || !gather(parcel,p))
        return stockSet(hit,dist,parcel,q,flags);
    float graphics;
    bool found=overlap(p,q,graphics);
    auto distances=reinterpret_cast<float*>(hit+16);
    *reinterpret_cast<unsigned*>(hit+12)|=flags&63u;
    for(unsigned i=0;i<6;++i){
        if((flags&(1u<<i)) && !(dist>distances[i]))distances[i]=dist;
        if(found && !(graphics>distances[5]))distances[5]=graphics;
    }
}
}
