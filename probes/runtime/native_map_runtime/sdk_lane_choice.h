#pragma once
namespace vehicles30 {
// GetNextLane, T12 24A1A780. Cache numeric identities only. Never follow a
// vehicle pointer from an earlier call after a despawn or a map change.
struct Reservations {
    struct Entry {
        unsigned long long key;
        unsigned vehicle;
        unsigned short prev,next;
        Byte turn;
    };
    static constexpr unsigned maxEntries=8192;
    Entry slots[maxEntries+1]; // one-based handles, zero terminates a directed link
    unsigned short heads[32768];
    // Only live heads need counters. Move them with the head on insertion
    // and removal instead of reserving four counters for every road.
    using Counts=std::array<unsigned short,4>;
    Counts totals[maxEntries+1];
    const Counts& counts(unsigned link)const{return totals[heads[link]];}
    unsigned epoch;
    unsigned network;
    void clear(){
        memset(slots,0,sizeof slots);
        memset(heads,0,sizeof heads);
        memset(totals,0,sizeof totals);
    }
    void reset(unsigned id){
        unsigned current=city12::routeEpoch();
        if(current==epoch && network==id)return;
        clear();
        network=id;epoch=current;
    }
    void discard(Entry& item){
        if(!item.key)return;
        unsigned link=(item.key>>4)&32767;
        auto& total=totals[heads[link]];
        --total[item.key&3];
        if(!item.prev && item.next)totals[item.next]=total;
        if(item.prev)slots[item.prev].next=item.next;
        else heads[link]=item.next;
        if(item.next)slots[item.next].prev=item.prev;
        item={};
    }
    void reserve(Entry& item,unsigned long long key,unsigned vehicle,Byte turn){
        discard(item);
        unsigned link=(key>>4)&32767;
        auto index=static_cast<unsigned short>(&item-slots);
        item={key,vehicle,0,heads[link],turn};
        if(item.next)slots[item.next].prev=index;
        totals[index]=counts(link);
        ++totals[index][key&3];
        heads[link]=index;
    }
    // Resolve IDs through the live table before using any vehicle fields.
    // Only contenders for this directed link can affect the current score.
    bool prune(Byte* obj,unsigned link){
        unsigned prev=0,remaining=maxEntries;
        for(auto i=heads[link];i;){
            // All reservations are disposable predictions. A broken chain
            // must not trap the owner or drive an unchecked unlink.
            if(!remaining-- || i>maxEntries){clear();return false;}
            auto& item=slots[i];
            if(!item.key || ((item.key>>4)&32767)!=link || item.prev!=prev ||
               item.next>maxEntries || (item.next && slots[item.next].prev!=i)){
                clear();return false;
            }
            auto index=i;
            i=item.next;
            auto v=lookup(obj,item.vehicle);
            if(!v || (unsigned(v)>>2)!=(item.key>>34) ||
               (word(v+0x9c)&65535)!=((item.key>>19)&32767) ||
               (word(v+0xa0)&65535)!=link || v[0x1d2]!=((item.key>>2)&3) ||
               v[0xa3]!=item.turn || (word(v+0x40)&0x20000))discard(item);
            else prev=index;
        }
        return true;
    }
};
static Reservations book;
static SRWLOCK bookLock=SRWLOCK_INIT;
struct ReservationGuard {
    ReservationGuard(){AcquireSRWLockExclusive(&bookLock);}
    ~ReservationGuard(){ReleaseSRWLockExclusive(&bookLock);}
};
static bool dual(unsigned type){return type==2 || type==34 || type==36 || type==110;}
#ifdef OPENSCP_TRAFFIC64
// Only stable, busy links merit speculative processing. A changed car,
// lane boundary or length invalidates a completed job, even in the same tick.
static bool remoteSpaces(unsigned link,unsigned count,float length,const Byte* row,
                         city12::road_edit::Range list,unsigned mask,float* score){
    unsigned cars=(list.end-list.start)/20;
    if(cars<4 || cars>64 || count>4)return false;
    const unsigned mx=_mm_getcsr();
    if(!retail::supportedMxcsr(mx)){
        return false;
    }
    const unsigned ftz=retail::mxcsrFtzBit(mx);
    traffic37::Access access;
    auto s=access.s;
    if(!s)return false;
    auto& q=s->memory->lanes[(link*2654435761u)>>27];
    auto& h=q.h;
    LONG status=s->status(h);
    if(status==1)return false;
    unsigned version=city12::routeEpoch(),dir=link&1;
    bool match=status==2 && h.key==link && h.epoch==version && h.reserved==ftz;
    if(!match && !traffic37::Session::permit(s->laneTick,s->lanesLeft))return false;
    unsigned values[148]={1,link,count,word(&length)};
    unsigned used=4;
    for(unsigned i=0;i<count;++i){
        values[used++]=word(row+32+dir*16+i*4);
        values[used++]=word(row+(dir^1)*16+i*4);
    }
    values[used++]=cars;
    for(unsigned pos=list.start;pos<list.end;pos+=20){
        auto item=reinterpret_cast<const Byte*>(pos);
        values[used++]=word(item);
        values[used++]=word(item+8);
    }
    if(match && h.count==used && !memcmp(q.values,values,used*4)){
        for(unsigned i=0;i<count;++i)if(mask&(1u<<i))score[i]=q.result[i];
        return true;
    }
    if(match && !traffic37::Session::permit(s->laneTick,s->lanesLeft))return false;
    memcpy(q.values,values,used*4);
    h.reserved=ftz;
    s->post(h,version,link,used);
    return false;
}
#endif
// 24A12420: first obstruction in each candidate lane. A vehicle spanning
// the dividing line occupies both lanes until it finishes moving.
static bool spaces(Network net,unsigned link,unsigned count,unsigned mask,float* score,unsigned* vacant=nullptr){
    unsigned seg=link>>1,dir=link&1;
    float length=net.length(seg),start[4]={};
    auto rows=range(net.obj,0x21c);
    if(!length || !rows.has(seg,76))return false;
    auto row=reinterpret_cast<Byte*>(rows.start)+76*seg;
    for(unsigned i=0;i<count;i++){
        start[i]=real(row+32+dir*16+i*4);
        float end=real(row+(dir^1)*16+i*4);
        score[i]=std::fabs(end-start[i])*length;
        if(!std::isfinite(score[i]))return false;
    }
    auto path=reinterpret_cast<Byte*>(range(net.obj,0x110).start)+56*seg;
    auto list=range(path,24+16*dir);
    if(!list.validFor(20))return false;
    const unsigned cars=(list.end-list.start)/20;
    if(vacant)*vacant=0;
    for(unsigned n=(std::min)(4096u,cars);n && mask;){
#ifdef OPENSCP_TRAFFIC64
        // Resolve the nearest four entries first. In a queue this often
        // settles all candidate lanes without copying the entire list.
        // Only lanes still missing an obstruction can use the full reply.
        if(n+4==cars && ReadAcquire(&traffic37::enabled) &&
           remoteSpaces(link,count,length,row,list,mask,score)){
            // A clear lane returns its entire span. A car at the far
            // stop line already consumes eight metres of that span.
            if(vacant)for(unsigned i=0;i<count;i++){
                float end=real(row+(dir^1)*16+i*4);
                if((mask&(1u<<i)) && score[i]==std::fabs(end-start[i])*length)*vacant|=1u<<i;
            }
            return true;
        }
#endif
        auto item=reinterpret_cast<Byte*>(list.start)+20*(--n);
        float p=real(item),x=real(item+8)-0.5f;
        if(!std::isfinite(p) || !(x>=-0.5f && x<=count-0.5f))continue;
        int nearLane=int(std::floor(x+0.5f));
        bool split=std::fabs(x-nearLane)>0.1f;
        for(unsigned i=0;i<count;i++){
            if(!(mask&(1u<<i)))continue;
            if(split ? std::fabs(x-i)>=1.f : i!=(std::min)(unsigned(nearLane),count-1))continue;
            score[i]=std::fabs(start[i]-p)*length-8.f;
            mask&=~(1u<<i);
        }
    }
    if(vacant && cars<=4096)*vacant=mask;
    return true;
}
// A reservation occupies a place even before the car reaches the new
// segment. Fill empty through lanes first, then prefer the longest
// remaining gap. Ties keep the native lane or its closest neighbour.
static unsigned fillThrough(unsigned stock,unsigned count,unsigned mask,unsigned vacant,const float* room,
                            const Reservations::Counts& booked){
    // Small differences in stop-line geometry must not pull cars out
    // of their own free lane and into a neighbouring stream.
    if((vacant&(1u<<stock)) && !booked[stock] && room[stock]>25.f)return stock;
    unsigned best=stock;
    float bestGap=-FLT_MAX;
    bool clear=false;
    for(unsigned i=0;i<count;i++){
        if(!(mask&(1u<<i)))continue;
        float gap=room[i]-8.f*booked[i];
        if(!(gap>=12.f))continue;
        bool open=(vacant&(1u<<i)) && !booked[i] && gap>25.f;
        if(clear && !open)continue;
        if(open!=clear || gap>bestGap ||
           (gap==bestGap && std::abs(int(i)-int(stock))<std::abs(int(best)-int(stock)))){
            best=i;bestGap=gap;clear=open;
        }
    }
    float own=room[stock]-8.f*booked[stock];
    if(!clear && own>=12.f && booked[stock]<=booked[best] && bestGap<own+8.f)return stock;
    return best;
}
static bool vehicleId(Byte* obj,Byte* agent,unsigned from,unsigned& id,unsigned transaction=UINT_MAX){
    auto path=reinterpret_cast<Byte*>(range(obj,0x110).start)+56*(from>>1);
    auto list=range(path,24+16*(from&1));
    if(!list.validFor(20) || list.end-list.start>4096*20)return false;
    if(trafficMode::assisted && transaction<=INT_MAX && list.end-list.start>20){
        // GetNextLane already supplies the transaction index. A long queue
        // should take one linear pass to index, not one search per car.
        // Store only tentative offsets. Check membership, slot identity and
        // the live agent on every use, including after a reorder or despawn.
        static thread_local unsigned short offsets[8192];
        const unsigned n=(list.end-list.start)/20;
        auto key=[&](unsigned i){return word(reinterpret_cast<const Byte*>(list.start)+20*i+16);};
        const unsigned pos=offsets[transaction&8191];
        bool found=pos<n && key(pos)==transaction;
        if(!found){
            for(unsigned i=0;i<n;i++){
                const unsigned k=key(i);
                if(k<=INT_MAX)offsets[k&8191]=static_cast<unsigned short>(i);
                found|=k==transaction;
            }
        }
        if(found && lookup(obj,transaction)==agent){id=transaction;return true;}
    }
#ifdef OPENSCP_TRAFFIC64
    auto frame=motion48::current;
    unsigned short* hint=nullptr;
    if(frame && frame->obj==obj && frame->cache && list.end-list.start>20){
        hint=&frame->cache->positionOf(agent);
        unsigned offset=20u*(*hint);
        if(offset<list.end-list.start){
            unsigned key=word(reinterpret_cast<Byte*>(list.start+offset)+16);
            if(key<=INT_MAX && lookup(obj,key)==agent){id=key;return true;}
        }
    }
#endif
    for(unsigned cursor=list.start;cursor<list.end;cursor+=20){
        unsigned candidate=word(reinterpret_cast<Byte*>(cursor)+16);
        if(candidate<=INT_MAX && lookup(obj,candidate)==agent){
#ifdef OPENSCP_TRAFFIC64
            if(hint)*hint=static_cast<unsigned short>((cursor-list.start)/20);
#endif
            id=candidate;return true;
        }
    }
    return false;
}
static unsigned selectLane(Byte* obj,Byte* agent,unsigned caller,unsigned stockLane,unsigned transaction=UINT_MAX){
    if(!obj || !agent || stockLane>3 || word(obj)!=0xd26b84 || word(obj+0x30)!=0x54abdf8c)return stockLane;
    unsigned flags=word(agent+0x40),from=word(agent+0x9c)&65535,to=word(agent+0xa0)&65535;
    unsigned current=agent[0x1d2],turn=agent[0xa3];
    if((flags&0x20000) || current>3 || (from|to)>=32768)return stockLane;
    bool consume=caller==0x72e575;
    Network net{obj};
    unsigned before,after;
    if(!net.lanes(from>>1,before) || !net.lanes(to>>1,after) || stockLane>=after)return stockLane;
    ReservationGuard guard;
    book.reset(unsigned(obj));
    unsigned id=unsigned(agent)>>2;
    if(!book.prune(obj,to))return stockLane;
    auto bucket=book.slots+1+8*((id*0x9e3779b1u)>>22);
    auto key=(static_cast<unsigned long long>(id)<<34)|(from<<19)|(to<<4)|(current<<2);
    unsigned cached=4;
    for(unsigned i=0;i<8;i++){
        auto& slot=bucket[i];
        if((slot.key&~3ull)==key)cached=unsigned(slot.key&3);
        if(consume && slot.key>>34==id)book.discard(slot);
    }
    if(cached<after)return cached;
    if(consume){
        if((flags&0x14237ea) || turn>1 || before<2)return stockLane;
    }else if(caller==0x72bb14 || caller==0x72bf34 || caller==0x72c5e5 || caller==0x72c4db ||
             (!(flags&0x300) && caller!=0x733c37 && caller!=0x7347b7 && caller!=0x722e6f))return stockLane;
    if(after<2)return stockLane;
    auto paths=reinterpret_cast<Byte*>(range(obj,0x110).start);
    bool both=turn==0 || (turn==1 && (consume || before>=after));
    if(both && after==2 && !dual(word(paths+56*(from>>1)+20)) && !dual(word(paths+56*(to>>1)+20)))both=false;
    unsigned mask=1u<<stockLane;
    if(stockLane && (both || turn==3 || (!consume && turn==1 && before<after)))mask|=1u<<(stockLane-1);
    if(stockLane+1<after && (both || turn==2))mask|=1u<<(stockLane+1);
    // Only plan a full-width crossing before the intersection spline
    // is built. An unplanned 72E575 arrival writes the lane directly.
    // 720C55 permits lanes 0..3. Use the actual destination width for
    // through traffic, retaining the native merge mask on a lane drop.
    bool spread=before<=after && turn<=1 && current<before;
    if(spread){
        if((flags&(0x14277eau&~0x300u)) || net.needed(agent,to>>1,after,0.f))return stockLane;
    }
    unsigned vehicle=0;
    bool canReserve=!consume && vehicleId(obj,agent,from,vehicle,transaction);
    if(spread && canReserve)mask=(1u<<after)-1;
    unsigned best=stockLane;
    for(unsigned i=0;i<8;i++)if(bucket[i].key>>34==id)book.discard(bucket[i]);
    float score[4]={};
    unsigned vacant=0;
    if((mask&(mask-1)) && spaces(net,to,after,mask,score,spread?&vacant:nullptr)){
        if(spread)best=fillThrough(stockLane,after,mask,vacant,score,book.counts(to));
        else{
            for(unsigned i=0;i<after;i++)score[i]-=8.f*book.counts(to)[i];
            for(unsigned i=0;i<after;i++)
                if((mask&(1u<<i)) && (!consume || score[i]>=12.f) && score[i]>score[best]+8.f)best=i;
        }
    }
    if(canReserve){
        // 24A12146: an overflowing bucket replaces the route-hashed slot.
        auto place=bucket+(((key>>4)*0x9e3779b97f4a7c15ull)>>61);
        for(unsigned i=0;i<8;i++)if(!bucket[i].key){place=bucket+i;break;}
        book.reserve(*place,key|best,vehicle,Byte(turn));
    }
    return best;
}
static unsigned (__thiscall *nextStock)(Byte*,Byte*,unsigned,unsigned);
static unsigned __fastcall nextLane(Byte* obj,void*,Byte* agent,unsigned path,unsigned offset){
    unsigned caller=unsigned(_ReturnAddress())-unsigned(image)+0x400000;
    unsigned result=nextStock(obj,agent,path,offset);
    if(offset || !inSdkCity())return result;
    unsigned chosen=selectLane(obj,agent,caller,result,path);
    return chosen;
}
}
