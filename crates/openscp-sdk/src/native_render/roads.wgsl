@group(0) @binding(0) var<uniform> camera: mat4x4<f32>;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var filtering: sampler;
struct Vertex {
 @builtin(position) clip: vec4f,
 @location(0) uv: vec2f,
 @location(1) world: vec3f,
 @location(2) @interpolate(flat) cutoff: f32,
}
@vertex fn vs(@builtin(instance_index) model: u32, @location(0) p: vec3f, @location(1) uv: vec2f)->Vertex {
 return Vertex(camera * vec4f(p,1.),uv,p,select(0.75,0.5,model==1u));
}
@fragment fn fs(v: Vertex)->@location(0) vec4f {
 let texel=textureSample(atlas,filtering,v.uv);
 let n=normalize(cross(dpdy(v.world),dpdx(v.world)));
 if(texel.a < v.cutoff){discard;}
 return vec4f(texel.rgb*(0.28+0.72*max(0.,dot(n,normalize(vec3f(-.96,-.24,.70))))),1.);
}

@vertex fn prop(@location(0) p:vec3f,@location(1) uv:vec2f,@location(2) x:vec4f,
 @location(3) y:vec4f,@location(4) z:vec4f,@location(5) t:vec4f)->Vertex {
 let world=mat4x4f(x,y,z,t)*vec4f(p,1.);
 return Vertex(camera*world,uv,world.xyz,.5);
}

@group(0) @binding(12) var<uniform> tree_height:f32;
struct PlantVertex {
 @builtin(position) clip:vec4f,
 @location(0) uv:vec2f,
 @location(1) world:vec3f,
 @location(2) crown:vec3f,
 @location(3) @interpolate(flat) seed:f32,
}
@vertex fn canopy(@location(0) p:vec3f,@location(1) uv:vec2f,@location(2) x:vec4f,
 @location(3) y:vec4f,@location(4) z:vec4f,@location(5) t:vec4f)->PlantVertex {
 let world=mat4x4f(x,y,z,t)*vec4f(p,1.);
 let height=max(.001,length(z.xyz)*tree_height);
 let seed=fract(dot(fract(t.xy*vec2f(.1031,.11369)),vec2f(31.7,13.1)));
 return PlantVertex(camera*world,uv,world.xyz,(world.xyz-t.xyz)/height,seed);
}
@fragment fn foliage(v:PlantVertex)->@location(0) vec4f {
 let texel=textureSample(atlas,filtering,v.uv);
 let n=normalize(cross(dpdy(v.world),dpdx(v.world)));
 if texel.a<.5 {discard;}
 let sun=normalize(vec3f(-.96,-.24,.70));
 if tree_height<=0. {return vec4f(texel.rgb*(.28+.72*max(0.,dot(n,sun))),1.);}
 // Shade the crown as a volume rather than lighting each intersecting card.
 let axis=vec3f(v.crown.xy*1.6,v.crown.z-.58);
 let outward=axis*inverseSqrt(max(dot(axis,axis),.0001));
 let top=smoothstep(.16,.95,v.crown.z);
 let facing=dot(outward,sun);
 let wrap=saturate((facing+.36)/1.36);
 // The perspective matrix's fourth row gives the view axis without
 // choosing a front side for a two-sided card. No rim in orthographic views.
 let axis_w=vec3f(camera[0].w,camera[1].w,camera[2].w);
 let eye=axis_w*inverseSqrt(max(dot(axis_w,axis_w),.0001));
 let rim=1.-saturate(abs(dot(outward,eye)));
 let transmission=max(-facing,0.)*rim*top*min(1.,dot(axis_w,axis_w));
 let sky=mix(vec3f(.21,.22,.18),vec3f(.47,.59,.72),top);
 let light=sky+vec3f(1.52,1.39,1.08)*wrap+vec3f(.64,.51,.23)*transmission;
 let tint=mix(vec3f(.94,1.02,1.04),vec3f(1.12,1.04,.90),v.seed);
 let y=dot(texel.rgb,vec3f(.2126,.7152,.0722));
 let leaf=mix(texel.rgb,vec3f(y),.16)*(1.27-.34*y);
 return vec4f(leaf*tint*light,1.);
}

// OpenSCP sign.frag.glsl: sample raw channel weights before thresholding.
@group(0) @binding(3) var<uniform> layers:array<vec4f,5>;
@group(0) @binding(11) var<uniform> seconds:f32;
@fragment fn decal(v:Vertex)->@location(0) vec4f {
 let m=textureSample(atlas,filtering,v.uv);
 var color=m;
 if layers[4].x>0. {
   color=vec4f(0.);
   for(var i=0;i<4;i++){
     if m[i]>=.5 {
       var light=1.;
       if layers[4].z>0. {
         // decalAnimateSDF: signed axis, phase and quantized chunks per channel.
         let param=abs(layers[i].w)+.0001;
         let chunks=max(1.,floor(param));
         let phase=fract(seconds*layers[4].z+.9999);
         let edge=floor((phase*3.-fract(param))*chunks)/chunks;
         let coord=select(v.uv.y,v.uv.x,layers[i].w>0.);
         light=mix(layers[4].w,.35,smoothstep(-.02,.15,coord-edge));
       }
       let rgb=layers[i].rgb;
       color=vec4f(rgb*light,select(1.,m[i],layers[4].y>0. && layers[4].z==0.));
     }
   }
 }
 if color.a<.01 {discard;}
 return color;
}

