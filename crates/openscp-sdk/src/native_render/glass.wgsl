// Scene-linear clear coat, before exposure and depth of field. All positions
// are relative to the eye, including in cities far from the world origin.
struct View {
 right:vec4f, up:vec4f, forward:vec4f, clip:vec4f, sun:vec4f,
}
@group(0) @binding(0) var scene:texture_2d<f32>;
@group(0) @binding(1) var depth:texture_depth_2d;
@group(0) @binding(2) var<uniform> view:View;
@vertex fn vs(@builtin(vertex_index) i:u32)->@builtin(position) vec4f {
 return vec4f(f32(i&2u)*2.-1.,f32(i&1u)*4.-1.,0.,1.);
}
fn metres(d:f32)->f32 {return 1./mix(view.clip.x,view.clip.y,d);}
fn point(p:vec2i,size:vec2f)->vec3f {
 let xy=((vec2f(p)+.5)/size-.5-vec2f(view.forward.w,view.sun.w))*vec2f(2.,-2.);
 return (view.forward.xyz+xy.x*view.right.xyz+xy.y*view.up.xyz)*metres(textureLoad(depth,p,0));
}
fn shorter(a:vec3f,b:vec3f)->vec3f {return select(b,a,dot(a,a)<dot(b,b));}
fn trace(origin:vec3f,dir:vec3f,size:vec2f,env:vec3f)->vec3f {
 let screen_x=view.right.xyz*view.right.w;
 let screen_y=view.up.xyz*view.up.w;
 let first=max(.15,dot(origin,view.forward.xyz)*length(view.up.xyz)*4./size.y);
 var prev=0.;
 // Limit the walk to nearby architecture. Refine the first crossing
 // and reject silhouettes where the ray was behind an unrelated wall.
 for(var i=0;i<16;i++){
   let t=first*(1.+f32(i*i)*.5);
   if t>160. {break;}
   var lo=prev;
   var hi=t;
   var x=t;
   for(var j=0;j<5;j++){
     let q=origin+dir*x;
     let z=dot(q,view.forward.xyz);
     if z<=view.clip.w {return env;}
     let uv=.5+vec2f(.5,-.5)*vec2f(dot(q,screen_x),dot(q,screen_y))/z+vec2f(view.forward.w,view.sun.w);
     let edge=min(uv,1.-uv);
     if any(edge<=vec2f(0.)) {return env;}
     let px=vec2i(uv*size);
     let dz=z-metres(textureLoad(depth,px,0));
     if dz<0. {
       if j==0 {break;}
       lo=x;
     }else{
       hi=x;
       if j==0 && i==0 {return env;}
       if dz<max(.1,first*.5) && j>=2 {
         let fade=smoothstep(0.,.06,min(edge.x,edge.y))*(1.-smoothstep(80.,160.,x));
         return mix(env,textureLoad(scene,px,0).rgb,fade);
       }
     }
     x=(lo+hi)*.5;
     if j==4 {return env;}
   }
   prev=t;
 }
 return env;
}
@fragment fn fs(@builtin(position) pos:vec4f)->@location(0) vec4f {
 let p=vec2i(pos.xy);
 let src=textureLoad(scene,p,0);
 if src.a>=0. {return src;}
 let base=vec4f(src.rgb,0.);
 let size=vec2i(textureDimensions(scene));
 if any(p<vec2i(1)) || any(p>=size-1) || textureLoad(depth,p,0)==view.clip.z {return base;}
 let s=vec2f(size);
 let c=point(p,s);
 let x=vec2i(1,0);
 let y=vec2i(0,1);
 let a=shorter(point(p+x,s)-c,c-point(p-x,s));
 let b=shorter(point(p+y,s)-c,c-point(p-y,s));
 let plane=cross(b,a);
 if dot(plane,plane)<1e-16 {return base;}
 let n=normalize(plane);
 let ray=normalize(c);
 let r=reflect(ray,n);
 let facing=saturate(abs(dot(ray,n)));
 let fresnel=.04+.96*pow(1.-facing,5.);
 let solar=max(0.,dot(r,view.sun.xyz));
 let day=smoothstep(-.08,.14,view.sun.z);
 let horizon=mix(vec3f(.14,.16,.19),vec3f(.67,.76,.87),smoothstep(-.2,.08,r.z));
 let sky=mix(horizon,vec3f(.16,.35,.64),smoothstep(.04,.72,r.z));
 let sun=vec3f(1.,.87,.62)*(pow(solar,24.)+6.*pow(solar,768.));
 let env=(sky+sun)*day;
 var reflection=env;
 let distance=length(c);
 if distance<480. {
   reflection=mix(trace(c,r,s,env),env,smoothstep(280.,480.,distance));
 }
 // Two air/glass interfaces. Fade the coat at night to preserve lit rooms.
 let amount=saturate(-src.a)*(2.*fresnel/(1.+fresnel))*day;
 return vec4f(mix(src.rgb,reflection,amount),0.);
}
