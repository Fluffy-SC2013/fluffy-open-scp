// Extra in-scattering + transmittance for the retail SM3 atmosphere pass.
// compile_clouds.py links the decoded depth as TEXCOORD1. No added samplers.
float3 eye : register(c1);
float3 sun : register(c13);
float3 sunlight : register(c15);
float4 weather : register(c215); // integrated wind XY (m), flash, 1 + rain (0 outside city)

// Four shared lattice corners. Hash integer coordinates before interpolation
// so a cloud stays continuous at cell boundaries, also in negative map space.
float noise(float2 p) {
    float2 f=frac(p);
    float2 cell=p-f;
    float4 corners=frac((cell.x + float4(0,1,0,1))*.1031 +
                        (cell.y + float4(0,0,1,1))*.1197);
    corners*=corners+31.32;
    corners=frac(corners*(corners+3.17));
    f=f*f*(3-2*f);
    float2 row=lerp(corners.xz,corners.yw,f.x);
    return lerp(row.x,row.y,f.y);
}

float4 main(float3 ray:TEXCOORD0, float depth:TEXCOORD1):COLOR0 {
    float4 layer=float4(0,0,0,1);
    float rain=saturate(weather.w-1);
    float3 hit=eye+ray*depth;
    float dawn=saturate(1-abs(sun.z)*3.45)*saturate(sun.x*1.65);
    float veil=lerp(.49*dawn,.46,rain)*saturate((length(ray)*depth-20)/340);
    [branch] if (weather.w>0 && veil>0) {
        // Sample along the sight line, bounded so distant haze doesn't shimmer.
        float2 p=(eye.xy+ray.xy*min(depth,600/max(length(ray),1))-weather.xy)/165;
        float tendril=noise(p)+.45*noise(p*3.4);
        veil*=lerp(1,.32,saturate((hit.z-55)/185))*(.83+.24*tendril);
        layer=float4(veil*float3(.147,.171,.20),1-veil);
    }

    // Match the stock moving shadow heights. Fade across the camera and
    // scene intersections instead of showing a hard cut through tall lots.
    float2 gap=float2(230,350)-eye.z;
    float2 t=gap*(ray.z/max(ray.z*ray.z,1));
    float2 gate=saturate(t*abs(ray.z)/64)*saturate((depth-t)*abs(ray.z)/45);
    [branch] if (weather.w>0 && gate.x+gate.y>0) {
        float2 p=(eye.xy+ray.xy*t.x-weather.xy*3.1)/247;
        float2 q=(eye.xy+ray.xy*t.y-weather.xy*4.7)/float2(388,171);
        float2 mid=float2(1.8*p.x-1.3*p.y,1.3*p.x+1.8*p.y);
        float broad=noise(p);
        float base=.52*broad+.28*noise(mid)+.14*noise(5.3*p)+.06*noise(6.7*mid);
        float mass=smoothstep(.395,.68,base+.136*rain);
        float high=smoothstep(.45,.78,noise(q)+.08*rain);
        float3 view=normalize(ray);
        float fromAbove=saturate(-view.z*5);
        float opacity=(gate.x*mass+gate.y*high*.39*(1-mass*gate.x))*
            lerp(.74,.17,fromAbove)*saturate(abs(view.z)*14);
        // Optical depth toward the sun controls relief. Thin edges scatter
        // forward, dense cores cool off and soften under rain.
        float relief=broad-noise(p+sun.xy*.36);
        float lining=saturate(dot(view,sun));
        lining*=lining;
        float lit=saturate(.48+relief*1.65+.23*abs(sun.z)+.16*fromAbove-.31*mass);
        float3 direct=saturate(sunlight*1.45);
        float daylight=max(direct.r,max(direct.g,direct.b));
        float3 light=float3(.019,.028,.048)+daylight*float3(.19,.246,.31);
        light+=direct*(.53*lit+.43*lining*lining*(1-mass)+.13*high);
        light*=1-.42*rain;
        layer.rgb=lerp(layer.rgb,light,opacity);
        layer.w*=1-opacity;
    }
    layer.rgb+=weather.z;
    return layer;
}
