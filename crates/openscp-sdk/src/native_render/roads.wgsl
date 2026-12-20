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

// OpenSCP sign.frag.glsl: sample raw channel weights before thresholding.
@group(0) @binding(3) var<uniform> layers:array<vec4f,5>;
@fragment fn decal(v:Vertex)->@location(0) vec4f {
 let m=textureSample(atlas,filtering,v.uv);
 var color=m;
 if layers[4].x>0. {
   color=vec4f(0.);
   for(var i=0;i<4;i++){
     if m[i]>=.5 {color=vec4f(layers[i].rgb,select(1.,m[i],layers[4].y>0.));}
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
 var layer=vec4f(base.rgb,scale.z);
 let aa=clamp(fwidth(mask)*.5,vec4f(.002),vec4f(.5));
 for(var k=0;k<4;k++){
   let border=lot_data[8][k];
   let start=.5-border;
   let end=.5+border;
   let coverage=smoothstep(start-aa[k],start+aa[k],mask[k]);
   let interior=select(1.,smoothstep(end-aa[k],end+aa[k],mask[k]),border>0.);
   let ink=mix(lot_data[k+4],lot_data[k],interior);
   let idx=select(lot_data[k+4].a,lot_data[k].a,interior>=.5);
   layer=vec4f(mix(layer.rgb,ink.rgb,coverage),select(layer.a,idx,coverage>=.5));
 }
 // Lawn approximation for grass-like material colors only. The regional
 // ED map stores soil in R and ground water in B, like the terrain pass.
 let field=textureSampleLevel(lot_eco,wrapping,(v.world.xy+16384.)/32768.+.5/2048.,0.);
 let growth=sqrt(field.r*field.b);
 let lawn=scale.w*smoothstep(.008,.05,layer.g-max(layer.r,layer.b));
 let dry=mix(vec3f(.54,.71,.62),vec3f(1.),growth);
 let luma=dot(layer.rgb,vec3f(.213,.715,.072));
 let albedo=mix(layer.rgb,mix(vec3f(luma),layer.rgb,.13+.61*growth)*dry,lawn);
 let bump=textureSampleGrad(patterns,wrapping,uv,i32(layer.a),dx,dy).xyz*2.-.9985;
 let mapped=normalize(mat3x3f(ds,dt,n)*bump);
 let sun=normalize(vec3f(-.96,-.24,.70));
 return vec4f(albedo*(.28+.72*max(0.,dot(mapped,sun))),1.);
}