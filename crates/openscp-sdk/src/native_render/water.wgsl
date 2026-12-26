@group(0) @binding(0) var<uniform> camera:mat4x4f;
@group(0) @binding(1) var beach:texture_2d<f32>;
@group(0) @binding(2) var repeat_filter:sampler;
@group(0) @binding(3) var<uniform> climate:vec4f;
struct Vertex {
 @builtin(position) clip:vec4f,
 @location(0) world:vec3f,
 @location(1) uv:vec4f,
 @location(2) column:f32,
}
@vertex fn water_vertex(@location(0) bed:vec3f,@location(1) level:vec4f)->Vertex{
 let p=vec3f(bed.xy,level.x);
 return Vertex(camera*vec4f(p,1.),p,level,level.x-bed.z);
}
// Four decorrelated slope bands in world space. Independent corner
// samples avoid the long interference fringes of a few plane waves.
fn corner(q:vec2i)->vec2f{
 let seed=bitcast<vec2u>(q);
 var h=seed.x*0x9e3779b9u+seed.y*0x85ebca6bu;
 h=(h^(h>>16u))*0x7feb352du;
 h=(h^(h>>15u))*0x846ca68bu;
 h=h^(h>>16u);
 return vec2f(f32(h&65535u),f32(h>>16u))/32767.5-1.;
}
fn slope(p:vec2f,time:f32)->vec2f{
 var q=p/6.;
 var grad=vec2f(0.);
 for(var i=0;i<4;i++){
   let t=q+vec2f(.31,.17)*time*(1.+f32(i));
   let cell=vec2i(floor(t));
   let w=smoothstep(vec2f(0.),vec2f(1.),fract(t));
   let a=mix(corner(cell),corner(cell+vec2i(1,0)),w.x);
   let b=mix(corner(cell+vec2i(0,1)),corner(cell+vec2i(1,1)),w.x);
   let footprint=max(length(dpdx(q)),length(dpdy(q)));
   grad+=mix(a,b,w.y)*.125*(1.-smoothstep(.35,1.5,footprint));
   q=mat2x2f(1.73,2.11,-2.11,1.73)*q;
 }
 return grad;
}
// hdWaterPS. Use destination blending for the undistorted scene term.
// The mesh supplies vertical depth in place of a refracted depth fetch.
@fragment fn water(v:Vertex)->@location(0) vec4f{
 let r=transpose(camera);
 let xy=(camera*vec4f(v.world,1.)).xy*v.clip.w;
 let dir=normalize(cross(r[0].xyz-xy.x*r[3].xyz,r[1].xyz-xy.y*r[3].xyz));
 let eye=select(-dir,dir,dir.z>=0.);
 let n=normalize(vec3f(slope(v.world.xy,v.uv.w),1.));
 let nv=dot(eye,n);
 let fresnel=max(.01,.925-saturate(sqrt(sqrt(5.*nv*nv))));
 let sun=normalize(vec3f(-.96,-.24,.70));
 let reflected=reflect(-eye,n);
 let sky=atmosphere(reflected.z,dot(reflected,sun),sun.z,climate.z,vec4f(climate.xy,1.,1.));
 // Filter the narrow specular lobe by the pixel's normal variance.
 let variance=.5*(dot(dpdx(n),dpdx(n))+dot(dpdy(n),dpdy(n)));
 let power=max(.001,v.uv.y);
 let width=1.+power*variance;
 let glint=pow(saturate(dot(reflected,sun)),power/width)*v.uv.z/width;
 let foam=textureSample(beach,repeat_filter,v.world.xy*(280./16384.));
 let coverage=saturate((3.5-max(0.,v.column-1.))/7.75)*foam.a;
 let spec=vec3f(1.,.95,.85)*glint*(1.-saturate(coverage*coverage*2.5));
 let veil=coverage*coverage*(1.-smoothstep(2000.,10000.,1./v.clip.w));
 let depth=v.column*abs(dot(r[3].xyz,eye))/max(.001,eye.z);
 if miniature {
   // Beer attenuation of the destination and Fresnel reflection at the
   // water/air boundary. Supply premultiplied RGB for the seabed blend.
   let path=max(0.,depth);
   let transmit=exp(-path*.38);
   let f=.02+.98*pow(1.-saturate(nv),5.);
   let scatter=mix(vec3f(.045,.28,.245),vec3f(.009,.074,.115),smoothstep(0.,17.,path));
   let body=scatter*(1.-transmit);
   let reflected_light=sky*f+spec;
   let shore=saturate(veil*2.);
   let lit=mix(body*(1.-f)+reflected_light,foam.rgb,shore);
   return vec4f(lit,1.-transmit*(1.-f)*(1.-shore));
 }
 let through=mix(.30,.005,smoothstep(0.,70.,depth));
 let opacity=saturate(.15+fresnel);
 let basin=vec3f(.06,.15,.12)*.15*(1.-through);
 let water_rgb=mix(basin,sky*sky*fresnel+spec,opacity);
 let rgb=mix(water_rgb,foam.rgb*mix(vec3f(1.),sky,.7),veil);
 return vec4f(rgb,1.-through*(1.-opacity)*(1.-veil));
}
