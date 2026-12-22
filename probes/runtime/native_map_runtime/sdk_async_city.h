#pragma once
// A single in-flight solve and a single completed result. Both own only
// numbers. The game thread never waits for a worker, including on teardown.
namespace sim17 {
struct Bin {unsigned id,amount;};
extern "C" bool sdk_frame_reconcile(unsigned*,unsigned,const Bin*,unsigned,const Bin*,unsigned);
using sim16::View;
using sim16::Range;
using sim16::range;
// Capture and live revalidation share the same canonical iteration order.
template<class Sink> static bool visit(const View& v,Sink& sink,unsigned first,unsigned end,bool final){
    auto push=[&](Range span,bool global=false){
        if(!span.validFor(12) || (span.end-span.start)/12>1048576u)return false;
        for(unsigned p=span.start;p<span.end;p+=12){
            auto src=reinterpret_cast<const Byte*>(p);
            short id;
            memcpy(&id,src,2);
            if(id<0 && global)continue;
            if(unsigned(id)>=v.size || !sink.add({unsigned(id),word(src+4)}))return false;
        }
        return true;
    };
    if(!first && (!push(v.globals,true) || !sink.boundary()))return false;
    for(unsigned i=first;i<end;i++){
        if(i+8<end){
            auto next=reinterpret_cast<const char*>(v.units.start+(i+8)*896);
            _mm_prefetch(next,_MM_HINT_T0);
            _mm_prefetch(next+0x210,_MM_HINT_T0);
        }
        auto unit=reinterpret_cast<Byte*>(v.units.start+i*896);
        if(word(unit+12) && !unit[101] && !push(range(unit,0x210)))return false;
        if((i&127)==127 && !sink.boundary())return false;
    }
    if(final && (end&127) && !sink.boundary())return false;
    if(final)for(unsigned i=0;i<(v.stamps.end-v.stamps.start)/4;i++)
        if(!(word(reinterpret_cast<Byte*>(v.stamps.start+4*i))&1) &&
           !push(range(reinterpret_cast<Byte*>(v.slots.start+i*200),28)))return false;
    return true;
}
struct Input {
    std::vector<Bin> rows;
    // An edit shifts only its 128-unit band. A single inserted resource
    // must not force every subsequent unit to be subtracted and re-added.
    std::vector<unsigned> cuts;
    bool boundary(){cuts.push_back(unsigned(rows.size()));return true;}
    bool add(Bin b){
        if(rows.size()>=1048576)return false;
        rows.push_back(b);
        return true;
    }
};
// No second full frame allocation. Feed changed blocks into private totals
// and publish only after checking the last unit and transaction.
struct Correction {
    const Input& old;
    std::vector<unsigned>& sum;
    Bin block[256];
    unsigned pos=0,used=0,band=0,prior=0;
    bool flush(bool final,bool boundaryReached=false){
        unsigned end=final || band>=old.cuts.size()?unsigned(old.rows.size()):old.cuts[band];
        unsigned count=(final || boundaryReached)?end-prior:(std::min)(used,end-prior);
        if(count!=used || (count && memcmp(old.rows.data()+prior,block,count*sizeof(Bin)))){
            if(!sdk_frame_reconcile(sum.data(),unsigned(sum.size()),count?old.rows.data()+prior:nullptr,
                                    count,block,used))return false;
        }
        pos+=used;prior+=count;used=0;
        return true;
    }
    bool boundary(){
        if(!flush(false,true))return false;
        ++band;
        return true;
    }
    bool add(Bin b){
        if(pos+used>=1048576)return false;
        block[used++]=b;
        return used<256 || flush(false);
    }
};
struct Plan {
    unsigned base,count,tick[64];
    static bool append(void* p,unsigned i,bool){
        auto& self=*static_cast<Plan*>(p);
        self.tick[i]=self.base+i+1;
        self.count=i+1;
        return true;
    }
    bool build(unsigned start,unsigned n){
        base=start;count=0;
        return sim16::sdk_sim_frame(n,this,append);
    }
};
struct Solve {
    unsigned generation,size,predicted,copied;
    HMODULE module;
    Input input;
    Plan plan;
    std::vector<unsigned> sum;
    bool compute(){
        if(!plan.build(plan.base,predicted))return false;
        sum.assign(size,0);
        return sdk_frame_reconcile(sum.data(),size,nullptr,0,input.rows.data(),unsigned(input.rows.size()));
    }
    bool commit(Byte* game){
        View live;
        if(!live.init(game) || size!=live.size)return false;
        Correction correction{input,sum,{}};
        if(!visit(live,correction,0,(live.units.end-live.units.start)/896,true) ||
            !correction.flush(true))return false;
        memcpy(reinterpret_cast<void*>(live.output.start),sum.data(),size*4);
        return true;
    }
};
static SRWLOCK lock=SRWLOCK_INIT;
static volatile LONG generation,running;
static std::unique_ptr<Solve> ready,partial;
static void reset(){
    std::unique_ptr<Solve> discard,unfinished;
    AcquireSRWLockExclusive(&lock);
    InterlockedIncrement(&generation);
    discard.swap(ready);unfinished.swap(partial);
    ReleaseSRWLockExclusive(&lock);
}
static void CALLBACK work(PTP_CALLBACK_INSTANCE instance,void* data){
    std::unique_ptr<Solve> job(static_cast<Solve*>(data));
    FreeLibraryWhenCallbackReturns(instance,job->module);
    bool valid=false;
    try{valid=job->generation==unsigned(generation) && job->compute();}
    catch(const std::bad_alloc&){}
    AcquireSRWLockExclusive(&lock);
    if(valid && job->generation==unsigned(generation))ready.swap(job);
    InterlockedExchange(&running,0);
    ReleaseSRWLockExclusive(&lock);
}
static std::unique_ptr<Solve> take(unsigned tick){
    std::unique_ptr<Solve> result;
    if(TryAcquireSRWLockExclusive(&lock)){
        result.swap(ready);
        ReleaseSRWLockExclusive(&lock);
    }
    if(result && (result->generation!=unsigned(generation) || result->plan.base!=tick))result.reset();
    return result;
}
static void submit(Byte* g,unsigned predicted,unsigned budget=1048576){
    if(running || !TryAcquireSRWLockExclusive(&lock))return;
    unsigned base=word(g+0x17a0),version=unsigned(generation);
    std::unique_ptr<Solve> stale;
    if(ready && ready->plan.base!=base)stale.swap(ready);
    bool start=!ready && !running;
    std::unique_ptr<Solve> job;
    if(start){
        InterlockedExchange(&running,1);
        job.swap(partial);
    }
    ReleaseSRWLockExclusive(&lock);
    if(!start)return;
    try{
        View view;
        if(view.init(g)){
            unsigned count=(view.units.end-view.units.start)/896;
            if(!job || job->plan.base!=base || job->size!=view.size || job->copied>count){
                job=std::make_unique<Solve>();
                job->generation=version;job->size=view.size;job->plan.base=base;
                job->input.rows.reserve(count);
                job->input.cuts.reserve(count/128+2);
            }
            job->predicted=predicted;
            unsigned end=(std::min)(count,job->copied+budget);
            if(!visit(view,job->input,job->copied,end,end==count)){
                InterlockedExchange(&running,0);
                return;
            }
            if(end<count){
                job->copied=end;
                AcquireSRWLockExclusive(&lock);
                if(version==unsigned(generation))partial.swap(job);
                InterlockedExchange(&running,0);
                ReleaseSRWLockExclusive(&lock);
                return;
            }
            if(GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
                reinterpret_cast<LPCWSTR>(&work),&job->module)){
                auto raw=job.release();
                if(TrySubmitThreadpoolCallback(work,raw,nullptr))return;
                FreeLibrary(raw->module);
                delete raw;
            }
        }
    }catch(const std::bad_alloc&){}
    InterlockedExchange(&running,0);
}
}
