#include "sdk_va_budget.h"
#ifdef OPENSCP_SKYLINE_MEMORY
#include "sdk_heap_gc.h"
#include "sdk_heap_growth.h"
#include "sdk_screenshot.h"
#ifdef OPENSCP_CAPTURE86
#include "sdk_capture_keys.h"
#endif
#endif
#include "sdk_device_generation.h"
#include "sdk_storm.h"
#include "sdk_sun.h"
#include "sdk_wind.h"
#include "sdk_retail.h"
#include "sdk_files.h"
#include "sdk_jobs.h"
#include "sdk_load_accel.h"
#include "sdk_load_parcels.h"
#include "sdk_stream_fast.h"
#include "sdk_load_migration.h"
#include "sdk_load_groups.h"
#include "sdk_refpack.h"
#include "sdk_rain.h"
#include "sdk_mesh.h"
#include "sdk_route.h"
#include "sdk_agents.h"
#include "sdk_road_edit.h"
#include "sdk_relax.h"
#include "sdk_city_draw.h"
#include "sdk_transport_pose.h"
#include "sdk_scene.h"
#include "sdk_traffic_frame.h"
#ifdef OPENSCP_SKYLINE_MEMORY
#include "sdk_city_gc.h"
#endif
#include "sdk_outline.h"
#include "sdk_volume_visibility.h"
#include "sdk_terrain_band.h"
#include "sdk_load_tiles.h"
#include "sdk_swarm.h"
#include "sdk_post_commands.h"
#include "sdk_particle_state.h"
#include "sdk_vertex_pool.h"
#include "sdk_vertex_growth.h"
#include "sdk_web_composition.h"
#include "sdk_simulation.h"
#include "sdk_sim_rules.h"
#include "sdk_pedestrian_order.h"
#include "sdk_pedestrian_commute.h"
#include "sdk_frontier.h"
#include "sdk_pools.h"
#include "sdk_destinations.h"
#include "sdk_transport.h"
#include "sdk_capacity_delta.h"
#include "sdk_vehicle_lanes.h"
#include "sdk_vehicle_turns.h"
#include "sdk_lane_choice.h"
#ifdef OPENSCP_SKYLINE_PHOTO
#include "sdk_photo_camera.h"
#endif
static void prepareRetail(const IMAGE_NT_HEADERS32* nt) {
    loadAccel::texTtl::scanPerFrame=nullptr;
    // Keep the EA and offline layouts paired at each SDK operation.
    const bool ea=nt->FileHeader.TimeDateStamp==0x69ebfe4d && imageSize==0xc6e000;
    const bool offline=nt->FileHeader.TimeDateStamp==0x5355c38b && imageSize==0xc6d000;
    if((!ea && !offline) ||
       nt->OptionalHeader.ImageBase!=0x400000)
        throw std::runtime_error("unsupported SDK retail image");
    if(ea)expect(image+0x238230,{0xa1,0xbc,0x13,0xfe,0,0xc3});
    else expect(image+0x237320,{0xa1,0x0c,0x04,0xfe,0,0xc3});
    retail::eaLoading=ea;
    if(ea)sunMotion::prepare(image);
#ifdef OPENSCP_SKYLINE_MEMORY
    cityGc::prepare(ea?image:nullptr);
    heapGc::prepare(ea?image:nullptr);
    heapGrowth::prepare(ea?image:nullptr);
    screenshot::prepare(ea?image:nullptr);
#ifdef OPENSCP_CAPTURE86
    frame_export::prepare(ea?image:nullptr);
#endif
#endif
#ifdef OPENSCP_SKYLINE_PHOTO
    if(ea)photoCamera::prepareVisibility(image);
#endif
#ifdef OPENSCP_TRAFFIC64
    // Validate the existing loading screen and pending-state contract. No new binding.
    load42::enabled=ea && !trafficMode::bypass &&
        !memcmp(image+0x36c811,"\xc6\x47\x76\x01",4) &&
        !memcmp(image+0x36ec83,"\xc6\x47\x76\x00",4) &&
        !memcmp(image+0x374e06,"\x89\x46\x74",3);
#endif
    retail::ui=reinterpret_cast<decltype(retail::ui)>(image+(ea ? 0x238230 : 0x237320));
    auto bindEntry=[](unsigned rva,std::initializer_list<Byte> prefix,auto& original,auto replacement){
        auto site=image+rva;
        expect(site,prefix);
        using Fn=std::remove_reference_t<decltype(original)>;
        original=reinterpret_cast<Fn>(trampoline(site,prefix.size()));
        patch(site,prefix.size(),reinterpret_cast<Byte*>(replacement));
    };
    // Retail profile. The matched setter publishes graphics+0x1c and
    // clears it before destruction. Do not assume offsets for other builds.
    expect(image+(ea ? 0x1b68a : 0x1b4fa),{0x8b,0x90,0xd0,0,0,0,0x53,0x8b,0xce,0xff,0xd2});
    if(ea)expect(image+0x5cf0,{0xa1,0x64,0xff,0xe4,0,0xc3});
    else expect(image+0x5d30,{0xa1,0xc4,0xef,0xe4,0,0xc3});
    expect(image+(ea ? 0x5d2ab : 0x5d39b),{0x8b,0x4e,0x1c,0x51,0xe8});
    expect(image+(ea ? 0xfb523 : 0xfad23),{0x8d,0x8e,0xdc,0,0,0});
    expect(image+(ea ? 0xfb0f0 : 0xfa9a0),{0x53,0x56,0x8b,0xf1,0x57,0x8d,0x7e,4,0xbb,4,0,0,0});
    if(target(image+(ea ? 0x5d2af : 0x5d39f))!=image+(ea ? 0x5f70 : 0x5fb0) || target(image+(ea ? 0xfb52e : 0xfad2e))!=image+(ea ? 0xfb0f0 : 0xfa9a0) ||
       target(image+(ea ? 0xfb4bf : 0xfacbf))!=image+(ea ? 0x4ee110 : 0x4e8300) || target(image+(ea ? 0xfb740 : 0xfaf40))!=image+(ea ? 0x4ee1d0 : 0x4e83c0) ||
       word(image+(ea ? 0x90580c : 0x9002e4))!=UINT_MAX || word(image+(ea ? 0x9058dc : 0x9003b4))!=(ea ? 0x4fb4a0u : 0x4faca0u))
        throw std::runtime_error("unsupported texture manager");
    retail::frameReturn=image+(ea ? 0x1b695 : 0x1b505);
    retail::textureVtable=unsigned(image+(ea ? 0x9058c8 : 0x9003a0));
    retail::lockTimeout=image+(ea ? 0x90580c : 0x9002e4);
    // 8EE120 checks the infinite sentinel. The other path tries once
    // before comparing the unsigned clock with the supplied deadline.
    retail::burstTimeout=retail::lockTimeout;
    if(ea){
        expect(image+0x4ee120,{0x83,0x7d,0,0xff,0x56,0x75,0x13});
        expect(image+0x4ee140,{0xff,0xd7,0x85,0xc0,0x75,0xe7});
        expect(image+0x4ee155,{0x3b,0x45,0,0x73,0x18});
        retail::burstTimeout=&retail::noWait;
    }
    retail::textureManager=reinterpret_cast<decltype(retail::textureManager)>(image+(ea ? 0x5cf0 : 0x5d30));
    retail::enterTextures=reinterpret_cast<decltype(retail::enterTextures)>(image+(ea ? 0x4ee110 : 0x4e8300));
    retail::leaveTextures=reinterpret_cast<decltype(retail::leaveTextures)>(image+(ea ? 0x4ee1d0 : 0x4e83c0));
    bindEntry((ea ? 0xfb0f0 : 0xfa9a0),{0x53,0x56,0x8b,0xf1,0x57},retail::drainTextures,textures::drain);
    bindEntry((ea ? 0xfa260 : 0xf9a90),{0x8b,0x81,0x44,1,0,0},textures::stockPending,textures::hasPending);
    bindEntry((ea ? 0xfa7a0 : 0xf9fd0),{0x53,0x56,0x8b,0xd9,0x57},textures::stockCancel,textures::cancelAll);
    bindEntry((ea ? 0xfa730 : 0xf9f60),{0x56,0x8b,0xf1,0x57,0x8d,0x4e,0x44},textures::stockDestroy,textures::destroy);
    bindEntry((ea ? 0xfbf80 : 0xfb780),{0x83,0xec,0x14,0x53,0x55},textures::stockForce,textures::force);
    if(target(image+(ea ? 0xfa92e : 0xfa1de))!=image+(ea ? 0xfa730 : 0xf9f60))throw std::runtime_error("texture teardown mismatch");
    bindEntry((ea ? 0x4e9260 : 0x4e3310),{0x51,0x56,0x8b,0xf1,0x83,0x7e,4,0xff},files::open,files::begin);
    bindEntry((ea ? 0x4e93a0 : 0x4e3450),{0x56,0x8b,0xf1,0x8b,0x46,4},files::close,files::end);
    bindEntry((ea ? 0x4e9630 : 0x4e36e0),{0x56,0x8b,0xf1,0x8b,0x46,4},files::read,files::consume);
    bindEntry((ea ? 0x4e9510 : 0x4e35c0),{0x83,0xec,8,0x56,0x6a,1},files::tell,files::position);
    bindEntry((ea ? 0x4e95a0 : 0x4e3650),{0x83,0xec,8,0x56,0x57},files::seek,files::reposition);
    bindEntry((ea ? 0x4076d0 : 0x4021f0),{0x6a,0xff,0x64,0xa1,0,0,0,0},mesh::path,mesh::road);
    bindEntry((ea ? 0x409bb0 : 0x4046d0),{0x64,0xa1,0,0,0,0},mesh::intersection,mesh::junction);
    expect(image+(ea ? 0xfaf50 : 0xfa800),{0x83,0xec,0x10,0x53,0x8b,0x5c,0x24});
    textures::submit=reinterpret_cast<decltype(textures::submit)>(image+(ea ? 0xfaf50 : 0xfa800));
    expect(image+(ea ? 0xf9de0 : 0xf9520),{0x53,0x8b,0x5c,0x24,0x8,0x55,0x56});
    textures::finish=reinterpret_cast<decltype(textures::finish)>(image+(ea ? 0xf9de0 : 0xf9520));
    expect(image+(ea ? 0x6e930 : 0x6e990),{0x56,0x57,0x85,0xc9,0x74,0x7,0x8d});
    textures::status=reinterpret_cast<decltype(textures::status)>(image+(ea ? 0x6e930 : 0x6e990));
    retail::batchStatus=ea && retail::statusMatches(image);
    expect(image+(ea ? 0x6e910 : 0x6e970),{0x85,0xc9,0x74,0x5,0x8d,0x41,0xf8});
    textures::retain=reinterpret_cast<decltype(textures::retain)>(image+(ea ? 0x6e910 : 0x6e970));
    expect(image+(ea ? 0x6eff0 : 0x6f010),{0x51,0x85,0xc9,0x74,0x5,0x8d,0x41});
    textures::release=reinterpret_cast<decltype(textures::release)>(image+(ea ? 0x6eff0 : 0x6f010));
    expect(image+(ea ? 0x710d0 : 0x71250),{0x51,0x53,0x56,0x57,0x85,0xc9,0x74});
    textures::wait=reinterpret_cast<decltype(textures::wait)>(image+(ea ? 0x710d0 : 0x71250));
    expect(image+(ea ? 0x70f10 : 0x71090),{0x85,0xc9,0x74,0x16,0x8b,0x54,0x24});
    textures::cancel=reinterpret_cast<decltype(textures::cancel)>(image+(ea ? 0x70f10 : 0x71090));
    expect(image+(ea ? 0xf9ce0 : 0xf9420),{0x56,0x8b,0xf1,0x8b,0x4e,0x4,0x85});
    textures::reset=reinterpret_cast<decltype(textures::reset)>(image+(ea ? 0xf9ce0 : 0xf9420));

    bindEntry((ea ? 0x5bf60 : 0x5be30),{0x55,0x8b,0xec,0x83,0xe4,0xf0},retail::graphicsUpdate,retail::graphics);
    bindEntry((ea ? 0x103910 : 0x103060),{0x53,0x56,0x57,0x8b,0x7c,0x24,0x10},retail::openStream,retail::begin);
    bindEntry((ea ? 0x103a10 : 0x103160),{0x53,0x56,0x8b,0xf1,0x8a,0x5e,0x14},retail::readStream,retail::read);
    bindEntry((ea ? 0x103ac0 : 0x103210),{0x53,0x56,0x8b,0xf1,0x80,0x7e,0x15,0},retail::closeStream,retail::finish);
    bindEntry((ea ? 0x16cd0 : 0x016ad0),{0x83,0xec,0x20,0x56,0x6a,0},retail::pump,retail::complete);
    // The existing EA trampoline preserves AL from PumpJobs. Unknown
    // implementations retain the original void call and no follow-ups.
    if(ea && !memcmp(image+0x16cf8,"\x8b\x52\x20\x6a\x01",5) &&
       !memcmp(image+0x16d06,"\xff\xd2\x5e\x83\xc4\x20\xc2\x04\x00",9) &&
       !memcmp(image+0x902400,"\xb0\x04\x47\x00",4) &&
       !memcmp(image+0x704e1,"\xe8\xaa\xfe\xff\xff\x8b\xcf\x8a\xd8",9) &&
       !memcmp(image+0x704f1,"\x8a\xc3\x5b\x59\xc2\x0c\x00",7) &&
       !memcmp(image+0x703fb,"\xb3\x01\x88\x5c\x24\x13",6) &&
       !memcmp(image+0x7043d,"\x80\x7c\x24\x34\x00\x75\x52",7) &&
       !memcmp(image+0x70496,"\x8a\x44\x24\x13",4))
        memcpy(&retail::jobPump,&retail::pump,sizeof(retail::pump));
    else retail::jobPump=nullptr;
    bindEntry((ea ? 0x4b8720 : 0x4b2d10),{0xf3,0x0f,0x10,0x44,0x24,0x08},retail::curve,retail::sample);
    bindEntry((ea ? 0x11e550 : 0x11dcb0),{0x51,0x8b,0x4c,0x24,0x10},retail::contains,retail::inside);
    bindEntry((ea ? 0x11f1d0 : 0x11e930),{0x0f,0x57,0xc0,0x8b,0x54,0x24,0x04},retail::segment,retail::clip);
    if(ea){
        if(!trafficMode::bypass){
            transportPose::prepare();
            trafficFrame::prepare();
        }
        outline::prepare();
        terrainBand::prepare();
        terrainBand::tiles::prepare();
        if(swarm::matches(image)){
            bindEntry(0x693430,{0x83,0xec,0x40,0x57,0x8b,0xf9},swarm::nativeWorld,swarm::world);
            bindEntry(0x694c40,{0x55,0x8b,0xe9,0x83,0x7d,0x24,0},swarm::nativeGroup,swarm::group);
        }
        if(unitAO::matches(image)){
            bindEntry(0x2ffdd0,{0x83,0xec,0x10,0x53,0x55},unitAO::nativeLayer,unitAO::layer);
            unitAO::prepare();
        }
        scene::prepare();
        vertexGrowth::prepare();
        quadUpload::prepare();
        particleState::prepare();
        if(postCommands::matches(image)){
            bindEntry(0x7a7a0,{0x51,0x8b,0x01,0x8b,0x50,4},postCommands::blit,postCommands::play<18>);
            bindEntry(0x7a880,{0x8b,0x01,0x8b,0x50,4},postCommands::targetSet,postCommands::play<20>);
            bindEntry(0x7a8b0,{0x8b,0x01,0x8b,0x50,4},postCommands::depthSet,postCommands::play<21>);
        }
        if(webComposition::matches(image)){
            webComposition::draw=reinterpret_cast<webComposition::Draw>(image+0x6442a0);
            webComposition::end=reinterpret_cast<webComposition::End>(image+0x37cf0);
            webComposition::begin=reinterpret_cast<webComposition::Begin>(image+0x3a370);
            bindEntry(0x6356d0,{0x56,0x8b,0xf1,0x80,0x7e,0x3c,0},
                      webComposition::original,webComposition::render);
        }
        using namespace city12;
        expect(image+0x1621e0,{0x56,0x8b,0xf1,0x8b,0x46,4});
        expect(image+0x25160,{0x56,0x8b,0x74,0x24,8});
        if(target(image+0x49f2cd)!=image+0x162150 || target(image+0x49f0d5)!=image+0x20a2a0 ||
           target(image+0x82c3aa)!=image+0x162110 || target(image+0x39f42e)!=image+0x25160 ||
           target(image+0x3ec349)!=image+0x3ec250 || word(image+0x39f3e6)!=0xfe27f0)
            throw std::runtime_error("EA city operation mismatch");
        if(target(image+0x162227)!=image+0x1620b0 || target(image+0x3241f0)!=image+0x36fcd0 ||
           target(image+0x324243)!=image+0x43b6b0)
            throw std::runtime_error("EA traffic contract mismatch");
        expect(image+0x36fcf5,{0x8b,0x40,0x14});
        expect(image+0x43b6cb,{0xc2,0x0c,0});
        if(!trafficMode::bypass){
            bindEntry(0x1621e0,{0x56,0x8b,0xf1,0x8b,0x46,4},insertStock,city14::enqueue);
            bindEntry(0x36fcd0,{0x8b,0x44,0x24,8,0x83,0xec,8},city14::findStock,city14::findAgent);
            bindEntry(0x43b6b0,{0x8b,0x4c,0x24,8,0x83,0xf9,1},city14::shareStock,city14::share);
        }
        routeCaller=image+0x49f0da;
        routeAlternate=image+0x49ef02;
        if(target(image+0x49eefd)!=image+0x20a2a0 ||
           target(image+0x49ffd9)!=image+0x49fd20 || target(image+0x49ffe5)!=image+0x49fd20 ||
           target(image+0x32429a)!=image+0x49f410)
            throw std::runtime_error("road resize/refresh contract mismatch");
        expect(image+0x3241c7,{0x8b,0x44,0xc2,4});
        publish=reinterpret_cast<decltype(publish)>(image+0x25160);
        shadowMatrix=image+0xbe27f0;
        if(!trafficMode::bypass){
            bindEntry(0x162110,{0x8b,1,0x3b,0x41,4},popStock,city12::pop);
            bindEntry(0x162150,{0x56,0x8b,0x74,0x24,8},removeStock,city12::remove);
            bindEntry(0x162190,{0x8b,0x54,0x24,4,0xf3,0x0f,0x10,0x0a},changeStock,change);
            bindEntry(0x20a2a0,{0x8b,0x81,0x30,1,0,0},neighborsStock,neighbors);
        }
        if(shadowLayout(image))bindEntry(0x39eb40,{0x81,0xec,0x94,1,0,0},shadowStock,shadow);
        bindEntry(0x3ec250,{0x56,0x57,0x8d,0x71,0x10},particleStock,batch);
        if(!trafficMode::bypass){
            bindEntry(0x49ffb0,{0x53,0x55,0x56,0x8b,0x74,0x24,0x10},road_edit::resizeStock,road_edit::resize);
            if(!destinations35::matches(image) || target(image+0x3291cc)!=image+0x3275a0)
                throw std::runtime_error("EA destination layout mismatch");
            bindEntry(0x3275a0,{0x83,0xec,0x1c,0x56,0x57},destinations35::stock,destinations35::current);
            if(road_edit::compatibleTransport(image))
                road_edit::transport=[](Byte* transportOwner,Byte* route,unsigned id){
                    return road_edit::distribute(transportOwner,route,id,routes18::demandUpdate);
                };
            bindEntry(0x3240a0,{0x83,0xec,0x34,0x53,0x8b,0x5c,0x24,0x40},road_edit::refreshStock,road_edit::refresh);
            if(pools32::capacityLayout(image))
                bindEntry(0x31ec00,{0x53,0x55,0x8b,0x6c,0x24,0x0c},pools32::capacityStock,pools32::capacityDelta);
        }
        // Retail updater: check the owner, the transaction barrier and every
        // direct call used by the frame adapter before installing its entry.
        auto method=[](unsigned site,unsigned destination,auto& fn){
            if(image[site]!=0xe8 || target(image+site)!=image+destination)
                throw std::runtime_error("EA simulation contract mismatch");
            fn=reinterpret_cast<std::remove_reference_t<decltype(fn)>>(image+destination);
        };
        if(target(image+0x1e9c7c)!=image+0x1e54d0 || target(image+0x1e9c83)!=image+0x1e6450)
            throw std::runtime_error("EA tick barrier mismatch");
        expect(image+0x1de987,{0x81,0xc6,0x80,3,0,0});
        expect(image+0x1de934,{0x8b,0x8e,0x14,2,0,0,0x2b,0x8e,0x10,2,0,0});
        expect(image+0x1dea38,{0x81,0x44,0x24,0x10,0xc8,0,0,0});
        expect(image+0x1e569c,{0x8b,0x92,0x60,2,0,0});
        method(0x1e5586,0x1e1dd0,sim16::drain);
        method(0x1e559e,0x1de850,sim16::totals);
        method(0x1e55ab,0x1d0110,sim16::setClock);
        sim17::ruleClockCompatible=sim17::matchesRuleClock(image);
        method(0x1e55bd,0x1dcc40,sim16::rules[0]);
        method(0x1e55c6,0x1dcf80,sim16::rules[1]);
        method(0x1e55cf,0x1dea60,sim16::rules[2]);
        method(0x1e55d8,0x1dd340,sim16::rules[3]);
        method(0x1e5680,0x1cce20,sim16::logTicks);
        method(0x1e5704,0x1d01d0,sim16::periods);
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
        if(!pools32::matches(image) || image[0x43e654]!=0xe8 ||
           target(image+0x43e654)!=image+0x43b630)
            throw std::runtime_error("EA path pool dispatch mismatch");
        if(!trafficMode::bypass){
            bindEntry(0x43b630,{0x51,0x53,0x55,0x56,0x57},pools32::regularStock,pools32::regular);
            bindEntry(0x3203a0,{0x53,0x55,0x56,0x8b,0xf1},pools32::allStock,pools32::all);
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
        if(word(image+0x9208d8)!=0x5e9b90 || target(image+0x1e9c66)!=image+0x1e6450 ||
           target(image+0x1e9c6d)!=image+0x1e76a0)
            throw std::runtime_error("EA pre-transport frame mismatch");
        expect(image+0x1e9c46,{0xd9,0x44,0x24,0x10});
        simRules::prepare(image);
        method(0x1e56d9,0x1e1d30,sim16::spend);
#ifdef OPENSCP_TRAFFIC64
        if(!trafficMode::bypass)commute::prepare(image);
        // Match the complete unpatched dispatcher before binding its usual entry.
        sim16::split47=sim16::dispatchMatches47(image);
        if(sim16::split47){
            method(0x1e9c17,0x1e6450,sim16::barrier47);
            method(0x1e9c6d,0x1e76a0,sim16::deltas47);
            if(!trafficMode::bypass && pedestrian49::matches(image)){
                method(0x34686f,0x342950,pedestrian49::rankNative);
                method(0x344a4f,0x3429d0,pedestrian49::restoreNative);
                auto replaceSort=[](unsigned offset,pedestrian49::Sort fn){
                    auto site=image+offset;
                    Bytes code;branch(code,site,reinterpret_cast<Byte*>(fn),0xe8);
                    patches.push_back({site,Bytes(site,site+5),code});
                };
                replaceSort(0x34686f,pedestrian49::order<true>);
                replaceSort(0x344a4f,pedestrian49::order<false>);
            }
        }
#endif
        bindEntry(0x1e9b90,{0x56,0x8b,0xf1,0x80,0xbe,6,4,0,0,0},sim16::gameUpdate,sim16::beginFrame);
        if(trafficMode::assisted && vehicles30::turns::layout(image)){
            namespace t=vehicles30::turns;
            bindEntry(0x322cf0,{0x81,0xec,0xac,0,0,0},t::nativeSpline,t::spline);
            method(0x333ad1,0x3294b0,t::nativePlan);
            method(0x336698,0x49daa0,t::nativeClear);
            auto replace=[](unsigned offset,auto fn){
                auto site=image+offset;
                Bytes code;
                branch(code,site,reinterpret_cast<Byte*>(fn),0xe8);
                patches.push_back({site,Bytes(site,site+5),code});
            };
            replace(0x333ad1,t::plan);
            replace(0x336698,t::retain);
        }
        if(!trafficMode::bypass && vehicles30::enabled()){
            // DoChangeLanePrePass and its existing check, movement and collision routines.
            method(0x334e1d,0x331dc0,vehicles30::check);
            method(0x334fc5,0x2c6810,vehicles30::distance);
            method(0x334ffd,0x32e6d0,vehicles30::blocker);
            method(0x334deb,0x320ff0,vehicles30::left);
            method(0x334e2e,0x321050,vehicles30::right);
            expect(image+0x3352f6,{0xc2,0x10,0});
            expect(image+0x331eaf,{0xc2,0x18,0});
            expect(image+0x32e86b,{0xc2,0x1c,0});
            expect(image+0x320c63,{0xc2,0x0c,0});
#ifdef OPENSCP_TRAFFIC64
            // Replace only the actual movement computations, never the global
            // road manager. Other distance queries and crossings stay native.
            if(sim16::split47 && image[0x336942]==0xe8 && target(image+0x336942)==image+0x336080 &&
               image[0x33452c]==0xe8 && target(image+0x33452c)==image+0x2c6810 &&
               image[0x33454f]==0xe8 && target(image+0x33454f)==image+0x2c6860){
                namespace v48=vehicles30::motion48;
                method(0x336942,0x336080,v48::step);
                method(0x33454f,0x2c6860,v48::inverse);
                auto operation=[](unsigned offset,auto fn){
                    auto site=image+offset;
                    Bytes code;branch(code,site,reinterpret_cast<Byte*>(fn),0xe8);
                    patches.push_back({site,Bytes(site,site+5),code});
                };
                operation(0x336942,v48::simulate);
                operation(0x33452c,v48::forward);
                operation(0x33454f,v48::advance);
                namespace s55=v48::substep55;
                if(s55::matches(image)){
                    method(0x43ee08,0x326580,s55::ascending);
                    method(0x43ee20,0x3264f0,s55::descending);
                    method(0x32af70,0x224b10,s55::interpolate);
                    auto site=image+0x33609b;
                    Bytes code={0x8b,0xce}; // mov ecx,esi
                    branch(code,site,reinterpret_cast<Byte*>(s55::sortVehicles),0xe8);
                    code.resize(12,0x90);
                    patches.push_back({site,Bytes(site,site+12),code});
                    operation(0x32af70,s55::roadSpline);
                }
                if(v48::speedMatches(image)){
                    method(0x333ada,0x31db30,v48::agentInfo);
                    operation(0x333ada,v48::integrateRetail);
                }
            }
#endif
            bindEntry(0x320a60,{0x53,0x55,0x56,0x57,0x8b,0x7c,0x24,0x14},vehicles30::nextStock,vehicles30::nextLane);
            bindEntry(0x334b80,{0x83,0xec,0x68,0x56,0x8b,0xd1},vehicles30::original,vehicles30::prepass);
        }
        // Keep all three transaction barriers and trade processing native.
        // Their call targets are verified above, but never redirected.
        bindEntry(0x1e54d0,{0x51,0xf3,0x0f,0x10,0x64,0x24,8},sim16::original,sim16::update);
        if(jobs::matches(image)){
            bindEntry(0x06f1c0,{0x8b,0x44,0x24,0x08,0x56,0x8b,0xf1,0x57},jobs::initStock,jobs::initWorkers);
        }
        if(loadAccel::lots::matches(image))
            bindEntry(0x281ac0,{0x83,0xec,0x4c,0x53,0x55,0x56,0x8b,0xf1},loadAccel::lots::stock,loadAccel::lots::update);
        if(loadAccel::parcels::matches(image)){
            loadAccel::parcels::zoning=reinterpret_cast<Byte* (__cdecl *)()>(image+0x2382e0);
            bindEntry(0x4628c0,{0x55,0x8b,0xec,0x83,0xe4,0xf8},loadAccel::parcels::stockPoly,loadAccel::parcels::poly);
            bindEntry(0x45d2d0,{0x83,0xec,0x08,0x53,0x55},loadAccel::parcels::stockSet,loadAccel::parcels::set);
        }
        if(loadAccel::uiThrottle::matches(image)){
            if(loadAccel::uiThrottle::pauseMatches(image))
                loadAccel::uiThrottle::setPaused=reinterpret_cast<decltype(loadAccel::uiThrottle::setPaused)>(image+0x36b420);
            bindEntry(0x63ee00,{0x81,0xec,0x80,0x00,0x00,0x00,0x53,0x55},loadAccel::uiThrottle::stock,loadAccel::uiThrottle::update);
        }
        if(loadAccel::texTtl::matches(image)){
            loadAccel::texTtl::scanPerFrame=reinterpret_cast<unsigned*>(image+0x9ea614);
            bindEntry(0x0fb4a0,{0x55,0x8b,0xec,0x83,0xe4,0xf8},loadAccel::texTtl::stock,loadAccel::texTtl::update);
        }
        if(loadAccel::aoCacheGuard::matches(image))
            bindEntry(0x0f90b0,{0x8b,0x44,0x24,0x04,0x83,0xec,0x0c},loadAccel::aoCacheGuard::stock,loadAccel::aoCacheGuard::saveToDb);
        loadAccel::migration::prepare(image);
        loadAccel::groups::prepare(image);
        if(streamFast::matches(image)){
            if(streamFast::arrayMatches(image))
                bindEntry(0x4f14c0,{0x8b,0x4c,0x24,0x04,0x8b,0x01,0x8b,0x50,0x30},streamFast::readArrayStock,streamFast::readArray);
            bindEntry(0x4f1640,{0x51,0x53,0x55,0x56,0x8b,0x74,0x24,0x14},streamFast::readLineStock,streamFast::readLine);
            bindEntry(0x4f15a0,{0x8b,0x4c,0x24,0x04,0x8b,0x01,0x8b,0x50,0x30},streamFast::readU32Stock,streamFast::readU32);
            bindEntry(0x4f18e0,{0x83,0x7c,0x24,0x10,0x01,0x53,0x56,0x57},streamFast::writeU32Stock,streamFast::writeU32);
        }
        if(refpack::matches(image))
            bindEntry(0x54c610,{0x56,0x8b,0x74,0x24,0x08},refpack::stock,rain::decode);
    }
}