// generic_lot: untransformed coverage and independent, repeating material UV.
@group(0) @binding(4) var bases:texture_2d_array<f32>;
@group(0) @binding(5) var patterns:texture_2d_array<f32>;
@group(0) @binding(6) var wrapping:sampler;
@group(0) @binding(7) var<uniform> lot_data:array<vec4f,10>;
@group(0) @binding(8) var lot_eco:texture_2d<f32>;
@group(0) @binding(9) var ground:texture_2d_array<f32>;
@group(0) @binding(10) var overlay_tint:texture_2d_array<f32>;
@fragment fn lot(v:Vertex)->@location(0) vec4f{
 let mask=textureSample(atlas,filtering,v.uv);
 let scale=lot_data[9];
 let uv=(v.uv-.5)*scale.xy;
 let dx=dpdx(uv);
 let dy=dpdy(uv);
 let px=dpdx(v.world);
 let py=dpdy(v.world);
 let n=normalize(cross(py,px));
 let tangent=normalize((px*dy.y-py*dx.y)*sign(dx.x*dy.y-dx.y*dy.x));
 let dt=normalize(cross(n,tangent));
 let ds=cross(dt,n);
 let base=textureSampleGrad(bases,wrapping,uv,i32(scale.z),dx,dy);
 // addOverlay and overlayGetAlphaAndIndex use UV derivatives. Borders
 // precede fill, and higher mask channels have priority over lower ones.
 let width=fwidth(v.uv);
 let edge=1.5*max(width.x,width.y);
 let lo=.5-lot_data[8];
 let hi=.5+lot_data[8];
 let fill=smoothstep(max(lo-edge,vec4f(.05)),min(lo+edge,vec4f(.95)),mask);
 let border=1.-smoothstep(max(hi-edge,vec4f(.05)),min(hi+edge,vec4f(.95)),mask);
 let overlay=saturate(dot(fill,vec4f(1.)));
 var layer=vec4f(base.rgb*(1.-overlay),scale.z);
 var remaining=1.;
 for(var k=3;k>=0;k--){
   let line=min(remaining,min(fill[k],border[k]));
   remaining-=line;
   let ink=min(remaining,fill[k]);
   remaining-=ink;
   layer=vec4f(layer.rgb+line*lot_data[k+4].rgb+ink*lot_data[k].rgb,layer.a);
 }
 for(var k=0;k<4;k++){
   if fill[k]>.5 {layer.a=select(lot_data[k].a,lot_data[k+4].a,border[k]>.5);}
 }
 let mode=scale.w%4.;
 let tint=textureSampleGrad(overlay_tint,wrapping,uv,i32(layer.a),dx,dy);
 if scale.w>=4. {layer=vec4f(layer.rgb*mix(1.,2.*tint.a,overlay),layer.a);}
 let bump=textureSampleGrad(patterns,wrapping,uv,i32(layer.a),dx,dy).xyz*2.-.9985;
 let mapped=normalize(mat3x3f(ds,dt,n)*bump);
 var albedo=layer.rgb;
 if mode>0. {
   let p=v.world.xy+16384.;
   let field=textureSampleLevel(lot_eco,wrapping,(v.world.xy/16.+.5)/vec2f(textureDimensions(lot_eco))+.5,0.);
   let growth=select(sqrt(field.r*field.b)*pow(saturate(mapped.z),16.),0.,mode==3.);
   let dry=textureSample(ground,wrapping,p/30.,0).rgb;
   let grass=textureSample(ground,wrapping,p/30.,1).rgb;
   let polluted=textureSample(ground,wrapping,p/30.,4).rgb;
   let soil=mix(mix(dry,grass,growth),polluted,field.a);
   let alpha=textureSampleGrad(patterns,wrapping,uv,i32(scale.z),dx,dy).a;
   let coverage=saturate(overlay+select(0.,alpha,mode==1.));
   albedo=mix(soil,layer.rgb,coverage);
 }
 let sun=normalize(vec3f(-.96,-.24,.70));
 if miniature {
   // Modulate the ground only. Preserve authored masks and normal relief.
   let detail=textureSampleGrad(bases,wrapping,uv*.37,i32(scale.z),dx*.37,dy*.37).rgb;
   let grain=dot(detail,vec3f(.2126,.7152,.0722));
   albedo*=mix(.94,1.16,saturate(grain*2.));
 }
 return vec4f(albedo*(.28+.72*max(0.,dot(mapped,sun))),1.);
}
