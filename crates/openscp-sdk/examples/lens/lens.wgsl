// Display-referred SDR. No scene depth or material IDs are available here.
@group(0) @binding(0) var image:texture_2d<f32>;
@group(0) @binding(1) var linear_filter:sampler;
@group(0) @binding(2) var<uniform> settings:vec4f;
@vertex fn vs(@builtin(vertex_index) i:u32)->@builtin(position) vec4f {
    return vec4f(f32(i&2u)*2.-1.,f32(i&1u)*4.-1.,0.,1.);
}
fn sample_at(uv:vec2f)->vec3f {
    return textureSampleLevel(image,linear_filter,uv,0.).rgb;
}
fn aperture(uv:vec2f, delta:vec2f, center:vec3f)->vec3f {
    // Paired disk samples, brighter out-of-focus points keep some energy.
    var sum=center*center;
    var axis=vec2f(1.,0.);
    for(var i=0;i<10;i++){
        let off=delta*axis*sqrt((f32(i)+.5)*.1);
        let a=sample_at(uv+off);
        let b=sample_at(uv-off);
        sum+=a*a+b*b;
        axis=mat2x2f(-.7373689,.6754903,-.6754903,-.7373689)*axis;
    }
    return sqrt(sum/21.);
}
fn grade(c:vec3f, uv:vec2f)->vec3f {
    let y=dot(c,vec3f(.2126,.7152,.0722));
    // Suppress the green cast of bright lawns. Keep shadow blues and warm sunlight.
    let lawn=smoothstep(.025,.21,c.g-max(c.b,c.r))*smoothstep(.15,.55,y);
    let chroma=(c-y)*(.86-.22*lawn);
    let curve=y+.44*y*(1.-y)*(y-.28);
    let cool=vec3f(-.014,.006,.034);
    let sun=vec3f(.037,.025,-.004);
    let tint=mix(cool,sun,smoothstep(.18,.78,y))*(1.-smoothstep(.81,1.,y));
    let d=(uv-.5)*vec2f(1.,.84);
    return clamp((curve+chroma+tint+vec3f(.026,.002,-.008)*lawn)*(1.-.32*dot(d,d)),vec3f(0.),vec3f(1.));
}
@fragment fn fs(@builtin(position) pos:vec4f)->@location(0) vec4f {
    let size=vec2f(textureDimensions(image));
    let uv=pos.xy/size;
    let orig=textureLoad(image,vec2i(pos.xy),0).rgb;
    // Feather the bottom toolbar, left tools and application controls. This
    // cannot isolate floating panels or labels already baked into the image.
    let edge=min(min(uv.x,1.-uv.x),uv.y);
    let controls=smoothstep(.047,.112,edge)*smoothstep(.085,.15,1.-uv.y);
    var rgb=orig;
    if controls>0. {
        let dist=abs(uv.y-settings.y+.062*(uv.x-.5));
        let blur=settings.x*smoothstep(.09,.42,dist);
        let radius=min(13.,size.y*.011)*blur;
        if radius>.3 {
            // At 75% retain 12.5% of the sharp input. Full strength keeps
            // the original aperture response for direct comparison.
            rgb=mix(orig,aperture(uv,radius/size,orig),smoothstep(.3,1.1,radius)*(.5+.5*settings.x));
        } else {
            let d=1./size;
            let mean=.25*(sample_at(uv+d)+sample_at(uv-d)+sample_at(uv+vec2f(d.x,-d.y))+sample_at(uv+vec2f(-d.x,d.y)));
            rgb=orig+clamp((orig-mean)*.28,vec3f(-.035),vec3f(.035));
        }
        rgb=mix(orig,grade(rgb,uv),controls);
    }
    if settings.z>0. {
        rgb=select(pow((rgb+.055)/1.055,vec3f(2.4)),rgb/12.92,rgb<=vec3f(.04045));
    }
    return vec4f(rgb,1.);
}
