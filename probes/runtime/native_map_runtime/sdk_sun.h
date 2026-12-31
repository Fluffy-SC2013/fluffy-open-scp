#pragma once
// EA cGraphicsGame::UpdateSunSky gets h = PeriodTime(0) * 24. The stock
// time-driven path calls SetTime(floor(h) + saturate(frac(h) * 20)), then
// passes -SunDirection() to SetShadowDir. Use the existing 1.0 clamp operand
// for this multiply alone. Neither shared constant nor the sim clock changes.
namespace sunMotion {
constexpr unsigned scaleOperand=0x2827ef, oneOperand=0x2827b2;
static bool matches(const Byte* base){
    // Validate both time gates, the interpolation, SetTime and shadow handoff.
    unsigned hash=2166136261u;
    for(unsigned i=0x282769;i<0x282869;++i)hash=(hash^base[i])*16777619u;
    return hash==0xbb6bc723 && word(base+0x9248c8)==0x41c00000 && // 24 hours
        word(base+scaleOperand)==0xd85198 && word(base+0x985198)==0x41a00000 &&
        word(base+oneOperand)==0xd84cdc && word(base+0x984cdc)==0x3f800000;
}
static void prepare(Byte* base){
    if(!matches(base))return;
    auto site=base+scaleOperand;
    auto one=base+oneOperand;
    patches.push_back({site,Bytes(site,site+4),Bytes(one,one+4)});
}
}
