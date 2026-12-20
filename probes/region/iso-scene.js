/** @file Render the OpenSCP map materials under the stock artwork camera. */
import * as T from "three";
import { createMapSceneRoot, mapToScene } from "@/components/map/map-coordinates";
import { createTerrainMaterial } from "@/components/map/terrain-material";
import { baseShadow, section, terrainGrid } from "./iso-geometry.js";
import { cityZooms } from "./iso-cities.js";
import { createMapWater } from "@/components/map/map-water";
import { nativeTreeAssets } from "@/components/map/map-native-assets";
import { createVegetation } from "@/components/map/map-vegetation";
import { cellRandom, roadPreviewMask } from "@/components/map/map-fields";
import { createNativeRoads } from "@/components/map/map-native-roads";

const width = 1280, height = 720, scale = 3;

/** @summary Decode a viewer PNG to ungraded RGBA before uploading data textures. */
async function pixels(base64) {
  const img = new Image();
  img.src = "data:image/png;base64," + base64;
  await img.decode();
  const c = document.createElement("canvas");
  c.width = img.width;
  c.height = img.height;
  const ctx = c.getContext("2d");
  ctx.drawImage(img, 0, 0);
  return ctx.getImageData(0, 0, c.width, c.height);
}

/** @summary Estimate the inhabited plateau from ground-level routes. On high
 * plateaus, framing solely by sea level makes streets float above the stock
 * midline. Cap the correction to keep the water and cut inside the frame.
 */
function plateauHeight(data) {
  const heights = data.staticLayers.sources.flatMap(source =>
    source.curves.filter(c => c.entryId === 0x017a430a).map(c => c.controls[0][2]));
  if (!heights.length) return 0;
  heights.sort((a,b) => a-b);
  const rise = heights[Math.floor(heights.length/2)] - data.waterZ;
  // Ordinary hills already fit the sea-level framing. Blend in the
  // correction only when most roads are on a high plateau.
  // Retain 135 m of elevation above the midline, calibrated against
  // the plateau, river and front edge together (about five pixels).
  return T.MathUtils.clamp(rise - 135, 0, 390)*T.MathUtils.smoothstep(rise,200,400);
}

/** @summary Cape Trinity spans 508 px. Larger retail regions cap at twice that width.
 * The base is anchored separately from the elevated terrain.
 */
function frame(span, sea, rise = null) {
  const sin = 145 / 254, cos = Math.sqrt(1 - sin * sin);
  const halfWidth=254*Math.min(span/8192,2);
  const meters = span * Math.SQRT2 / (2*halfWidth);
  const center=rise===null ? 337 : 338+rise*cos/meters;
  const cam = new T.OrthographicCamera(-640*meters, 640*meters, center*meters, (center-height)*meters, 1, 5*span);
  const d = 2 * span;
  cam.position.set(-d*cos/Math.SQRT2, sea+d*sin, d*cos/Math.SQRT2);
  cam.lookAt(0, sea, 0);
  cam.updateMatrixWorld();
  return { cam, bottom: sea + (rise??0) - 76 * meters / cos, halfWidth, halfDepth:halfWidth*sin,
    area: 2*halfWidth*(halfWidth*sin+76) };
}

/** @summary A full-resolution overview grid replaces interactive camera LOD selection. */
function terrain(data, tex, bottom) {
  const {size, metersPerPixel: step, heightDiv, heightBias, originWorld: [x0,y0]} = data;
  const span = size * step;
  const raw = Uint16Array.from({ length: size*size }, (_, i) =>
    tex.height.data[4*i]*256 + tex.height.data[4*i+1]);
  /** @summary Interpolate the same surface for map geometry, vegetation and road ribbons. */
  function sample(x,y) {
    const u = T.MathUtils.clamp((x-x0)/step, 0, size-1);
    const v = T.MathUtils.clamp((y-y0)/step, 0, size-1);
    const i = Math.floor(u), j = Math.floor(v);
    const row = k => T.MathUtils.lerp(raw[k*size+i], raw[k*size+Math.ceil(u)], u-i);
    return T.MathUtils.lerp(row(j),row(Math.ceil(v)),v-j)/heightDiv+heightBias;
  }
  const {geo,skirt}=terrainGrid(data,sample,bottom,span);
  return {sample, surface:new T.Mesh(geo,createTerrainMaterial(data,raw,tex.ground.data,tex)),
    sides:new T.Mesh(skirt,new T.MeshLambertMaterial({vertexColors:true}))};
}

