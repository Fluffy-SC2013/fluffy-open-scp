#pragma once
// Included inside load42. A row is sealed only when the next existing
// operation starts. No renderer state, game addresses or filenames cross
// the mailbox. Only the newly sealed suffix needs copying on publication.
static Tick* const lotData=words+192;
static Gap gaps[gapLimit];
static unsigned copied,activity;
static Tick firstSkip,lastPublish;
static bool firstGap;
static void sealGap(Tick delta,Tick cpu,unsigned next){
    if(lotData[32]>=gapLimit){++lotData[33];return;}
    unsigned boundary=next<=Lot?next:3;
    gaps[lotData[32]++]={delta,cpu,boundary|activity|(firstGap?32u:0u),firstSkip};
    firstGap=false;
}
static void startGap(){
    firstSkip=0;activity=0;
}
// Called under gate after successful payload work. Measure only whole
// calls. Exclude size lookups, empty reads and partial boundary overlap.
static void batchDone(bool package,Tick began,Tick ended,unsigned bytes){
    if(!bytes || !sixGeneration || began<words[Last])return;
    const bool other=GetCurrentThreadId()!=frameOwner;
    const unsigned group=(package?2u:0u)+(other?1u:0u);
    auto count=[&](Tick* p){
        ++p[0];p[1]+=bytes;p[2]+=ended-began;
        p[3]=(std::max)(p[3],ended-began);
    };
    count(lotData+16+4*group);
    if(began<cursor){++lotData[34];return;}
    if(bucket!=AfterLot)return;
    count(lotData+4*group);
    activity|=other?8u:4u;
}
static void skipBoundary(){
    if(sixGeneration && bucket==AfterLot && !(activity&16u) && GetCurrentThreadId()==frameOwner){
        firstSkip=now()-cursor;
        activity|=16u;
    }
}
