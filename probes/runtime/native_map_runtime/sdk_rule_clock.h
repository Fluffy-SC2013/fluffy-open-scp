// Included in sim17. EA 005D0110 computes the period and phase used by
// the four rule groups. Only numeric inputs cross the tick boundary.
static bool ruleClockCompatible=false;
static bool matchesRuleClock(const Byte* exe){
    // Match the full routine and its four external constants before
    // interpreting the clock vectors. Unknown builds keep setClock.
    unsigned digest=2166136261u;
    for(unsigned i=0x1d0110;i<0x1d01cd;++i)digest=(digest^exe[i])*16777619u;
    return digest==0x72c0cc09 && word(exe+0x8f8cb4)==0x80000000u &&
           word(exe+0x8f8cb0)==0x4b000000 && word(exe+0x984cdc)==0x3f800000 &&
           word(exe+0x8f9844)==0x4f800000;
}
struct RuleClock {
    struct Layout {
        Range rate,offset,phase,period;
        bool read(Byte* g){
            rate=range(g,0x18b4);offset=range(g,0x18c4);
            phase=range(g,0x18d4);period=range(g,0x18e4);
            unsigned bytes=phase.end-phase.start;
            if(!bytes || bytes>256*4)return false;
            Range spans[]={rate,offset,phase,period};
            for(unsigned i=0;i<4;++i){
                auto a=spans[i];
                if(!a.validFor(4) || a.end-a.start!=bytes)return false;
                for(unsigned j=0;j<i;++j)
                    if(a.start<spans[j].end && spans[j].start<a.end)return false;
            }
            return true;
        }
    };
    unsigned n=0,count=0,base=0,mx=0;
    unsigned short cw=0;
    float rates[256],offsets[256];
    std::vector<float> data;
    static unsigned short control(){
        unsigned short v;
        __asm fnstcw v
        return v;
    }
    void capture(Byte* g){
        n=count=0;
        Layout l;
        if(!ruleClockCompatible || !l.read(g))return;
        cw=control();mx=_mm_getcsr()&0xffc0u;
        if((cw&0xc3f)!=0x3f || (mx&0x7f80)!=0x1f80)return;
        unsigned bytes=l.phase.end-l.phase.start;
        memcpy(rates,reinterpret_cast<void*>(l.rate.start),bytes);
        memcpy(offsets,reinterpret_cast<void*>(l.offset.start),bytes);
        const unsigned entries=bytes/4;
        for(unsigned i=0;i<entries;++i){
            if(!std::isfinite(rates[i]) || !std::isfinite(offsets[i]) ||
               std::fabs(rates[i])>1e6f || std::fabs(offsets[i])>1e7f)return;
        }
        n=entries;
    }
    // Keep the extended value alive through the final subtraction.
    // Rounding to float before subtracting loses the sub-period residual.
    static void compute(unsigned tick,float rate,float shiftValue,float* whole,float* part){
        const __int64 wide=tick;
        float rounded;
        __asm {
            fild qword ptr wide
            fmul rate
            fadd shiftValue
            fst rounded
        }
        auto v=_mm_set_ss(rounded);
        auto bias=_mm_or_ps(_mm_set_ss(8388608.f),_mm_and_ps(v,_mm_set_ss(-0.f)));
        auto t=_mm_sub_ss(_mm_add_ss(v,bias),bias);
        auto over=_mm_cmpnle_ss(_mm_sub_ss(t,v),_mm_setzero_ps());
        float floorValue=_mm_cvtss_f32(_mm_sub_ss(t,_mm_and_ps(over,_mm_set_ss(1.f))));
        float fraction;
        __asm {
            fsub floorValue
            fstp fraction
        }
        *whole=floorValue;*part=fraction;
    }
    void prepare(unsigned tick,unsigned steps){
        count=0;
        if(!n || !steps || steps>64)return;
        try{data.resize(2*n*steps);}catch(const std::bad_alloc&){return;}
        unsigned prior=_mm_getcsr();
        auto saved=control();
        unsigned short mode=cw;
        __asm fldcw mode
        _mm_setcsr(mx);
        for(unsigned i=0;i<steps;++i){
            float* row=data.data()+2*n*i;
            for(unsigned j=0;j<n;++j)
                compute(tick+i+1,rates[j],offsets[j],row+j,row+n+j);
        }
        __asm fldcw saved
        _mm_setcsr(prior);
        base=tick;count=steps;
    }
    bool publish(Byte* g,unsigned tick)const{
        unsigned i=tick-base-1;
        if(i>=count || control()!=cw || (_mm_getcsr()&0xffc0u)!=mx)return false;
        Layout l;
        if(!l.read(g) || l.phase.end-l.phase.start!=4*n ||
           memcmp(rates,reinterpret_cast<void*>(l.rate.start),4*n) ||
           memcmp(offsets,reinterpret_cast<void*>(l.offset.start),4*n))return false;
        const float* row=data.data()+2*n*i;
        memcpy(reinterpret_cast<void*>(l.period.start),row,4*n);
        memcpy(reinterpret_cast<void*>(l.phase.start),row+n,4*n);
        return true;
    }
};