/** @summary Draw the retail transport curves at constant screen widths after projection. */
function legend(ctx, paths, cam, sample, sea, shaded) {
  ctx.lineCap = ctx.lineJoin = "round";
  const strokes=[new Path2D(),new Path2D()];
  for (const {rail,points,polyline} of paths) {
    const vertices=points.map(([x,y])=>new T.Vector2(x,y));
    const line=polyline ? vertices : new T.CubicBezierCurve(...vertices).getPoints(48);
    const stroke=strokes[Number(rail)];
    let first=true;
    for (const {x,y} of line) {
      const p = mapToScene(x,y,Math.max(sample(x,y),sea)).project(cam);
      const px=(1+p.x)*width/2, py=(1-p.y)*height/2;
      if (first) stroke.moveTo(px,py);
      else stroke.lineTo(px,py);
      first=false;
    }
  }
  ctx.save();
  if (shaded) {
    ctx.shadowOffsetY=1.25*scale;
    ctx.shadowBlur=1.6*scale;
    ctx.shadowColor="rgba(34,21,10,0.54)";
  }
  for (const [rail,stroke] of strokes.entries()) {
    ctx.strokeStyle = rail ? "#ffffff" : "#ffea00";
    ctx.lineWidth = rail ? 1.8 : 2.36;
    ctx.stroke(stroke);
  }
  ctx.restore();
}

/** @summary Resolve native texture keys for road ribbons and instanced models. */
async function roadTextures(assets) {
  const result = {};
  for (const [id,png] of Object.entries(assets.textures)) result[id] = await pixels(png);
  for (const [id,model] of Object.entries(assets.models)) result["model:"+id] = await pixels(model.diffusePngBase64);
  return result;
}

/** @summary Shape display-space midtones after lighting and sRGB conversion.
 * The reference desert and tropical maps have wider luminance ranges than
 * the viewer. Temperate rock already spans that range. Taper the adjustment
 * near black and white and away from already saturated colours.
 */
function gradeTerrain(source) {
  const output="#include <colorspace_fragment>";
  if (!source.includes(output)) throw Error("Missing terrain colour output");
  return source.replace(output,`
    #include <colorspace_fragment>
    vec3 rgb=clamp(gl_FragColor.rgb,0.,1.);
    float luma=dot(rgb,vec3(0.2126,0.7152,0.0722));
    float peak=max(rgb.r,max(rgb.g,rgb.b));
    float chroma=peak-min(rgb.r,min(rgb.g,rgb.b));
    float mid=4.*luma*(1.-luma);
    #ifdef ISO_DESERT
      float lift=0.027+0.24*(luma-0.50);
      float vibrance=0.13;
    #elif defined(ISO_TROPICAL)
      float lift=0.016+0.41*(luma-0.37);
      float vibrance=0.06;
    #else
      float lift=0.025+0.06*(luma-0.57);
      float vibrance=0.08;
    #endif
    float gain=vibrance*(1.-smoothstep(0.28,0.62,chroma));
    gl_FragColor.rgb=clamp(rgb+mid*(lift+gain*(rgb-luma)),0.,1.);
  `);
}

/** @summary Tint the existing Caspiar tree impostors in stable groves.
 * The ecology field records density but does not encode flowering species.
 */
function islandCrowns(tile) {
  const mesh=tile.levels.at(-1).object;
  if (!mesh.isInstancedMesh) return;
  const matrix=new T.Matrix4(), tint=new T.Color(), spread=new T.Vector3(1.48,1.48,1.48);
  for(let i=0;i<mesh.count;i++) {
    mesh.getMatrixAt(i,matrix);
    const x=tile.position.x+matrix.elements[12], z=tile.position.z+matrix.elements[14];
    const grove=cellRandom(Math.floor(x/192),Math.floor(z/192),16);
    const seed=cellRandom(Math.floor(x/32),Math.floor(z/32),17);
    if(seed<0.24+0.52*grove) tint.setRGB(55,13+17*seed,0.4);
    else tint.setRGB(1.3,1.4,0.85);
    mesh.setColorAt(i,tint);
    mesh.setMatrixAt(i,matrix.scale(spread));
  }
  mesh.instanceMatrix.needsUpdate=true;
  mesh.computeBoundingSphere();
}

