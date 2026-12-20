// cSunSky::UpdateDensity and UpdatePerezConstants at default turbidity 2.
// Zenith luminance is exposure-adjusted for the SDK's linear LDR targets.
fn perez(mu:f32,g:f32)->vec3f{
 let t=2.;
 let a=vec3f(-.01925*t-.25922,-.01669*t-.26078,.17872*t-1.46303);
 let b=vec3f(.00081-.06651*t,.00921-.09495*t,.42749-.3554*t);
 let c=vec3f(.21247-.00041*t,.21023-.00792*t,5.32505-.02266*t);
 let d=vec3f(-.06409*t-.89887,-.04405*t-1.65369,.12064*t-2.57705);
 let e=vec3f(.04517-.00325*t,.05291-.01092*t,.37027-.06696*t);
 return (1.+a*exp(b/max(mu,.02)))*(1.+c*exp(d*acos(clamp(g,-1.,1.)))+e*g*g);
}
fn atmosphere(mu:f32,g:f32,sunZ:f32)->vec3f{
 // Clear sky zenith chromaticities at T=2 (Preetham).
 let s=acos(sunZ);
 let poly=vec4f(s*s*s,s*s,s,1.);
 let x=dot(poly,vec4f(.06549,-.09938,.0048,.26673));
 let y=dot(poly,vec4f(.08018,-.11256,-.00373,.27718));
 let xyY=vec3f(x,y,.225)*perez(mu,g)/perez(1.,sunZ);
 let xyz=xyY.z/max(.01,xyY.y)*vec3f(xyY.xy,1.-xyY.x-xyY.y);
 let rgb=max(vec3f(0.),vec3f(dot(xyz,vec3f(2.80298,-1.18735,-.437286)),
 dot(xyz,vec3f(-1.07909,1.97927,.0423073)),dot(xyz,vec3f(.0746015,-.248513,1.08196))));
 return 1.-exp(-rgb*1.45);
}
