#pragma once
// Read once during runtime preparation. Bypass omits the entire traffic
// binding set so validation and fallback wrappers cannot change stock calls.
namespace trafficMode {
static bool bypass=false;
// Missing = keep the previous SDK profile. Explicit off also omits the
// previous traffic bindings. Explicit on opts into the movement policy.
static bool assisted=false;
static bool parseBoolToken(const wchar_t* s,bool& out){
    if(!s || !s[0])return false;
    if(!wcscmp(s,L"1") || !_wcsicmp(s,L"true") || !_wcsicmp(s,L"on") || !_wcsicmp(s,L"yes")){
        out=true;return true;
    }
    if(!wcscmp(s,L"0") || !_wcsicmp(s,L"false") || !_wcsicmp(s,L"off") || !_wcsicmp(s,L"no")){
        out=false;return true;
    }
    return false;
}

static void configure(const wchar_t* path){
    bool value=GetPrivateProfileIntW(L"runtime",L"trafficBypass",0,path)!=0;
    wchar_t buf[32]={};
    DWORD n=GetEnvironmentVariableW(L"OPENSCP_TRAFFIC_BYPASS",buf,_countof(buf));
    if(n && n<_countof(buf))parseBoolToken(buf,value);
    const DWORD count=GetPrivateProfileStringW(L"runtime",L"trafficOptimizations",L"",buf,_countof(buf),path);
    bool requested=false;
    bool specified=count!=0;
    if(specified)parseBoolToken(buf,requested);
    n=GetEnvironmentVariableW(L"OPENSCP_TRAFFIC_OPTIMIZATIONS",buf,_countof(buf));
    if(n){
        specified=true;
        if(n>=_countof(buf) || !parseBoolToken(buf,requested))requested=false;
    }
    bypass=value || (specified && !requested);
    assisted=!bypass && specified;
}
}
