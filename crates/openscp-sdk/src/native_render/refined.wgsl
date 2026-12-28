// Daytime building4 color path from tests/consumer/examples/city_draw.html.
// Separate bindings keep the original position stream and pick IDs intact.
@group(0) @binding(0) var<uniform> camera:mat4x4f;
@group(0) @binding(1) var<storage,read> attributes:array<f32>;
@group(0) @binding(2) var<storage,read> params:array<vec4f>;
@group(0) @binding(3) var tint:texture_2d<f32>;
@group(0) @binding(4) var palette:texture_2d<f32>;
@group(0) @binding(5) var linear_filter:sampler;
@group(0) @binding(6) var<uniform> sea:f32;

@group(0) @binding(10) var reflection_cube:texture_cube<f32>;
@group(0) @binding(11) var normals:texture_2d<f32>;
@group(0) @binding(12) var windows:texture_2d<f32>;
@group(0) @binding(13) var rooms:texture_2d<f32>;
struct FacadeConfig { flags:vec4u, sky:vec4f }
@group(0) @binding(14) var<uniform> config:FacadeConfig;
@group(0) @binding(15) var<storage,read> room_states:array<vec2f>;
@group(0) @binding(16) var lighting:texture_2d<f32>;
struct Vertex {
 @location(7) @interpolate(flat) lights:vec2f,
 @builtin(position) clip:vec4f,
 @location(0) world:vec3f,
 @location(1) uv:vec4f,
 @location(2) column:f32,
 @location(3) normal:vec3f,
 @location(4) tangent:vec3f,
 @location(5) origin_seed:vec4f,
 @location(6) projected:vec4f,
}
@vertex fn building(@location(0) p:vec3f,@location(1) x:vec4f,@location(2) y:vec4f,
 @location(3) z:vec4f,@location(4) t:vec4f,@builtin(instance_index) slot:u32,@builtin(vertex_index) i:u32)->Vertex{
 let world=mat4x4f(x,y,z,t)*vec4f(p,1.);
 let k=i*config.flags.x;
 var n=vec3f(0.);
 var tan=vec3f(0.);
 var seed=0.;
 if config.flags.x==12u {
   let basis=mat3x3f(x.xyz,y.xyz,z.xyz);
   n=basis*vec3f(attributes[k+5u],attributes[k+6u],attributes[k+7u]);
   tan=basis*vec3f(attributes[k+8u],attributes[k+9u],attributes[k+10u]);
   seed=attributes[k+11u];
 }
 return Vertex(room_states[slot],camera*world,world.xyz,vec4f(attributes[k],attributes[k+1u],
  attributes[k+2u],attributes[k+3u]),attributes[k+4u],n,tan,vec4f(t.xyz,seed),camera*world);
}
fn light(n:vec3f)->f32{
 return .38+.62*max(0.,dot(n,normalize(vec3f(-.96,-.24,.70))));
}
fn tile(tex:texture_2d<f32>,uv:vec2f,r:vec4f,dx:vec2f,dy:vec2f)->vec4f{
 let a=r.zw;
 let b=a+r.xy;
 let inset=.5*min(abs(r.xy),1./vec2f(textureDimensions(tex)));
 let at=clamp(a+uv*r.xy,min(a,b)+inset,max(a,b)-inset);
 return textureSampleGrad(tex,linear_filter,at,dx*r.xy,dy*r.xy);
}
fn pigment(u:f32,value:vec4f,row:f32)->vec4f{
 let at=fract(vec2f(u,row)+(value.rg+.5)/vec2f(512.,16.));

 return textureSampleLevel(palette,linear_filter,at,0.)*(2.*value.b);
}
// refinedRender.ts scFastNoise, scInteriorMap and per-window selection.
fn room_noise(seed:vec3f)->f32{
 let scale=vec3f(78.233,12.9898,43758.5453);
 let q=seed*scale+.819*scale;
 return fract(q.z*fract(q.x*fract(q.y)));
}
fn interior(grid:vec2f,scale:vec2f,origin:vec2f,eye:vec3f,model:vec4f,lights:vec2f)->vec4f{
 var seed=round(model.w*255.)/255.;
 if seed<.5 {seed=room_noise(vec3f(floor(model.xy*2.)+floor(model.zz*2.),seed));}
 let pick=room_noise(vec3f(floor(grid),seed))*4.;
 // GetInfo at daytimeAmount=1. The third threshold also gates emission.
 let thresholds=vec3f(lights.xx,1.)*lights.y;
 let column=floor(pick)*4.+dot(step(thresholds,vec3f(fract(pick))),vec3f(1.));
 var ray=eye*scale.xyx;
 ray.z=max(abs(ray.z)*.5,1e-6);
 let pos=vec3f(1.-2.*fract(grid),0.);
 let d=(1.-sign(ray)*pos)/max(abs(ray),vec3f(1e-8));
 let hit=pos+ray*min(d.x,min(d.y,d.z));
 let inset=min(vec2f(.5),.5/(vec2f(textureDimensions(rooms))*origin.x));
 let tc=clamp(.5-.5*hit.xy*mix(.9,.5,hit.z),inset,1.-inset);
 let uv=fract((tc+vec2f(column,0.))*origin.x+vec2f(0.,origin.y));
 return textureSampleLevel(rooms,linear_filter,uv,0.);
}
// Intersection of the two screen-coordinate planes gives the world view
// ray for either perspective or orthographic projections.
fn view_ray(clip:vec4f,n:vec3f)->vec3f{
 let r=transpose(camera);
 let xy=clip.xy/clip.w;
 let dir=normalize(cross(r[0].xyz-xy.x*r[3].xyz,r[1].xyz-xy.y*r[3].xyz));
 return select(-dir,dir,dot(dir,n)>0.);
}
// building4ClipAndReliefMapPS, as in OpenSCP reliefShader.ts.
// Slot 3 stores height and cone ratio in RG; BA stay available for
// specular strength and window opacity. Trace in the top UV frame.
fn relief(src:vec2f,r:vec4f,dx:vec3f,dy:vec3f,a:vec2f,b:vec2f,n:vec3f,v:Vertex,gx:vec2f,gy:vec2f)->vec2f{
 // The height lookup uses base-domain gradients. tile multiplies by r.xy.
 let gradx=gx/r.xy;
 let grady=gy/r.xy;
 let det=a.x*b.y-a.y*b.x;
 let ray=view_ray(v.projected,n);
 let forward=transpose(camera)[3].xyz;
 let axial=dot(forward,ray);
 if abs(axial)<1e-6 || v.projected.w*v.projected.w>160000.*axial*axial {return src;}
 // worldSpaceNormalTangent + building5 VS. UV2 can be mirrored or
 // degenerate even on faces that have a valid RW4 tangent frame.
 var eye=vec3f(0.);
 if dot(cross(v.tangent,v.normal),cross(v.tangent,v.normal))>1e-8 {
   let z=normalize(v.normal);
   let x=normalize(v.tangent);
   eye=transpose(mat3x3f(x,cross(x,z),z))*ray;
 } else {
   let du=(dx*b.y-dy*a.y)*sign(det);
   if abs(det)<1e-10 || dot(du,du)<1e-18 {return src;}
   let u=normalize(du);
   eye=transpose(mat3x3f(u,cross(u,n)*sign(det),n))*ray;
 }
 if abs(eye.z)<1e-5 {return src;}
 let ds=-.16*eye.xy/(abs(r.xy)*eye.z);
 let ratio=length(ds*r.xy);
 var pos=vec3f(src-ds*(23./255.),0.);
 var last=0.;
 for(var i=0;i<8;i++){
   let control=tile(windows,saturate(pos.xy),r,gradx,grady);
   let h=saturate(control.r-pos.z);
   let cone=.5*control.g;
   let step_size=cone*h/max(ratio+cone,1e-5);
   // Zero height cannot advance the ray or change the last nonzero
   // step. A zero cone with positive height still resets last.
   if h==0. {break;}
   last=step_size;
   if step_size==0. {break;}
   pos+=vec3f(ds,1.)*step_size;
 }
 // Both bisections would add or subtract an all-zero vector.
 if last==0. {return pos.xy;}
 var delta=vec3f(ds,1.)*last;
 pos-=delta;
 for(var i=0;i<2;i++){
   delta*=.5;
   let h=tile(windows,saturate(pos.xy),r,gradx,grady).r;
   pos+=select(-delta,delta,h>=pos.z);
 }
 return pos.xy;
}
@fragment fn refined(v:Vertex)->@location(0) vec4f{return shade(v,false);}
@fragment fn building_normals(v:Vertex)->@location(0) vec4f{return shade(v,true);}
fn shade(v:Vertex,normals_only:bool)->vec4f{
 let n=normalize(cross(dpdy(v.world),dpdx(v.world)));
 let dx=dpdx(v.world);
 let dy=dpdy(v.world);
 let a=dpdx(v.uv.xy);
 let b=dpdy(v.uv.xy);
 let tx=dpdx(v.uv.zw);
 let ty=dpdy(v.uv.zw);
 var data=vec4f(0.);
 if !normals_only && textureDimensions(lighting).x>1u {data=textureLoad(lighting,vec2i(v.clip.xy),0);}
 // The visibility buffer is FP16. Leave room for roundoff. Discard
 // before material fetches, preserving helper invocations for derivatives.
 if data.w==2048. && v.clip.z<data.z*.998-1e-7 {discard;}
 let det=a.x*b.y-a.y*b.x;
 let stride=arrayLength(&params)/4u;
 let c=min(u32(floor(v.column+.5)),stride-1u);
 let pal=params[c];
 let wall=tile(tint,fract(v.uv.xy),params[c+stride],a,b);
 if wall.a<.5 {discard;}
 let top=params[c+2u*stride];
 let pad=params[c+3u*stride].xy;
 var local=fract(v.uv.zw)*(1.+pad)-.5*pad;
 if config.flags.z!=0u && all(abs(top.xy)>vec2f(1e-6)){
   local=relief(local,top,dx,dy,tx,ty,n,v,a*params[c+stride].xy,b*params[c+stride].xy);
 }
 var overlay=vec4f(0.);
 if all(abs(top.xy)>vec2f(1e-6)) && all(abs(local-.5)<=vec2f(.5)){
   overlay=tile(tint,local,top,tx,ty);
 }
 var ao=1.;
 var normal=n;
 let base=params[c+stride];
 let uv=fract(v.uv.xy);
 var u=vec3f(1.,0.,0.);
 var w=vec3f(0.,1.,0.);
 if abs(det)>1e-10 {
   u=normalize((dx*b.y-dy*a.y)/det);
   w=normalize((dy*a.x-dx*b.x)/det);
 }
 if config.flags.y!=0u {
   var value=tile(normals,uv,base,a,b);
   if overlay.a>.001 {value=mix(value,tile(normals,local,top,tx,ty),overlay.a);}
   ao=value.a;
   let bump=value.xyz*2.-.9985;
   var basis=mat3x3f(u,w,n);
   let bitangent=cross(v.normal,v.tangent);
   if dot(bitangent,bitangent)>1e-8 {
     let z=normalize(v.normal);
     let y=normalize(bitangent);
     basis=mat3x3f(cross(y,z),y,z)*select(-1.,1.,dot(z,n)>=0.);
   }
   let mapped=basis*bump;
   if dot(mapped,mapped)>1e-8 {normal=normalize(mapped);}
 }
 let inv=params[c+3u*stride].zw;
 // Zero disables lighting, negative requests normals, 2048 tags RG visibility.
 if normals_only || data.w<0. {return vec4f(normal*.5+.5,0.);}
 let pigment_color=mix(pigment(pal.x,wall,0.),pigment(pal.y,overlay,0.),overlay.a);
 let albedo=pigment_color.rgb;
 var color=albedo;
 var glow=vec3f(0.);
 color*=ao;
 // Direct and ambient are independent. No RGB bounce in the stock pass.
 let stock=data.w==2048.;
 let packed=u32(max(0.,data.w-1.));
 let direct=select(select(1.,f32(packed&31u)/31.,data.w>0.),data.r,stock);
 let ambient=select(select(1.,f32(packed>>5u)/31.,data.w>0.),data.g,stock);
 let bounce=select(data.rgb,vec3f(0.),stock);
 var illumination=vec3f(.38*ambient+(light(normal)-.38)*direct)+bounce;
 var shine=vec3f(0.);
 var pane=0.;
 if config.flags.z!=0u {
   var sm=tile(windows,uv,base,a,b);
   if overlay.a>.001 {sm=mix(sm,tile(windows,local,top,tx,ty),overlay.a);}
   let opacity=sm.a;
   let view=view_ray(v.projected,n);
   // building4CombinePS: layer intensity precedes the coverage blend.
   let surface=mix(pigment(pal.x,wall,.875),pigment(pal.y,overlay,.875),overlay.a);
   let strength=2.*sm.b;
   let spec_a=pigment_color.a;
   let exponent=spec_a*spec_a*spec_a*2048.+1.;
   var bent=view;
   bent.z+=2.*saturate(-bent.z)*(1.-saturate(normal.z));
   bent=normalize(bent);
   let sun=normalize(vec3f(-.96,-.24,.70));
   let sun_color=vec3f(1.,.95,.85);
   let half_dir=normalize(sun-bent);
   let spec=pow(clamp(dot(normal,half_dir),0.,1.),exponent)*(exponent+2.)/8.;
   let schlick=mix(surface.a,1.,exp2(-8.65617*clamp(dot(sun,half_dir),0.,1.)));
   shine=direct*spec*schlick*strength*max(dot(sun,normal),0.)*sun_color;
   let reflected=reflect(bent,normal);
   // EnvLighting uses SkyColorConv, not the tuned background. Use
   // the ungraded prefiltered theta/gamma rows at roughness 1-s.
   let s=.75*saturate(spec_a*strength);
   let sample_dir=mix(normal,reflected,s);
   let sky=sky_conv(sample_dir.z,dot(sample_dir,sun),sun.z,
                      bitcast<f32>(config.flags.w),vec4f(config.sky.xy,1.,1.),1.-s);
   // building4 adds shColorDiff and shColorSpec (weights 1-s and s).
   illumination=sky*ambient+sun_color*direct*saturate(dot(normal,sun))+bounce;
   // building4CombineFinalPS: s6 is independent of sky saturation,
   // surface AO, and the interior/exterior opacity mix.
   // The camera's W row points into the scene. Recover the incident
   // direction independently of triangle winding for coated windows.
   let incident=select(-view,view,dot(view,transpose(camera)[3].xyz)>0.);
   let coated=config.flags.z==2u && data.w>0.;
   let coverage=(1.-opacity)*saturate(strength)*(1.-smoothstep(.65,.95,abs(normal.z)));
   pane=select(0.,coverage,coated);
   let mirror=reflect(incident,normal);
   let use_mirror=pane>0.;
   let env=textureSampleGrad(reflection_cube,linear_filter,select(reflected,mirror,use_mirror),
     select(dpdx(reflected),dpdx(mirror),use_mirror),select(dpdy(reflected),dpdy(mirror),use_mirror));
   shine+=env.rgb*surface.g*strength;
   if miniature {
     // Separate roof weathering from grazing-angle reflections in glazing.
     let roof=smoothstep(.65,.95,normal.z);
     let matte=mix(.9,1.1,wall.b);
     color=mix(color,vec3f(dot(color,vec3f(.2126,.7152,.0722))),.21);
     // Diffuse skylight on matte roof surfaces follows their relief and AO.
     color+=roof*ao*matte*vec3f(.085,.083,.079);
     let glass=(1.-opacity)*(1.-roof);
     let facing=saturate(abs(dot(normal,view)));
     let fresnel=.04+.96*pow(1.-facing,5.);
     shine*=mix(vec3f(1.),vec3f(.82,.94,1.04)*(.64+.8*fresnel),glass);
     shine+=glass*sky*fresnel*ambient;
     illumination*=mix(vec3f(.97,1.,1.065),vec3f(1.12,1.075,1.),direct*saturate(dot(normal,sun)));
   }
   if opacity<.999 && pal.z>0. && all(abs(inv)>vec2f(1e-6)) {
     let eye=vec3f(dot(view,u),dot(view,w),dot(view,n));
     let room=interior(v.uv.xy*base.xy*inv,inv,pal.zw,eye,v.origin_seed,v.lights);
     color=mix(room.rgb,color,opacity);
     glow=room.rgb*(room.a*16.*v.lights.y*(1.-opacity));
     glow=min(glow,2.-1./max(glow,vec3f(1.)));
   }
 }
 return vec4f(color*illumination+glow+shine,select(1.,select(0.,-pane,pane>0.),data.w>0.));
}
