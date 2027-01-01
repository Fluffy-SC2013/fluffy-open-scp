#pragma once
// Wire decoding belongs to the Rust SDK. Never interpret a bad V2 envelope
// as absence (legacy). The remaining bits are internal to the static bridge.
extern "C" unsigned openscp_native_selection();
namespace nativeProfile {
constexpr unsigned valid=1,invalid=2,path=4,sun=8,requirePath=16,requireSun=32;
constexpr unsigned water=64,glass=128,requireWater=256,requireGlass=512;
constexpr unsigned clouds=1u<<18,requireClouds=1u<<19;
static unsigned flags,accepted;
static unsigned materials(){return ((accepted&(water|glass))>>6) | ((accepted&clouds)>>16);}
static unsigned swellPercent(){return accepted&water ? (flags>>10)&255u : 0u;}
static bool legacy(){return flags==0;}
static bool routing(){return (accepted&path)!=0;}
static bool needsCity(){return routing() || (accepted&clouds)!=0;}
static void configure(const wchar_t* config){
    flags=openscp_native_selection();
    accepted=0;
    if(legacy())return trafficMode::configure(config);
    // Retain emergency vetoes. Do not import the old all-traffic preset.
    wchar_t value[32]={};
    DWORD n=GetEnvironmentVariableW(L"OPENSCP_TRAFFIC_BYPASS",value,_countof(value));
    bool veto=false;
    if(n && (n>=_countof(value) || !trafficMode::parseBoolToken(value,veto)))veto=true;
    trafficMode::bypass=veto || GetPrivateProfileIntW(L"runtime",L"trafficBypass",0,config)!=0;
    trafficMode::assisted=false;
}
static const char* detail(){
    if(flags==invalid)return "native: invalid session, no enhancements";
    if(materials()){
        static char message[160];
        sprintf_s(message,"native: prepared%s%s%s%s%s",accepted&path?" traffic.pathfinding":"",
            accepted&sun?" render.sun-motion":"",accepted&water?" render.water":"",
            accepted&glass?" render.glass":"",accepted&clouds?" weather.clouds":"");
        return message;
    }
    if(accepted==(path|sun))return "native: prepared traffic.pathfinding and render.sun-motion";
    if(accepted==path)return "native: prepared traffic.pathfinding";
    if(accepted==sun)return "native: prepared render.sun-motion";
    return flags==valid?"native: no enhancements":"native: requested enhancements unavailable";
}
}
