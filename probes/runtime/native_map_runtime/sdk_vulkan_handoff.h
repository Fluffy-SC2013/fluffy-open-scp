#pragma once
// Included in city_vk. Keep the 9On12 queue independent of the lifetime of
// the external Vulkan owner. Only a local fence may release the conditional
// copy. A missing output skips it, leaving this frame's original LDR intact.
struct Handoff {
    ComPtr<ID3D12Fence> gate,returned;
    ComPtr<ID3D12Resource> predicate;
    UINT64* mapped=nullptr;
    PTP_WAIT wait=nullptr;
    Handle notice,drain;
    ID3D12Fence* timeline=nullptr;
    UINT64 target=0;
    bool pending=false;
    bool valid=false; // Only read after joining the one-shot callback.
    volatile LONG claimed=0;
    bool assisted=false;

    // Either the notification or the rendering thread can observe the
    // completed output first. Only the winner may publish the predicate.
    // A late callback must never touch memory already consumed by the GPU.
    void publish(bool complete){
        valid=complete;
        *mapped=complete?1ull:0ull; // EQUAL_ZERO skips the copy on zero
        MemoryBarrier(); // publish upload memory before releasing the GPU
        gate->Signal(target);
    }
    bool outputReady() const{
        const auto value=timeline->GetCompletedValue();
        return value!=UINT64_MAX && value>=target;
    }
    void assist(){
        if(pending && !ReadAcquire(&claimed) && outputReady() &&
           InterlockedCompareExchange(&claimed,1,0)==0){
            assisted=true;
            publish(true);
        }
    }
    static void CALLBACK decide(PTP_CALLBACK_INSTANCE,void* ctx,PTP_WAIT,TP_WAIT_RESULT reason){
        auto& h=*static_cast<Handoff*>(ctx);
        if(InterlockedCompareExchange(&h.claimed,1,0)==0)
            h.publish(reason==WAIT_OBJECT_0 && h.outputReady());
    }
    bool init(ID3D12Device* device,ID3D12Fence* shared){
        timeline=shared;
        D3D12_HEAP_PROPERTIES heap{};
        heap.Type=D3D12_HEAP_TYPE_UPLOAD;
        heap.CreationNodeMask=heap.VisibleNodeMask=1;
        D3D12_RESOURCE_DESC r{};
        r.Dimension=D3D12_RESOURCE_DIMENSION_BUFFER;
        r.Width=sizeof(UINT64);
        r.Height=r.SampleDesc.Count=1;
        r.DepthOrArraySize=r.MipLevels=1;
        r.Layout=D3D12_TEXTURE_LAYOUT_ROW_MAJOR;
        D3D12_RANGE none{};
        if(FAILED(device->CreateFence(0,D3D12_FENCE_FLAG_NONE,IID_PPV_ARGS(&gate))) ||
           FAILED(device->CreateFence(0,D3D12_FENCE_FLAG_NONE,IID_PPV_ARGS(&returned))) ||
           FAILED(device->CreateCommittedResource(&heap,D3D12_HEAP_FLAG_NONE,&r,
                  D3D12_RESOURCE_STATE_GENERIC_READ,nullptr,IID_PPV_ARGS(&predicate))) ||
           FAILED(predicate->Map(0,&none,reinterpret_cast<void**>(&mapped))))return false;
        drain.value=CreateEventW(nullptr,FALSE,FALSE,nullptr);
        // This callback holds up the entire 9On12 queue. Put only this
        // short notification ahead of ordinary pool work, not the process.
        TP_CALLBACK_ENVIRON env{};
        InitializeThreadpoolEnvironment(&env);
        SetThreadpoolCallbackPriority(&env,TP_CALLBACK_PRIORITY_HIGH);
        wait=CreateThreadpoolWait(decide,this,&env);
        DestroyThreadpoolEnvironment(&env);
        return drain.value && wait;
    }
    bool arm(UINT64 output,DWORD ms=33){
        if(pending || !wait)return false;
        if(!drain.value)drain.value=CreateEventW(nullptr,FALSE,FALSE,nullptr);
        if(!drain.value)return false;
        target=output;
        assisted=false;
        InterlockedExchange(&claimed,0);
        if(outputReady()){
            pending=true;
            InterlockedExchange(&claimed,1);
            publish(true);
            return true;
        }
        // A manual event can wake both the pool and the blocking consumer.
        // The previous wait has been joined before either handle is reused.
        if(!notice.value)notice.value=CreateEventW(nullptr,TRUE,FALSE,nullptr);
        else if(!ResetEvent(notice.value))return false;
        if(!notice.value || FAILED(timeline->SetEventOnCompletion(output,notice.value)))return false;
        pending=true;
        FILETIME deadline{};
        LARGE_INTEGER relative{};
        relative.QuadPart=-10000ll*ms;
        deadline.dwLowDateTime=relative.LowPart;
        deadline.dwHighDateTime=DWORD(relative.HighPart);
        SetThreadpoolWait(wait,notice.value,&deadline);
        return true;
    }
    // At most one frame in flight. The following frame can build its
    // scene while the previous one resolves, but cannot reuse either
    // plane, the allocator or the predicate until the return copy retires.
    bool settle(bool block,bool& late,UINT64& confirmed){
        if(!pending)return true;
        assist();
        auto done=returned->GetCompletedValue();
        if(done<target){
            if(!block || !drain.value || FAILED(returned->SetEventOnCompletion(target,drain.value)))return false;
            // A busy pool must not strand a completed Vulkan result behind
            // the gate while the render thread sleeps on the return fence.
            // Only assist a real completion. Preserve the original deadline.
            const ULONGLONG start=GetTickCount64();
            DWORD result;
            if(notice.value && !ReadAcquire(&claimed)){
                const HANDLE events[]={drain.value,notice.value};
                result=WaitForMultipleObjects(2,events,FALSE,33);
                if(result==WAIT_OBJECT_0+1){
                    assist();
                    const auto elapsed=GetTickCount64()-start;
                    result=WaitForSingleObject(drain.value,elapsed<33?DWORD(33-elapsed):0);
                }
            }else result=WaitForSingleObject(drain.value,33);
            if(result!=WAIT_OBJECT_0){
                CloseHandle(drain.value);
                drain.value=nullptr;
                return false;
            }
            done=returned->GetCompletedValue();
            if(done<target)return false;
        }
        // Failed recording can signal returned without submitting a wait.
        // The callback still owns the predicate until the gate is open.
        if(done!=UINT64_MAX && gate->GetCompletedValue()<target)return false;
        SetThreadpoolWait(wait,nullptr,nullptr);
        // A queued loser cannot change an already published predicate.
        // Still join any callback that has actually begun executing.
        WaitForThreadpoolWaitCallbacks(wait,assisted || done==UINT64_MAX);
        pending=false;
        late=!valid || done==UINT64_MAX;
        if(late || assisted){
            // A timed out registration may signal much later. Never allow
            // that notification to be consumed by a subsequent frame.
            if(notice.value)CloseHandle(notice.value);
            notice.value=nullptr;
        }
        if(!late)confirmed=target;
        return true;
    }
    ~Handoff(){
        if(wait){
            SetThreadpoolWait(wait,nullptr,nullptr);
            WaitForThreadpoolWaitCallbacks(wait,TRUE);
            CloseThreadpoolWait(wait);
        }
        if(mapped)predicate->Unmap(0,nullptr);
    }
};
