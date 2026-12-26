#pragma once
namespace verify49 {
struct Row { unsigned type,index,level,key; };
static unsigned ranked,restored;
static void __cdecl rank(Byte* a,Byte* b,unsigned arg){
    assert(arg==42 && b-a==64*16);
    auto rows=reinterpret_cast<Row*>(a);
    std::swap(rows[3],rows[27]);
    ++ranked;
}
static void __cdecl restore(Byte* a,Byte* b,unsigned arg){
    assert(arg==43 && b-a==64*16);
    auto rows=reinterpret_cast<Row*>(a);
    assert(rows[3].index==27 && rows[27].index==27);
    ++restored;
}
static void run(){
    namespace p=pedestrian49;
    using settlement::walkingPressure;
    assert(!walkingPressure(50000,800000,10000000));
    assert(!walkingPressure(60000,1200000,10000000));
    assert(walkingPressure(60001,1200000,10000000));
    auto oldRank=p::rankNative,oldRestore=p::restoreNative;
    p::rankNative=rank;p::restoreNative=restore;
    auto mx=_mm_getcsr();_mm_setcsr(0x1f80);
    Row rows[64];
    auto a=reinterpret_cast<Byte*>(rows),b=a+sizeof rows;
    for(unsigned i=0;i<64;i++)rows[i]={0,i,3,0x3f800000};
    ranked=restored=0;
    p::order<true>(a,b,42);
    assert(rows[3].index==27 && ranked==1);
    rows[3].level=0;
    p::order<false>(a,b,43);
    assert(rows[27].index==27 && rows[27].level==0 && !restored);
    rows[27].level=3;
    p::order<true>(a,b,42);
    assert(rows[3].index==27 && ranked==1);
    rows[27].index=27;
    p::order<false>(a,b,43);
    assert(restored==1);
    rows[3].index=3; ++rows[63].key;
    p::order<true>(a,b,42);
    assert(ranked==2);
    _mm_setcsr(0x1fc0);
    p::order<true>(a,b,42);
    assert(ranked==3);
    _mm_setcsr(mx);
    p::rankNative=oldRank;p::restoreNative=oldRestore;
}
}
