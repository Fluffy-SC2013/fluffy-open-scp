#pragma once
// Independent 9On12 device only. Pyramid colors differ at every level.
// Render + read back to check native uploads separately from the CPU view.
static void checkPagedPixels(IDirect3DDevice9* dev,IDirect3DTexture9* tex,DWORD color=0x80402010u,
                             UINT changed=UINT_MAX,DWORD replacement=0,UINT band=UINT_MAX){
    using Microsoft::WRL::ComPtr;
    ComPtr<IDirect3DStateBlock9> state;
    ComPtr<IDirect3DSurface9> original,rt,copy;
    assert(dev->CreateStateBlock(D3DSBT_ALL,&state)==D3D_OK);
    assert(dev->GetRenderTarget(0,&original)==D3D_OK);
    assert(dev->CreateRenderTarget(2,2,D3DFMT_A8R8G8B8,D3DMULTISAMPLE_NONE,0,FALSE,&rt,nullptr)==D3D_OK);
    assert(dev->CreateOffscreenPlainSurface(2,2,D3DFMT_A8R8G8B8,D3DPOOL_SYSTEMMEM,&copy,nullptr)==D3D_OK);
    assert(dev->SetRenderTarget(0,rt.Get())==D3D_OK);
    assert(dev->SetFVF(D3DFVF_XYZRHW|D3DFVF_TEX1)==D3D_OK);
    assert(dev->SetRenderState(D3DRS_CULLMODE,D3DCULL_NONE)==D3D_OK);
    assert(dev->SetRenderState(D3DRS_ZENABLE,FALSE)==D3D_OK);
    assert(dev->SetTexture(0,tex)==D3D_OK);
    assert(dev->SetTextureStageState(0,D3DTSS_COLOROP,D3DTOP_SELECTARG1)==D3D_OK);
    assert(dev->SetTextureStageState(0,D3DTSS_ALPHAOP,D3DTOP_SELECTARG1)==D3D_OK);
    assert(dev->SetSamplerState(0,D3DSAMP_MIPFILTER,D3DTEXF_POINT)==D3D_OK);
    struct Vertex{float x,y,z,w,u,v;} quad[4];
    const float v=band==UINT_MAX?.75f:(float(band)+.5f)/8.f;
    for(int i=0;i<4;++i)
        quad[i]={float(i&1)*2-.5f,float(i/2)*2-.5f,0,1,.75f,v};
    for(UINT m=0;m<12;++m){
        assert(dev->SetSamplerState(0,D3DSAMP_MAXMIPLEVEL,m)==D3D_OK);
        assert(dev->BeginScene()==D3D_OK);
        assert(dev->DrawPrimitiveUP(D3DPT_TRIANGLESTRIP,2,quad,sizeof(Vertex))==D3D_OK);
        assert(dev->EndScene()==D3D_OK);
        assert(dev->GetRenderTargetData(rt.Get(),copy.Get())==D3D_OK);
        D3DLOCKED_RECT r{};
        assert(copy->LockRect(&r,nullptr,D3DLOCK_READONLY)==D3D_OK);
        const DWORD expected=color+m+(band==UINT_MAX?0u:(band>>m)*256u);
        assert(*static_cast<DWORD*>(r.pBits)==(m==changed?replacement:expected));
        assert(copy->UnlockRect()==D3D_OK);
    }
    assert(dev->SetRenderTarget(0,original.Get())==D3D_OK);
    assert(state->Apply()==D3D_OK);
}

