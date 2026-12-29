#pragma once
// Included in contour::draw. SC::cGraphicsUnitMeshBatcher::UpdateModel
// publishes 48 (position, quaternion, animation) triples. The last vector
// contains four independent timelines. A dp4 with a row of the identity
// matrix can propagate 0*NaN or 0*Inf from an unrelated timeline on 9On12.
namespace batchAnimation {
struct Program { unsigned long long hash; unsigned words,select,identity; };
// Unique retail SM3 bodies across the four shader tiers
// (0469A3F7:40212004). Include depth and auxiliary passes as well as color.
constexpr Program programs[]={
    {0xe7bd347bc6b5008aULL,450,116,206}, {0xe0f77dc478d661d5ULL,450,116,206},
    {0xac848c59ec39cef3ULL,824,180,226}, {0x3fe7a5451c1d90adULL,675,177,206},
    {0x7f9add18227e571fULL,562,162,204}, {0x4cde5542555ff6ebULL,824,180,226},
    {0x350af90c58e07185ULL,675,177,206}, {0x67e79fefaaae38adULL,562,162,204}
};
constexpr unsigned capacity=1+824+16;
static bool rewrite(const DWORD* code,DWORD (&out)[capacity]){
    __try{
        if(!code || (uintptr_t(code)&3) || code[0]!=0xfffe0300)return false;
        const DWORD* body=code+1;
        while((*body&0xffff)==D3DSIO_COMMENT){
            body+=1+((*body>>16)&32767);
            if(body-code>65536)return false;
        }
        unsigned n=0;
        while(n<824 && body[n]!=D3DSIO_END)n+=1+((body[n]>>24)&15);
        ++n;
        if(n!=450 && n!=562 && n!=675 && n!=824)return false;
        unsigned long long h=14695981039346656037ULL;
        auto bytes=reinterpret_cast<const unsigned char*>(body);
        for(unsigned i=0;i<4*n;++i)h=(h^bytes[i])*1099511628211ULL;
        for(const auto& p:programs){
            if(n!=p.words || h!=p.hash)continue;
            auto a=body+p.select;
            if(a[0]!=0x0200002e || a[1]!=0xb0010000 || a[2]!=0x80000000 ||
               a[10]!=0x03000001 || a[12]!=0xa0e42032 || a[13]!=0xb0550000 ||
               a[14]!=0x04000009 || a[17]!=(0xa0e42000|p.identity) ||
               a[18]!=0xb0000000)return false;
            // Retain the integral channel computed by animMorphRot and
            // the original slot lookup. r9 is unused in all eight programs.
            out[0]=code[0];
            memcpy(out+1,body,4*(p.select+14));
            auto dest=out+1+p.select;
            dest[0]=0x02000001;dest[1]=0x80010009; // mov r9.x, r0.x
            dest+=14;
            const DWORD c=0xa0000000|p.identity;
            const DWORD select[]={
                0x02010029,0x80000009,c|0x00550000, // if_gt r9.x, zero
                0x02000001,0x80010000,0x80550000,   //   mov r0.x, r0.y
                0x0000002b,                         // endif
                0x02010029,0x80000009,c,            // if_gt r9.x, one
                0x02000001,0x80010000,0x80aa0000,   //   mov r0.x, r0.z
                0x0000002b,
                0x02020029,0x80000009,0xa0aa0000|(p.identity+4), // if_eq r9.x, three
                0x02000001,0x80010000,0x80ff0000,   //   mov r0.x, r0.w
                0x0000002b
            };
            static_assert(sizeof(select)==(5+16)*sizeof(DWORD));
            memcpy(dest,select,sizeof(select));
            memcpy(dest+21,a+19,4*(n-p.select-19));
            return true;
        }
    }__except(EXCEPTION_EXECUTE_HANDLER){return false;}
    return false;
}
}
