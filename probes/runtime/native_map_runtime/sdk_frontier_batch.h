// EA 89F480 must pop exactly one live minimum per iteration. Gather only
// immutable neighbourhoods ahead of it. Never speculate costs or ranks.
// One owner dispatch shares only numeric adjacency across its pools.
// The consumer still validates every link. Nested updates get a fresh set.
struct PoolScope;
static thread_local PoolScope* activePools;
static thread_local unsigned reversePass;
static thread_local unsigned reversePassSeq;
struct PoolScope {
    PoolScope* prior=activePools;
    unsigned priorReverse=reversePass;
    unsigned version=routeEpoch(),roads=0;
    struct Slot {unsigned key;Ring ring;} slots[128]={};
    PoolScope(){
        activePools=this;
        if(!++reversePassSeq)++reversePassSeq;
        reversePass=reversePassSeq;
    }
    ~PoolScope(){
        activePools=prior;
        reversePass=priorReverse;
    }
    Slot& slot(unsigned first){return slots[(first*2654435761u)>>25];}
};
struct FrontierBatch {
    struct Entry {unsigned first;Ring ring;};
    Entry prepared[8];
    unsigned used=0,version=0,roads=0;
    void gather(Byte* route,const Heap& heap,int remaining){
        used=0;
        if(remaining<2 || !heap.begin || heap.end-heap.begin<2)return;
        Network net(route);
        if(!net.load(0,0) || !net.side[1].validFor(16))return;
        roads=net.count();
        if(!roads || roads>262144)return;
        version=routeEpoch();
        const unsigned n=(std::min)(unsigned(heap.end-heap.begin),(std::min)(8u,unsigned(remaining)));
        for(unsigned k=0;k<n;++k){
            for(unsigned dir=0;dir<2;++dir){
                Range side=net.side[dir];
                unsigned offset=unsigned(heap.begin[k])-side.start;
                if(offset>=side.end-side.start || offset%16 || offset/16>=roads)continue;
                unsigned j=net.roads()[offset/16].ends[dir];
                if(!net.heads.has(j,4))break;
                unsigned first=reinterpret_cast<unsigned*>(net.heads.start)[j];
                if(first/2<roads)prepared[used++].first=first;
                break;
            }
        }
        if(!used)return;
        if(activePools && activePools->version==version && activePools->roads==roads){
            unsigned k=0;
            for(;k<used;++k){
                auto& slot=activePools->slot(prepared[k].first);
                if(slot.key!=prepared[k].first+1)break;
                prepared[k].ring=slot.ring;
            }
            if(k==used)return;
        }
#ifdef OPENSCP_TRAFFIC64
        // Never issue cross-process SetEvent page requests from the 8-pop
        // frontier stripe: check the thread-local page cache first, then fall
        // straight through to the L1-hot local 4-hop walk below.
        if(roads>=512 && ReadAcquire(&traffic37::enabled)){
            unsigned k=0;
            for(;k<used;++k){
                if(!lookupLocalPage(version,roads,prepared[k].first,prepared[k].ring))break;
            }
            if(k==used)return;
        }else
#endif
        if(roads>=512 && TryAcquireSRWLockShared(&graphLock)){
            const bool found=published && published->epoch==version && published->roads==roads;
            if(found){
                for(unsigned k=0;k<used;++k)
                    prepared[k].ring=published->rings[prepared[k].first];
            }
            ReleaseSRWLockShared(&graphLock);
            if(found)return;
        }
        // Cold loads and small networks have no published graph. Gather
        // one hop for each independent frontier entry before the next hop.
        // Dynamic costs, ordering and the pop budget remain owner-only.
        for(unsigned k=0;k<used;k++)
            prepared[k].ring={{prepared[k].first,UINT_MAX,UINT_MAX,UINT_MAX}};
        const Road* live=net.roads();
        for(unsigned hop=1;hop<4;hop++){
            for(unsigned k=0;k<used;k++){
                auto& entry=prepared[k];
                unsigned previous=entry.ring.edge[hop-1];
                if(previous==UINT_MAX)continue;
                unsigned next=live[previous/2].links[previous&1];
                if(next/2<roads && next/2!=entry.first/2)entry.ring.edge[hop]=next;
            }
        }
        if(roads>=512)schedule(live,roads,version);
    }
    unsigned read(const Road* live,unsigned size,unsigned first,unsigned* out)const{
        if(!used || size!=roads || version!=routeEpoch())return 0;
        for(unsigned k=0;k<used;++k){
            if(prepared[k].first!=first)continue;
            auto edges=prepared[k].ring.edge;
            unsigned n=0;
            while(n<4 && edges[n]!=UINT_MAX){
                unsigned e=edges[n++];
                if(e/2>=size || (n==1 && e!=first))return 0;
                if(n==4)break;
                unsigned next=live[e/2].links[e&1];
                if(next/2==first/2){
                    if(edges[n]!=UINT_MAX)return 0;
                    break;
                }
                if(next!=edges[n] || next/2>=size)return 0;
            }
            if(n && activePools && activePools->version==version){
                if(!activePools->roads)activePools->roads=size;
                if(activePools->roads==size)
                    activePools->slot(first)={first+1,prepared[k].ring};
            }
            if(n)memcpy(out,edges,n*4);
            return n;
        }
        return 0;
    }
};
static thread_local const FrontierBatch* currentBatch;
struct BatchScope {
    const FrontierBatch* prior=currentBatch;
    explicit BatchScope(const FrontierBatch& batch){currentBatch=&batch;}
    ~BatchScope(){currentBatch=prior;}
};