/** @summary Apply a separate thumbnail lighting and material preset, leaving viewer code untouched. */
function artwork(scene,sun,sides,water,data,bottom,surface,forest) {
  const {biome,waterZ:sea}=data;
  const islands=data.staticLayers.template==="Caspiar";
  section(sides,sea,bottom);
  // Large regions use the viewer's baked impostors at overview distance.
  // Full geometry on the dense tropical maps costs tens of millions of triangles.
  for (const tile of forest.children) {
    if(islands && tile.isLOD) islandCrowns(tile);
    if (!tile.isLOD || forest.children.length>64) continue;
    tile.autoUpdate=false;
    tile.levels.forEach(({object},i)=>{ object.visible=i===0; });
  }
  const ground=surface.material;
  const viewerShader=ground.onBeforeCompile;
  ground.customProgramCacheKey=()=>"iso-thumbnail-"+biome;
  const desert=biome==="desert", tropical=biome==="tropical";
  ground.defines={...ground.defines,ISO_DESERT:desert,ISO_TROPICAL:tropical,ISO_ISLANDS:islands};
  ground.onBeforeCompile=(shader,renderer)=>{
    viewerShader(shader,renderer);
    const coastal=surface.geometry.hasAttribute("shore");
    const varyings="varying float vExposure; varying float vShore;\n";
    shader.vertexShader="attribute float exposure; attribute float shore; "+varyings+shader.vertexShader
      .replace("#include <begin_vertex>",`#include <begin_vertex>\n vExposure=exposure; vShore=${coastal?"shore":"0."};`);
    shader.fragmentShader=varyings+gradeTerrain(shader.fragmentShader);
    const anchor="surface *= biomeGain;";
    if (!shader.fragmentShader.includes(anchor)) throw Error("Terrain shader changed");
    shader.fragmentShader=shader.fragmentShader.replace(anchor,`
      float mottling=terrainNoise(worldXZ/143.)-0.5;
      float grit=terrainNoise(worldXZ/27.)-0.5;
      float reach=terrainExtent<10000. ? 890. : 195.;
      #ifdef ISO_CITY
        // Zoom resolves the sandy apron of the small coastal template.
        reach=terrainExtent<10000. ? 1680. : 105.;
      #endif
      float coast=(1.-smoothstep(0.06,1.,vShore/reach+0.20*mottling+0.17*grit))
        *(1.-smoothstep(14.,55.,aboveWater));
      float cliff=smoothstep(0.025,0.23,1.-up);
      vec3 beach=vec3(0.195,0.165,0.063);
      #ifdef ISO_CITY
        beach=vec3(0.256,0.194,0.078);
        coast=mix(coast,smoothstep(0.05,0.66,coast),0.72);
      #endif
      vec3 turf=vec3(0.033,0.126,0.005);
      vec3 stone=vec3(0.090,0.080,0.093);
      float cover=smoothstep(0.,0.90,grass+0.21*mottling+0.17*grit);
      vec3 meadow=mix(vec3(0.092,0.111,0.028),turf,0.22+0.68*cover);
      vec3 land=mix(meadow,beach,coast);
      #ifdef ISO_DESERT
        // The ecology mask controls soil moisture here, not grass cover.
        float dry=clamp(0.54+0.4*grass+0.16*terrainNoise(worldXZ/220.),0.,1.);
        land=mix(vec3(0.066,0.023,0.007),vec3(0.208,0.108,0.027),dry);
        // Sandstone ledges follow elevation. Attenuate thin beds when the
        // projected layer spacing falls below the fragment footprint.
        float strata=aboveWater+7.*mottling+2.*grit;
        float phase=strata*0.068+0.72*sin(strata*0.021);
        float fine=sin(strata*0.32)*(1.-smoothstep(0.65,2.7,fwidth(strata)*0.32));
        float band=0.77+0.54*smoothstep(-0.2,0.18,sin(phase))+0.21*fine;
        float seam=smoothstep(0.53,0.82,sin(phase*2.0));
        stone=mix(vec3(0.174,0.081,0.029),vec3(0.045,0.009,0.002),seam)*band;
        land*=0.8+0.33*terrainNoise(worldXZ/410.)+0.16*mottling;
        cliff=smoothstep(0.014,0.17,1.-up);
        surface*=vec3(0.92,0.61,0.34);
      #elif defined(ISO_TROPICAL)
        land=mix(vec3(0.005,0.047,0.002),vec3(0.023,0.132,0.007),grass);
        land=mix(land,beach,1.-smoothstep(0.,4.,aboveWater));
        stone=vec3(0.013,0.061,0.003);
        surface*=vec3(0.34,0.64,0.26);
        #ifdef ISO_ISLANDS
          // Expose the ash cone and inner crater walls on the measured
          // height field. Low coastal slopes carry grass and pale sand.
          float ash=smoothstep(670.,890.,aboveWater+65.*mottling);
          cliff=max(ash,smoothstep(0.038,0.24,1.-up));
          stone=mix(vec3(0.041,0.043,0.039),vec3(0.034,0.032,0.030),ash);
          land=mix(vec3(0.012,0.088,0.002),vec3(0.023,0.125,0.003),grass);
          land=mix(land,vec3(0.48,0.39,0.245),1.-smoothstep(0.,4.,aboveWater));
          surface=mix(surface,stone,cliff);
          forest*=1.-ash;
        #endif
      #else
        // Avoid abrupt bare patches where the viewer's soil mask reaches
        // zero. The overview resolves meadow colours over a broader area.
        surface=mix(surface,meadow,0.79*(1.-coast));
        cliff=smoothstep(0.009,0.14,1.-up);
      #endif
      surface=mix(surface*vec3(0.86,1.12,1.2),mix(land,stone,cliff),0.72)*biomeGain;
      float sunFacing=dot(terrainNormal,normalize(vec3(1.,0.75,-1.)));
      float slopeLight=clamp(1.+0.76*(sunFacing-0.47),0.51,1.42);
      float grain=terrainNoise(worldXZ/19.)-0.5;
      // Broken rock faces scatter light at several scales. Break up
      // smooth Lambert highlights, retaining the actual geometric normals.
      float facets=terrainNoise(worldXZ/55.+vec2(aboveWater/41.,-aboveWater/67.))-0.5;
      float rough=clamp(0.91+0.85*facets+0.55*grit+0.42*grain,0.38,1.43);
      float reliefGain=vExposure*slopeLight*(1.+0.30*grain);
      #if !defined(ISO_DESERT) && !defined(ISO_TROPICAL)
        // Pale temperate cliffs already have high material contrast.
        reliefGain=mix(1.,reliefGain,0.31+0.51*cliff);
        surface*=mix(vec3(1.),vec3(1.36,1.13,0.96),cliff*smoothstep(0.45,0.91,sunFacing));
        surface*=1.+0.28*grit;
      #endif
      surface*=reliefGain*mix(1.,rough,cliff);
      #ifdef ISO_CITY
        surface*=1.+(terrainNoise(worldXZ/7.)-0.5)*0.33;
      #endif
      #ifdef ISO_DESERT
        surface*=1.+vec3(0.58,0.33,0.08)*cliff*smoothstep(0.6,0.95,sunFacing)*rough;
      #elif defined(ISO_TROPICAL) && !defined(ISO_ISLANDS)
        // Warm the exposed foliage without lifting the shaded valley floor.
        surface+=vec3(0.053,0.042,0.006)*cliff*smoothstep(0.64,0.96,sunFacing)*vExposure*rough;
      #endif
    `);
  };
  ground.needsUpdate=true;
  sun.position.copy(mapToScene(9000,-9000,16000));
  sun.intensity=desert||tropical ? 6.8 : 5.1;
  scene.add(new T.AmbientLight(0xfff9f2,desert||tropical ? 1.25 : 3.8));
  // Map water approximates a perspective eye. Broaden the specular response
  // and raise the sky contribution at the overview camera distance.
  const mat=water.mesh.material;
  mat.defines.ISO_WARM=desert||tropical;
  mat.defines.ISO_TROPICAL=tropical;
  mat.defines.ISO_ISLANDS=islands;
  mat.uniforms.specularPower.value=54;
  mat.uniforms.specularScale.value=0.015;
  mat.fragmentShader=mat.fragmentShader.replace("#include <tonemapping_fragment>",`
    float sky=smoothstep(-0.02,0.75,(world.x-world.z)/extent);
    gl_FragColor.rgb=mix(gl_FragColor.rgb*vec3(1.75,1.75,2.1),
      vec3(0.34,0.62,0.97),sky*0.87);
    // Break up the periodic viewer wave field at regional scale.
    vec2 cell=floor(vec2(mapXY.x+mapXY.y, mapXY.x-mapXY.y)*vec2(0.065,0.027));
    float ripple=fract(sin(dot(mod(cell,4096.),vec2(12.9898,78.233)))*43758.5453);
    gl_FragColor.rgb*=0.86+0.28*ripple;
    float glint=smoothstep(0.25,0.56,world.z/extent+(ripple-0.5)*0.25)
      *(1.-smoothstep(0.0,0.45,abs(world.x/extent-0.39)));
    gl_FragColor.rgb=mix(gl_FragColor.rgb,vec3(1.,0.96,0.90),glint*0.86);
    float waves=0.5+0.5*sin(dot(mapXY,vec2(0.052,0.063))+wave.x*8.+ripple*3.);
    float shoal=exp(-depth/38.);
    #ifdef ISO_ISLANDS
      vec3 ocean=mix(vec3(0.11,0.42,0.48),vec3(0.24,0.48,0.32),shoal);
      float haze=smoothstep(-0.28,0.88,(world.x-world.z)/extent);
      gl_FragColor.rgb=mix(ocean,vec3(0.88,0.97,1.),haze)*(0.94+0.12*waves);
    #elif defined(ISO_WARM)
      float haze=smoothstep(-0.2,0.57,(world.x-world.z)/extent);
      gl_FragColor.rgb=mix(gl_FragColor.rgb*vec3(1.0,1.85,1.42),vec3(0.94,1.,1.),haze*0.88);
      #ifdef ISO_TROPICAL
        // Let the sky reflection build towards the horizon, retaining
        // the contrast of the foreground waves and darker open water.
        float reflection=smoothstep(-0.49,0.18,(world.x-world.z)/extent);
        gl_FragColor.rgb=mix(gl_FragColor.rgb,vec3(0.68,0.94,1.),0.55*reflection);
        gl_FragColor.rgb*=vec3(0.96,1.08,1.17)*(0.92+0.16*ripple);
      #else
        vec3 river=mix(vec3(0.048,0.21,0.196),vec3(0.17,0.41,0.35),shoal);
        gl_FragColor.rgb=mix(river,vec3(0.96,1.,0.93),haze)*(0.88+0.24*waves);
      #endif
    #else
      gl_FragColor.rgb*=vec3(0.72,0.78,0.91)*(0.91+0.18*ripple);
      gl_FragColor.rgb=mix(gl_FragColor.rgb,vec3(0.18,0.36,0.41),0.29*shoal);
      float reflection=exp(-19.*pow(abs((world.x-world.z)/extent-0.18),2.)
        -35.*pow(abs((world.x+world.z)/extent+0.21),2.));
      gl_FragColor.rgb+=vec3(0.38)*reflection*clamp(0.42+wave.x+0.36*(ripple-0.5),0.,1.);
      gl_FragColor.rgb+=vec3(0.16)*sky*smoothstep(0.68,1.,ripple);
    #endif
    #ifdef ISO_CITY
      // The region-wide sky glint would otherwise wash out entire rivers.
      gl_FragColor.rgb=mix(gl_FragColor.rgb,color*vec3(1.7,1.9,2.1),0.46);
      gl_FragColor.rgb+=vec3(0.62,0.56,0.43)*(1.-smoothstep(0.,2.8,depth));
    #endif
    #include <tonemapping_fragment>`);
  mat.needsUpdate=true;
}

