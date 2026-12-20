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
// Snapshot substitute for runtime Tessendorf normal maps. Filter waves
// below the pixel footprint so a moving camera doesn't alias the glints.
fn slope(p:vec2f)->vec2f{
 var d=vec2f(.8,.6);
 var k=.27;
 var grad=vec2f(0.);
 for(var i=0;i<14;i++){
   let phase=dot(p,d)*k+f32(i*i);
   grad+=d*cos(phase)*.046*(1.-smoothstep(.5,3.14,fwidth(phase)));
   d=mat2x2f(-.73737,.67549,-.67549,-.73737)*d;
   k*=1.46;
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
 let n=normalize(vec3f(slope(v.world.xy),1.));
 let nv=dot(eye,n);
 let fresnel=max(.01,.925-saturate(sqrt(sqrt(5.*nv*nv))));
 let sun=normalize(vec3f(-.96,-.24,.70));
 let reflected=reflect(-eye,n);
 let sky=atmosphere(reflected.z,dot(reflected,sun),sun.z,climate.z,vec4f(climate.xy,1.,1.));
 let glint=pow(saturate(dot(reflected,sun)),max(.001,v.uv.y))*v.uv.z;
 let foam=textureSample(beach,repeat_filter,v.world.xy*(280./16384.));
 let coverage=saturate((3.5-max(0.,v.column-1.))/7.75)*foam.a;
 let spec=vec3f(1.,.95,.85)*glint*(1.-saturate(coverage*coverage*2.5));
 let veil=coverage*coverage*(1.-smoothstep(2000.,10000.,1./v.clip.w));
 let depth=v.column*abs(dot(r[3].xyz,eye))/max(.001,eye.z);
 let through=mix(.30,.005,smoothstep(0.,70.,depth));
 let opacity=saturate(.15+fresnel);
 let basin=vec3f(.06,.15,.12)*.15*(1.-through);
 let water_rgb=mix(basin,sky*sky*fresnel+spec,opacity);
 let rgb=mix(water_rgb,foam.rgb*mix(vec3f(1.),sky,.7),veil);
 return vec4f(rgb,1.-through*(1.-opacity)*(1.-veil));
}
