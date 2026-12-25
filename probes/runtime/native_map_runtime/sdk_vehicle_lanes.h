#pragma once
#include <cmath>
// EA cTransportVehicle::DoChangeLanePrePass, after the engine has processed
// the attached agents. Keep all agent access and decisions on the caller.
namespace vehicles30 {
using city12::road_edit::range;
struct Lane { Byte* agent; int key; float position,bound; };
static_assert(sizeof(Lane)==16);
using Pass=void(__thiscall*)(Byte*,Byte*,unsigned,unsigned,unsigned);
using Change=void(__thiscall*)(Byte*,Byte*,int,unsigned);
static Pass original;
static Change left,right;
static bool (__thiscall *check)(Byte*,Byte*,Byte*,unsigned,unsigned,unsigned,Lane*);
static float (__thiscall *distance)(Byte*,float,unsigned,unsigned);
static int (__thiscall *blocker)(Byte*,int,unsigned,unsigned,unsigned,float,float*,int);
static bool enabled(){
    wchar_t value[8]={};
    auto n=GetEnvironmentVariableW(L"OPENSCP_LANE_BALANCE",value,8);
    return !n || (n<8 && wcscmp(value,L"0") && _wcsicmp(value,L"false") && _wcsicmp(value,L"off"));
}
static float real(const Byte* p){
    float x;
    memcpy(&x,p,4);
    return x;
}
static Byte* lookup(Byte* obj,unsigned key){
    auto buckets=reinterpret_cast<Byte**>(word(obj+0x1d4));
    unsigned count=word(obj+0x1d8);
    if(!buckets || !count || count>1048576)return nullptr;
    auto row=buckets[key%count];
    for(unsigned i=0;row && i<64;++i){
        if(word(row)==key)return word(row+4)==0xd26b20?row+4:nullptr;
        row=reinterpret_cast<Byte*>(word(row+0x1dc));
    }
    return nullptr;
}
struct Network {
    Byte* obj;
    bool lanes(unsigned seg,unsigned& count)const{
        auto paths=range(obj,0x110);
        if(!paths.has(seg,56) || paths.end-paths.start>32768*56)return false;
        unsigned index=word(reinterpret_cast<Byte*>(paths.start)+56*seg+20);
        auto types=range(obj,0xa8);
        if(index>=4096 || !types.has(index,32))return false;
        count=word(reinterpret_cast<Byte*>(types.start)+32*index+4);
        return count>=1 && count<=4;
    }
    float length(unsigned seg)const{
        auto graph=reinterpret_cast<Byte*>(word(obj+0xa4));
        if(!graph)return 0;
        auto lengths=range(graph,0x90);
        if(!lengths.has(seg,4) || lengths.end-lengths.start>32768*4)return 0;
        float v=real(reinterpret_cast<Byte*>(lengths.start)+4*seg);
        return v>0.1f && v<=50000.f?v:0.f;
    }
    // 24A11DF0. Preserve pending turns, a near lane drop and a vehicle's
    // own destination. The next eleven route entries begin at +A0.
    bool needed(Byte* vehicle,unsigned seg,unsigned count,float remaining)const{
        int destination=-1;
        auto begin=word(vehicle+0xcc);
        if(begin && begin!=word(vehicle+0xd0) && !(begin&3))
            destination=int(word(reinterpret_cast<Byte*>(begin)+4))>>1;
        if(int(seg)==destination)return true;
        float ahead=remaining>=0 && std::isfinite(remaining)?remaining:0;
        for(unsigned k=0;k<11;++k){
            auto step=vehicle+0xa0+4*k;
            short link;memcpy(&link,step,2);
            if(link<0)break;
            unsigned next=unsigned(link)>>1,available;
            if(!lanes(next,available))return false;
            if(available<count)return (!k && remaining<=160.f) || ahead<=110.f;
            if(step[3]==2 || step[3]==3 || int(next)==destination)return ahead<=110.f;
            ahead+=length(next);
            if(ahead>110.f)break;
        }
        return false;
    }
};
static int choose(unsigned lane,unsigned count,const Lane* seen,float position,float length,float remaining){
    if(remaining<=25 || seen[lane].key==-1)return -1;
    float gap=std::fabs(position-seen[lane].position)*length;
    if(!(gap<85.f))return -1;
    float best=gap+12.f;
    int target=-1;
    for(unsigned j:{lane-1,lane+1}){
        if(j>=count)continue;
        float space=std::fabs(position-(seen[j].key==-1?seen[j].bound:seen[j].position))*length;
        if(space>best){best=space;target=int(j);}
    }
    return target;
}
static void balance(Byte* obj,Byte* list,unsigned seg,unsigned dir,unsigned count){
    if(count!=3 || dir>1 || !list || word(obj)!=0xd26b84 || word(obj+0x30)!=0x54abdf8c)return;
    auto start=word(list),end=word(list+4);
    if(!start || start>=end || (start&3) || (end-start)%20 || end-start<40 || end-start>512*20)return;
    Network net{obj};
    unsigned actual;
    if(!net.lanes(seg,actual) || actual!=count)return;
    auto segments=range(obj,0x21c);
    if(!segments.has(seg,76) || segments.end-segments.start>32768*76)return;
    float length=net.length(seg);
    if(!length)return;
    Lane seen[4]={};
    for(unsigned j=0;j<4;++j){
        float bound=real(reinterpret_cast<Byte*>(segments.start)+76*seg+16*(dir^1)+4*j);
        seen[j]={nullptr,-1,0,std::isfinite(bound)?bound:float(!dir)};
    }
    unsigned changes=0;
    for(unsigned p=start;p<end;p+=20){
        auto entry=reinterpret_cast<Byte*>(p);
        int key=int(word(entry+16));
        if(key<0)continue;
        Byte* agent=lookup(obj,unsigned(key));
        float position=real(entry);
        if(!agent || !std::isfinite(position))continue;
        unsigned lane=agent[0x1d2];
        if(lane>=count)continue;
        float remaining=std::fabs(seen[lane].bound-position)*length;
        unsigned flags=word(agent+0x40);
        if((flags&0x1c000) && !(flags&0x14237ea) && !net.needed(agent,seg,count,remaining)){
            flags&=~0x1c000u;
            sim16::put(agent+0x40,flags);
        }
        int selected=changes<12 && !(flags&0x14277ea)?
            choose(lane,count,seen,position,length,remaining):-1;
        if(selected>=0){
            unsigned target=unsigned(selected);
            bool allow=check(obj,entry,agent,target,seg,dir,seen);
            if(!allow && seen[target].key==-1 &&
               std::fabs(position-seen[lane].position)*length<20.f && real(agent+0x15c)<4.f &&
               remaining>=35.f && std::fabs(position-seen[target].bound)*length>=35.f){
                auto road=reinterpret_cast<Byte*>(word(obj+0xdc));
                if(road){
                    float radius=35.f;
                    float at=distance(road,position,seg,dir);
                    allow=blocker(obj,key,seg,dir,target,at,&radius,1)==-1;
                }
            }
            if(allow){
                (lane>target?left:right)(obj,agent,key,seg);
                ++changes;
                perf::add(perf::counters.laneChanges);
            }
        }
        auto update=[&](unsigned j){
            if(j>=count)return;
            auto& s=seen[j];
            s.agent=agent;s.key=key;s.position=position;
            s.bound=dir?(std::max)(position,s.bound):(std::min)(position,s.bound);
        };
        update(agent[0x1d2]);
        if(agent[0x1d0]!=agent[0x1d2])update(agent[0x1d0]);
    }
}
static void __fastcall prepass(Byte* obj,void*,Byte* list,unsigned seg,unsigned dir,unsigned count){
    perf::Timer timer(perf::counters.tLanes);
    original(obj,list,seg,dir,count);
    if(inSdkCity() && !perf::bypassTraffic()){
        perf::add(perf::counters.lanePrepass);
        balance(obj,list,seg,dir,count);
    }
}
}
