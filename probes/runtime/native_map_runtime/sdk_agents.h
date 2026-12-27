#pragma once
namespace city14 {
// 7241F0 consumes both fields of the iterator. The miss position is the
// table sentinel, which need not be null. Never cache a live game address.
struct Agent {unsigned key,values[4];Agent* next;};
struct Table {unsigned reserved;Agent** slots;unsigned count;};
struct Cursor {Agent* entry;Agent** slot;};
// A missing key in a cyclic collision chain used to spin forever. Detect
// repeated nodes without a second pointer chase or truncating valid chains.
static Agent* matchBucket(Agent* p,unsigned key){
    Agent* checkpoint=p;
    unsigned width=1,remaining=1;
    while(p && p->key!=key){
        p=p->next;
        if(p==checkpoint)return nullptr;
        if(!--remaining){
            checkpoint=p;
            remaining=width*=2;
        }
    }
    return p;
}
static_assert(sizeof(Agent)==24 && sizeof(Cursor)==8);
struct Divisor {unsigned count,reciprocal;};
extern "C" unsigned sdk_agent_bucket(Divisor*,unsigned,unsigned);
extern "C" void sdk_distribution(Divisor*,int,int,int*,int*);
extern "C" int sdk_agent_share(Divisor*,int,int,int);
static Cursor* (__thiscall *findStock)(Table*,Cursor*,const unsigned*);
static int (__thiscall *shareStock)(void*,int,int,int);
static Cursor* __fastcall findAgent(Table* t,void*,Cursor* out,const unsigned* id){
    if(!inSdkCity() || !t->count || !t->slots)return findStock(t,out,id);
    // Alternating agent tables need independent reciprocal histories.
    static thread_local Divisor buckets[16];
    auto& divisor=buckets[(t->count^(t->count>>4))&15];
    unsigned key=*id;
    auto slot=t->slots+sdk_agent_bucket(&divisor,key,t->count);
    Agent* p=matchBucket(*slot,key);
    if(!p){slot=t->slots+t->count;p=*slot;}
    *out={p,slot};
    return out;
}
// 83B6B0 ignores ECX, including calls from outside the traffic manager.
static int __fastcall share(void* obj,void*,int i,int n,int total){
    if(!inSdkCity())return shareStock(obj,i,n,total);
    if(n<=1)return total;
    // Each road fans out over successive indices for the same load.
    // Keep reciprocal state for common degrees across intervening roads.
    // One split covers the entire fan-out including interleaved junctions.
    // Store the two runs implicitly; no arrays sized by live demand.
    struct Split {int count,total,base,extra;};
    static thread_local Divisor degrees[32];
    static thread_local Split splits[64];
    auto &s=splits[(unsigned(n)*17u+unsigned(total))&63];
    if(s.count!=n || s.total!=total){
        s.count=n;s.total=total;
        sdk_distribution(&degrees[unsigned(n)&31],n,total,&s.base,&s.extra);
    }
    return s.base+int(s.extra>i);
}
static void __fastcall enqueue(city12::Heap* h,void*,city12::Node* node,float cost){
    // Leave allocation, including capacity changes, with the original vector.
    if(!inSdkCity() || !city12::valid(h) || h->end==h->limit ||
       unsigned(h->end-h->begin)>=(1u<<24))
        return city12::insertStock(h,node,cost);
    unsigned i=unsigned(h->end-h->begin);
    node->cost=cost;
    if(!i || h->begin[(i-1)/2]->cost<=cost){
        *h->end++=node;
        node->rank=int(i);
        return;
    }
    ++h->end;
    city12::sdk_route_sift(h->begin,i+1,i,node);
}
}
