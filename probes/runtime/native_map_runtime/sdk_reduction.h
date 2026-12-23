#pragma once
// Included inside sim17::lane. Only the city worker joins the helpers.
// Each shard owns an independent sum; none can publish to the game.
extern "C" unsigned sdk_city_workers(unsigned,unsigned,unsigned,unsigned);
extern "C" void sdk_city_merge(unsigned*,const unsigned*,unsigned);
struct Shard {
    const Bin* input;
    unsigned rows,version,size;
    unsigned* output;
    bool ok;
    void run(bool primary){
        for(unsigned i=0;i<rows;i+=8192){
            if(primary)serviceClock();
            if(version!=unsigned(generation) ||
               !sdk_frame_reconcile(output,size,nullptr,0,input+i,(std::min)(rows-i,8192u)))return;
        }
        ok=true;
    }
    static void CALLBACK execute(PTP_CALLBACK_INSTANCE,void* ctx,PTP_WORK){
        static_cast<Shard*>(ctx)->run(false);
    }
};
static unsigned workerLimit(){
    wchar_t value[4]={};
    DWORD n=GetEnvironmentVariableW(L"OPENSCP_CITY_WORKERS",value,4);
    return n==1 && value[0]>=L'1' && value[0]<=L'4'?unsigned(value[0]-L'0'):4u;
}
static bool reduceCity(Solve& job,unsigned workers){
    unsigned n=unsigned(job.input.rows.size());
    job.sum.assign(job.size,0);
    if(!n)return true;
    // Finish all potentially throwing allocations before submitting work.
    std::vector<unsigned> scratch;
    try{scratch.resize((workers-1)*job.size);}
    catch(const std::bad_alloc&){workers=1;}
    Shard shards[4]={};
    PTP_WORK work[4]={};
    for(unsigned k=0;k<workers;++k){
        unsigned begin=n*k/workers,end=n*(k+1)/workers;
        auto dest=k?scratch.data()+(k-1)*job.size:job.sum.data();
        shards[k]={job.input.rows.data()+begin,end-begin,job.generation,job.size,dest,false};
        if(k){
            work[k]=CreateThreadpoolWork(Shard::execute,shards+k,nullptr);
            if(work[k])SubmitThreadpoolWork(work[k]);
        }
    }
    shards[0].run(true);
    bool ok=shards[0].ok;
    for(unsigned k=1;k<workers;++k){
        if(work[k]){
            WaitForThreadpoolWorkCallbacks(work[k],FALSE);
            CloseThreadpoolWork(work[k]);
        }else shards[k].run(true);
        ok=ok && shards[k].ok;
        if(ok)sdk_city_merge(job.sum.data(),shards[k].output,job.size);
        serviceClock();
    }
    return ok && job.generation==unsigned(generation);
}
