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

    static void CALLBACK decide(PTP_CALLBACK_INSTANCE,void* ctx,PTP_WAIT,TP_WAIT_RESULT reason){
        auto& h=*static_cast<Handoff*>(ctx);
        const auto completed=h.timeline->GetCompletedValue();
        h.valid=reason==WAIT_OBJECT_0 && completed!=UINT64_MAX && completed>=h.target;
        *h.mapped=h.valid?1ull:0ull; // EQUAL_ZERO skips the copy on zero
        MemoryBarrier(); // publish upload memory before releasing the GPU
        h.gate->Signal(h.target);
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
        wait=CreateThreadpoolWait(decide,this,nullptr);
        return drain.value && wait;
    }
    bool arm(UINT64 output,DWORD ms=33){
        if(pending || !wait)return false;
        if(!drain.value)drain.value=CreateEventW(nullptr,FALSE,FALSE,nullptr);
        if(!drain.value)return false;
        if(!notice.value)notice.value=CreateEventW(nullptr,FALSE,FALSE,nullptr);
        if(!notice.value || FAILED(timeline->SetEventOnCompletion(output,notice.value)))return false;
        target=output;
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
        auto done=returned->GetCompletedValue();
        if(done<target){
            if(!block || !drain.value || FAILED(returned->SetEventOnCompletion(target,drain.value)))return false;
            if(WaitForSingleObject(drain.value,33)!=WAIT_OBJECT_0){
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
        WaitForThreadpoolWaitCallbacks(wait,done==UINT64_MAX);
        pending=false;
        late=!valid || done==UINT64_MAX;
        if(late){
            // A timed out registration may signal much later. Never allow
            // that notification to be consumed by a subsequent frame.
            CloseHandle(notice.value);
            notice.value=nullptr;
        }else confirmed=target;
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
