// settings.z is the sRGB target flag in SDR or the Windows SDR white
// multiplier in scRGB. settings.w is zero in SDR, peak scRGB in HDR.
@group(0) @binding(0) var image:texture_2d<f32>;
@group(0) @binding(1) var linear_filter:sampler;
@group(0) @binding(2) var<uniform> settings:vec4f;
@vertex fn vs(@builtin(vertex_index) i:u32)->@builtin(position) vec4f {
    return vec4f(f32(i&2u)*2.-1.,f32(i&1u)*4.-1.,0.,1.);
}
fn linear(c:vec3f)->vec3f {
    return select(pow((max(c,vec3f(0.))+.055)/1.055,vec3f(2.4)),c/12.92,c<=vec3f(.04045));
}
fn display_rgb(raw:vec3f)->vec3f {
    if settings.w<=0. {return raw;}
    let c=max(raw/settings.z,vec3f(0.));
    return select(1.055*pow(c,vec3f(1./2.4))-.055,12.92*c,c<=vec3f(.0031308));
}
fn sample_at(uv:vec2f)->vec3f {
    return display_rgb(textureSampleLevel(image,linear_filter,uv,0.).rgb);
}
fn luma(c:vec3f)->f32 {return dot(c,vec3f(.2126,.7152,.0722));}
fn radiance(c:vec3f)->f32 {return mix(luma(c),max(c.r,max(c.g,c.b)),.38);}
// Local contrast identifies small bright points. Flat white roofs get
// neither an exposure boost nor a halo. No semantic light mask is available.
struct Neighborhood {
    glow: vec3f,
    lamp: f32,
    shade: f32,
    fill: vec3f,
}
fn lights(uv:vec2f, size:vec2f, center:vec3f)->Neighborhood {
    let step=clamp(size.y/1080.,1.,2.)/size;
    var surround=0.;
    var cavity=0.;
    var indirect=vec3f(0.);
    var hot=vec3f(0.);
    let c=radiance(center);
    // Opposite samples reject one-sided silhouettes. This estimates image
    // contrast, not geometry occlusion. Reuse the light taps for color bleed.
    for(var i=0;i<4;i++){
        let axis=array<vec2f,4>(vec2f(2.,0.),vec2f(0.,2.),vec2f(5.,5.),vec2f(5.,-5.))[i]*step;
        let a=sample_at(uv+axis);
        let b=sample_at(uv-axis);
        let pair=vec2f(radiance(a),radiance(b));
        surround+=pair.x+pair.y;
        let w=smoothstep(vec2f(.41),vec2f(.87),pair)*smoothstep(vec2f(.09),vec2f(.55),pair-c);
        hot+=(a*w.x+b*w.y)*select(1.,.32,i>=2);
        cavity+=smoothstep(.035,.24,min(luma(a),luma(b))-luma(center));
        indirect+=min(a,vec3f(.85))+min(b,vec3f(.85));
    }
    let isolation=c-surround*.125;
    let mask=smoothstep(.32,.73,c)*smoothstep(.075,.35,isolation);
    let y=luma(center);
    let shade=.25*cavity*smoothstep(.025,.15,y)*(1.-smoothstep(.45,.80,y));
    let ambient=indirect*.125;
    let fill=(ambient*.14+vec3f(.008,.014,.024))*smoothstep(.015,.13,y)*(1.-smoothstep(.18,.62,y));
    return Neighborhood(hot*.08,mask,shade,fill);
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
    // Raise midtones in SDR too, with a soft shoulder and fixed black.
    let curve=y+.66*y*(1.-y)*smoothstep(.005,.16,y);
    let cool=vec3f(-.014,.006,.034);
    let sun=vec3f(.037,.025,-.004);
    let tint=mix(cool,sun,smoothstep(.18,.78,y))*(1.-smoothstep(.81,1.,y));
    let d=(uv-.5)*vec2f(1.,.84);
    return clamp((curve+chroma+tint*min(1.,y*10.)+vec3f(.026,.002,-.008)*lawn)*(1.-.12*dot(d,d)),vec3f(0.),vec3f(1.));
}
fn defocus(uv:vec2f)->f32 {
    // Negative focus selects the clear skyline preset, independent of DOF.
    if settings.y<0. {return 0.;}
    // Rounded rectangular field. Keep the central block sharp at all focus
    // offsets, and gradually defocus both the horizontal and vertical edges.
    let p=abs(uv-vec2f(.5,settings.y))/vec2f(.47,.39);
    let q=p*p;
    let r=sqrt(sqrt(dot(q,q)));
    let core=max(abs(uv.x-.5)/.15,abs(uv.y-.5)/.17);
    return settings.x*smoothstep(.32,.95,r)*smoothstep(1.,1.45,core);
}
fn skyline(c:vec3f,uv:vec2f)->vec3f {
    // Only reduce the veil on the upper part of a shot. Avoid turning
    // the bright sky gray or crushing dark foregrounds at night.
    let y=luma(c);
    let haze=(1.-smoothstep(.30,.65,uv.y))*smoothstep(.14,.48,y)*(1.-smoothstep(.76,.97,y));
    return clamp((c-vec3f(.19,.196,.205)*haze)/(1.-.22*haze),vec3f(0.),vec3f(1.));
}
@fragment fn fs(@builtin(position) pos:vec4f)->@location(0) vec4f {
    let size=vec2f(textureDimensions(image));
    let uv=pos.xy/size;
    let raw=textureLoad(image,vec2i(pos.xy),0).rgb;
    let orig=display_rgb(raw);
    // Feather the bottom toolbar, left tools and application controls. This
    // cannot isolate floating panels or labels already baked into the image.
    let topRight=smoothstep(.845,.91,uv.x)*(1.-smoothstep(.085,.145,uv.y));
    let tools=(1.-smoothstep(.04,.085,uv.x))*smoothstep(.57,.72,uv.y);
    let controls=(1.-max(topRight,tools))*smoothstep(.064,.107,1.-uv.y);
    if controls<=0. {
        if settings.w<=0. && settings.z>0. {return vec4f(linear(raw),1.);}
        return vec4f(raw,1.);
    }
    var rgb=orig;
    if controls>0. {
        let blur=defocus(uv);
        let radius=min(16.,size.y*.014)*blur;
        if radius>.3 {
            // At 75% retain 12.5% of the sharp input. Full strength keeps
            // the original aperture response for direct comparison.
            rgb=mix(orig,aperture(uv,radius/size,orig),smoothstep(.3,1.1,radius)*(.5+.5*settings.x));
        } else {
            let d=1./size;
            let mean=.25*(sample_at(uv+d)+sample_at(uv-d)+sample_at(uv+vec2f(d.x,-d.y))+sample_at(uv+vec2f(-d.x,d.y)));
            let gain=select(.28,.54,settings.y<0.);
            rgb=orig+clamp((orig-mean)*gain,vec3f(-.05),vec3f(.05));
        }
        if settings.y<0. {rgb=skyline(rgb,uv);}
        let detail=1.-smoothstep(.02,.62,blur);
        // No point-light or cavity samples outside the detail transition.
        var local:Neighborhood;
        if detail>0. {local=lights(uv,size,orig);}
        let lamp=local.lamp*detail;
        let graded=grade(rgb,uv);
        let lit=(graded+local.fill*detail)*(1.-.23*local.shade*detail);
        let boost=min(lamp*lit*.86+local.glow*detail,vec3f(.90));
        let lifted=clamp(lit+boost*(1.-lit),vec3f(0.),vec3f(1.));
        if settings.w>0. {
            let base=linear(lifted)*settings.z;
            let extra=max(linear(rgb)-1.,vec3f(0.))*settings.z;
            let headroom=settings.w-settings.z;
            let light=linear(graded)*lamp*headroom*.78;
            let hdr=min(base+extra+light,vec3f(settings.w));
            return vec4f(mix(raw,hdr,controls),1.);
        }
        rgb=mix(orig,lifted,controls);
    }
    if settings.z>0. {
        rgb=linear(rgb);
    }
    return vec4f(rgb,1.);
}
