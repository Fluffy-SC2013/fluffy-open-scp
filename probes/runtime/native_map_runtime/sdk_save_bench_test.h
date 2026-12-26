#pragma once
// Independent file adapter benchmark. The OS page cache is deliberately warm.
// No game launch, new hook or runtime instrumentation.
namespace saveBench {
using saveViewTest::Reader;
using files::SaveView;
static long long tick(){
    LARGE_INTEGER t={};
    QueryPerformanceCounter(&t);
    return t.QuadPart;
}
static int run(const wchar_t* path){
    if(wcslen(path)>=260)return 2;
    std::ifstream input(path,std::ios::binary|std::ios::ate);
    if(!input || input.tellg()<18 || input.tellg()>(64<<20))return 3;
    const unsigned size=unsigned(input.tellg());
    Bytes expected(size),output(size);
    input.seekg(0);
    if(!input.read(reinterpret_cast<char*>(expected.data()),size))return 4;
    saveViewTest::bindReader();
    LARGE_INTEGER freq={};
    QueryPerformanceFrequency(&freq);
    printf("QPC %lld %u %u\n",freq.QuadPart,size,word(expected.data()+size-4));
    for(unsigned block:{4096u,65536u}){
        for(unsigned trial=0;trial<12;trial++){
            SaveView::trim();
            // Rotate the baseline across the two SDK runs. A fresh SDK
            // snapshot must always precede the reopen of the same input.
            unsigned pass=0;
            for(unsigned order=0;order<3;order++){
                unsigned mode=order==trial%3?0:++pass;
                Byte f[0x22c]={};
                sim16::put(f+4,UINT_MAX);sim16::put(f+0x214,1u);
                if(wcscpy_s(reinterpret_cast<wchar_t*>(f+8),260,path))return 5;
                memset(output.data(),trial+order,output.size());
                auto startReads=saveViewTest::nativeReads;
                auto start=tick();
                if(!(mode?files::begin(f,nullptr,1,0,1,0):Reader::open(f,nullptr,1,0,1,0)))return 6;
                auto opened=tick();
                auto slot=mode?files::find(f):nullptr;
                bool cached=slot && slot->archive.data;
                unsigned at=0;
                while(at<size){
                    unsigned n=(std::min)(block,size-at);
                    unsigned got=mode?files::consume(f,nullptr,output.data()+at,n):
                                      Reader::read(f,nullptr,output.data()+at,n);
                    if(!got || got>n)return 7;
                    at+=got;
                }
                if(!(mode?files::end(f,nullptr):Reader::close(f,nullptr)))return 8;
                auto end=tick();
                if(expected!=output || SaveView::readers || files::find(f))return 9;
                printf("SAVE %u %u %u %u %u %lld %lld\n",block,trial,mode,unsigned(cached),
                       saveViewTest::nativeReads-startReads,opened-start,end-start);
            }
        }
    }
    SaveView::trim();
    return 0;
}
}