/** @summary The stock overview covers at most the central 16 km. Some retail
 * fields include a surrounding ocean. Keep heights and ecology in lockstep.
 */
function cropOverview(data,tex) {
  const size=16384/data.metersPerPixel;
  if (data.size<=size) return;
  const offset=(data.size-size)/2;
  for (const key of ["height","ground"]) {
    const src=tex[key].data;
    const crop=new ImageData(size,size);
    for (let row=0; row<size; row++) {
      const start=4*((row+offset)*data.size+offset);
      crop.data.set(src.subarray(start,start+4*size),4*row*size);
    }
    tex[key]=crop;
  }
  data.originWorld=data.originWorld.map(o=>o+offset*data.metersPerPixel);
  data.size=size;
}

/** @summary Render equal-size samples using the MapViewer3D lights and layer builders. */
export async function renderIso({data,textures,artworkOnly,citiesOnly,editor=false}) {
  const tex = {};
  for (const [key,png] of Object.entries(textures)) tex[key] = await pixels(png);
  if(!editor) cropOverview(data,tex);
  const renderer = new T.WebGLRenderer({alpha:true,antialias:true});
  try {
    return await draw(renderer,data,tex,artworkOnly,citiesOnly,editor);
  } finally {
    renderer.dispose();
    renderer.forceContextLoss();
  }
}

