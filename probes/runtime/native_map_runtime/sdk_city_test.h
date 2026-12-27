#pragma once
namespace verify12 {
using namespace city12;
static unsigned shadows,publications;
static void __fastcall update(Byte*,void*,Byte*,unsigned,unsigned,unsigned,unsigned){++shadows;}
static void __cdecl send(unsigned slot,Byte*,unsigned count){assert(slot==0x223 && count==1);++publications;}
static void __fastcall insert(Heap* h,void*,Node* n,float key){
    n->rank=int(h->end-h->begin);n->cost=key;*h->end++=n;
}
static void staggeredShadows(Byte* first,Byte* view,Byte* camera){
    Byte second[512]={};
    memcpy(second+0x4c,&camera,4);
    unsigned updates[2]={};
    for(unsigned frame=0;frame<12;frame++){
        for(unsigned i=0;i<2;i++){
            unsigned before=shadows;
            shadow(i?second:first,nullptr,view,0,0,0,0);
            updates[i]+=shadows-before;
        }
    }
    assert(updates[0]==2 && updates[1]==3);
    const unsigned before=shadows;
    for(auto ptr:{view+48,view+4,camera+0xc0,first+0x19c,first+0x80}){
        ++*ptr;
        shadow(first,nullptr,view,0,0,0,0);
    }
    assert(shadows==before+5);
    InterlockedIncrement(&meshEpoch);
    shadow(first,nullptr,view,0,0,0,0);
    assert(shadows==before+6);
}
static void shadowSections(Byte* object,Byte* view,Byte* viewport,Byte* matrix){
    // Four section numbers on a single renderer. Emulate a caller
    // rebinding the corresponding output before visiting each section.
    for(unsigned width:{1024u,2048u,4096u}){
        sim16::put(viewport+0x80,width);
        InterlockedIncrement(&meshEpoch);
        unsigned updates[4]={};
        const unsigned period=width==1024?6:width==2048?8:12;
        for(unsigned frame=0;frame<2*period;++frame){
            for(unsigned section=0;section<4;++section){
                sim16::put(object+0x90,float(section));
                unsigned before=shadows;
                shadow(object,nullptr,view,section==0,section==3,0,section);
                updates[section]+=shadows-before;
            }
        }
        assert(updates[0]==2 && updates[1]==3 && updates[2]==3 && updates[3]==3);
    }
    const unsigned prior=shadows;
    for(auto ptr:{object+0x90,view+0x138,viewport+0x74,viewport+0x84,
                  object+0x124,object+0x144,matrix+16}){
        ++*ptr;
        shadow(object,nullptr,view,0,1,0,3);
    }
    assert(shadows==prior+7);
    shadow(object,nullptr,view,0,1,0,4);
    sim16::put(viewport+0x84,0u);
    shadow(object,nullptr,view,0,1,0,3);
    assert(shadows==prior+9);
    puts("PASS 4 shadow sections x 3 viewport sizes, output, zoom, sun, frustum and invalid viewport fallback");
}
static void particleDirections(){
    constexpr unsigned n=4096;
    float axis[3*n]={},threshold[15]={};
    for(int i=0;i<15;i++)threshold[i]=float(i-7)*0.25f;
    Job j={};j.axis=axis;j.bins=15;j.thresholds=threshold;j.total=n;
    assert(orderedBins(j));
    unsigned seed=91;
    for(unsigned i=0;i<3*n;++i){
        seed=seed*1664525u+1013904223u;
        axis[i]=float(int(seed>>16)-32768)/8192.f;
    }
    for(unsigned k=0;k<2;k++){
        for(unsigned i=0;i<n;++i)assert(direction15(j,i)==direction(j,i));
        threshold[9]=threshold[8];
    }
    threshold[4]=100;
    assert(!orderedBins(j));
    threshold[4]=-0.75f;
    volatile unsigned total[2]={};
    auto micros=[&](bool packed){
        auto t=std::chrono::steady_clock::now();
        unsigned sum=0;
        for(unsigned pass=0;pass<64;pass++)
            for(unsigned i=0;i<n;i++)sum+=unsigned(packed?direction15(j,i):direction(j,i));
        total[packed]=sum;
        return std::chrono::duration_cast<std::chrono::microseconds>(std::chrono::steady_clock::now()-t).count();
    };
    const auto baseline=micros(false),packed=micros(true);
    assert(total[0]==total[1]);
    printf("PASS 262144 particle directions scalar=%lldus packed=%lldus same bins\n",baseline,packed);
}
static void quadSites(Byte* base,bool enabled){
    assert(quadUpload::matches(base));
    for(unsigned at:{0xa7b2d4u,0xa7b2d0u,0x123651u,0x1236aeu,0x3ef6afu,0x3ef6b8u,
                     0x3ef956u,0xae259u,0xb1ff4u,0x3ec261u,0x8308du}){
        base[at]^=1;assert(!quadUpload::matches(base));base[at]^=1;
    }
    for(const auto& f:quadUpload::fields){
        unsigned hits=0;
        for(const auto& patch:patches)if(patch.site==base+f.rva){
            assert(patch.before.size()==4 && patch.after.size()==4);
            assert(word(patch.before.data())==f.prior && word(patch.after.data())==f.next);
            ++hits;
        }
        assert(hits==unsigned(enabled));
    }
}
static void mergedQuads(){
    constexpr unsigned n=4093;
    std::vector<float> axes(3*n),sizes(n);
    std::vector<unsigned> rgba(n);
    std::vector<uint64_t> mergedMasks(n,7);
    for(unsigned i=0;i<n;i++){sizes[i]=float(i+1);rgba[i]=0x80000000u+i;axes[3*i]=float(i);}
    float cuts[15]={};int ids[64]={1,2,3};
    for(unsigned count:{2045u,2046u,2047u,4091u,4092u,4093u,12279u}){
        std::vector<unsigned> original(36*count+2,0xdadadada),merged=original;
        Job input={axes.data(),axes.data(),sizes.data(),rgba.data(),1,15,0,n,0,cuts,-1,ids,mergedMasks.data(),0,7,7,36,0};
        auto run=[&](unsigned step,unsigned* dst){
            Job job=input;
            Batch list[8];
            for(unsigned i=0;i<count;i+=step)list[job.blocks++]={dst+1+36*i,(std::min)(step,count-i)};
            assert(mappedParticles(job,list));
            assert(job.blocks==(count+step-1)/step);
            return job;
        };
        Job a=run(2046,original.data()),b=run(4092,merged.data());
        assert(a.cursor==b.cursor && a.remaining==b.remaining && a.previous==b.previous);
        assert(original==merged && merged.front()==0xdadadada && merged.back()==0xdadadada);
        Batch bad={merged.data(),4093};input.blocks=1;
        assert(!mappedParticles(input,&bad) && !input.cursor);
    }
    puts("PASS EA impostor batch order, alpha and resume across 2046 and 4092, invalid size rejected");
}
static void multiQuads(){
    mergedQuads();
    constexpr unsigned n=70;
    float xyz[n*3]={},size[n]={},threshold[16]={};
    unsigned colors[n]={},expected[n*4*36]={},actual[n*4*36]={};
    int ids[64]={};
    uint64_t quadMasks[n]={};
    for(unsigned i=0;i<64;i++)ids[i]=900+i;
    unsigned used=0;
    for(unsigned i=0;i<n;i++){
        colors[i]=0x80000000+i;
        size[i]=float(i+1);
        quadMasks[i]=i%5?(uint64_t(1)<<63)|5:0;
        Particle p={{},size[i],colors[i],0,quadMasks[i],-1};
        // axis=(0,0), thresholds all zero, final bin wraps to zero.
        used+=sdk_particle_group(&p,1,ids,expected+36*used,4)&65535;
    }
    assert(used==168);
    for(unsigned split:{1u,2u,3u,32u,95u,167u}){
        Job j={xyz,xyz,size,colors,1,15,0,n,0,threshold,-1,ids,quadMasks,0,0,~uint64_t(0),36,2};
        memset(actual,0xff,sizeof(actual));
        Batch dest[]={{actual,split},{actual+36*split,n*4-split}};
        assert(particles(j,dest) && j.cursor==n && !j.remaining);
        assert(!memcmp(actual,expected,sizeof(expected)));
    }
    // Simulate 168 separately locked quads in reverse address order.
    // Empty spans must not consume a bit. Canary words catch any overrun.
    unsigned padded[168][38];
    Batch parts[336]={};
    for(unsigned i=0;i<168;i++){
        parts[i*2]={padded[167-i]+1,1};
        parts[i*2+1]={padded[167-i]+1,0};
    }
    for(unsigned cut=1;cut<=168;++cut){
        memset(padded,0xcd,sizeof(padded));
        Job j={xyz,xyz,size,colors,1,15,0,n,0,threshold,-1,ids,quadMasks,0,0,~uint64_t(0),36,cut*2};
        assert(particles(j,parts));
        const unsigned source=(cut-1)/3;
        assert(j.cursor==source+1+source/4);
        assert(j.remaining==(cut%3==1?((uint64_t(1)<<63)|4):cut%3==2?uint64_t(1)<<63:0));
        assert(j.previous==ids[cut%3==1?0:cut%3==2?2:63]);
        if(cut<168){
            assert(padded[167-cut][1]==0xcdcdcdcd);
            j.blocks=2*(168-cut);
            assert(particles(j,parts+cut*2));
        }
        for(unsigned i=0;i<168;++i){
            auto p=padded[167-i];
            assert(p[0]==0xcdcdcdcd && p[37]==0xcdcdcdcd);
            assert(!memcmp(p+1,expected+36*i,144));
        }
    }
    Job invalid={xyz,xyz,size,colors,1,15,0,n,0,threshold,-1,ids,quadMasks,0,0,~uint64_t(0),36,336};
    parts[335].count=2047;
    memset(padded,0xcd,sizeof(padded));
    assert(!particles(invalid,parts) && !invalid.cursor && padded[167][1]==0xcdcdcdcd);
    puts("PASS ordered scatter, 168 cut/resume points, reversed spans, empty spans, guards and invalid tail");
    assert(reserveQuads(~uint64_t(0),63)==0 && reserveQuads(5,5)==3);
    puts("PASS SDK27 alternating shadows, camera/light/epoch changes, 168 ordered quads, six lock splits");
}
static void check(){
    InterlockedExchangePointer(&sdkTerrain,state);
    InterlockedExchange(&active,1);
    Node* storage[256]={};
    Heap h{storage,storage,storage+256};
    city14::Agent tail{10,{},nullptr},head{3,{},&tail},sentinel{};
    city14::Agent* buckets[8]={};buckets[3]=&head;buckets[7]=&sentinel;
    city14::Table table{0,buckets,7};
    city14::Cursor cursor{};
    for(unsigned key:{10u,3u,17u}){
        assert(city14::findAgent(&table,nullptr,&cursor,&key)==&cursor);
        assert(cursor.slot==buckets+(key==17?7:3));
        assert(cursor.entry==(key==17?&sentinel:key==3?&head:&tail));
    }
    {
        unsigned missing=17;
        tail.next=&head;
        city14::findAgent(&table,nullptr,&cursor,&missing);
        assert(cursor.entry==&sentinel && cursor.slot==buckets+7);
        assert(city14::matchBucket(&head,10)==&tail);
        tail.next=&tail;
        assert(!city14::matchBucket(&head,missing));
        tail.next=nullptr;
        city14::Agent chain[257]={};
        for(unsigned i=1;i<257;i++)chain[i-1].next=chain+i;
        chain[256].key=17;
        assert(city14::matchBucket(chain,17)==chain+256);
        chain[256].next=chain+61;
        assert(!city14::matchBucket(chain,18));
    }
    assert(city14::share(nullptr,nullptr,1,3,11)==4);
    assert(city14::share(nullptr,nullptr,2,3,11)==3);
    for(int n:{2,3,4,34,35,36,2,3,4})
        for(int value:{-111,0,111}){
            int sum=0;
            for(int i=0;i<n;i++){
                int part=city14::share(nullptr,nullptr,i,n,value);
                assert(part==value/n+(value%n>i));sum+=part;
            }
            if(value>=0)assert(sum==value);
        }
    for(int t:{INT_MIN,-100,0,100,INT_MAX}){
        for(int n:{2,3,65,66,129,257}){
            for(int i=-1;i<=n;++i){
                int value=city14::share(nullptr,nullptr,i,n,t);
                assert(value==t/n+int(t%n>i));
                assert(city14::share(nullptr,nullptr,i,n+64,t)==t/(n+64)+int(t%(n+64)>i));
            }
        }
    }
    puts("PASS SDK25 interleaved traffic splits including collisions and signed extrema");
    Node sequence[256]={};
    for(int k=255;k>=0;--k)city14::enqueue(&h,nullptr,sequence+k,float(k));
    for(int k=0;k<256;++k)assert(pop(&h,nullptr)==sequence+k);
    Node stale{1,79,0,0};
    city12::remove(&h,nullptr,&stale);
    assert(h.end==storage && stale.rank==-1);
    h={nullptr,nullptr,nullptr};
    stale.rank=79;
    city12::remove(&h,nullptr,&stale);
    assert(!h.end && stale.rank==-1);
    h={storage,storage,storage+256};
    loadtest::mock(insertStock,insert);
    stale.rank=79;
    change(&h,nullptr,&stale,4.f);
    assert(pop(&h,nullptr)==&stale && stale.rank==-1);
    Node nodes[256]={};
    for(int k=0;k<256;k++){
        nodes[k].cost=float(k);
        nodes[k].rank=k;
        *h.end++=nodes+k;
    }
    for(int k=0;k<256;k++){
        nodes[k].rank=999;
        assert(locate(&h,nodes+k)==k);
    }
    change(&h,nullptr,nodes+120,119.5f);
    assert(nodes[120].rank==120 && nodes[120].cost==119.5f);
    change(&h,nullptr,nodes+120,121.5f);
    assert(nodes[120].rank==120 && nodes[120].cost==121.5f);
    nodes[7].rank=79;
    city12::remove(&h,nullptr,nodes+7);
    assert(nodes[7].rank==-1 && nodes[79].rank>=0);
    change(&h,nullptr,nodes+99,-5);
    assert(pop(&h,nullptr)==nodes+99);
    change(&h,nullptr,nodes+1,300);
    float prior=-6;
    while(auto v=pop(&h,nullptr)){
        assert(v->cost>=prior && v->rank==-1);
        prior=v->cost;
        for(auto p=h.begin;p!=h.end;++p)assert((*p)->rank==p-h.begin);
    }
    assert(prior==300);
    printf("CASE heap 256 %u\n",unsigned(h.end-h.begin));
    std::vector<Road> roads(65536);
    for(unsigned i=0;i<roads.size();++i)roads[i].links[0]=(i+1)%5*2;
    unsigned out[5]={0,0,0,0,123};
    assert(adjacent(roads.data(),65536,0,out,true)==4 && out[4]==123);
    assert(staging && staging->copied==512 && !busy);
    // Interrupt mid-copy with a new city, then complete a fresh graph.
    InterlockedIncrement(&meshEpoch);
    Sleep(501);
    adjacent(roads.data(),65536,0,out,true);
    assert(staging && staging->copied==512 && staging->epoch==routeEpoch());
    for(unsigned i=1;i<128;i++)adjacent(roads.data(),65536,0,out,true);
    assert(!staging);
    for(int i=0;busy && i<5000;i++)Sleep(1);
    assert(!busy && published && published->rings[0].edge[3]==6);
    assert(adjacent(roads.data(),65536,0,out,false)==4 && out[3]==6);
    roads[1].links[0]=0;
    assert(adjacent(roads.data(),65536,0,out,false)==2);
    roads[1].links[0]=UINT_MAX;
    assert(adjacent(roads.data(),65536,0,out,false)==2);
    // Compare against a live walk on both sides, including edits that
    // leave the road count unchanged and the last ID in the snapshot.
    for(unsigned j=0;j<131072;j++){
        unsigned first=(j*65537u)&131071u;
        if(j%11==0)roads[first>>1].links[first&1]=(first+5)&131071;
        unsigned used=adjacent(roads.data(),65536,first,out,false);
        unsigned liveEdge=first,count=0;
        while(count<4 && (liveEdge>>1)<65536){
            assert(count<used && out[count]==liveEdge);
            ++count;
            liveEdge=roads[liveEdge>>1].links[liveEdge&1];
            if((liveEdge>>1)==(first>>1))break;
        }
        assert(count==used && out[4]==123);
    }
    delete published;published=nullptr;
    roads[0].links[0]=2;roads[1].links[0]=0;
    assert(adjacent(roads.data(),16,0,out,true)==2);
    roads[0].links[0]=0;
    assert(adjacent(roads.data(),16,0,out,true)==1);
    puts("PASS SDK15 interrupted capture, 128 stripes and small-city edit");
    Byte object[512]={},camera[0x2b4]={},view[0x2b4]={},matrix[64]={},viewport[0x88]={};
    auto raster=viewport;
    memcpy(view+0x2a4,&raster,4);
    sim16::put(viewport+0x80,1024u);sim16::put(viewport+0x84,1024u);
    auto ptr=camera;
    memcpy(object+0x4c,&ptr,4);
    shadowMatrix=matrix;publish=send;
    loadtest::mock(shadowStock,update);
    for(int i=0;i<7;i++)shadow(object,nullptr,view,0,0,0,0);
    assert(shadows==2 && publications==5);
    InterlockedExchange(&active,0);
    view[0]++;
    shadow(object,nullptr,view,0,0,0,0);
    object[0x19c]++;
    shadow(object,nullptr,view,0,0,0,0);
    assert(shadows==4);
    shadow(object,nullptr,view,0,0,0,0);
    assert(shadows==4 && publications==6);
    staggeredShadows(object,view,camera);
    shadowSections(object,view,viewport,matrix);
    Byte aux[0x90]={};
    sim16::put(camera+0x2a4,aux+0);
    sim16::put(viewport+0x84,1024u);sim16::put(viewport+0x80,1024u);
    // The first renderer occupies slot zero. Force synchronized camera
    // changes, then verify that the four sections separate again.
    for(auto field:{view+48,view+4,view+0x290,object+0x19c,viewport+0x40,viewport+0x5c,
                    viewport+0x70,aux+0x40,camera+0x290,camera+8}){
        ++*field;
        for(unsigned k=0;k<4;k++){
            const unsigned begin=shadows;
            sim16::put(object+0x90,float(k));
            for(unsigned i=0;i<=6-k;i++){
                shadow(object,nullptr,view,k==0,k==3,0,k);
                assert(shadows==begin+(i==6-k?2u:1u));
            }
        }
    }
    puts("PASS shadow pan, rotation, zoom, sun and auxiliary targets, immediately dirty then 6/5/4/3 refresh offsets");
    particleDirections();
    multiQuads();
    float coords[]={1,2,3,4,5,6},axis[]={1,0,0,1,0,0},size[]={4,5},threshold[16]={};
    unsigned color[]={0x11223344,0xff001122},v[36]={},w[108]={};
    int ids[64]={};ids[0]=101;
    uint64_t bits[]={3,1};
    Job j={coords,axis,size,color,2,15,0,2,0,threshold,-1,ids,bits,0,3,~uint64_t(0),36,2};
    Batch batches[]={{v,1},{w,3}};
    assert(particles(j,batches));
    assert(v[6]==color[0] && w[8]==0x42ca0000 && w[42]==color[1] && !w[78]);
    batches[1].count=2047;
    assert(!particles(j,batches));
    float xyz[300]={},sizes[100]={};
    unsigned colors[100]={},quads[100*36]={};
    uint64_t groupMasks[100]={};
    for(unsigned i=0;i<100;i++){colors[i]=i+1;groupMasks[i]=(i%4)?1:0;}
    Job group={xyz,xyz,sizes,colors,1,15,0,100,0,threshold,-1,ids,groupMasks,0,0,~uint64_t(0),36,3};
    Batch split[]={{quads,31},{quads+31*36,32},{quads+63*36,37}};
    assert(particles(group,split) && group.cursor==100);
    unsigned rendered=0;
    for(unsigned i=0;i<100;i++)if(groupMasks[i])assert(quads[36*(rendered++)+6]==colors[i]);
    assert(rendered==75 && !quads[75*36+6]);
    memset(quads,0xff,sizeof(quads));
    Job filtered={xyz,xyz,sizes,colors,1,15,0,100,0,threshold,-1,ids,groupMasks,0,0,2,36,3};
    assert(particles(filtered,split) && filtered.cursor==100 && filtered.masks==groupMasks+100);
    for(auto x:quads)assert(!x);
    puts("PASS SDK17 131072 directional queries and filtered particle batches");
    puts("PASS SDK14 traffic buckets, share, queue insert and split particle groups");
    InterlockedExchange(&active,0);
    InterlockedExchangePointer(&sdkTerrain,nullptr);
    puts("PASS SDK12 stale rank 79, route order, 65536-road async snapshot, edits, shadows, quad batches");
}
}
