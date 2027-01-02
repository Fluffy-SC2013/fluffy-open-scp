#pragma once
// x64 sink only. Activate a render loopback for the parent game process tree.
// No default endpoint fallback: never capture another application or a mic.
#include <audioclient.h>
#include <audioclientactivationparams.h>
#include <mmdeviceapi.h>
#include <wrl/implements.h>
#include <atomic>
#include <thread>
#include <string>
#include <algorithm>
#pragma comment(lib,"mmdevapi.lib")
namespace frame_export {
using Microsoft::WRL::ComPtr;
class Activation final : public Microsoft::WRL::RuntimeClass<
    Microsoft::WRL::RuntimeClassFlags<Microsoft::WRL::ClassicCom>,
    IActivateAudioInterfaceCompletionHandler,Microsoft::WRL::FtmBase> {
public:
    HANDLE event=CreateEventW(nullptr,TRUE,FALSE,nullptr);
    ComPtr<IAudioClient> client;
    ~Activation(){if(event)CloseHandle(event);}
    HRESULT STDMETHODCALLTYPE ActivateCompleted(IActivateAudioInterfaceAsyncOperation* operation) override {
        ComPtr<IUnknown> result;
        HRESULT status=E_FAIL;
        if(SUCCEEDED(operation->GetActivateResult(&status,&result)) && SUCCEEDED(status) && result)
            result.As(&client);
        SetEvent(event);
        return S_OK;
    }
};
struct GameAudio {
    std::thread reader;
    std::atomic<bool> closing{false};
    bool wrote=false;
    static bool write(HANDLE file,const BYTE* src,UINT frames){
        BYTE zero[4096]{};
        while(frames){
            DWORD count=(std::min)(frames,1024u),sent=0;
            if(!WriteFile(file,src?src:zero,count*4,&sent,nullptr) || sent!=count*4)return false;
            if(src)src+=count*4;
            frames-=count;
        }
        return true;
    }
    bool run(DWORD pid,HANDLE file,UINT64 began){
        auto callback=Microsoft::WRL::Make<Activation>();
        if(!callback || !callback->event)return false;
        AUDIOCLIENT_ACTIVATION_PARAMS config{};
        config.ActivationType=AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK;
        config.ProcessLoopbackParams.TargetProcessId=pid;
        config.ProcessLoopbackParams.ProcessLoopbackMode=PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE;
        PROPVARIANT params{};
        params.vt=VT_BLOB;params.blob.cbSize=sizeof(config);
        params.blob.pBlobData=reinterpret_cast<BYTE*>(&config);
        ComPtr<IActivateAudioInterfaceAsyncOperation> op;
        if(FAILED(ActivateAudioInterfaceAsync(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,__uuidof(IAudioClient),
                                               &params,callback.Get(),&op)) ||
           WaitForSingleObject(callback->event,3000)!=WAIT_OBJECT_0 || !callback->client)return false;
        auto& client=callback->client;
        WAVEFORMATEX fmt{WAVE_FORMAT_PCM,2,48000,192000,4,16,0};
        ComPtr<IAudioCaptureClient> capture;
        if(FAILED(client->Initialize(AUDCLNT_SHAREMODE_SHARED,AUDCLNT_STREAMFLAGS_LOOPBACK|
             AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM|AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,0,0,&fmt,nullptr)) ||
           FAILED(client->GetService(IID_PPV_ARGS(&capture))) || FAILED(client->Start()))return false;
        UINT64 cursor=0;
        bool ok=true,heard=false;
        while(ok && !closing.load()){
            UINT32 n=0;
            if(FAILED(capture->GetNextPacketSize(&n))){ok=false;break;}
            if(!n){Sleep(4);continue;}
            DWORD flags=0;BYTE* data=nullptr;
            if(FAILED(capture->GetBuffer(&data,&n,&flags,nullptr,nullptr))){ok=false;break;}
            // Align the first packet and gaps in the render stream, without
            // accumulating the scheduler jitter of individual packet reads.
            UINT64 now=clockMs();
            UINT64 end=now>=began?(now-began)*48:0;
            if(end>cursor+n+(cursor?4800:0)){
                auto gap=end-cursor-n;
                ok=gap<=UINT_MAX && write(file,nullptr,UINT(gap));
                cursor+=gap;
            }
            bool silent=(flags&AUDCLNT_BUFFERFLAGS_SILENT)!=0;
            if(!silent && data)heard=true;
            ok=ok && write(file,silent?nullptr:data,n);
            cursor+=n;
            if(FAILED(capture->ReleaseBuffer(n)))ok=false;
        }
        if(FAILED(client->Stop()))ok=false;
        return ok && heard;
    }
    void start(DWORD pid,const std::wstring& path,UINT64 began){
        closing=false;wrote=false;
        if(!pid)return;
        reader=std::thread([this,pid,path,began]{
            if(FAILED(CoInitializeEx(nullptr,COINIT_MULTITHREADED)))return;
            HANDLE f=CreateFileW(path.c_str(),GENERIC_WRITE,0,nullptr,CREATE_NEW,FILE_ATTRIBUTE_NORMAL,nullptr);
            if(f!=INVALID_HANDLE_VALUE){
                wrote=run(pid,f,began);
                CloseHandle(f);
            }
            CoUninitialize();
        });
    }
    bool stop(){closing=true;if(reader.joinable())reader.join();return wrote;}
    ~GameAudio(){stop();}
};
}
