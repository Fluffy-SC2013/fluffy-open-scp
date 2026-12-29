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
        auto begin=word(vehicle+0xcc),end=word(vehicle+0xd0);
        if(begin!=end){
            if(begin<65536 || (begin&3) || end<begin || end-begin<8)return true;
            destination=int(word(reinterpret_cast<Byte*>(begin)+4))>>1;
        }
        if(int(seg)==destination)return true;
        if(remaining>160.f)return false;
        float ahead=remaining>=0 && std::isfinite(remaining)?remaining:0;
        for(unsigned k=0;k<11;++k){
            auto step=vehicle+0xa0+4*k;
            short link;memcpy(&link,step,2);
            if(link<0)break;
            unsigned next=unsigned(link)>>1,available;
            if(!lanes(next,available))return true;
            if(available<count)return (!k && remaining<=160.f) || ahead<=110.f;
            if(step[3]==2 || step[3]==3 || int(next)==destination)return ahead<=110.f;
            ahead+=length(next);
            if(ahead>110.f)break;
        }
        return false;
    }
};
static int choose(unsigned lane,unsigned count,const Lane* seen,float position,float length,float remaining,
                  unsigned blocked=0){
    if(remaining<=25 || seen[lane].key==-1)return -1;
    float gap=std::fabs(position-seen[lane].position)*length;
    if(!(gap<85.f))return -1;
    float best=gap+12.f;
    int target=-1;
    for(unsigned j:{lane-1,lane+1}){
        if(j>=count || (blocked&(1u<<j)))continue;
        float space=std::fabs(position-(seen[j].key==-1?seen[j].bound:seen[j].position))*length;
        if(!(space>gap+12.f))continue;
        bool empty=seen[j].key==-1;
        if(target>=0 && empty!=(seen[target].key==-1)){
            if(!empty)continue;
        }else if(space<=best)continue;
        best=space;target=int(j);
    }
    return target;
}
// A stationary obstruction can be a bus, emergency vehicle or another
// queue. Use live motion, never an asset ID. A moving leader already
// meeting our desired speed is not a reason to weave between lanes.
static bool needsPass(const Byte* agent,const Byte* leader){
    if(!leader)return false;
    const float ahead=real(leader+0x15c),speed=real(agent+0x15c),goal=real(agent+0x160);
    if(!(ahead>=0 && ahead<=500 && speed>=0 && speed<=500 && goal>=0 && goal<=500))return false;
    return !ahead || ahead<(std::max)(speed,goal);
}
#ifdef OPENSCP_TRAFFIC64
#include "sdk_vehicle_batch.h"
// Only an actual lane trial needs the worker's whole-link prediction.
// Check every row, including cars behind the current car, before using
// it. Reuse lookups only until the next call into the native manager.
static bool matchesLanes(Byte* obj,unsigned start,unsigned end,unsigned count,
                         const motion48::Input* rows,Byte** agents){
    for(unsigned p=start;p<end;p+=20,++rows){
        auto entry=reinterpret_cast<Byte*>(p);
        if(rows->value[0]!=word(entry))return false;
        unsigned key=word(entry+16);
        auto a=int(key)<0?nullptr:lookup(obj,key);
        if(!a || rows->value[1]!=word(a+0x15c) ||
           rows->value[2]!=motion48::lanePair(a,count))return false;
        *agents++=a;
    }
    return true;
}
#endif
static void balance(Byte* obj,Byte* list,unsigned seg,unsigned dir,unsigned count){
    if(count<2 || count>4 || dir>1 || !list || word(obj)!=0xd26b84 || word(obj+0x30)!=0x54abdf8c)return;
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
    float finish[4];
    for(unsigned j=0;j<4;++j){
        float bound=real(reinterpret_cast<Byte*>(segments.start)+76*seg+16*(dir^1)+4*j);
        seen[j]={nullptr,-1,0,std::isfinite(bound)?bound:float(!dir)};
        finish[j]=seen[j].bound;
    }
#ifdef OPENSCP_TRAFFIC64
    auto batch=motion48::current;
    const unsigned (*answers)[8]=nullptr;
    const motion48::Input* pendingRows=nullptr;
    Byte* checked[512];
    Byte** verified=nullptr;
    if(batch && batch->obj==obj && batch->valid() && seg<32768){
        const auto& m=*batch->cache;
        const auto& base=m.active();
        const auto link=base.link.find(2*seg+dir);
        const auto geom=m.curve.find(2*seg+dir);
        if(link && link->seq==base.seq && link->complete && geom && geom->loaded && geom->lanes==count &&
           link->n==(end-start)/20 && geom->length==length && (count!=3 ||
           (geom->bounds[0]==finish[0] && geom->bounds[1]==finish[1] && geom->bounds[2]==finish[2]))){
            answers=m.out.data.get()+link->start;
            pendingRows=base.data[base.seq&1].data.get()+link->start;
        }
    }
#endif
    unsigned changes=0;
    for(unsigned p=start;p<end;p+=20){
        auto entry=reinterpret_cast<Byte*>(p);
        int key=int(word(entry+16));
        if(key<0)continue;
#ifdef OPENSCP_TRAFFIC64
        auto agent=verified?verified[(p-start)/20]:lookup(obj,unsigned(key));
#else
        Byte* agent=lookup(obj,unsigned(key));
#endif
        float position=real(entry);
        if(!agent || !std::isfinite(position))continue;
        unsigned lane=agent[0x1d2];
        if(lane>=count)continue;
        // seen.bound moves to the last leader. It is not the stop line:
        // a tight queue can still have hundreds of metres to spread out.
        float remaining=std::fabs(finish[lane]-position)*length;
        unsigned flags=word(agent+0x40);
        bool intent=(flags&0x1c000) && !(flags&0x14237ea);
        bool trial=changes<12 && !(flags&0x14237ea) && remaining>25 && seen[lane].key!=-1 &&
                   (agent[0x1d0]>=count || agent[0x1d0]==lane) &&
                   std::fabs(position-seen[lane].position)*length<85.f;
        if(trafficMode::assisted && trial)
            trial=!intent && needsPass(agent,seen[lane].agent);
        bool required=(intent || trial) && net.needed(agent,seg,count,remaining);
        if(intent && !required && !trafficMode::assisted){
            flags&=~0x1c000u;
            sim16::put(agent+0x40,flags);
        }
        int selected=-1;
        unsigned veto=0;
        if(trial && !required){
#ifdef OPENSCP_TRAFFIC64
            if(batch)++batch->stats[motion48::LaneTrials];
            if(pendingRows){
                if(matchesLanes(obj,start,end,count,pendingRows,checked))verified=checked;
                else answers=nullptr;
                pendingRows=nullptr;
            }
            if(answers){
                const auto result=answers[(p-start)/20];
                ++batch->stats[motion48::LaneHits];
                // Traffic64 publishes neighbours and the conflict mask
                // for every width, but only three lane ends travel over
                // the wire. Score other widths here using live bounds.
                unsigned candidate=count==3?result[4]:unsigned(choose(lane,count,seen,position,length,remaining));
                veto=result[5];
                if(result[6]!=UINT_MAX && candidate<count){
                    ++batch->stats[motion48::Checks];
                    // Keep the worker's front/rear veto on every candidate.
                    // A blocked first choice need not strand an open sibling.
                    if((result[5]&(1u<<candidate)) || (count==3 && seen[candidate].key!=-1))
                        selected=choose(lane,count,seen,position,length,remaining,result[5]);
                    else selected=int(candidate);
                    if(selected<0)++batch->stats[motion48::Blocked];
                }
            }else
#endif
            selected=choose(lane,count,seen,position,length,remaining);
        }
        if(selected>=0){
            unsigned target=unsigned(selected);
#ifdef OPENSCP_TRAFFIC64
            verified=nullptr;
#endif
            bool allow=check(obj,entry,agent,target,seg,dir,seen);
            if(!allow && trafficMode::assisted){
                // The owner can veto a gap even after a worker prediction.
                // Try the other immediate neighbour at most once. Never
                // bypass a front or rear veto, or start a second change.
                const int other=choose(lane,count,seen,position,length,remaining,veto|(1u<<target));
                if(other>=0){
                    target=unsigned(other);
                    allow=check(obj,entry,agent,target,seg,dir,seen);
                }
            }
            if(!allow && !trafficMode::assisted && seen[target].key==-1 &&
               std::fabs(position-seen[lane].position)*length<20.f && real(agent+0x15c)<4.f &&
               remaining>=35.f && std::fabs(position-seen[target].bound)*length>=35.f){
                auto road=reinterpret_cast<Byte*>(word(obj+0xdc));
                if(road){
                    float radius=35.f;
                    float at=distance(road,position,seg,dir);
                    allow=blocker(obj,key,seg,dir,target,at,&radius,1)==-1;
                }
            }
#ifdef OPENSCP_TRAFFIC64
            if(answers && !allow)++batch->stats[motion48::OwnerVeto];
            if(batch && !answers){
                ++batch->stats[motion48::LocalChecks];
                batch->stats[motion48::LocalChanges]+=allow;
            }
#endif
            if(allow){
                (lane>target?left:right)(obj,agent,key,seg);
#ifdef OPENSCP_TRAFFIC64
                if(answers){++batch->stats[motion48::Changes];answers=nullptr;}
#endif
                ++changes;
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
#ifdef OPENSCP_TRAFFIC64
    if(auto f=motion48::current;f && f->obj==obj){
        if(!f->tried)motion48::submit(*f);
        auto start=load42::now();
        original(obj,list,seg,dir,count);
        auto done=load42::now();
        f->stats[motion48::Prepass]+=done-start;
        if(count>1 && inSdkCity())balance(obj,list,seg,dir,count);
        f->stats[motion48::Balance]+=load42::now()-done;
        return;
    }
#endif
    original(obj,list,seg,dir,count);
    if(inSdkCity())balance(obj,list,seg,dir,count);
}
}
