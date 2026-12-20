/** @file Render individual launcher plots from the same world-space map as the overview. */
import * as T from "three";
import { mapToScene } from "@/components/map/map-coordinates";
import { baseShadow, section, terrainGrid } from "./iso-geometry.js";

// Measured from the Cape Trinity launcher Zoom images at native resolution.
const width=350, height=245, halfWidth=157, halfDepth=92, baseY=123, scale=3;

/** @summary Match the plot UID, never the source array order. Keep fractional grid offsets. */
function plot(data,site) {
  const sources=data.staticLayers.sources.filter(s=>s.site===site);
  if(sources.length!==1 || !sources[0].bounds) throw Error("Missing or ambiguous plot "+site);
  const [left,top,right,bottom]=sources[0].bounds;
  const span=right-left, [x0,y0]=data.originWorld, extent=data.size*data.metersPerPixel;
  if(![left,top,right,bottom].every(Number.isFinite) || span<=0 || span!==bottom-top
    || span%data.metersPerPixel || left<x0 || top<y0 || right>x0+extent || bottom>y0+extent)
    throw Error("Invalid plot bounds "+site);
  return {left,top,right,bottom,span,x:left+span/2,y:top+span/2};
}

/** @summary Preserve the stock footprint on elevated and coastal plots.
 * Limit the projected relief to the clearance above the rear corner.
 * Only the camera projection changes, leaving world-space water, vegetation,
 * texture coordinates and lighting on the original height field.
 */
function cityFrame({span,x,y},positions,sea) {
  const sin=halfDepth/halfWidth, cos=Math.sqrt(1-sin*sin);
  const meters=span*Math.SQRT2/(2*halfWidth);
  let datum=Infinity, high=-Infinity;
  for(let i=0;i<positions.count;i++){
    const z=Math.max(sea,positions.getY(i));
    datum=Math.min(datum,z);
    high=Math.max(high,z);
  }
  const relief=Math.min(1,8*meters/(cos*Math.max(1,high-datum)));
  const bottom=datum-19*meters/(cos*relief);
  const camera=new T.OrthographicCamera(-width*meters/2,width*meters/2,baseY*meters,(baseY-height)*meters,1,6*span);
  const target=mapToScene(x,y,bottom);
  camera.position.copy(target).addScaledVector(new T.Vector3(-cos/Math.SQRT2,sin,cos/Math.SQRT2),3*span);
  camera.lookAt(target);
  camera.updateMatrixWorld();
  if(relief<1) {
    const vertical=new T.Matrix4().makeScale(1,relief,1).setPosition(0,bottom*(1-relief),0);
    camera.projectionMatrix.multiply(camera.matrixWorldInverse).multiply(vertical).multiply(camera.matrixWorld);
    camera.projectionMatrixInverse.copy(camera.projectionMatrix).invert();
  }
  return {camera,bottom,datum,halfWidth,halfDepth};
}

/** @summary Copy trees rooted in the plot while sharing viewer models and materials.
 * Use the detailed LOD at city scale and retain any regional crown tint.
 */
function cityTrees(forest,{left,top,right,bottom}) {
  const group=new T.Group(), matrix=new T.Matrix4(), tint=new T.Color();
  for(const tile of forest.children) {
    if(!tile.isLOD) continue;
    const near=tile.levels[0].object, far=tile.levels.at(-1).object;
    near.traverse(source=>{
      if(!source.isInstancedMesh) return;
      const ids=[];
      for(let i=0;i<source.count;i++) {
        source.getMatrixAt(i,matrix);
        const x=tile.position.x+matrix.elements[12], y=tile.position.z+matrix.elements[14];
        if(x>=left && x<right && y>=top && y<bottom) ids.push(i);
      }
      if(!ids.length) return;
      const mesh=new T.InstancedMesh(source.geometry,source.material,ids.length);
      mesh.position.copy(tile.position);
      const colors=source.instanceColor ? source : far.instanceMatrix===source.instanceMatrix ? far : null;
      ids.forEach((id,i)=>{
        source.getMatrixAt(id,matrix);
        mesh.setMatrixAt(i,matrix);
        if(colors?.instanceColor) {
          colors.getColorAt(id,tint);
          mesh.setColorAt(i,tint);
        }
      });
      group.add(mesh);
    });
  }
  return group;
}

/** @summary Replace region geometry after its last draw. World texture coordinates
 * remain unchanged. The plot water plane clips the water at the same four edges.
 */
export function cityZooms(renderer,scene,root,data,{surface,sides,forest,water,sample}) {
  const canvas=document.createElement("canvas");
  canvas.width=width;
  canvas.height=height;
  const ctx=canvas.getContext("2d",{willReadFrequently:true});
  ctx.imageSmoothingQuality="high";
  renderer.setSize(width*scale,height*scale);
  root.remove(surface,sides,forest);
  for(const material of [surface.material,water.mesh.material]) {
    material.defines.ISO_CITY=true;
    material.needsUpdate=true;
  }
  const results={};
  for(const {site} of data.staticLayers.cities) {
    const bounds=plot(data,site);
    const {x,y,span}=bounds;
    const {geo,skirt}=terrainGrid(data,sample,data.waterZ,span,x,y);
    const frame=cityFrame(bounds,geo.attributes.position,data.waterZ);
    // The thin Zoom cut may sit above the seafloor. Clip the visible mesh
    // only, retaining the original bathymetry in the water depth texture.
    const positions=geo.attributes.position;
    for(let i=0;i<positions.count;i++) {
      if(positions.getY(i)<frame.bottom) positions.setY(i,frame.bottom);
    }
    const land=new T.Mesh(geo,surface.material), cut=new T.Mesh(skirt,sides.material);
    section(cut,frame.datum,frame.bottom);
    const trees=cityTrees(forest,bounds);
    water.mesh.position.set(x,data.waterZ,y);
    const ratio=span/(data.size*data.metersPerPixel);
    water.mesh.scale.set(ratio,ratio,1);
    root.add(land,cut,trees);
    renderer.render(scene,frame.camera);
    ctx.clearRect(0,0,width,height);
    baseShadow(ctx,frame,baseY,true);
    ctx.drawImage(renderer.domElement,0,0,width,height);
    const key=data.staticLayers.template+"_"+site+"_Zoom";
    const pixels=ctx.getImageData(0,0,width,height).data;
    let opaque=0;
    for(let i=3;i<pixels.length;i+=4) {
      if(pixels[i]<=248) continue;
      if(i>=4*width*(baseY+halfDepth+1)) throw Error("Geometry below city cut "+key);
      opaque++;
    }
    if(opaque<2*frame.halfWidth*frame.halfDepth || pixels[3] || results[key])
      throw Error("Invalid city silhouette or duplicate "+key);
    results[key]=canvas.toDataURL();
    root.remove(land,cut,trees);
    for(const mesh of trees.children) mesh.dispose();
    geo.dispose();
    skirt.dispose();
    cut.material.dispose();
  }
  return results;
}
