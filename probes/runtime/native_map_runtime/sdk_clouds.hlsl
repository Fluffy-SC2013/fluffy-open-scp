// Extra in-scattering + transmittance for the retail SM3 atmosphere pass.
// compile_clouds.py links the decoded depth as TEXCOORD1. No added samplers.
float3 eye : register(c1);
float3 sun : register(c13);
float3 sunlight : register(c15);
float4 weather : register(c215); // integrated wind XY (m), flash, 1 + rain (0 off, -1 clouds, -2 far sky only)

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
#ifdef DIRECTIONAL_SKY
    // The sun direction can fold above the horizon at night. Gate the
    // new light by the native green irradiance, not elevation alone.
    float day=smoothstep(.08,.62,sunlight.g);
    float golden=saturate(1-2*sun.z);
    // A cool, thin second layer on distant geometry only. Use the same
    // world-space drift and height falloff as the dawn veil, never stack
    // additional density on top of rain or a denser native dawn.
    float distant=saturate((length(ray)*depth-650)/2350)*saturate((.99-depth)*50);
    veil=max(veil,.16*distant*day);
#endif
    [branch] if (weather.w>0 && veil>0) {
        // Sample along the sight line, bounded so distant haze doesn't shimmer.
        float2 p=(eye.xy+ray.xy*min(depth,600/max(length(ray),1))-weather.xy)/165;
        float tendril=noise(p)+.45*noise(p*3.4);
        veil*=lerp(1,.32,saturate((hit.z-55)/185))*(.83+.24*tendril);
        layer=float4(veil*float3(.147,.171,.20),1-veil);
    }

    // Retail uses 0.99 to select the far atmosphere. A sky pixel has no
    // solid hit at depth * farRay. Intersecting it as if it had one cuts
    // holes in the sky at short draw distances and at grazing angles.
    float3 view=ray*rsqrt(max(dot(ray,ray),1e-6));
    float farSky=smoothstep(.990,.999,depth);
    float elevation=view.z;
#ifdef DIRECTIONAL_SKY
    // SimCity supplies a world-space sun and sky radiance, not an HDRI
    // rotation. Use the sun's direction for the chromatic horizon. Keep
    // the native sky underneath, including its sun, night and weather.
    float facing=saturate(dot(view,sun));
    float toward=facing*facing;
    [branch] if (weather.w!=0 && farSky>0 && day>0) {
        float rim=saturate(1-abs(elevation));
        rim*=rim;
        float3 zenith=lerp(float3(.049,.195,.465),float3(.105,.112,.294),golden);
        float3 away=lerp(float3(.315,.204,.392),float3(.20,.328,.495),saturate(sun.x));
        float3 warm=lerp(away,float3(1,.34,.117),toward);
        float3 edge=lerp(float3(.57,.744,.91),warm,golden);
        float3 sky=lerp(zenith,edge,rim*rim);
        float halo=toward*toward;
        halo*=halo;
        sky+=halo*halo*float3(.62,.38,.175);
        float amount=farSky*day*(.66-.36*rain);
        layer.rgb+=layer.w*amount*sky;
        layer.w*=1-amount;
    }
#endif
    float horizon=smoothstep(.003,.052,elevation);
    float2 gap=float2(230,350)-eye.z;
    float2 reach=depth*ray.z-gap;
    float2 across=saturate(abs(gap)/64)*saturate(sign(gap)*reach/45);
    float2 gate=lerp(across,1,farSky)*horizon;
    // A thin aerial layer only where the eye and the scene hit straddle it.
    gate+=across*.145*smoothstep(.04,.45,-elevation);
    // Without a completion signal, draw only on the native sky sentinel.
    // Never project a layer through loading geometry or onto a rooftop.
    if (weather.w < -1.5) gate=farSky*horizon;
    [branch] if (weather.w!=0 && gate.x+gate.y>0) {
        // Cap horizon stretch with a curved sky shell. The residual height
        // above high cameras avoids a singularity on crossing either deck.
        float2 height=lerp(abs(gap),max(gap,float2(155,245)),farSky*step(0,elevation));
        float2 t=height*rsqrt(elevation*elevation+float2(.0049,.0036));
        float2 x=eye.xy+view.xy*t.x-weather.xy*1.35;
        float2 y=eye.xy+view.xy*t.y-weather.xy*1.91;
        float2 p=float2(.86*x.x+.51*x.y,-.51*x.x+.86*x.y)/float2(316,185);
        float2 q=float2(y.x+.17*y.y,y.y-.17*y.x)/float2(585,173);
        float broad=noise(p);
        float2 mid=float2(2.18*p.x-1.16*p.y,1.16*p.x+2.18*p.y);
        float fringe=noise(mid*6.3);
        mid+=.36*(fringe-.5);
        float base=.47*broad+.26*noise(mid)+.17*noise(p*6.28)+.10*fringe;
        float mass=smoothstep(.516,.609,base+.183*rain);
        float high=smoothstep(.59,.74,.73*noise(q)+.27*noise(3.65*q)+.09*rain);
        float front=mass*gate.x;
        float veilHigh=high*gate.y*.67;
        float opacity=.94*(front+veilHigh*(1-front));
        // Offset toward the sun for self-shadow and forward scatter.
        float2 toSun=float2(.86*sun.x+.51*sun.y,-.51*sun.x+.86*sun.y);
        float relief=broad-noise(p+toSun*float2(.28,.48));
        float lining=saturate(dot(view,sun));
        lining*=lining;
        float lit=saturate(.58+1.62*relief+.14*fringe+.14*sun.z-.45*mass);
        float3 direct=saturate(sunlight*1.55);
        float daylight=max(direct.r,max(direct.g,direct.b));
#ifdef DIRECTIONAL_SKY
        // Warm the sun-facing fringe as the sun approaches the horizon.
        // Rain softens the fringe. Preserve the density and night colors.
        float lowSun=golden; // 30 degrees down to the horizon
        lit+=.42*lining*lit*(1-mass)*(1-rain);
#else
        float lowSun=saturate(1-abs(sun.z)*3.6);
#endif
        direct*=lerp(1,float3(1,.73,.49),lowSun);
        float3 light=float3(.012,.019,.037)+daylight*float3(.205,.265,.345);
        light+=direct*(.9*lit+.69*lining*lining*(1-.75*mass)+.105*high);
        light*=1-.46*rain;
        layer.rgb=lerp(layer.rgb,light,opacity);
        layer.w*=1-opacity;
    }

    layer.rgb+=weather.z;
    return layer;
}
