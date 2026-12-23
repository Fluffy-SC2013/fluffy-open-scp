#pragma once
namespace vehicles30 {
// GetNextLane, T12 24A1A780. Cache numeric identities only. Never follow a
// vehicle pointer from an earlier call after a despawn or a map change.
struct Reservations {
    unsigned long long slots[512][8];
    unsigned short counts[32768][4];
    LONG epoch;
    unsigned network;
    void reset(unsigned id){
        LONG current=InterlockedCompareExchange(&meshEpoch,0,0);
        if(current==epoch && network==id)return;
        memset(slots,0,sizeof slots);
        memset(counts,0,sizeof counts);
        network=id;epoch=current;
    }
    void discard(unsigned long long& slot){
        if(slot)--counts[(slot>>4)&32767][slot&3];
        slot=0;
    }
};
static Reservations book;
static SRWLOCK bookLock=SRWLOCK_INIT;
struct ReservationGuard {
    ReservationGuard(){AcquireSRWLockExclusive(&bookLock);}
    ~ReservationGuard(){ReleaseSRWLockExclusive(&bookLock);}
};
static bool dual(unsigned type){return type==2 || type==34 || type==36 || type==110;}
// 24A12420: first obstruction in each candidate lane. A vehicle spanning
// the dividing line occupies both lanes until it finishes moving.
static bool spaces(Network net,unsigned link,unsigned count,unsigned mask,float* score){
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
    for(unsigned n=(std::min)(4096u,(list.end-list.start)/20);n && mask;){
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
    return true;
}
static unsigned selectLane(Byte* obj,Byte* agent,unsigned caller,unsigned stockLane){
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
    auto& bucket=book.slots[(id*0x9e3779b1u)>>23];
    auto key=(static_cast<unsigned long long>(id)<<34)|(from<<19)|(to<<4)|(current<<2);
    unsigned cached=4;
    for(auto& slot:bucket){
        if((slot&~3ull)==key)cached=unsigned(slot&3);
        if(consume && slot>>34==id)book.discard(slot);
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
    unsigned best=stockLane;
    for(auto& slot:bucket)if(slot>>34==id)book.discard(slot);
    float score[4]={};
    if((mask&(mask-1)) && spaces(net,to,after,mask,score)){
        for(unsigned i=0;i<after;i++)score[i]-=8.f*book.counts[to][i];
        for(unsigned i=0;i<after;i++)
            if((mask&(1u<<i)) && (!consume || score[i]>=12.f) && score[i]>score[best]+8.f)best=i;
    }
    if(!consume){
        // 24A12146: an overflowing bucket replaces the route-hashed slot.
        auto place=bucket+(((key>>4)*0x9e3779b97f4a7c15ull)>>61);
        for(auto& slot:bucket)if(!slot){place=&slot;break;}
        book.discard(*place);
        *place=key|best;
        ++book.counts[to][best];
    }
    return best;
}
static unsigned (__thiscall *nextStock)(Byte*,Byte*,unsigned,unsigned);
static unsigned __fastcall nextLane(Byte* obj,void*,Byte* agent,unsigned path,unsigned offset){
    unsigned caller=unsigned(_ReturnAddress())-unsigned(image)+0x400000;
    unsigned result=nextStock(obj,agent,path,offset);
    return offset || !inSdkCity()?result:selectLane(obj,agent,caller,result);
}
}
