// Standalone x64 capture sink. No game code, keyboard listener or desktop capture.
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <d3d12.h>
#include <dxgi1_4.h>
#include <wrl/client.h>
#include <wincodec.h>
#include <shlobj.h>
#include <vector>
#include <string>
#include <thread>
#include <mutex>
#include <condition_variable>
#include <deque>
#include <memory>
#include <algorithm>
#include "sdk_capture_wire.h"
#include "sdk_capture_video.h"
#pragma comment(lib,"windowscodecs.lib")
#pragma comment(lib,"ole32.lib")
#pragma comment(lib,"shell32.lib")
#pragma comment(lib,"user32.lib")
#pragma comment(lib,"dxgi.lib")
#pragma comment(lib,"d3d12.lib")
static_assert(sizeof(void*)==8);

namespace frame_export {
static void check(HRESULT hr){if(FAILED(hr))throw hr;}
static void png(const wstring& path,BYTE* data,UINT w,UINT h){
    ComPtr<IWICImagingFactory> factory;
    check(CoCreateInstance(CLSID_WICImagingFactory,nullptr,CLSCTX_INPROC_SERVER,IID_PPV_ARGS(&factory)));
    ComPtr<IWICStream> stream;
    check(factory->CreateStream(&stream));
    check(stream->InitializeFromFilename(path.c_str(),GENERIC_WRITE));
    ComPtr<IWICBitmapEncoder> encoder;
    check(factory->CreateEncoder(GUID_ContainerFormatPng,nullptr,&encoder));
    check(encoder->Initialize(stream.Get(),WICBitmapEncoderNoCache));
    ComPtr<IWICBitmapFrameEncode> frame;
    check(encoder->CreateNewFrame(&frame,nullptr));check(frame->Initialize(nullptr));
    check(frame->SetSize(w,h));
    auto format=GUID_WICPixelFormat24bppBGR;
    check(frame->SetPixelFormat(&format));
    if(format!=GUID_WICPixelFormat24bppBGR)throw E_FAIL;
    ComPtr<IWICBitmap> pixels;
    check(factory->CreateBitmapFromMemory(w,h,GUID_WICPixelFormat32bppBGR,w*4,w*h*4,data,&pixels));
    ComPtr<IWICFormatConverter> converted;
    check(factory->CreateFormatConverter(&converted));
    check(converted->Initialize(pixels.Get(),format,WICBitmapDitherTypeNone,nullptr,0,WICBitmapPaletteTypeCustom));
    check(frame->WriteSource(converted.Get(),nullptr));check(frame->Commit());check(encoder->Commit());
}
struct Photo {
    std::thread writer;
    void submit(Wire& wire,const wstring& path,std::vector<BYTE>& pixels,UINT w,UINT h){
        if(writer.joinable())writer.join();
        writer=std::thread([&wire,path,buf=std::move(pixels),w,h]()mutable{
            if(FAILED(CoInitializeEx(nullptr,COINIT_MULTITHREADED)))return;
            auto temp=path+L".part";
            try{
                png(temp,buf.data(),w,h);
                if(!MoveFileW(temp.c_str(),path.c_str()))throw E_FAIL;
                if(!ReadAcquire(&wire.saved)){
                    if(path.size()<_countof(wire.filename)){
                        wcscpy_s(wire.filename,path.c_str());
                        InterlockedExchange(&wire.saved,1);
                    }else{
                        warning(L"截图路径过长，无法发送保存通知。",L"Screenshot saved, but path exceeded notification limit.");
                    }
                }
            }catch(...){
                DeleteFileW(temp.c_str());
                warning(L"截图保存失败，请检查图片目录和磁盘空间。",L"Screenshot failed. Check folder access and free disk space.");
            }
            CoUninitialize();
        });
    }
    ~Photo(){if(writer.joinable())writer.join();}
};
struct Reader {
    ComPtr<ID3D12Resource> buffer,stage;
    ComPtr<ID3D12Fence> pending,done;
    ComPtr<ID3D12CommandQueue> queue;
    ComPtr<ID3D12CommandAllocator> allocator;
    ComPtr<ID3D12GraphicsCommandList> list;
    Handle event;
    UINT width=0,height=0,pitch=0,vendorId=0x10de;
    UINT64 plane=0;
    void init(const Wire& c,HANDLE surface,HANDLE signal){
        width=c.width;height=c.height;pitch=c.pitch;
        if(c.magic!=version || !valid(width,height) || pitch!=pitchFor(width))throw E_INVALIDARG;
        plane=(UINT64(pitch)*height+511)&~511ull;
        ComPtr<IDXGIFactory4> factory;
        ComPtr<IDXGIAdapter1> adapter;
        check(CreateDXGIFactory1(IID_PPV_ARGS(&factory)));
        check(factory->EnumAdapterByLuid(c.adapter,IID_PPV_ARGS(&adapter)));
        DXGI_ADAPTER_DESC1 adesc{};
        if(SUCCEEDED(adapter->GetDesc1(&adesc)))vendorId=adesc.VendorId;
        ComPtr<ID3D12Device> dev;
        check(D3D12CreateDevice(adapter.Get(),D3D_FEATURE_LEVEL_11_0,IID_PPV_ARGS(&dev)));
        check(dev->OpenSharedHandle(surface,IID_PPV_ARGS(&buffer)));
        check(dev->OpenSharedHandle(signal,IID_PPV_ARGS(&pending)));
        auto desc=buffer->GetDesc();
        if(desc.Dimension!=D3D12_RESOURCE_DIMENSION_BUFFER || desc.Width!=plane*slots)throw E_INVALIDARG;
        D3D12_COMMAND_QUEUE_DESC q{};
        check(dev->CreateCommandQueue(&q,IID_PPV_ARGS(&queue)));
        check(dev->CreateFence(0,D3D12_FENCE_FLAG_NONE,IID_PPV_ARGS(&done)));
        check(dev->CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT,IID_PPV_ARGS(&allocator)));
        check(dev->CreateCommandList(0,D3D12_COMMAND_LIST_TYPE_DIRECT,allocator.Get(),nullptr,IID_PPV_ARGS(&list)));
        check(list->Close());
        D3D12_HEAP_PROPERTIES props{};props.Type=D3D12_HEAP_TYPE_READBACK;
        desc.Width=plane;
        check(dev->CreateCommittedResource(&props,D3D12_HEAP_FLAG_NONE,&desc,D3D12_RESOURCE_STATE_COPY_DEST,
                                           nullptr,IID_PPV_ARGS(&stage)));
        event.h=CreateEventW(nullptr,FALSE,FALSE,nullptr);
        if(!event)throw E_FAIL;
    }
    void wait(ID3D12Fence* fence,UINT64 serial,const Wire& c,HANDLE parent){
        const auto completed=fence->GetCompletedValue();
        if(completed==UINT64_MAX)throw E_FAIL;
        if(completed>=serial)return;
        check(fence->SetEventOnCompletion(serial,event.h));
        // Slice waits so a 3+ s large-city GPU/sim hitch does not kill the
        // capture worker, while device removal or parent exit aborts quickly.
        for(unsigned slice=0;slice<30;++slice){
            const DWORD res=WaitForSingleObject(event.h,1000);
            const auto now=fence->GetCompletedValue();
            if(now==UINT64_MAX)throw E_FAIL;
            if(res==WAIT_OBJECT_0 || now>=serial)return;
            if(ReadAcquire(&c.quit)!=0 || WaitForSingleObject(parent,0)!=WAIT_TIMEOUT)throw E_FAIL;
        }
        throw E_FAIL;
    }
    void read(unsigned index,LONG serial,std::vector<BYTE>& destination,const Wire& c,HANDLE parent){
        wait(pending.Get(),serial,c,parent);
        check(allocator->Reset());check(list->Reset(allocator.Get(),nullptr));
        list->CopyBufferRegion(stage.Get(),0,buffer.Get(),plane*index,plane);
        check(list->Close());
        ID3D12CommandList* batch=list.Get();
        queue->ExecuteCommandLists(1,&batch);
        check(queue->Signal(done.Get(),serial));
        wait(done.Get(),serial,c,parent);
        const unsigned row=4*width;
        destination.resize(row*height);
        void* map=nullptr;
        D3D12_RANGE region{0,pitch*height};
        check(stage->Map(0,&region,&map));
        if(row==pitch)memcpy(destination.data(),map,region.End);
        else for(UINT y=0;y<height;++y)
            memcpy(destination.data()+row*y,static_cast<BYTE*>(map)+pitch*y,row);
        D3D12_RANGE empty{};stage->Unmap(0,&empty);
    }
};
static bool directory(const wstring& path){
    return CreateDirectoryW(path.c_str(),nullptr)!=FALSE || GetLastError()==ERROR_ALREADY_EXISTS;
}
static wstring outputRoot(HANDLE parent,bool& test){
    wchar_t path[2048]{};
    DWORD n=_countof(path);
    if(!QueryFullProcessImageNameW(parent,0,path,&n))throw E_FAIL;
    auto file=wcsrchr(path,L'\\');
    if(!file)throw E_FAIL;
    test=_wcsicmp(file+1,L"CaptureTest86.exe")==0;
    if(test){*file=0;return path;}
    if(_wcsicmp(file+1,L"SimCity.exe"))throw E_FAIL;
    wchar_t* folder=nullptr;
    check(SHGetKnownFolderPath(FOLDERID_Documents,KF_FLAG_DEFAULT,nullptr,&folder));
    wstring base(folder);CoTaskMemFree(folder);
    return base+L"\\SimCity";
}
// The first Vulkan Video pipeline can take several frames to start. Absorb
// that delay in x64 memory and keep the screenshot slots independent of IO.
class VideoPump {
    struct Job {
        LONG session;
        UINT64 stamp;
        std::vector<BYTE> data;
    };
    std::mutex lock;
    std::condition_variable ready;
    std::deque<Job> jobs;
    std::vector<std::vector<BYTE>> spare;
    bool quitting=false;
    Video* activeMovie=nullptr;
    std::thread thread;
    Wire& wire;
    const wstring folder;
    const DWORD game;
    const bool test,enabled;
    const UINT w,h,vendorId,limit;
    void run(){
        Video movie;movie.pid=game;
        {
            std::lock_guard<std::mutex> guard(lock);
            activeMovie=&movie;
        }
        struct Detach {
            std::mutex& m; Video*& slot;
            ~Detach(){std::lock_guard<std::mutex> g(m); slot=nullptr;}
        } detach{lock,activeMovie};
        LONG bad=0;
        std::vector<BYTE> previous;
        auto fail=[&](LONG token){
            bad=token;
            InterlockedExchange(&wire.failed,token);
            movie.finish();
            if(!test && !movie.cancelled.load(std::memory_order_acquire))
                warning(L"录像未完成，请检查编码器和磁盘空间。截图仍可使用。",
                        L"Video recording failed. Check the encoder and free space. Screenshots are still available.");
        };
        auto position=[&](UINT64 t){return t>movie.began?((t-movie.began)*60+500)/1000:0;};
        auto close=[&](UINT64 stopped){
            if(!movie.session)return;
            const auto token=movie.session;
            if(stopped>movie.began && movie.count &&
               !movie.send(previous.data(),(std::min)(position(stopped),movie.count+120))){
                fail(token);return;
            }
            if(!movie.finish())fail(token);
            previous={};
            std::lock_guard<std::mutex> guard(lock);
            spare.clear();
        };
        for(;;){
            Job job{};
            {
                std::unique_lock<std::mutex> guard(lock);
                ready.wait(guard,[&]{return quitting || !jobs.empty();});
                if(jobs.empty())break;
                job=std::move(jobs.front());jobs.pop_front();
                ready.notify_one();
            }
            const LONG token=job.session;
            if(!token){close(job.stamp);continue;}
            if(token==bad)continue;
            if(token!=movie.session){
                close(job.stamp);
                if(!enabled || !movie.begin(folder,token,job.stamp,w,h,vendorId)){fail(token);continue;}
            }
            const auto due=position(job.stamp);
            if(movie.count && due>movie.count+120)movie.began=job.stamp-movie.count*1000/60;
            else if(movie.count && !movie.send(previous.data(),due)){fail(token);continue;}
            if(!movie.send(job.data.data(),movie.count+1)){fail(token);continue;}
            previous.swap(job.data);
            if(!job.data.empty()){
                std::lock_guard<std::mutex> guard(lock);
                if(spare.size()<limit)spare.push_back(std::move(job.data));
            }
        }
        close(0);
    }
public:
    VideoPump(Wire& c,const wstring& dir,DWORD pid,bool fixture,bool codec,UINT width,UINT height,UINT vendor)
        :wire(c),folder(dir),game(pid),test(fixture),enabled(codec),w(width),h(height),vendorId(vendor),
         limit((std::max)(2u,(std::min)(24u,(160u<<20)/(w*h*4)))){
        thread=std::thread([this]{
            try{run();}catch(...){
                InterlockedExchange(&wire.ready,-1);
                std::lock_guard<std::mutex> guard(lock);
                quitting=true;ready.notify_all();
            }
        });
    }
    void push(LONG session,UINT64 stamp,std::vector<BYTE>& data,HANDLE parent=nullptr){
        std::unique_lock<std::mutex> guard(lock);
        while(!quitting && jobs.size()>=limit){
            if(ready.wait_for(guard,std::chrono::milliseconds(500),
                              [&]{return quitting || jobs.size()<limit;}))break;
            if(parent && WaitForSingleObject(parent,0)!=WAIT_TIMEOUT){
                quitting=true;
                Video* active=activeMovie;
                ready.notify_all();
                guard.unlock();
                if(active)active->cancel();
                throw E_FAIL;
            }
        }
        if(quitting)throw E_FAIL;
        jobs.push_back({session,stamp,std::move(data)});
        if(session && !spare.empty()){
            data=std::move(spare.back());spare.pop_back();
        }
        ready.notify_one();
    }
    ~VideoPump(){
        Video* active=nullptr;
        {
            std::lock_guard<std::mutex> guard(lock);
            quitting=true;
            active=activeMovie;
            ready.notify_all();
        }
        // Only cancel a blocked codec pipe if parent actually exited abnormally;
        // normal shutdown drains queued frames and lets Video::finish() mux cleanly.
        if(active && ReadAcquire(&wire.ready)<0)active->cancel();
        if(thread.joinable())thread.join();
    }
    void abortBlocked(){
        Video* active=nullptr;
        {
            std::lock_guard<std::mutex> guard(lock);
            quitting=true;
            active=activeMovie;
            ready.notify_all();
        }
        if(active)active->cancel();
    }
};
static int consume(Wire& c,HANDLE pixels,HANDLE fence,HANDLE parent,HANDLE wake){
    bool test=false;
    wstring base=outputRoot(parent,test);
    const wstring pictures=base+L"\\Pictures",movies=base+L"\\Movies";
    if(!directory(base) || !directory(pictures) || !directory(movies))return 4;
    Reader source;
    source.init(c,pixels,fence);
    Photo photo;
    std::vector<BYTE> still,video;
    Handle codec;
    codec.h=CreateFileW(OPENSCP_CAPTURE_CODEC,GENERIC_READ,FILE_SHARE_READ,nullptr,OPEN_EXISTING,FILE_FLAG_SEQUENTIAL_SCAN,nullptr);
    bool canRecord=encoderMatches(codec.h);
    VideoPump pump(c,movies,GetProcessId(parent),test,canRecord,source.width,source.height,source.vendorId);
    LONG next=1,session=0;
    auto close=[&](){
        std::vector<BYTE> empty;
        pump.push(0,UINT64(InterlockedCompareExchange64(&c.stoppedAt,0,0)),empty,parent);
        session=0;
    };
    HANDLE events[]={parent,wake};
    InterlockedExchange(&c.ready,1);
    for(;;){
        const bool parentDead=WaitForSingleObject(parent,0)!=WAIT_TIMEOUT;
        const bool leaving=ReadAcquire(&c.quit)!=0 || parentDead;
        const LONG requested=ReadAcquire(&c.movie);
        unsigned index=0;
        while(index<slots && ReadAcquire(&c.ring[index].sequence)!=next)++index;
        if(index==slots){
            if(parentDead)pump.abortBlocked();
            else if(session && (requested!=session || leaving))close();
            if(leaving)break;
            if(WaitForMultipleObjects(2,events,FALSE,500)==WAIT_FAILED)break;
            continue;
        }
        auto& packet=c.ring[index];
        const auto token=packet.session;
        const auto t=packet.timeMs;
        if(token && session && token!=session)close();
        source.read(index,next++,token?video:still,c,parent);
        InterlockedExchange(&packet.sequence,0);
        if(!token)photo.submit(c,filename(pictures,L".png"),still,source.width,source.height);
        else{session=token;pump.push(token,t,video,parent);}
    }
    return 0;
}
}
int wmain(int argc,wchar_t** argv){
    if(argc!=7 || wcscmp(argv[1],L"--frames-v1"))return 1;
    HANDLE handles[5]{};
    for(int i=0;i<5;++i){
        wchar_t* end=nullptr;
        auto value=wcstoull(argv[2+i],&end,10);
        if(!value || *end || value>UINT32_MAX)return 1;
        handles[i]=ULongToHandle(ULONG(value));
    }
    if(FAILED(CoInitializeEx(nullptr,COINIT_MULTITHREADED)))return 2;
    using namespace frame_export;
    auto c=static_cast<Wire*>(MapViewOfFile(handles[0],FILE_MAP_WRITE,0,0,sizeof(Wire)));
    if(!c)return 3;
    int rc=5;
    try{rc=consume(*c,handles[1],handles[2],handles[3],handles[4]);}catch(...){rc=6;}
    InterlockedExchange(&c->ready,-1);
    UnmapViewOfFile(c);
    for(auto h:handles)CloseHandle(h);
    CoUninitialize();
    return rc;
}
