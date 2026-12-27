// The input has already been exposed in the sunlight pass. Preserve its
// highlights above diffuse white until the display peak is known.
@group(0) @binding(3) var hud:texture_2d<f32>;
@group(0) @binding(4) var<uniform> display:vec4f; // paper white, peak, map, UI

fn rec2020(rgb:vec3f)->vec3f {
 return mat3x3f(.627404,.069097,.016391,
                .329283,.919540,.088013,
                .043313,.011363,.895596)*rgb;
}
fn pq(nits:vec3f)->vec3f {
 let x=pow(saturate(nits/10000.),vec3f(2610./16384.));
 return pow((3424./4096.+(2413./128.)*x)/(1.+(2392./128.)*x),vec3f(2523./32.));
}
@fragment fn hdr10(@builtin(position) p:vec4f)->@location(0) vec4f {
 let xy=vec2i(p.xy);
 var rgb=textureLoad(scene,xy,0).rgb;
 if display.z<.5 {rgb=lens_color(p);}
 let white=display.x;
 let limit=display.y;
 // Match print_color's neutral midpoint (0.186 maps to 0.5).
 // The highlight shoulder starts at paper white with unit slope.
 // Scale the whole triplet to preserve hue.
 var nits=rec2020(max(rgb,vec3f(0.)))*(white*(.5/.186));
 let peak=max(nits.r,max(nits.g,nits.b));
 if peak>white {
   let shoulder=(peak-white)/(limit-white);
   nits*=(white+(limit-white)*(shoulder/(1.+shoulder)))/peak;
 }
 if display.w>.5 {
   let ui=textureLoad(hud,xy,0);
   nits=mix(nits,rec2020(ui.rgb)*white,ui.a);
 }
 return vec4f(pq(nits),1.);
}
