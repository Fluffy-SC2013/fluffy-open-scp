#pragma once
// Included in draw::managed. The file section already contains tightly
// packed 2048 and 1024 BGRA levels. Import those bytes directly, without
// a second CPU allocation or a 9On12 SYSTEMMEM rename for each strip.
#ifdef OPENSCP_SCENE84
// One private transfer at most, even across a Reset. A later render, a
// new upload or page destruction can reclaim it. No loader-lock destructor.
struct SectionFlight {
    UINT64 id=0;
    ComPtr<ID3D12CommandQueue> queue;
    ComPtr<ID3D12Heap> heap;
    ComPtr<ID3D12Resource> source,target;
    ComPtr<ID3D12CommandAllocator> allocator;
    ComPtr<ID3D12GraphicsCommandList> list;
    ComPtr<ID3D12Fence> fence;
};
static SRWLOCK transferLock=SRWLOCK_INIT;
static SectionFlight* flight;
static UINT64 transferId;
static volatile LONG disposing;
static void CALLBACK disposeUpload(PTP_CALLBACK_INSTANCE,void* done){
    delete static_cast<SectionFlight*>(done);
    InterlockedExchange(&disposing,0);
}
static void collectUpload(){
    if(!TryAcquireSRWLockExclusive(&transferLock))return;
    SectionFlight* done=nullptr;
    if(flight && flight->fence->GetCompletedValue()){done=flight;flight=nullptr;}
    ReleaseSRWLockExclusive(&transferLock);
    if(!done)return;
    // Releasing a pinned section can retire thousands of driver mappings.
    // Keep just one completed ticket off-thread. A second one never queues.
    if(!InterlockedCompareExchange(&disposing,1,0)){
        if(TrySubmitThreadpoolCallback(disposeUpload,done,nullptr))return;
        InterlockedExchange(&disposing,0);
    }
    delete done;
}
struct SectionReader {
    UINT64 id=0;
    UINT levels=0;
    bool writable(UINT i){
        if(!id || i>=levels)return true;
        ComPtr<ID3D12Fence> fence;
        {
            Guard hold(transferLock);
            if(flight && flight->id==id)fence=flight->fence;
        }
        if(fence && !fence->GetCompletedValue()){
            city_vk::Handle event;
            event.value=CreateEventW(nullptr,FALSE,FALSE,nullptr);
            if(!event.value || FAILED(fence->SetEventOnCompletion(1,event.value)) ||
               WaitForSingleObject(event.value,250)!=WAIT_OBJECT_0)return false;
        }
        id=0;
        return true;
    }
};
// Never unwrap an already-bound texture. Never queue an upload behind
// an unresolved predicate, or wait for the renderer lock under a page lock.
static bool sectionUpload(Device* d,Texture* dst,HANDLE file,UINT levels,
                          ID3D12Heap* prepared,SectionReader& reader){
    collectUpload();
    if(!TryAcquireSRWLockExclusive(&transferLock))return false;
    struct Leave { ~Leave(){ReleaseSRWLockExclusive(&transferLock);} } leave;
    if(flight)return false;
    sdk_va::Headroom room{};
    if(!sdk_va::queryTotals(&room) || room.availVirtualMiB<224 ||
       room.availPhysMiB<1024 || !TryAcquireSRWLockExclusive(&city_vk::lock))return false;
    ComPtr<ID3D12CommandQueue> queue;
    auto active=city_vk::active;
    if(active && !active->creating() && !active->handoff.pending && !active->busy())
        queue=active->queue;
    ReleaseSRWLockExclusive(&city_vk::lock);
    if(!queue)return false;
    ComPtr<IDirect3DDevice9On12> provider;
    ComPtr<ID3D12Device3> gpu,owner;
    ComPtr<ID3D12Heap> heap=prepared;
    ComPtr<ID3D12Resource> source,target;
    ComPtr<ID3D12CommandAllocator> allocator;
    ComPtr<ID3D12GraphicsCommandList> list;
    ComPtr<ID3D12Fence> fence;
    auto ticket=std::unique_ptr<SectionFlight>(new(std::nothrow) SectionFlight);
    if(!ticket || FAILED(d->QueryInterface(IID_PPV_ARGS(&provider))) ||
       FAILED(provider->GetD3D12Device(IID_PPV_ARGS(&gpu))) ||
       FAILED(queue->GetDevice(IID_PPV_ARGS(&owner))) || gpu.Get()!=owner.Get())return false;
    owner.Reset();
    if(heap && (FAILED(heap->GetDevice(IID_PPV_ARGS(&owner))) || owner.Get()!=gpu.Get()))return false;
    if(!heap && FAILED(gpu->OpenExistingHeapFromFileMapping(file,IID_PPV_ARGS(&heap))))return false;
    D3D12_RESOURCE_DESC desc{};
    desc.Dimension=D3D12_RESOURCE_DIMENSION_BUFFER;
    desc.Width=levels==2?20u<<20:16u<<20;
    desc.Height=desc.SampleDesc.Count=1;
    desc.MipLevels=desc.DepthOrArraySize=1;
    desc.Flags=D3D12_RESOURCE_FLAG_ALLOW_CROSS_ADAPTER;
    desc.Layout=D3D12_TEXTURE_LAYOUT_ROW_MAJOR;
    const auto q=queue->GetDesc();
    if(FAILED(gpu->CreatePlacedResource(heap.Get(),0,&desc,D3D12_RESOURCE_STATE_GENERIC_READ,
                                        nullptr,IID_PPV_ARGS(&source))) ||
       FAILED(gpu->CreateCommandAllocator(q.Type,IID_PPV_ARGS(&allocator))) ||
       FAILED(gpu->CreateCommandList(0,q.Type,allocator.Get(),nullptr,IID_PPV_ARGS(&list))) ||
       FAILED(gpu->CreateFence(0,D3D12_FENCE_FLAG_NONE,IID_PPV_ARGS(&fence))) ||
       FAILED(provider->UnwrapUnderlyingResource(dst,queue.Get(),IID_PPV_ARGS(&target))))return false;
    const auto tex=target->GetDesc();
    bool copied=false;
    if(tex.Dimension==D3D12_RESOURCE_DIMENSION_TEXTURE2D && tex.Width==2048 &&
       tex.Height==2048 && tex.MipLevels==12 && tex.SampleDesc.Count==1 &&
       (tex.Format==DXGI_FORMAT_B8G8R8A8_UNORM || tex.Format==DXGI_FORMAT_B8G8R8X8_UNORM ||
        tex.Format==DXGI_FORMAT_B8G8R8A8_TYPELESS || tex.Format==DXGI_FORMAT_B8G8R8X8_TYPELESS)){
        D3D12_RESOURCE_BARRIER barrier{};
        barrier.Type=D3D12_RESOURCE_BARRIER_TYPE_TRANSITION;
        for(UINT i=0;i<levels;++i){
            D3D12_TEXTURE_COPY_LOCATION from{},to{};
            from.pResource=source.Get();
            from.Type=D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
            const UINT edge=2048u>>i;
            from.PlacedFootprint.Offset=i?16u<<20:0;
            from.PlacedFootprint.Footprint={tex.Format,edge,edge,1,edge*4};
            to.pResource=target.Get();
            to.Type=D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
            to.SubresourceIndex=i;
            barrier.Transition={target.Get(),i,D3D12_RESOURCE_STATE_COMMON,D3D12_RESOURCE_STATE_COPY_DEST};
            list->ResourceBarrier(1,&barrier);
            list->CopyTextureRegion(&to,0,0,0,&from,nullptr);
            barrier.Transition={target.Get(),i,D3D12_RESOURCE_STATE_COPY_DEST,D3D12_RESOURCE_STATE_COMMON};
            list->ResourceBarrier(1,&barrier);
        }
        if(SUCCEEDED(list->Close())){
            ID3D12CommandList* work=list.Get();
            queue->ExecuteCommandLists(1,&work);
            if(SUCCEEDED(queue->Signal(fence.Get(),1))){
                // 9On12 orders the first dependent draw. CPU fills of
                // other mip levels may continue while this copy retires.
                reader.id=++transferId;
                reader.levels=levels;
                *ticket={reader.id,queue,heap,source,target,allocator,list,fence};
                flight=ticket.release();
                copied=true;
            }
        }
    }
    UINT64 ready=1;
    auto signal=fence.Get();
    const HRESULT hr=provider->ReturnUnderlyingResource(dst,copied?1:0,
                                                       copied?&ready:nullptr,copied?&signal:nullptr);
    return copied && SUCCEEDED(hr);
}
#endif
