// cSunSky::UpdateDensity and UpdatePerezConstants with SetPollution.
// Zenith luminance is exposure-adjusted for the SDK's linear LDR targets.
fn perez(mu:f32,g:f32,t:f32)->vec3f{
 let a=vec3f(-.01925*t-.25922,-.01669*t-.26078,.17872*t-1.46303);
 let b=vec3f(.00081-.06651*t,.00921-.09495*t,.42749-.3554*t);
 let c=vec3f(.21247-.00041*t,.21023-.00792*t,5.32505-.02266*t);
 let d=vec3f(-.06409*t-.89887,-.04405*t-1.65369,.12064*t-2.57705);
 let e=vec3f(.04517-.00325*t,.05291-.01092*t,.37027-.06696*t);
 return (1.+a*exp(b/max(mu,.02)))*(1.+c*exp(d*acos(clamp(g,-1.,1.)))+e*g*g);
}
fn zenith_y(t:f32,s:f32)->f32{
 return (4.0453*t-4.971)*tan((4./9.-t/120.)*(3.14159265-2.*s))-.2155*t+2.4192;
}
@group(0) @binding(7) var sky_table:texture_2d<f32>;
@group(0) @binding(8) var sky_filter:sampler;
@group(0) @binding(9) var<uniform> ranges:array<vec4f,4>;
fn atmosphere(mu:f32,g:f32,sunZ:f32,p:f32,profile:vec4f)->vec3f{
 return sky_conv(saturate(mu),g,sunZ,p,profile,0.);
}
fn sky_conv(mu:f32,g:f32,sunZ:f32,p:f32,profile:vec4f,rough:f32)->vec3f{
 let t=profile.x+10.*p;
 let s=acos(sunZ);
 let poly=vec4f(s*s*s,s*s,s,1.);
 let x=dot(poly,vec4f(.11693,-.21196,.06052,.25885)+t*(vec4f(-.02902,.06377,-.03202,.00394)+t*vec4f(.00165,-.00374,.00208,0.)));
 let y=dot(poly,vec4f(.15346,-.26756,.06669,.26688)+t*(vec4f(-.04214,.0897,-.04153,.00515)+t*vec4f(.00275,-.0061,.00316,0.)));
 // 40200100:2C09938C daytime film profile, cSunSky::UpdatePerezConstants
 // and SkyColorTableCompressedWithTuning.
 let Y=1000.*zenith_y(t,s)*.000032552085*profile.y;
 let v=(.5+3.*rough)/8.;
 let theta=textureSampleLevel(sky_table,sky_filter,vec2f(.5*(mu+1.),v),0.).rgb;
 let gamma=textureSampleLevel(sky_table,sky_filter,vec2f(sqrt(saturate((1.-g)*.5)),v+.5),0.).rgb;
 let a=mix(ranges[0].xyz,ranges[1].xyz,theta);
 let b=mix(ranges[2].xyz,ranges[3].xyz,gamma);
 let raw=vec3f(x,y,Y)*(1.+a)*(1.+b)/perez(1.,sunZ,t);
 let xyY=saturate(vec3f(mix(vec2f(.33333),raw.xy,profile.z),raw.z*profile.w));
 let xyz=xyY.z/max(.01,xyY.y)*vec3f(xyY.xy,1.-xyY.x-xyY.y);
 let rgb=max(vec3f(0.),vec3f(dot(xyz,vec3f(2.80298,-1.18735,-.437286)),
 dot(xyz,vec3f(-1.07909,1.97927,.0423073)),dot(xyz,vec3f(.0746015,-.248513,1.08196))));
 return rgb;
}
