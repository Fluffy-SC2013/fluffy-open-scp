// Discover only OpenSCP content-addressed packages with the exact uncompressed
// city F0 contract checked by sc-map. Never infer eligibility from ecoSize alone.
#include <algorithm>
static std::vector<uint32_t> mapEnvironments;
static bool readAt(HANDLE file,DWORD offset,void* out,DWORD size) {
    LARGE_INTEGER pos={};pos.QuadPart=offset;DWORD got=0;
    return SetFilePointerEx(file,pos,nullptr,FILE_BEGIN) &&
        ReadFile(file,out,size,&got,nullptr) && got==size;
}
static uint32_t mapEnvironment(HANDLE file) {
    DWORD h[24]={};LARGE_INTEGER length={};
    if(!GetFileSizeEx(file,&length)||!readAt(file,0,h,sizeof(h))||
       h[0]!=0x46504244 || h[9]==0 || h[9]>65536 || h[11]!=8+28*h[9] ||
       h[16]<96 || LONGLONG(h[16])+h[11]>length.QuadPart)return 0;
    std::vector<DWORD> index(h[11]/4);
    if(!readAt(file,h[16],index.data(),h[11])||index[0]!=4||index[1]!=0)return 0;
    uint32_t result=0;bool bootstrapFound=false;
    for(DWORD i=0;i<h[9];++i){
        const DWORD* row=index.data()+2+7*i;
        if(row[0]==0x08068aed)bootstrapFound=true;
        if(row[0]!=0x03e421f0||row[2]!=0x8238c400||row[5]!=0x200014)continue;
        if(result||!row[1]||(row[4]&0x7fffffff)!=row[5]||(row[6]&0xffff)!=0||
           row[3]<96||LONGLONG(row[3])+row[5]>h[16])return 0;
        DWORD image[5]={};
        if(!readAt(file,row[3],image,sizeof(image))||image[1]!=0x40000||
           image[2]!=0x40000||image[4]!=0x2000)return 0;
        result=row[1];
    }
    return bootstrapFound?result:0;
}
static std::wstring normalizeSearchDir(const std::wstring& directory) {
    wchar_t full[1024] = {};
    const DWORD n = GetFullPathNameW(directory.c_str(), _countof(full), full, nullptr);
    if (!n || n >= _countof(full)) return directory;
    std::wstring resolved(full, n);
    if (!resolved.empty() && resolved.back() != L'\\') resolved.push_back(L'\\');
    if (resolved.size() + 84 >= MAX_PATH && resolved.rfind(L"\\\\", 0) != 0) {
        return L"\\\\?\\" + resolved;
    }
    return resolved;
}
static void discoverMaps(const std::wstring& rawDirectory) {
    const std::wstring directory = normalizeSearchDir(rawDirectory);
    WIN32_FIND_DATAW info={};
    HANDLE search=FindFirstFileW((directory+L"OpenSCP_*.package").c_str(),&info);
    if(search==INVALID_HANDLE_VALUE)return;
    do {
        if(info.dwFileAttributes&(FILE_ATTRIBUTE_DIRECTORY|FILE_ATTRIBUTE_REPARSE_POINT))continue;
        const wchar_t* hash=info.cFileName+8;
        if(wcsspn(hash,L"0123456789abcdefABCDEF")!=64||_wcsicmp(hash+64,L".package"))continue;
        HANDLE file=CreateFileW((directory+info.cFileName).c_str(),GENERIC_READ,FILE_SHARE_READ,
            nullptr,OPEN_EXISTING,FILE_ATTRIBUTE_NORMAL,nullptr);
        if(file==INVALID_HANDLE_VALUE)continue;
        uint32_t env=mapEnvironment(file);CloseHandle(file);
        if(env)mapEnvironments.push_back(env);
    }while(FindNextFileW(search,&info));
    FindClose(search);
}
static bool knownMap(uint32_t env) {
    return env && std::find(mapEnvironments.begin(),mapEnvironments.end(),env)!=mapEnvironments.end();
}
