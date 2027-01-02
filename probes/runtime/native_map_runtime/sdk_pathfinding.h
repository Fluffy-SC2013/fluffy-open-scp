#pragma once
// Shared by the legacy EA plan and the selective session. The directional
// heap must track node relocation, but pool scheduling, destination choice,
// road refresh, lane assistance and worker dispatch belong to other features.
static const auto bindEntry=[](unsigned rva,std::initializer_list<Byte> prefix,auto& original,auto replacement){
    auto site=image+rva;
    expect(site,prefix);
    using Fn=std::remove_reference_t<decltype(original)>;
    original=reinterpret_cast<Fn>(trampoline(site,prefix.size()));
    patch(site,prefix.size(),reinterpret_cast<Byte*>(replacement));
};
static const auto method=[](unsigned site,unsigned destination,auto& fn){
    if(image[site]!=0xe8 || target(image+site)!=image+destination)
        throw std::runtime_error("EA simulation contract mismatch");
    fn=reinterpret_cast<std::remove_reference_t<decltype(fn)>>(image+destination);
};

static void preparePathfinding(bool enable){
    using namespace city12;
    if(target(image+0x49f2cd)!=image+0x162150 || target(image+0x49f0d5)!=image+0x20a2a0 ||
       target(image+0x82c3aa)!=image+0x162110 || target(image+0x162227)!=image+0x1620b0 ||
       target(image+0x49eefd)!=image+0x20a2a0 || target(image+0x49ffd9)!=image+0x49fd20 ||
       target(image+0x49ffe5)!=image+0x49fd20 || target(image+0x32429a)!=image+0x49f410)
        throw std::runtime_error("EA pathfinding layout mismatch");
    routeCaller=image+0x49f0da;
    routeAlternate=image+0x49ef02;
    if(target(image+0x49f325)!=image+0x49f020 || target(image+0x49f469)!=image+0x49f020 ||
       word(image+0x926b58)!=0x89eed0 || word(image+0x92cd58)!=0x7f7fffff ||
       word(image+0x9024d4)!=0x358637bd)
        throw std::runtime_error("EA directional route mismatch");
    expect(image+0x49f1cf,{0xf3,0x0f,0x10,4,0xb9,0xf3,0x0f,0x58,4,0xba,0xf3,0x0f,0x58,0xc1});
    expect(image+0x49efdb,{0xd9,0x44,0x11,8});
    method(0x49f0ec,0x238300,routes18::manager);
    method(0x49f0f3,0x2c79b0,routes18::returnAllowed);
#ifdef OPENSCP_TRAFFIC64
    routes18::owner46::retailSet=routes18::owner46::setLayout(image);
#endif
    if(target(image+0x49f332)!=image+0x49f020 || target(image+0x49f69c)!=image+0x49f020 ||
       target(image+0x49f85e)!=image+0x49ee80 || target(image+0x49f877)!=image+0x49eea0 ||
       word(image+0x926b44)!=0x89f480 || word(image+0x926b48)!=0x89f5e0 ||
       word(image+0x926b50)!=0x89f300 || word(image+0x926b54)!=0x89ee20)
        throw std::runtime_error("EA route frontier mismatch");
    if(!enable)return;
    bindEntry(0x1621e0,{0x56,0x8b,0xf1,0x8b,0x46,4},insertStock,city14::enqueue);
    bindEntry(0x162110,{0x8b,1,0x3b,0x41,4},popStock,city12::pop);
    bindEntry(0x162150,{0x56,0x8b,0x74,0x24,8},removeStock,city12::remove);
    bindEntry(0x162190,{0x8b,0x54,0x24,4,0xf3,0x0f,0x10,0x0a},changeStock,change);
    bindEntry(0x20a2a0,{0x8b,0x81,0x30,1,0,0},neighborsStock,neighbors);
    bindEntry(0x49ffb0,{0x53,0x55,0x56,0x8b,0x74,0x24,0x10},road_edit::resizeStock,road_edit::resize);
    bindEntry(0x49ee20,{0x8b,0x91,0xec,0,0,0},routes18::choiceStock,routes18::choice);
    bindEntry(0x49ee80,{0x8b,0x44,0x24,4,0x8b,0x4c,0x24,8},routes18::fillStock,routes18::fill);
    bindEntry(0x49eea0,{0x8b,0x4c,0x24,8,0x8b,0x44,0x24,4},routes18::constructStock,routes18::construct);
    bindEntry(0x49f300,{0x53,0x56,0x57,0x8b,0x7c,0x24,0x10},routes18::pairStock,routes18::pairUpdate);
    bindEntry(0x49f410,{0x8b,0x44,0x24,8,0x8b,0x54,0x24,4},routes18::demandStock,routes18::demandUpdate);
    bindEntry(0x49f480,{0x83,0xec,0x10,0x83,0x7c,0x24,0x14,0},routes18::budgetStock,routes18::frontier);
    bindEntry(0x49f5e0,{0x83,0xec,0x14,0x53,0x57},routes18::junctionStock,routes18::junctionUpdate);
    bindEntry(0x49eed0,{0x83,0xec,0x18,0x8b,0x44,0x24,0x1c},routes18::filterStock,routes18::filter);
    bindEntry(0x49f020,{0x83,0xec,0x24,0x8b,0x54,0x24,0x30},routes18::relaxStock,routes18::relax);
}

static void prepareSelected(const IMAGE_NT_HEADERS32* nt){
    using namespace nativeProfile;
    accepted=0;
    if(!(flags&valid) || nt->FileHeader.TimeDateStamp!=0x69ebfe4d ||
       imageSize!=0xc6e000 || nt->OptionalHeader.ImageBase!=0x400000)return;
    const auto count=patches.size(),bytes=codeUsed;
    if((flags&path) && !trafficMode::bypass){
        try{
            preparePathfinding(true);
            accepted|=path;
        }catch(const std::runtime_error& error){
            // Roll back even an error in the very last route entry.
            patches.resize(count);
            codeUsed=bytes;
            log(error.what());
        }
    }
    if((flags&sun) && sunMotion::matches(image)){
        sunMotion::prepare(image);
        accepted|=sun;
    }
#if defined(OPENSCP_SCENE84) && defined(OPENSCP_SKYLINE_PHOTO)
    // Water and glass use the device adapter alone. Clouds also use the
    // existing terrain lifetime guard. No draw worker or traffic preset.
    accepted|=flags&(water|glass|clouds);
#ifdef OPENSCP_SCENE74
    accepted|=flags&facade;
#endif
#endif
    if(((flags&requirePath) && !(accepted&path)) || ((flags&requireSun) && !(accepted&sun)) ||
       ((flags&requireWater) && !(accepted&water)) || ((flags&requireGlass) && !(accepted&glass)) ||
       ((flags&requireFacade) && !(accepted&facade)) ||
       ((flags&requireClouds) && !(accepted&clouds))){
        patches.resize(count);
        codeUsed=bytes;
        accepted=0;
        log("native: required capability unavailable");
    }
}
