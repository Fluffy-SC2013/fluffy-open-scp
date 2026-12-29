// EA 7240A0. Each agent divides one capacity over its entire 24-byte
// assignment vector. The remainder belongs to the original indices,
// including indices whose signed road ID does not match this request.
namespace city12::road_edit {
static bool compatibleTransport(const Byte* exe){
    unsigned digest=2166136261u;
    for(unsigned i=0x3240a0;i<0x3242c6;++i)digest=(digest^exe[i])*16777619u;
    return digest==0x7779a23e;
}
static unsigned unmet(const Byte* entries,unsigned count,unsigned id,int capacity){
    if(!count)return 0;
    int base=capacity,extra=0;
    if(count>1){
        static thread_local city14::Divisor fanout[32];
        city14::sdk_distribution(&fanout[count&31],int(count),capacity,&base,&extra);
    }
    unsigned total=0;
    for(unsigned i=0;i<count;++i){
        auto p=entries+24*i;
        short road;
        memcpy(&road,p,2);
        if(int(road)!=int(id))continue;
        unsigned deficit=unsigned(base)+unsigned(extra>int(i))-word(p+4);
        if(int(deficit)>0)total+=deficit;
    }
    return total;
}
using Capacity=Byte*(__thiscall*)(Byte*,unsigned);
using SubmitDemand=void(__fastcall*)(Byte*,void*,unsigned,unsigned,int);
static bool distribute(Byte* transportOwner,Byte* route,unsigned id,SubmitDemand submit){
    auto graph=reinterpret_cast<Byte*>(word(transportOwner+0xa4));
    if(!graph || graph!=reinterpret_cast<Byte*>(word(route+4)))return false;
    auto live=range(graph,0x6c);
    if(!live.validFor(4))return false;
    if(!live.has(id,4) || (reinterpret_cast<unsigned*>(live.start)[id]&1))return true;
    // A callback can remove and recreate the same road before returning.
    // Keep the full live stamp, not just the low deletion bit.
    const unsigned roadStamp=reinterpret_cast<unsigned*>(live.start)[id];
    const auto version=routeEpoch();
    auto segments=range(graph,0x7c);
    if(!segments.has(id,28))return false;
    auto type=reinterpret_cast<Road*>(segments.start)[id].index;
    auto types=range(graph,0xd0);
    if(!types.has(type,24))return false;
    unsigned kind=reinterpret_cast<unsigned*>(types.start)[6*type];
    if(kind>=256 || !(word(route+0x38+4*(kind>>5))&(1u<<(kind&31))))return true;
    auto a=range(transportOwner,0x188),b=range(transportOwner,0x198);
    if(!a.has(id,12) || !b.has(id,12))return false;
    bool force=!route[0x105] && (reinterpret_cast<Byte*>(a.start)[12*id+8] ||
                                reinterpret_cast<Byte*>(b.start)[12*id+8]);
    auto agents=reinterpret_cast<city14::Table*>(transportOwner+0x64);
    if(!agents->slots || !agents->count || !word(transportOwner+0x44))return false;
    auto current=[&](){
        if(!inSdkCity() || version!=routeEpoch() || word(transportOwner+0xa4)!=unsigned(graph) ||
           word(route+4)!=unsigned(graph))return false;
        auto stamps=range(graph,0x6c);
        return stamps.has(id,4) && reinterpret_cast<unsigned*>(stamps.start)[id]==roadStamp;
    };
    // Do not replay callbacks or the first direction on a mid-cycle edit.
    for(unsigned dir=0;dir<2;++dir){
        if(!current() || !ready(route,id))return true;
        auto row=reinterpret_cast<Byte*>(range(route,0xac+16*dir).start+20*id);
        auto entries=range(row,4);
        unsigned total=0;
        for(unsigned p=entries.start;p<entries.end;p+=8){
            unsigned key=word(reinterpret_cast<Byte*>(p)+4);
            auto provider=reinterpret_cast<Byte*>(word(transportOwner+0x44));
            if(!provider)return true;
            auto providerTable=reinterpret_cast<Byte*>(word(provider));
            if(!providerTable || !word(providerTable+0x1f8))return true;
            auto capacity=reinterpret_cast<Capacity>(word(providerTable+0x1f8))(provider,key);
            if(!current() || !agents->slots || !agents->count)return true;
            auto latest=range(route,0xac+16*dir);
            if(!latest.has(id,20) || latest.start+20*id!=unsigned(row))return true;
            auto outstanding=range(row,4);
            if(outstanding.start!=entries.start || outstanding.end!=entries.end ||
               word(reinterpret_cast<Byte*>(p)+4)!=key)return true;
            city14::Cursor found{};
            city14::findAgent(agents,nullptr,&found,&key);
            if(found.entry==agents->slots[agents->count])continue;
            if(!capacity || !found.entry)return true;
            auto records=range(reinterpret_cast<Byte*>(found.entry),4);
            if(!records.validFor(24))return true;
            total+=unmet(reinterpret_cast<Byte*>(records.start),(records.end-records.start)/24,
                         id,int(word(capacity+12)));
        }
        int delta=int(total-word(row));
        if(force || delta)submit(route,nullptr,id,dir,delta);
    }
    return true;
}
}