static void checkPagedTextures(IDirect3DDevice9* dev,D3DPRESENT_PARAMETERS& pp){
    using Microsoft::WRL::ComPtr;
    namespace draw=contour::draw;
    namespace pages=draw::managed;
    using T=IDirect3DTexture9;
    const bool pressure=sdk_va::envFlag("OPENSCP_TEST_PAGES_LIMITED");
    auto create=[&](UINT edge,bool paged){
        ComPtr<T> t;
        if(paged){
            assert(dev->CreateTexture(edge,edge,0,0,D3DFMT_A8R8G8B8,D3DPOOL_MANAGED,&t,nullptr)==D3D_OK);
        }else{
            const HRESULT hr=draw::makeTexture.get(dev)(dev,edge,edge,0,0,D3DFMT_A8R8G8B8,
                                                        D3DPOOL_MANAGED,&t,nullptr);
            if(pressure && (hr==E_OUTOFMEMORY || hr==D3DERR_OUTOFVIDEOMEMORY)){
                printf("9On12 native managed CreateTexture exhausted memory hr=0x%08lx\n",hr);
                return t;
            }
            assert(hr==D3D_OK);
        }
        assert(bool(pages::asPage(t.Get()))==(paged && edge>=2048));
        for(UINT m=0;m<t->GetLevelCount();++m){
            D3DLOCKED_RECT lr{};
            assert(t->LockRect(m,&lr,nullptr,0)==D3D_OK);
            for(UINT row=0;row<(edge>>m);++row)
                std::fill_n(reinterpret_cast<DWORD*>(static_cast<BYTE*>(lr.pBits)+row*lr.Pitch),
                            edge>>m,0x80402010u+m);
            assert(t->UnlockRect(m)==D3D_OK);
        }
        return t;
    };
    assert(!pages::head);
    {
        auto& spare=pages::nextRaster;
        static_assert(pages::NextRaster::total==22369620);
        const auto priorBudget=sdk_va::streaming;
        auto idle=[&](){
            const auto limit=GetTickCount64()+5000;
            for(;;){
                {pages::Guard guard(spare.guard);if(!spare.running)return;}
                assert(GetTickCount64()<limit);
                Sleep(1);
            }
        };
        spare.drop();
        idle();
        sdk_va::streaming={true,UINT64_MAX};
        spare.prepare();
        assert(!spare.running && !spare.ready.file);
        sdk_va::streaming=priorBudget;
        if(pages::NextRaster::room()){
            spare.prepare();
            idle();
            auto prepared=spare.ready.file;
            assert(prepared && spare.ready.top);
            ComPtr<T> fresh;
            assert(dev->CreateTexture(2048,2048,12,0,D3DFMT_A8R8G8B8,D3DPOOL_MANAGED,&fresh,nullptr)==D3D_OK);
            auto p=pages::asPage(fresh.Get());
            D3DLOCKED_RECT data{};
            assert(p && fresh->LockRect(0,&data,nullptr,0)==D3D_OK);
            assert(p->file==prepared && !p->untouched && data.Pitch==8192);
            auto words=static_cast<DWORD*>(data.pBits);
            assert(!words[0] && !words[2048*2048-1]);
            words[2048*2048-1]=0xabcdf123;
            assert(fresh->UnlockRect(0)==D3D_OK && !p->levels[0].view);
            spare.drop();
            idle();
            assert(!spare.ready.file && !spare.deadline.load());
            assert(fresh->LockRect(0,&data,nullptr,D3DLOCK_READONLY)==D3D_OK);
            assert(static_cast<DWORD*>(data.pBits)[2048*2048-1]==0xabcdf123);
            assert(fresh->UnlockRect(0)==D3D_OK);
            spare.prepare();
            idle();
            spare.deadline.store(GetTickCount()|1u);
            Sleep(20);
            spare.expire();
            assert(!spare.ready.file && !spare.deadline.load());
            puts("PASS 2048 CPU staging, spare handoff, readback, pressure refusal, cancellation and expiry");
        }
    }
    {
        const auto saved=pages::rewrites;
        const bool priorAuthored=authored;
        pages::rewrites={};
        constexpr UINT bytes=pages::NextRaster::total;
        assert(!pages::rewrites.drain(bytes,false,true));
        assert(pages::rewrites.drain(bytes,true));
        assert(!pages::rewrites.drain(bytes,true));
        assert(pages::rewrites.drain(bytes,false,true));
        assert(!pages::rewrites.drain(bytes,false,true));
        assert(pages::rewrites.drain(bytes,false));
        assert(!pages::rewrites.bytes && !pages::rewrites.loading);
        if(pages::NextRaster::room()){
            authored=true;
            const auto before=draw::pacedFlushes;
            auto first=create(2048,true);
            const bool pending=pages::rewrites.loading;
            assert(draw::pacedFlushes==before+(pending?0:1));
            auto second=create(2048,true);
            if(pending)assert(!pages::rewrites.loading && draw::pacedFlushes==before+1);
            checkPagedPixels(dev,first.Get());
            checkPagedPixels(dev,second.Get());
            assert(dev->SetTexture(0,nullptr)==D3D_OK);
            if(pending)puts("PASS 9On12 initial raster pair, one wait, all 24 GPU levels");
        }
        authored=priorAuthored;
        pages::rewrites=saved;
    }
    for(UINT n:{1u,12u}){
        ComPtr<T> t;
        assert(dev->CreateTexture(2048,2048,n,0,D3DFMT_X8R8G8B8,D3DPOOL_MANAGED,&t,nullptr)==D3D_OK);
        assert(pages::asPage(t.Get()) && t->GetLevelCount()==n);
        D3DLOCKED_RECT r{};
        for(UINT i=n;i;--i){
            assert(t->LockRect(i-1,&r,nullptr,0)==D3D_OK);
            memset(r.pBits,0xab,size_t(r.Pitch)*(2048u>>(i-1)));
            assert(t->UnlockRect(i-1)==D3D_OK);
        }
        assert(dev->SetTexture(0,t.Get())==D3D_OK);
        assert(dev->SetTexture(0,nullptr)==D3D_OK);
        const auto uploads=draw::pacedFlushes;
        assert(dev->EvictManagedResources()==D3D_OK);
        assert(dev->SetTexture(0,t.Get())==D3D_OK && uploads==draw::pacedFlushes);
        assert(dev->SetTexture(0,nullptr)==D3D_OK);
    }
    {
        ComPtr<T> compressed,smallTex,rt;
        assert(dev->CreateTexture(2048,2048,1,0,D3DFMT_DXT1,D3DPOOL_MANAGED,&compressed,nullptr)==D3D_OK);
        assert(dev->CreateTexture(512,512,1,0,D3DFMT_A8R8G8B8,D3DPOOL_MANAGED,&smallTex,nullptr)==D3D_OK);
        assert(dev->CreateTexture(2048,2048,1,D3DUSAGE_RENDERTARGET,D3DFMT_A8R8G8B8,
                                  D3DPOOL_DEFAULT,&rt,nullptr)==D3D_OK);
        for(auto* t:{compressed.Get(),smallTex.Get(),rt.Get()})assert(!pages::asPage(t));
    }
    ComPtr<T> tex=create(2048,true);
    auto page=pages::asPage(tex.Get());
    assert(page && !page->dirty && !page->locked() && !page->managed);
    ComPtr<IDirect3DBaseTexture9> bound;
    ComPtr<IDirect3DStateBlock9> captured;
    assert(dev->BeginStateBlock()==D3D_OK);
    assert(dev->SetTexture(1,tex.Get())==D3D_OK);
    assert(dev->EndStateBlock(&captured)==D3D_OK);
    assert(captured->Apply()==D3D_OK);
    {
        // A native texture readback must not need the upload lock, even
        // when this very atlas is being rewritten by a worker.
        pages::Guard uploading(page->lock);
        assert(dev->GetTexture(1,&bound)==D3D_OK && bound.Get()==tex.Get());
    }
    assert(dev->UpdateTexture(tex.Get(),tex.Get())==D3DERR_INVALIDCALL);
    assert(dev->SetTexture(1,nullptr)==D3D_OK);
    captured.Reset();
    bound.Reset();
    for(UINT m=0;m<12;++m){
        D3DSURFACE_DESC desc{};
        assert(tex->GetLevelDesc(m,&desc)==D3D_OK && desc.Pool==D3DPOOL_MANAGED && desc.Width==(2048u>>m));
        D3DLOCKED_RECT lr{};
        assert(tex->LockRect(m,&lr,nullptr,D3DLOCK_READONLY)==D3D_OK);
        assert(tex->LockRect(m,&lr,nullptr,0)==D3DERR_INVALIDCALL);
        assert(*static_cast<DWORD*>(lr.pBits)==0x80402010u+m);
        assert(tex->UnlockRect(m)==D3D_OK && !page->locked());
        assert(tex->UnlockRect(m)==D3DERR_INVALIDCALL);
    }
    // Reproduce cAtlas::LockAddAllUnlock. A simultaneous draw must retain
    // all twelve old colors until the worker releases its final level.
    DWORD oldColor=0x80402010u;
    for(DWORD color:{0x90203040u,0x80402010u}){
        const auto uploads=draw::pacedFlushes;
        for(UINT m=0;m<12;++m){
            D3DLOCKED_RECT locked{};
            assert(tex->LockRect(m,&locked,nullptr,0)==D3D_OK);
            std::fill_n(static_cast<DWORD*>(locked.pBits),(2048u>>m)*(2048u>>m),color+m);
        }
        for(UINT m=0;m<11;++m)assert(tex->UnlockRect(m)==D3D_OK);
        checkPagedPixels(dev,tex.Get(),oldColor);
        assert(draw::pacedFlushes==uploads);
        assert(tex->UnlockRect(11)==D3D_OK);
        assert(draw::pacedFlushes==uploads+1 && !page->dirty && !page->managed);
        checkPagedPixels(dev,tex.Get(),color);
        oldColor=color;
    }
    {
        D3DLOCKED_RECT r{};
        assert(tex->LockRect(11,&r,nullptr,D3DLOCK_READONLY)==D3D_OK);
        assert(tex->LockRect(0,&r,nullptr,0)==D3D_OK);
        assert(tex->UnlockRect(0)==D3D_OK && page->dirty);
        checkPagedPixels(dev,tex.Get());
        assert(tex->UnlockRect(11)==D3D_OK && !page->dirty);
    }
    puts("PASS 9On12 atlas: bind while locked, all 12 old colors then 12 new, one flush, readonly tail");
    {
        D3DLOCKED_RECT data{};
        for(UINT i=0;i<12;++i)assert(tex->LockRect(i,&data,nullptr,0)==D3D_OK);
        assert(tex->UnlockRect(0)==D3D_OK);
        assert(tex->UnlockRect(0)==D3DERR_INVALIDCALL && page->locked());
        assert(tex->UnlockRect(1)==D3D_OK);
        assert(tex->LockRect(0,&data,nullptr,0)==D3D_OK);
        assert(!page->grouped && !page->levels[1].view);
        assert(tex->UnlockRect(0)==D3D_OK);
        for(UINT i=2;i<12;++i)assert(tex->UnlockRect(i)==D3D_OK);
        assert(!page->locked() && !page->dirty && !page->grouped);
        for(auto& level:page->levels)assert(!level.view);
        checkPagedPixels(dev,tex.Get());
        puts("PASS full-batch relock retains dirty bytes and releases idle mip views");
    }
    {
        const bool priorCity=city,priorReady=frameReady;
        const auto priorBudget=sdk_va::streaming;
        const auto priorWrites=pages::rewrites;
        city=frameReady=true;
        sdk_va::streaming={false,UINT64_MAX};
        assert(!page->interactiveAtlas());
        assert(tex->AddDirtyRect(nullptr)==D3D_OK && page->interactiveAtlas());
        sdk_va::streaming.limited=true;
        assert(!page->interactiveAtlas());
        sdk_va::streaming.limited=false;
        frameReady=false;
        assert(!page->interactiveAtlas());
        frameReady=true;
        assert(page->resolve()==D3D_OK);
        for(bool bands:{true,false}){
            for(UINT m=0;m<12;++m){
                D3DLOCKED_RECT r{};
                assert(tex->LockRect(m,&r,nullptr,0)==D3D_OK);
                for(UINT y=0;y<(2048u>>m);++y){
                    const DWORD delta=bands?(y/256u)*256u:0;
                    std::fill_n(reinterpret_cast<DWORD*>(static_cast<BYTE*>(r.pBits)+r.Pitch*y),
                                2048u>>m,0x80402010u+m+delta);
                }
            }
            for(UINT m=0;m<11;++m)assert(tex->UnlockRect(m)==D3D_OK);
            if(bands)checkPagedPixels(dev,tex.Get());
            assert(tex->UnlockRect(11)==D3D_OK && !page->dirty && !page->locked());
            if(bands)for(UINT b=0;b<8;++b)
                checkPagedPixels(dev,tex.Get(),0x80402010u,UINT_MAX,0,b);
        }
        checkPagedPixels(dev,tex.Get());
        UINT attempts=0;
        assert(pages::submitAtlas(true,[&](bool strips){
            assert(strips==(attempts++==0));
            return strips?D3DERR_INVALIDCALL:D3D_OK;
        })==D3D_OK && attempts==2);
        assert(pages::submitAtlas(true,[&](bool strips){
            assert(strips);++attempts;return D3DERR_DEVICELOST;
        })==D3DERR_DEVICELOST && attempts==3);
        city=priorCity;
        frameReady=priorReady;
        sdk_va::streaming=priorBudget;
        pages::rewrites=priorWrites;
        puts("PASS 9On12 256-row atlas: eight positions x 12 mips, full retry, device loss and VA gate");
    }
    {
        const bool priorCity=city,priorReady=frameReady;
        const auto priorBudget=sdk_va::streaming;
        const auto priorWrites=pages::rewrites;
        city=frameReady=true;
        auto idle=[](){
            for(auto& slot:pages::atlasRows){
                const auto until=GetTickCount64()+5000;
                for(;;){
                    {pages::Guard hold(slot.guard);if(!slot.busy)break;}
                    assert(GetTickCount64()<until);
                    Sleep(1);
                }
            }
        };
        pages::expireRows(true);
        idle();
        // Force the constrained branch even on an otherwise empty device.
        sdk_va::streaming={true,UINT64_MAX};
        page->rewritten=false;
        sdk_va::Headroom room{};
        room.availPhysMiB=1024;
        room.availVirtualMiB=307;
        assert(!pages::AtlasRows::fits(room,20) && pages::AtlasRows::fits(room,0));
        room.availVirtualMiB=308;
        assert(pages::AtlasRows::fits(room,20));
        room.availVirtualMiB=196;
        assert(pages::AtlasRows::fitsResident(room,20) && !pages::AtlasRows::fits(room,20));
        room.availVirtualMiB=195;
        assert(!pages::AtlasRows::fitsResident(room,20));
        room.availVirtualMiB=308;
        room.availPhysMiB=1023;
        assert(!pages::AtlasRows::fits(room,0));
        assert(!pages::AtlasRows::fitsResident(room,0));
        D3DLOCKED_RECT r[12]{};
        auto lockAll=[&](){
            for(UINT m=0;m<12;++m)assert(tex->LockRect(m,&r[m],nullptr,0)==D3D_OK);
        };
        auto tail=[&](){
            for(UINT m=2;m<12;++m)assert(tex->UnlockRect(m)==D3D_OK);
            assert(!page->dirty && !page->grouped);
            for(auto& level:page->levels)assert(!level.view);
        };
        lockAll();
        assert(tex->UnlockRect(0)==D3D_OK && page->grouped);
        assert(tex->UnlockRect(1)==D3D_OK);
        tail();
        for(auto& slot:pages::atlasRows)assert(!slot.image && !slot.busy);
        puts("PASS 9On12 constrained atlas reuses locked views and releases every level");
        if(pages::AtlasRows::admit(true,20) && sdk_va::resolveInterval(128u<<20)){
            lockAll();
            assert(tex->UnlockRect(0)==D3D_OK && tex->UnlockRect(1)==D3D_OK);
            tail();
            idle();
            lockAll();
            assert(page->levels[0].watched && page->levels[1].watched);
            auto pixels=static_cast<DWORD*>(r[0].pBits);
            pixels[1536*2048+1536]=0xaaff4400;
            for(UINT m=2;m<12;++m)
                std::fill_n(static_cast<DWORD*>(r[m].pBits),(2048u>>m)*(2048u>>m),0x80402010u+m);
            assert(tex->UnlockRect(0)==D3D_OK);
            auto span=page->levels[0].rows;
            assert(span.left==1024 && span.right==2048 && span.first==1536 && span.end==1537);
            assert(tex->UnlockRect(1)==D3D_OK);
            tail();
            checkPagedPixels(dev,tex.Get(),0x80402010u,0,0xaaff4400);
            lockAll();
            pixels=static_cast<DWORD*>(r[0].pBits);
            assert(pixels[1536*2048+1536]==0xaaff4400);
            pixels[1536*2048+1536]=0x80402010u;
            pages::expireRows(true);
            assert(tex->UnlockRect(0)==D3D_OK && tex->UnlockRect(1)==D3D_OK);
            tail();
            idle();
            checkPagedPixels(dev,tex.Get());
            puts("PASS constrained hot atlas, right half-row, packed tail and CPU/GPU consistency");
        }
        sdk_va::streaming.limited=false;
        if(pages::AtlasRows::room()){
            lockAll();
            assert(tex->UnlockRect(0)==D3D_OK && tex->UnlockRect(1)==D3D_OK);
            tail();
            idle();
            lockAll();
            assert(page->levels[0].watched && page->levels[1].watched);
            auto row=[&](UINT m,UINT y){
                return reinterpret_cast<DWORD*>(static_cast<BYTE*>(r[m].pBits)+y*r[m].Pitch);
            };
            assert(row(0,1536)[1536]==0x80402010u);
            row(0,1536)[1536]=0x88553311u;
            row(1,1023)[1023]=0x11223344u;
            assert(tex->UnlockRect(0)==D3D_OK);
            assert(page->levels[0].rows.first==1536 && page->levels[0].rows.end==1537);
            assert(tex->UnlockRect(1)==D3D_OK);
            assert(page->levels[1].rows.first==1023 && page->levels[1].rows.end==1024);
            tail();
            checkPagedPixels(dev,tex.Get(),0x80402010u,0,0x88553311u);
            lockAll();
            assert(row(1,1023)[1023]==0x11223344u);
            row(0,0)[0]=0x80402010u;
            row(0,1536)[1536]=0x80402010u;
            row(1,1023)[1023]=0x80402011u;
            pages::expireRows(true); // never free the pointers before unlock
            assert(tex->UnlockRect(0)==D3D_OK && page->levels[0].rows.first==0);
            assert(page->levels[0].rows.end==1537);
            assert(tex->UnlockRect(1)==D3D_OK);
            tail();
            assert(!pages::atlasRows[0].image && !pages::atlasRows[1].image);
            assert(tex->LockRect(1,&r[1],nullptr,D3DLOCK_READONLY)==D3D_OK);
            assert(row(1,1023)[1023]==0x80402011u && tex->UnlockRect(1)==D3D_OK);
            checkPagedPixels(dev,tex.Get());
            puts("PASS atlas dirty rows, odd page, last texel, separated rows, CPU/GPU readback, active cancellation");
        }
        pages::expireRows(true);
        city=priorCity;
        frameReady=priorReady;
        sdk_va::streaming=priorBudget;
        pages::rewrites=priorWrites;
    }
    {
        const bool priorCity=city,priorReady=frameReady;
        const auto priorBudget=sdk_va::streaming;
        city=true;
        frameReady=true;
        sdk_va::streaming={false,UINT64_MAX};
        auto rewrite=[&](){
            D3DLOCKED_RECT rect{};
            assert(tex->LockRect(0,&rect,nullptr,0)==D3D_OK);
            assert(tex->UnlockRect(0)==D3D_OK && !page->dirty);
        };
        const LONG start=draw::pacedFlushes;
        for(UINT i=0;i<3;++i)rewrite();
        assert(draw::pacedFlushes==start);
        rewrite();
        assert(draw::pacedFlushes==start+1);
        sdk_va::streaming.limited=true;
        rewrite();
        assert(draw::pacedFlushes==start+2);
        sdk_va::streaming.limited=false;
        frameReady=false;
        rewrite();
        assert(draw::pacedFlushes==start+3);
        frameReady=true;
        city=false;
        rewrite();
        assert(draw::pacedFlushes==start+4);
        city=priorCity;
        frameReady=priorReady;
        sdk_va::streaming=priorBudget;
        checkPagedPixels(dev,tex.Get());
        puts("PASS 9On12 atlas: lock-independent GetTexture, four live writes one drain, low VA/load/menu each drain");
    }
    // A 3x4 lock must preserve its native pitch and land at the right
    // destination position. Mip 6 starts inside a 64 KiB-aligned view.
    for(UINT m:{0u,6u}){
        const LONG p=1536>>m;
        const RECT area{p-1,p-2,p+2,p+2};
        const RECT other{1,2,2,3};
        D3DLOCKED_RECT r{};
        assert(tex->LockRect(m,&r,&area,0)==D3D_OK && r.Pitch==INT(8192u>>m));
        auto pixel=[&](){return reinterpret_cast<DWORD*>(static_cast<BYTE*>(r.pBits)+2*r.Pitch)+1;};
        *pixel()=0xadbccbdau;
        assert(tex->UnlockRect(m)==D3D_OK && !page->dirty && !page->locked());
        checkPagedPixels(dev,tex.Get(),0x80402010u,m,0xadbccbdau);
        assert(tex->LockRect(m,&r,&area,D3DLOCK_NO_DIRTY_UPDATE)==D3D_OK);
        *pixel()=0x80402010u+m;
        assert(tex->UnlockRect(m)==D3D_OK && !page->dirty && !page->locked());
        checkPagedPixels(dev,tex.Get(),0x80402010u,m,0xadbccbdau);
        // Unpublished CPU bytes force a complete upload on the next write.
        assert(tex->LockRect(m,&r,&other,0)==D3D_OK);
        assert(tex->UnlockRect(m)==D3D_OK && !page->dirty && !page->locked());
        checkPagedPixels(dev,tex.Get());
    }
    puts("PASS 9On12 partial upload: mip 0 and 6, offset, pitch, no-dirty then complete resync");
    RECT box={1,2,2,3};
    D3DLOCKED_RECT lr{};
    assert(tex->LockRect(11,&lr,&box,0)==D3DERR_INVALIDCALL);
    assert(tex->LockRect(0,&lr,&box,0)==D3D_OK);
    *static_cast<DWORD*>(lr.pBits)=0xdeadbeef;
    assert(tex->UnlockRect(0)==D3D_OK);
    checkPagedPixels(dev,tex.Get());
    assert(dev->SetTexture(0,tex.Get())==D3D_OK);
    assert(dev->Reset(&pp)==D3D_OK);
    assert(!page->native && page->file);
    checkPagedPixels(dev,tex.Get());
    assert(page->native && !page->managed && !page->dirty);
    ComPtr<IDirect3DSurface9> surface;
    assert(dev->SetTexture(0,tex.Get())==D3D_OK && dev->SetTexture(5,tex.Get())==D3D_OK);
    assert(tex->GetSurfaceLevel(0,&surface)==D3D_OK && page->managed);
    for(UINT slot:{0u,5u}){
        assert(dev->GetTexture(slot,&bound)==D3D_OK && bound.Get()==tex.Get());
        assert(dev->SetTexture(slot,nullptr)==D3D_OK);
        bound.Reset();
    }
    assert(surface->LockRect(&lr,&box,D3DLOCK_READONLY)==D3D_OK);
    assert(*static_cast<DWORD*>(lr.pBits)==0xdeadbeef);
    assert(surface->UnlockRect()==D3D_OK);
    surface.Reset();
    tex.Reset();
    assert(!pages::head);
    puts("PASS 9On12 managed 2048 RGBA: 12 GPU + CPU mips, partial lock, surface, state block and Reset");
    puts("PASS 9On12 XRGB 1/12 levels, reversed writes, menu eviction, DXT/RT/small bypass, bound promotion");
    pages::nextRaster.drop();
    if(!pressure && !sdk_va::envFlag("OPENSCP_TEST_PAGES_STRESS"))return;
    // Reserve VA without charging system commit. Keep the same fragmented
    // layout for two city cycles and the native managed control. The exact
    // point at which that control runs out of VA is driver-dependent.
    std::vector<void*> held;
    if(pressure){
        for(unsigned unit:{64u,16u,4u,1u})for(;;){
            sdk_va::Headroom h{};
            assert(sdk_va::queryHeadroom(&h));
            if(h.availVirtualMiB<520+unit)break;
            auto p=VirtualAlloc(nullptr,unit<<20,MEM_RESERVE,PAGE_NOACCESS);
            if(!p)break;
            held.push_back(p);
        }
    }
    for(bool paged:{true,true,false}){
        sdk_va::Headroom before{},peak{},after{};
        assert(sdk_va::queryHeadroom(&before));
        std::vector<ComPtr<T>> retained;
        for(int n=0;n<22;++n){
            auto t=create(2048,paged);
            if(!t){assert(pressure && !paged);break;}
            if(!paged){t->PreLoad();draw::paceUpload(dev);}
            assert(dev->SetTexture(0,t.Get())==D3D_OK);
            retained.push_back(t);
        }
        assert(dev->SetTexture(0,nullptr)==D3D_OK);
        assert(sdk_va::queryHeadroom(&peak));
        const auto completed=retained.size();
        if(paged)assert(completed==22);
        retained.clear();
        assert(!pages::head);
        dev->EvictManagedResources();
        assert(sdk_va::queryHeadroom(&after));
        printf("9On12 %zu/22 x 2048 RGBA mode=%s free MiB=%u -> %u -> %u largest=%u -> %u -> %u\n",
               completed,paged?"paged":"managed",before.availVirtualMiB,peak.availVirtualMiB,after.availVirtualMiB,
               before.largestFree>>20,peak.largestFree>>20,after.largestFree>>20);
        if(paged)assert(before.availVirtualMiB<peak.availVirtualMiB+128u);
    }
    for(auto p:held)assert(VirtualFree(p,0,MEM_RELEASE));
}
