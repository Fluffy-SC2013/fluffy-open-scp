// map-water.ts periodic wave field and terrain-clipped, antialiased shoreline.
fn ripple(uv:vec2f)->vec2f{
    let t=uv*6.2831853;
    let uv3=cos(3.*t.x+2.*t.y)*.32+cos(7.*t.x-5.*t.y)*.13;
    let uv2=cos(2.*t.x-3.*t.y)*.30+cos(5.*t.x+7.*t.y)*.12;
    return vec2f(uv3,uv2)*.5;
}
fn water_color(xy:vec2f,depth:f32,eye_vector:vec3f,view_depth:f32,water:vec3f)->vec4f{
    let shoreline=max(1.5,fwidth(depth));
    let p=xy/150.;
    let dt=water.x;
    let wave=(ripple(p+dt*vec2f(.0024,.0014))+ripple(p*1.73+dt*vec2f(-.0016,.0018)))*.55;
    let waveLOD=1.-smoothstep(.02,.3,length(fwidth(p)));
    let n=normalize(vec3f(wave*waveLOD,1.));
    let dir=normalize(eye_vector);
    let nv=max(dot(n,dir),0.);
    let fresnel=clamp(.925-sqrt(sqrt(nv*nv*5.)),.01,1.);
    let sky=vec3f(.34,.48,.62);
    let refraction=mix(vec3f(.055,.22,.20),vec3f(.012,.063,.115),1.-exp(-max(depth,0.)/24.));
    var color=mix(refraction,sky,fresnel);
    let sun=reflect(-normalize(vec3f(.4,.3,.85)),n);
    let specular=pow(max(dot(sun,dir),.00001),water.y)*water.z;
    let beach=textureSample(foamMap,wrap,xy/48.+vec2f(dt*.0004));
    var foam=clamp((3.5-max(0.,depth-1.))/7.75,0.,1.)*beach.a;
    foam*=foam;
    color+=vec3f(.8,.75,.6)*specular*(1.-clamp(foam*2.5,0.,1.));
    foam*=1.-smoothstep(2000.,10000.,view_depth);
    color=mix(color,beach.rgb*mix(vec3f(1.),sky,.7),foam);
    return vec4f(color,smoothstep(0.,shoreline,depth)*.94);
}

// MapViewer3D.vue GridHelper: one division per 2048 m, six metres below
// the lake. This plane stays visible through lowered or hidden water.
fn map_bed_grid(uv:vec2f, span:f32)->vec4f{
    let count=max(round(span/2048.),1.);
    let coord=uv*count;
    let dist=abs(fract(coord+.5)-.5)/max(fwidth(coord),vec2f(.00001));
    let nearest=select(coord.y,coord.x,dist.x<dist.y);
    let central=abs(round(nearest)-count*.5)<.01;
    let ink=select(vec3f(.015996,.029557,.066626),vec3f(.030713,.052861,.107023),central);
    return vec4f(ink,.55*clamp(1.-min(dist.x,dist.y),0.,1.));
}