/** @summary Draw either the offline comparisons or the active editor snapshot. */
async function draw(renderer,data,tex,artworkOnly,citiesOnly,editor) {
  renderer.setSize(width*scale,height*scale);
  const scene = new T.Scene(), root = createMapSceneRoot();
  const sun = new T.DirectionalLight(0xffffff,1.35);
  sun.position.copy(mapToScene(9000,8000,22000));
  scene.add(root,sun,new T.AmbientLight(0xffffff,0.62),new T.HemisphereLight(0x9db8d8,0x30281c,0.5));
  const span=data.size*data.metersPerPixel;
  const overview=frame(span,data.waterZ);
  const thumbnail=frame(span,data.waterZ,plateauHeight(data));
  const {cam,bottom,area} = thumbnail;
  const {sample,surface,sides} = terrain(data,tex,overview.bottom);
  const water = createMapWater(data,tex.height,tex.foam);
  const trees = nativeTreeAssets(data.forestModels,
    await Promise.all(data.forestModels.map(m=>pixels(m.diffusePngBase64))),renderer);
  const forest = createVegetation(data,tex.ground,roadPreviewMask(tex.ground.data,data.size),sample,trees);
  const roads = citiesOnly || editor ? new T.Group() : createNativeRoads(data,await roadTextures(data.roadAssets),sample);
  root.add(surface,sides,water.mesh,forest,roads);
  console.log("forest batches",forest.children.length,"road batches",roads.children.length);
  if (!citiesOnly && !editor && !roads.children.length) throw Error("Missing road geometry");
  const out = document.createElement("canvas");
  out.width=width; out.height=height;
  const ctx=out.getContext("2d",{willReadFrequently:true});
  ctx.imageSmoothingQuality="high";
  const result={};
  const passes=citiesOnly ? [] : artworkOnly || editor ? ["viewer-artwork"] : ["viewer","viewer-legend","viewer-artwork"];
  for (const name of passes) {
    roads.visible = name === "viewer";
    if(name==="viewer-artwork") artwork(scene,sun,sides,water,data,bottom,surface,forest);
    const camera=name==="viewer-artwork" ? cam : overview.cam;
    renderer.render(scene,camera);
    const full = document.createElement("canvas");
    full.width=width*scale; full.height=height*scale;
    const pass=full.getContext("2d");
    pass.drawImage(renderer.domElement,0,0);
    pass.scale(scale,scale);
    if (!roads.visible) legend(pass,data.legend,camera,sample,data.waterZ,name==="viewer-artwork");
    ctx.clearRect(0,0,width,height);
    if(name==="viewer-artwork") baseShadow(ctx,thumbnail);
    ctx.drawImage(full,0,0,width,height);
    const rgba=ctx.getImageData(0,0,width,height).data;
    let yellow=0,white=0,opaque=0;
    for (let i=0;i<rgba.length;i+=4) {
      if (rgba[i+3]<250) continue;
      opaque++;
      if (rgba[i]>230 && rgba[i+1]>205 && rgba[i+2]<65) yellow++;
      if (rgba[i]>239 && rgba[i+1]>239 && rgba[i+2]>239) white++;
    }
    console.log(name,{opaque,yellow,white});
    if (!opaque || (!editor && (Math.abs(opaque-area)>0.08*area || rgba[3]))) throw Error("Invalid silhouette");
    if (!editor && !roads.visible && ((data.legend.some(p=>!p.rail) && yellow<300)
      || (data.legend.some(p=>p.rail) && white<100))) throw Error("Missing legend");
    result[name]=out.toDataURL();
  }
  if(citiesOnly) artwork(scene,sun,sides,water,data,bottom,surface,forest);
  if(!artworkOnly) Object.assign(result,cityZooms(renderer,scene,root,data,{surface,sides,forest,water,sample}));
  return result;
}
