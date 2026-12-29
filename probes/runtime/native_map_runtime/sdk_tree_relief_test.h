#pragma once
// Replay the actual reciprocal/mad operands and the inserted guards on
// a tiny floating-point target. Preserve negative relief and signed zero.
static void sampleTreeRelief(IDirect3DDevice9* dev,const DWORD* body,const DWORD* patch){
    using Microsoft::WRL::ComPtr;
    ComPtr<IDirect3DStateBlock9> saved;
    ComPtr<IDirect3DSurface9> old,rt,copy;
    assert(dev->CreateStateBlock(D3DSBT_ALL,&saved)==D3D_OK);
    assert(dev->GetRenderTarget(0,&old)==D3D_OK);
    constexpr D3DFORMAT fmt=D3DFMT_A32B32G32R32F;
    assert(dev->CreateRenderTarget(2,2,fmt,D3DMULTISAMPLE_NONE,0,FALSE,&rt,nullptr)==D3D_OK);
    assert(dev->CreateOffscreenPlainSurface(2,2,fmt,D3DPOOL_SYSTEMMEM,&copy,nullptr)==D3D_OK);
    assert(dev->SetRenderTarget(0,rt.Get())==D3D_OK);
    assert(dev->SetRenderState(D3DRS_ZENABLE,FALSE)==D3D_OK);
    assert(dev->SetRenderState(D3DRS_CULLMODE,D3DCULL_NONE)==D3D_OK);
    assert(dev->SetFVF(D3DFVF_XYZRHW)==D3D_OK);
    const DWORD c=patch[3]&2047u;
    while(*body==0x05000051 && (body[1]&2047u)!=c)body+=6;
    assert(*body==0x05000051 && (body[1]&2047u)==c);
    const DWORD source=patch[4]&2047u;
    const DWORD mask=patch[13]&0x000f0000u;
    const DWORD result=mask==0x00010000?0x80000000:0x80aa0000;
    const DWORD screen[]={0x02000001,0x800f0000|source,0xa0e4001e};
    const DWORD emit[]={0x02000001,0x800f0800,result,65535};
    DWORD code[31]={0xffff0300};
    memcpy(code+1,body,24);
    memcpy(code+7,screen,sizeof(screen));
    memcpy(code+10,patch,17*4);
    memcpy(code+27,emit,sizeof(emit));
    ComPtr<IDirect3DPixelShader9> shader;
    assert(dev->CreatePixelShader(code,&shader)==D3D_OK);
    assert(dev->SetPixelShader(shader.Get())==D3D_OK);
    const float quad[][4]={{-.5f,-.5f,0,1},{1.5f,-.5f,0,1},{-.5f,1.5f,0,1},{1.5f,1.5f,0,1}};
    const float inputs[][3]={{0,0,0},{1,0,0},{1,.125f,.5f},{0,.5f,-.5f},
                             {.125f,.5f,-.25f},{.25f,.5f,0},{.375f,.5f,.25f},{.5f,.5f,.5f}};
    for(const auto& x:inputs){
        const float v[]={0,0,x[0],x[1]};
        assert(dev->SetPixelShaderConstantF(30,v,1)==D3D_OK);
        assert(dev->BeginScene()==D3D_OK);
        assert(dev->DrawPrimitiveUP(D3DPT_TRIANGLESTRIP,2,quad,sizeof(quad[0]))==D3D_OK);
        assert(dev->EndScene()==D3D_OK);
        assert(dev->GetRenderTargetData(rt.Get(),copy.Get())==D3D_OK);
        D3DLOCKED_RECT r{};
        assert(copy->LockRect(&r,nullptr,D3DLOCK_READONLY)==D3D_OK);
        assert(*static_cast<const float*>(r.pBits)==x[2]);
        assert(copy->UnlockRect()==D3D_OK);
    }
    assert(dev->SetRenderTarget(0,old.Get())==D3D_OK);
    assert(saved->Apply()==D3D_OK);
}
// Independent device. Fixture records are length-prefixed retail programs,
// twenty matched tree bodies followed by four low-tier or unrelated controls.
static void checkTreeRelief(IDirect3DDevice9* dev){
    wchar_t path[MAX_PATH]{};
    if(!GetEnvironmentVariableW(L"OPENSCP_TREE_RELIEF_FIXTURE",path,MAX_PATH))return;
    FILE* file=nullptr;
    assert(!_wfopen_s(&file,path,L"rb") && file);
    DWORD data[16384]{},bytes=0;
    unsigned index=0,enhanced=0;
    while(fread(&bytes,4,1,file)==1){
        assert(bytes<=sizeof(data) && bytes>=12 && bytes%4==0 && fread(data,1,bytes,file)==bytes);
        DWORD output[2048]{},actual[2048]{};
        const auto count=contour::tryMaterial(data,output);
        const auto words=contour::treeRelief::protect(data,output,count);
        const DWORD* body=data+1;
        while((*body&65535)==D3DSIO_COMMENT)body+=1+((*body>>16)&32767);
        if(index++>=20){assert(words==count);continue;}
        enhanced+=count!=0;
        const auto original=count?count:unsigned(data+bytes/4-body)+1;
        assert(words==original+9);
        Microsoft::WRL::ComPtr<IDirect3DPixelShader9> shader;
        assert(dev->CreatePixelShader(data,&shader)==D3D_OK);
        UINT length=sizeof(actual);
        assert(shader->GetFunction(actual,&length)==D3D_OK && length==words*4);
        assert(!memcmp(actual,output,length));
        const DWORD* guard=output+1;
        while(*guard!=D3DSIO_END && (*guard!=0x04000058 || guard[1]!=0x800c001b))guard+=1+((*guard>>24)&15);
        assert(guard+17<=output+words && guard[1]==0x800c001b);
        sampleTreeRelief(dev,body,guard);
        assert(dev->SetPixelShader(shader.Get())==D3D_OK);
        assert(dev->SetPixelShader(nullptr)==D3D_OK);
        data[bytes/4-2]^=1;
        assert(!contour::treeRelief::protect(data,output,0));
    }
    fclose(file);
    assert(index==24 && enhanced==8);
    puts("PASS 20 retail tree relief programs, 160 float GPU samples, eight enhanced color programs retained, four controls, tamper rejection");
}
