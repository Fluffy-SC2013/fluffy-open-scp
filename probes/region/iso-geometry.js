/** @file Shared terrain geometry, cut faces and footprint for overview and city artwork. */
import * as T from "three";
import { createTerrainSkirtGeometry } from "@/components/map/terrain-skirt";

/** @summary Only the footprint casts a contact shadow. Keep the opaque
 * source off canvas so it cannot produce a black rim at the cut edge.
 */
export function baseShadow(ctx,{halfWidth,halfDepth},y=414,city=false) {
  const width=ctx.canvas.width, x=-width/2;
  ctx.save();
  ctx.shadowOffsetX=width;
  // The smaller stock footprint has a longer shadow at the same resolution.
  ctx.shadowOffsetY=city ? 12 : halfWidth<=254 ? 9 : 6;
  ctx.shadowColor=city ? "rgba(0,0,0,0.66)" : "rgba(0,0,0,0.46)";
  ctx.shadowBlur=17;
  ctx.beginPath();
  ctx.moveTo(x-halfWidth,y);
  ctx.lineTo(x,y-halfDepth);
  ctx.lineTo(x+halfWidth,y);
  ctx.lineTo(x,y+halfDepth);
  ctx.closePath();
  ctx.fill();
  ctx.restore();
}

/** @summary Estimate sky visibility and low-angle sunlight from the height
 * horizon. Sample in map space so slopes shade their neighbours independently
 * of the screen resolution. Positive curvature exposes the crest of a ridge.
 */
function relief(sample,x,y,z,step) {
  let blocked=0, crest=0, horizon=0;
  for (const distance of [2*step,6*step,16*step]) {
    const east=(sample(x+distance,y)-z)/distance;
    const west=(sample(x-distance,y)-z)/distance;
    const north=(sample(x,y+distance)-z)/distance;
    const south=(sample(x,y-distance)-z)/distance;
    const curvature=(east+west+north+south)*0.25;
    blocked+=Math.max(0,curvature);
    crest+=Math.max(0,-curvature);
    horizon=Math.max(horizon,(sample(x+distance,y-distance)-z)/(distance*Math.SQRT2));
  }
  const shade=T.MathUtils.smoothstep(horizon,0.42,1.30);
  return T.MathUtils.clamp((1+0.65*crest)/(1+blocked*1.35)*(1-0.60*shade),0.22,1.48);
}

/** @summary Distance to the nearest submerged sample in metres. Two chamfer
 * passes keep a low, flat inland plain from turning into one large beach.
 */
function shoreDistance(position,side,sea,step) {
  const field=new Float32Array(position.count);
  for(let i=0;i<field.length;i++) field[i]=position.getY(i)<=sea ? 0 : side*step*2;
  for(const direction of [1,-1]) {
    for(let k=0;k<field.length;k++) {
      const i=direction===1 ? k : field.length-1-k;
      const row=i-direction*side, col=i%side;
      if(col>0) field[i]=Math.min(field[i],field[i-1]+step);
      if(col<side-1) field[i]=Math.min(field[i],field[i+1]+step);
      if(row<0 || row>=field.length) continue;
      field[i]=Math.min(field[i],field[row]+step);
      if(col>0) field[i]=Math.min(field[i],field[row-1]+step*Math.SQRT2);
      if(col<side-1) field[i]=Math.min(field[i],field[row+1]+step*Math.SQRT2);
    }
  }
  return new T.BufferAttribute(field,1);
}

