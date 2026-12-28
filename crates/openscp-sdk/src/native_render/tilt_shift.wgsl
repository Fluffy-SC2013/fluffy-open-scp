@group(0) @binding(0) var scene:texture_2d<f32>;
@group(0) @binding(1) var linear_filter:sampler;
@group(0) @binding(2) var half_scene:texture_2d<f32>;
@vertex fn vs(@builtin(vertex_index) i:u32)->@builtin(position) vec4f {
 return vec4f(f32(i&2u)*2.-1.,f32(i&1u)*4.-1.,0.,1.);
}
@fragment fn prefilter(@builtin(position) p:vec4f)->@location(0) vec4f {
 let size=vec2f(textureDimensions(scene));
 let uv=p.xy*2./size;
 let center=textureSampleLevel(scene,linear_filter,uv,0.);
 // Broaden the footprint of distant bokeh taps without averaging depth
 // across a roof edge. The full-resolution focus band bypasses this path.
 let a=vec2f(1.5,1.5)/size;
 let b=vec2f(-a.x,a.y);
 let around=textureSampleLevel(scene,linear_filter,uv+a,0.).rgb
           +textureSampleLevel(scene,linear_filter,uv-a,0.).rgb
           +textureSampleLevel(scene,linear_filter,uv+b,0.).rgb
           +textureSampleLevel(scene,linear_filter,uv-b,0.).rgb;
 return vec4f((center.rgb*2.+around)/6.,center.a);
}
fn median(a:f32,b:f32,c:f32)->f32 {
 return max(min(a,b),min(max(a,b),c));
}
fn focus(size:vec2i)->f32 {
 // Median across three small patches keeps a single pole from stealing focus.
 let d=max(size/32,vec2i(1));
 var row=vec3f(0.);
 for(var i=0;i<3;i++){
   let p=size/2+vec2i(0,(i-1)*d.y);
   let offset=vec2i(d.x,0);
   row[i]=median(textureLoad(scene,clamp(p-offset,vec2i(0),size-1),0).a,
                 textureLoad(scene,clamp(p,vec2i(0),size-1),0).a,
                 textureLoad(scene,clamp(p+offset,vec2i(0),size-1),0).a);
 }
 return median(row.x,row.y,row.z);
}
// A tilted plane is affine in inverse axial depth and screen coordinates.
// Positive defocus is on the near side. Radius scales with output height.
fn coc(uv:vec2f,z:f32,f:f32,h:f32)->f32 {
 let offset=dot(uv-.5,vec2f(.055,1.))+.26*(exp2(f-z)-1.);
 return sign(offset)*h*.019*smoothstep(.082,.64,abs(offset));
}
fn print_color(c:vec3f,uv:vec2f)->vec3f {
 let rgb=max(vec3f(0.),c);
 let y=dot(rgb,vec3f(.2126,.7152,.0722));
 let x=pow(y/.186,1.47);
 let l=x/(1.+x);
 let chroma=(rgb-y)*(l/max(y,.00001));
 let peak=max(max(chroma.r,chroma.g),chroma.b);
 let tone=vec3f(l)+chroma*min(mix(.97,.56,smoothstep(.4,1.,l)),(1.-l)/max(peak,.0001));
 let balance=mix(vec3f(.83,.99,1.13),vec3f(1.045,1.02,.985),smoothstep(.035,.65,l));
 let vignette=1.-.32*smoothstep(.12,.52,dot(uv-.5,uv-.5));
 return saturate((tone*balance+vec3f(.003,.005,.008))*vignette);
}
@fragment fn overview(@builtin(position) p:vec4f)->@location(0) vec4f {
 return vec4f(print_color(textureLoad(scene,vec2i(p.xy),0).rgb, vec2f(.5)),1.);
}
fn lens_tap(uv:vec2f,dir:vec2f,i:i32,radius:f32,size:vec2f,f:f32)->vec4f {
 let dist=radius*sqrt((f32(i)+.5)/48.);
 let q=uv+dir*dist/size;
 let tap=textureSampleLevel(half_scene,linear_filter,q,0.);
 let reach=abs(coc(q,tap.a,f,size.y));
 let weight=smoothstep(dist-1.5,dist+.5,reach);
 return vec4f(tap.rgb*weight,weight);
}
fn lens_color(p:vec4f)->vec3f {
 let size=vec2f(textureDimensions(scene));
 let uv=p.xy/size;
 let center=textureLoad(scene,vec2i(p.xy),0);
 let f=focus(vec2i(size));
 let radius=abs(coc(uv,center.a,f,size.y));
 var color=center.rgb;
 if radius>.5 {
   var sum=vec3f(0.);
   var total=0.;
   var dir=vec2f(1.,0.);
   let turn=mat2x2f(-.7373689,.6754903,-.6754903,-.7373689);
   for(var i=0;i<48;i+=4){
     let d1=turn*dir;
     let d2=turn*d1;
     let d3=turn*d2;
     // Issue independent taps together. Keep the original accumulation order.
     let t0=lens_tap(uv,dir,i,radius,size,f);
     let t1=lens_tap(uv,d1,i+1,radius,size,f);
     let t2=lens_tap(uv,d2,i+2,radius,size,f);
     let t3=lens_tap(uv,d3,i+3,radius,size,f);
     sum=sum+t0.rgb+t1.rgb+t2.rgb+t3.rgb;
     total=total+t0.a+t1.a+t2.a+t3.a;
     dir=turn*d3;
   }
   color=mix(color,sum/max(total,.0001),smoothstep(.5,2.6,radius)*saturate(total));
 }
 return color;
}
@fragment fn aperture(@builtin(position) p:vec4f)->@location(0) vec4f {
 return vec4f(print_color(lens_color(p),p.xy/vec2f(textureDimensions(scene))),1.);
}
