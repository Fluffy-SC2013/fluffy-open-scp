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
fn lights(uv:vec2f, size:vec2f, center:vec3f)->vec4f {
    let step=clamp(size.y/1080.,1.,2.)/size;
    var surround=0.;
    var hot=vec3f(0.);
    let c=radiance(center);
    for(var i=0;i<8;i++){
        let dir=array<vec2f,8>(vec2f(1.,0.),vec2f(-1.,0.),vec2f(0.,1.),vec2f(0.,-1.),
            vec2f(1.,1.),vec2f(-1.,1.),vec2f(1.,-1.),vec2f(-1.,-1.))[i];
        let tap=sample_at(uv+dir*step*select(2.,4.,i>=4));
        let t=radiance(tap);
        surround+=t;
        hot+=tap*smoothstep(.60,.94,t)*smoothstep(.12,.65,t-c)*select(1.,.36,i>=4);
    }
    let isolation=c-surround*.125;
    let mask=smoothstep(.48,.90,c)*smoothstep(.10,.48,isolation);
    return vec4f(hot*.045,mask);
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
    let raw=textureLoad(image,vec2i(pos.xy),0).rgb;
    let orig=display_rgb(raw);
    // Feather the bottom toolbar, left tools and application controls. This
    // cannot isolate floating panels or labels already baked into the image.
    let edge=min(min(uv.x,1.-uv.x),uv.y);
    let controls=smoothstep(.047,.112,edge)*smoothstep(.085,.15,1.-uv.y);
    if controls<=0. {
        if settings.w<=0. && settings.z>0. {return vec4f(linear(raw),1.);}
        return vec4f(raw,1.);
    }
    var rgb=orig;
    var glow=vec4f(0.);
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
        glow=lights(uv,size,orig)*(1.-.65*blur);
        let graded=grade(rgb,uv);
        let lifted=graded+glow.w*graded*(1.-graded)*.85+glow.rgb*(1.-graded);
        if settings.w>0. {
            let base=linear(lifted)*settings.z;
            let extra=max(linear(rgb)-1.,vec3f(0.))*settings.z;
            let headroom=settings.w-settings.z;
            let light=linear(graded)*glow.w*headroom*.78;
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
