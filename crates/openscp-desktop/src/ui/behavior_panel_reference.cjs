// Offline parity test. Use node on the original panel editor's TypeScript;
// no game code, Node runtime, or generated preview page is bundled.
const ts = require("typescript");
const fs = require("node:fs");
const path = require("node:path");
const root = path.resolve(__dirname, "../../../..");
const src = path.join(root, "src/pages/studio/components/asset/panel-editor");
const out = path.join(root, "tmp/studio-panel-parity-20261230");
const library = JSON.parse(fs.readFileSync(path.join(out, "library.json"), "utf8"));
const urls = new Map(library.resources.map((row,i)=>[row.path, "/res/"+i]));
const modules = new Map();
function compile(name) {
    if (modules.has(name)) return modules.get(name);
    const exports = {};
    const code = ts.transpileModule(fs.readFileSync(path.join(src,name+".ts"),"utf8"), {
        compilerOptions:{target:ts.ScriptTarget.ES2022, module:ts.ModuleKind.CommonJS, esModuleInterop:true}
    }).outputText;
    const load = id=>{
        if (id.endsWith("?raw")) return fs.readFileSync(path.join(src,id.slice(0,-4)),"utf8");
        if (id.startsWith("@/")) return require(path.join(root,"src",id.slice(2)));
        if (id==="@tauri-apps/api/core") return {convertFileSrc:p=>urls.get(p)};
        if (id.startsWith("./")) return compile(id.slice(2));
        if (id==="typescript") return ts;
        throw Error(id);
    };
    Function("exports","require",code)(exports,load);
    modules.set(name,exports);
    return exports;
}
const {previewDocument} = compile("previewDocument");
const {extractBindings,extractServiceBindings}=compile("extractBindings");
const {resolvePanelItems,nameHash,popupIds}=compile("model");
const write = (name,s) => fs.writeFileSync(path.join(out,name),s);
write("original.html",previewDocument(library));
write("original-game.js",extractBindings(library.gameScript));
if(library.serviceScript)write("original-service.js",extractServiceBindings(library.serviceScript,library.serviceConstants));
// Execute the actual send() code in PanelCanvas.vue with a recording iframe.
const vue=fs.readFileSync(path.join(src,"PanelCanvas.vue"),"utf8");
const selection = vue.slice(vue.indexOf("const previewItems="),vue.indexOf("const overlays=")) +
    vue.slice(vue.indexOf("function send()"),vue.indexOf("function fit()"));
const send=ts.transpileModule(selection+"\nfusionStage.value=stage;send();",{
    compilerOptions:{target:ts.ScriptTarget.ES2022}
}).outputText;
function scenario({ids,mode="click",stage="ready",closed=false,hasAnnexes=false,power=true,locale="en-US",requiresControlNet=true,missingFeedback="hide"}) {
    const schema={...library.schema,hover:[],click:[],[mode]:ids,power,missingFeedback};
    let oracle;
    const frame={value:{contentWindow:{postMessage:message=>oracle=message}}};
    const title="OpenSCP & Studio <Park>";
    const props={mode,schema,library,title,requiresControlNet,closed,hasAnnexes};
    Function("props","resolvePanelItems","nameHash","popupIds","stage","locale","frame","ready","computed","shallowRef",
        "let revision=0;\n"+send)(props,resolvePanelItems,nameHash,popupIds,stage,{value:locale},frame,{value:true},
            f=>({get value(){return f()}}),v=>({value:v}));
    if(!oracle)throw Error("missing PanelCanvas.send");
    return {schema,mode,title,stage,closed,hasAnnexes,locale,requiresControlNet,oracle};
}
const cases=[
    {ids:[]},{ids:["maintenance"]},
    {ids:["maintenance","feedback","park-hours","park-visitors-title","park-visitors"],hasAnnexes:true,locale:"zh-CN"},
    {ids:["park-feedback","park-hours","park-visitors"],mode:"hover",power:false},
    {ids:["maintenance","feedback","park-hours","park-visitors-title","park-visitors"],closed:true},
    {ids:["residents","residence-feedback","land-value-residential","density-happiness","residential-happiness-reasons"]},
    {ids:["workers-by-wealth","mall-average-shoppers","tower-business-profit","profit-index"]},
    {ids:["shoppers","hotel-occupancy","hotel-guests","tourists","tourism-profit","tourism-revenue"]},
    {ids:["casino-gamblers","casino-revenue","profit"]},
    {ids:["education-feedback","education-hours","students","workers"],missingFeedback:"native"},
    {ids:["maintenance","feedback","controlnet-workers","controlnet-production"]},
    ...["ready","charging","running"].map((stage,i)=>({ids:["maintenance","feedback","fusion-generation","fusion-charge","fusion-controlnet"],stage,requiresControlNet:i!==1})),
    ...library.components.map(({id})=>({ids:[id]}))
].map(scenario);
write("cases.json",JSON.stringify(cases));
console.log(cases.length,"panel scenarios",library.resources.length,"source resources");
