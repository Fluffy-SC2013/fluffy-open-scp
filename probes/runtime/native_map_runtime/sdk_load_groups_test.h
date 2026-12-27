#pragma once
namespace groupTest {
using namespace loadAccel::groups;
static std::vector<Key> source;
static unsigned scans,delegated,locks,freed;
static unsigned __fastcall lockDb(Byte*,void*,const void*){assert(!locks);return ++locks;}
static unsigned __fastcall unlockDb(Byte*,void*){assert(locks==1);return --locks;}
static unsigned __fastcall fallback(Byte*,void*,List*,const Filter*){++delegated;return UINT_MAX;}
static void __fastcall release(Byte*,void*,Byte*){assert(!reserved);++freed;}
static void __fastcall grow(List* list,void*,Key* cursor,const Key* k){
    assert(cursor==list->end && locks==1);
    *list->end++=*k;++list->capacity;
}
static unsigned __fastcall scan(Byte*,void*,List* out,const Filter* f){
    assert(locks==1);++scans;
    if(out)return UINT_MAX-1;
    auto vt=reinterpret_cast<const unsigned*>(f->vt);
    auto accept=reinterpret_cast<bool(__thiscall*)(const Filter*,const Key*)>(vt[1]);
    for(auto& k:source)assert(!accept(f,&k));
    return 0;
}
static void check(){
    loadtest::mock(enter,lockDb);loadtest::mock(leave,unlockDb);
    loadtest::mock(stock,fallback);loadtest::mock(destroy,release);
    loadtest::mock(enumerate,scan);loadtest::mock(insert,grow);
    Byte db[0x2c4]={},index[24]={};
    sim16::put(db+0x14,1u);sim16::put(db+0x2c0,index);
    sim16::put(index,0xd428b8u);sim16::put(index+0x14,4096u);
    for(unsigned i=0;i<4096;++i)source.push_back({i%157,i%3?prop:12u,i%493});
    load42::enabled=true;load42::phase(0,true,false);
    Filter f{byGroup,prop,0,0,0};
    std::vector<Key> storage(source.size()+1);
    for(unsigned g=0;g<=500;++g){
        f.b=g;
        Key* first=storage.data();
        *first={1,2,3};
        List list{first,first+1,first+1,0};
        unsigned n=keys(db,nullptr,&list,&f);
        assert(n==keys(db,nullptr,nullptr,&f) && list.end==first+1+n && first->group==3);
        unsigned j=0;
        for(auto& k:source)if(k.type==prop && k.group==g)assert(!memcmp(first+(++j),&k,12));
        assert(j==n);
    }
    Filter wide{masked,UINT_MAX,UINT_MAX,prop,UINT_MAX};
    List list{storage.data(),storage.data(),storage.data()+storage.size(),0};
    unsigned n=keys(db,nullptr,&list,&wide),j=0;
    for(auto& k:source)if(k.type==prop)assert(!memcmp(storage.data()+j++,&k,12));
    assert(n==j && scans==1 && !locks);
    wide.b=1;wide.mask=255;
    assert(keys(db,nullptr,&list,&wide)==UINT_MAX);
    sim16::put(db+0x14,3u);
    assert(keys(db,nullptr,&list,&f)==UINT_MAX-1 && !locks);
    drop(db,nullptr,index);
    sim16::put(db+0x14,1u);
    source[0]={1,prop,500};
    assert(keys(db,nullptr,nullptr,&f)==1 && scans==3 && freed==1);
    load42::world();
    assert(keys(db,nullptr,&list,&f)==UINT_MAX && delegated==2);
    discard();load42::retire();load42::enabled=false;
    assert(!reserved && !locks && keys(db,nullptr,&list,&f)==UINT_MAX);
    source.clear();
    puts("PASS PROP groups 501 exact lists, order, collisions, count, append, remount, masked, writable, terrain and menu");
}
}
