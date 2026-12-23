// EA 89F480 must pop exactly one live minimum per iteration. Gather only
// immutable neighbourhoods ahead of it. Never speculate costs or ranks.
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
        if(roads<512 || roads>262144)return;
        version=epoch();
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
        if(!used || !TryAcquireSRWLockShared(&graphLock)){used=0;return;}
        if(published && published->epoch==version && published->roads==roads){
            for(unsigned k=0;k<used;++k)
                prepared[k].ring=published->rings[prepared[k].first];
        }else used=0;
        ReleaseSRWLockShared(&graphLock);
    }
    unsigned read(const Road* live,unsigned size,unsigned first,unsigned* out)const{
        if(!used || size!=roads || version!=epoch())return 0;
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
