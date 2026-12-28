#pragma once
#include <memory>
// GetPropertyListIDs -> Manager::GetRecordKeyList -> DatabasePackedFile.
// Cache *one database's* PROP enumeration. Manager still visits the current
// mount list in priority order and handles duplicates on every request.
namespace loadAccel::groups {
constexpr unsigned prop=0xb1b104, byGroup=0xd23854, masked=0xd1b3e4;
struct Key {unsigned instance,type,group;};
struct List {Key *begin,*end,*capacity;unsigned allocator;};
struct Filter {unsigned vt,a,b,c,mask;};
static_assert(sizeof(Key)==12 && sizeof(List)==16);
static bool query(const Filter* f,bool& all,unsigned& group){
    if(!f)return false;
    all=false;
    if(f->vt==byGroup && f->a==prop){group=f->b;return true;}
    if(f->vt!=masked || f->a!=UINT_MAX || f->c!=prop)return false;
    group=f->b;
    all=group==UINT_MAX;
    return all || f->mask==UINT_MAX;
}
static unsigned (__thiscall *stock)(Byte*,List*,const Filter*);
static void (__thiscall *destroy)(Byte*,Byte*);
static unsigned (__thiscall *enter)(Byte*,const void*);
static unsigned (__thiscall *leave)(Byte*);
static const void* timeout;
static void (__thiscall *insert)(List*,Key*,const Key*);
static unsigned (__thiscall *enumerate)(Byte*,List*,const Filter*);
struct Table {
    struct Row {Key key;unsigned next;};
    unsigned first[256]={};
    sdk_va::ScratchArray<Row> rows;
    static unsigned bin(unsigned g){return (g*2654435769u)>>24;}
    // PFIndexModifiable::GetKeyList supplies native bucket/chain order.
    // Link backwards to preserve that exact order even on hash collisions.
    bool build(Byte* index,unsigned capacity){
        rows.reserve(capacity);
        struct Collector {
            virtual ~Collector()=default;
            virtual bool include(const Key& k){
                if(k.type==prop){
                    if(table->rows.size()==limit)overflow=true;
                    else table->rows.push_back({k,0});
                }
                return false;
            }
            Table* table;
            unsigned limit;
            bool overflow=false;
        } collect;
        collect.table=this;collect.limit=capacity;
        enumerate(index,nullptr,reinterpret_cast<const Filter*>(&collect));
        if(collect.overflow)return false;
        for(unsigned i=unsigned(rows.size());i;--i){
            auto& r=rows[i-1];
            auto& head=first[bin(r.key.group)];
            r.next=head;head=i;
        }
        return true;
    }
    unsigned append(List* out,bool all,unsigned group)const{
        unsigned count=0;
        auto emit=[&](const Key& k){
            ++count;
            if(!out)return;
            if(out->end==out->capacity)insert(out,out->end,&k);
            else *out->end++=k;
        };
        if(all){for(auto& r:rows)emit(r.key);}
        else for(unsigned i=first[bin(group)];i;i=rows[i-1].next){
            const Key& k=rows[i-1].key;
            if(k.group==group)emit(k);
        }
        return count;
    }
};
struct Entry {Byte *db,*index;LONG generation;unsigned capacity;std::shared_ptr<Table> table;};
static Entry slots[64];
static unsigned reserved;
static SRWLOCK gate=SRWLOCK_INIT;
struct Guard {
    Guard(){AcquireSRWLockExclusive(&gate);}
    ~Guard(){ReleaseSRWLockExclusive(&gate);}
};
static void discard(Byte* db=nullptr){
    Guard hold;
    for(auto& e:slots)if(e.db && (!db || db==e.db)){
        reserved-=e.capacity;e={};
    }
}
static void __fastcall drop(Byte* db,void*,Byte* index){
    // CloseInternal destroys the index even on a failed open. Invalidate
    // before the allocator can recycle either address on a script switch.
    discard(db);
    destroy(db,index);
}
static std::shared_ptr<Table> lookup(Byte* db,Byte* index,LONG id){
    unsigned count=word(index+0x14);
    if(count<128 || count>65536)return {};
    Guard hold;
    Entry* empty=nullptr;
    for(auto& e:slots){
        if(e.db==db || (e.db && e.generation!=id)){
            if(e.db==db && e.generation==id && e.index==index && e.capacity==count)return e.table;
            reserved-=e.capacity;e={};
        }
        if(!e.db)empty=&e;
    }
    if(!empty || reserved+count>131072)return {};
    try{
        auto table=std::make_shared<Table>();
        if(!table->build(index,count))return {};
        *empty={db,index,id,count,table};reserved+=count;
        return table;
    }catch(const std::bad_alloc&){return {};}
}
static unsigned __fastcall keys(Byte* db,void*,List* out,const Filter* filter){
    bool all=false;unsigned group=0;
    LONG id=ReadAcquire(&load42::generation);
    if(!id || !query(filter,all,group))return stock(db,out,filter);
    {
        load42::Lock hold;
        if(load42::words[load42::World] || id!=load42::generation)id=0;
    }
    if(!id)return stock(db,out,filter);
    Byte* mutex=db+0x270;
    enter(mutex,timeout);
    struct Unlock {Byte* m;~Unlock(){leave(m);}} unlock{mutex};
    unsigned access=word(db+0x14);
    if(!access)return 0;
    auto index=reinterpret_cast<Byte*>(word(db+0x2c0));
    if(word(index)!=0xd428b8){
        auto native=reinterpret_cast<decltype(enumerate)>(word(reinterpret_cast<Byte*>(word(index))+0x1c));
        return native(index,out,filter);
    }
    if(access==1){
        auto table=lookup(db,index,id);
        if(table)return table->append(out,all,group);
    }
    return enumerate(index,out,filter);
}
static bool matches(const Byte* base){
    auto body=[&](unsigned start,unsigned size,unsigned expected){
        unsigned hash=2166136261u;
        for(unsigned i=0;i<size;++i)hash=(hash^base[start+i])*16777619u;
        return hash==expected;
    };
    return body(0x92f710,0x8c,0xf8654dbbu) && body(0x4ee7d0,0x51,0xbd5128e6u) &&
        body(0x54b7d0,0xaf,0x63d9bbcbu) && body(0x4ef4e0,0xb3,0xa5c517acu) &&
        body(0x4ee450,0x19,0x2da91a10u) && body(0x63280,0x21,0xe0ae5f5eu) &&
        body(0x15bb0,0x44,0x85d75211u) && body(0x68890,0x13f,0xe866d85bu) &&
        body(0x4ee110,0xc0,0x7fc43fceu) && body(0x4ee1d0,0x25,0x19f41a47u) &&
        body(0x4eea10,0x45,0xc72effdbu) && word(base+0x92f664)==UINT_MAX &&
        word(base+0x9428d4)==0x94b7d0 && word(base+0x923858)==0x463280 &&
        word(base+0x91b3e8)==0x415bb0;
}
static void prepare(Byte* base){
    if(!matches(base))return;
    stock=reinterpret_cast<decltype(stock)>(base+0x4ee7d0);
    destroy=reinterpret_cast<decltype(destroy)>(base+0x4ee450);
    enter=reinterpret_cast<decltype(enter)>(base+0x4ee110);
    leave=reinterpret_cast<decltype(leave)>(base+0x4ee1d0);
    timeout=base+0x92f664;
    insert=reinterpret_cast<decltype(insert)>(base+0x68890);
    enumerate=reinterpret_cast<decltype(enumerate)>(base+0x54b7d0);
    auto replace=[&](unsigned offset,unsigned address){
        auto slot=base+offset;
        Bytes code;put(code,address);
        patches.push_back({slot,Bytes(slot,slot+4),code});
    };
    replace(0x92f798,unsigned(drop));
    replace(0x92f740,unsigned(keys));
}
}
