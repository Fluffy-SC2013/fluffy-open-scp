// Extra in-scattering + transmittance for the retail SM3 atmosphere pass.
// compile_clouds.py links the decoded depth as TEXCOORD1. No added samplers.
float3 eye : register(c1);
float3 sun : register(c13);
float4 invExpVec : register(c14); // w = 1/exposure (matches ApplyBloom c7.w hard clip)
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
    // Scale linear HDR outputs by retail 1/exposure (c14.w, ~0.3333 in daylight)
    // so P038 ApplyBloom's min(c7.w, HDRColor) never clips clouds/sky to flat white.
    // Use > .01 (not > 0) because SM3 cmp treats 0 as >= 0; unbound c14.w==0 -> 1.0.
    float invExp=invExpVec.w>.01?saturate(invExpVec.w):1;
    float rain=saturate(weather.w-1);
    // SimCity 2013 sea-level datum is Z = -870.0 m (city ground ~ -856 m),
    // matching retail Atmosphere c8.w = 870.0 and Skirt VS c0.x = -870.0.
    // hitAlt - 65 == eye.z + ray.z * depth + 805; decks 380/620 m AGL == -490/-250 m world Z.
    float hitAltOff=eye.z+ray.z*depth+805;
    // The sun direction can fold above the horizon at night. Gate daylight
    // by native green irradiance, not elevation alone.
    float day=smoothstep(.08,.62,sunlight.g);
    float dawn=saturate(1-abs(sun.z)*3.45)*saturate(sun.x*1.65);
    float veil=lerp(.49*dawn,.46,rain)*saturate((length(ray)*depth-20)/340);
#ifdef DIRECTIONAL_SKY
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
        veil*=lerp(1,.32,saturate(hitAltOff/185))*(.83+.24*tendril);
        // Darken rain/haze color at night to prevent a milky nocturnal veil.
        float3 veilCol=lerp(float3(.004,.006,.011),float3(.147,.171,.20),day);
        layer=float4(veil*veilCol,1-veil);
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
        float3 zenith=lerp(float3(.036,.150,.390),float3(.085,.092,.245),golden);
        float3 away=lerp(float3(.275,.175,.345),float3(.175,.285,.440),saturate(sun.x));
        float3 warm=lerp(away,float3(.92,.31,.105),toward);
        float3 edge=lerp(float3(.48,.65,.82),warm,golden);
        float3 sky=lerp(zenith,edge,rim*rim);
        float halo=toward*toward;
        halo*=halo;
        sky=min(sky+halo*halo*float3(.48,.29,.135),.96);
        float amount=farSky*day*(.66-.36*rain);
        layer.rgb+=layer.w*amount*sky;
        layer.w*=1-amount;
    }
#endif
    // Fade cloud decks out cleanly right above the mathematical horizon
    // (+0.17 deg..+2.8 deg) to avoid horizon stretching while DIRECTIONAL_SKY
    // continues seamlessly across negative elevations via 1 - abs(elevation).
    float horizon=saturate((elevation-.003)*22);
    float2 gap=float2(-490,-250)-eye.z;
    float2 reach=depth*ray.z-gap;
    float2 across=saturate(sign(gap)*reach/45);
    float2 gate=lerp(across,1,farSky)*horizon;
    // A thin aerial layer only where the eye and the scene hit straddle it.
    gate+=across*.145*saturate((-elevation-.04)*2.44);
    // Without a completion signal, draw only on the native sky sentinel.
    // Never project a layer through loading geometry or onto a rooftop.
    if (weather.w < -1.5) gate=farSky*horizon;
    gate*=saturate((abs(gap)-15)/80);
    [branch] if (weather.w!=0 && gate.x+gate.y>0) {
        // Cap horizon stretch with a curved sky shell. The residual height
        // above high cameras avoids a singularity on crossing either deck.
        float2 height=lerp(abs(gap),max(gap,float2(180,290)),farSky*step(0,elevation));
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
        // Subtle warm urban skyglow on overcast night cloud undersides,
        // keeping clear night skies crisp and preventing a milky rain veil.
        float3 nightGlow=float3(.0018,.0028,.0055)+(1-day)*mass*float3(.016,.011,.0055);
        float3 light=nightGlow+daylight*float3(.18,.24,.32);
        light+=direct*(.68*lit+.48*lining*lining*(1-.75*mass)+.09*high);
        light=min(light*(1-.46*rain),.95);
        layer.rgb=lerp(layer.rgb,light,opacity);
        layer.w*=1-opacity;
    }

    layer.rgb=(layer.rgb+weather.z)*invExp;
    return layer;
}