/** @summary Sample an exact square in map coordinates, including both far edges. */
export function terrainGrid(data,sample,bottom,span,xCenter=0,yCenter=0) {
  const step=data.metersPerPixel, size=span/step;
  const geo = new T.PlaneGeometry(span, span, size, size).rotateX(-Math.PI/2);
  if(xCenter || yCenter) geo.translate(xCenter,0,yCenter);
  const {position, normal} = geo.attributes;
  const exposure=new Float32Array(position.count);
  for (let i=0; i<position.count; i++) {
    const x = position.getX(i), y = position.getZ(i);
    const z=sample(x,y);
    position.setY(i,z);
    exposure[i]=relief(sample,x,y,z,step);
    const n = new T.Vector3(sample(x-step,y)-sample(x+step,y),2*step,sample(x,y-step)-sample(x,y+step)).normalize();
    normal.setXYZ(i,n.x,n.y,n.z);
  }
  geo.setAttribute("exposure",new T.BufferAttribute(exposure,1));
  if(data.biome!=="desert" && data.biome!=="tropical")
    geo.setAttribute("shore",shoreDistance(position,size+1,data.waterZ,step));
  const skirt = createTerrainSkirtGeometry(position.array,size+1,
    {north:true,south:true,east:true,west:true},bottom);
  return {geo,skirt};
}

/** @summary Shade the viewer skirt with sediment layers measured below the bed.
 * The upper vertices extend to sea level where the height field is submerged.
 */
export function section(sides, sea, bottom) {
  const geo=sides.geometry, pos=geo.attributes.position;
  const bed=new Float32Array(pos.count);
  for(let i=0;i<pos.count;i+=2) {
    bed[i]=bed[i+1]=pos.getY(i);
    pos.setY(i,Math.max(sea,bed[i]));
    pos.setY(i+1,bottom);
  }
  pos.needsUpdate=true;
  geo.setAttribute("bed",new T.BufferAttribute(bed,1));
  sides.material=new T.ShaderMaterial({
    uniforms:{sea:{value:sea}, thickness:{value:sea-bottom}},
    vertexShader:`
      attribute float bed;
      varying vec3 local;
      varying float surface,light;
      void main() {
        local=position;
        surface=bed;
        light=normal.z< -0.5 ? 1.0:0.76;
        gl_Position=projectionMatrix*modelViewMatrix*vec4(position,1.0);
      }`,
    fragmentShader:`
      uniform float sea, thickness;
      varying float surface,light;
      varying vec3 local;
      void main() {
        float along=local.x-local.z;
        float depth=(sea-local.y)/thickness;
        float cut=clamp((sea-surface)/thickness,0.,1.);
        float bed=0.48*(1.-exp(-cut*4.5));
        float folds=sin(along/777.)*0.024+sin(along/235.)*0.012+sin(along/84.)*0.004;
        // The sediment starts at the land surface above sea level, or at
        // the submerged bed. Never classify exposed rock as water.
        float layer=depth-bed+max(0.,surface-sea)/thickness;
        // Independent, ordered horizons taper out along the cut. Deeper
        // deposits follow the erosion profile less than the topsoil does.
        float cap=max(0.012,0.07+folds+0.052*sin(along/525.));
        float clay=cap+max(0.,0.048+0.054*cos(along/360.)-0.034*sin(along/916.));
        float shale=clay+max(0.,0.075+0.082*sin(along/655.)+0.056*cos(along/197.));
        float base=shale+max(0.,0.12+0.15*sin(along/1130.)-folds);
        vec3 soil=vec3(0.55,0.455,0.30)*(1.02-0.18*smoothstep(0.3,1.,depth));
        soil*=1.19-0.16*smoothstep(cap,cap+0.014,layer)
          -0.14*smoothstep(shale,shale+0.014,layer)+0.11*smoothstep(base,base+0.02,layer);
        soil=mix(soil,vec3(0.54,0.49,0.44),0.74*
          (smoothstep(clay,clay+0.012,layer)-smoothstep(shale,shale+0.012,layer)));
        vec3 water=mix(vec3(0.37,0.66,0.85),vec3(0.14,0.32,0.49),smoothstep(0.,0.22,depth));
        gl_FragColor=vec4((depth>=0. && depth<bed ? water : soil)*light,1.0);
      }`,
  });
}
