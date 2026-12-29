//! Render the real desktop routes against a fresh database under project tmp.
//! Only compiled into debug builds with the opt-in shell-smoke feature.
use super::*;
use special::road::RoadAction;
fn isolated() -> (Arc<Services>, PathBuf) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!(
        "../../tmp/shell-smoke-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let docs = path.join("writing");
    std::fs::create_dir_all(&docs).unwrap();
    let store = sc_store::Store::open(path.join("openscp.db")).unwrap();
    store.set_workspace_config(&docs.to_string_lossy()).unwrap();
    drop(store);
    let app = Services::open(service::Paths {
        local: path.clone(),
        roaming: path.clone(),
        resources: path,
    })
    .unwrap();
    (Arc::new(app), docs)
}
impl Studio {
    pub(crate) fn smoke_shell(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.smoke = true;
        self.shell_test = true;
        let (app, root) = isolated();
        self.shell.services = Some(app);
        #[cfg(windows)]
        if std::env::var_os("OPENSCP_DOCUMENT_SMOKE").is_some() {
            self.document_window(&root, w, cx);
            return;
        }
        self.go(Page::Overview, w, cx);
        #[cfg(windows)]
        if std::env::var_os("OPENSCP_WINDOW_SMOKE").is_some(){
            self.check_window(w,cx);
            return;
        }
        cx.spawn_in(w, async move |this, cx| {
            let mut step = 0;
            let review=std::env::var("OPENSCP_SMOKE_REVIEW").unwrap_or_default();
            let mut reviewed=std::collections::HashSet::new();
            for _ in 0..1200 {
                if (review.split(',').any(|n|n.parse::<usize>().ok()==Some(step)) || (review=="1"&&step==34)) && reviewed.insert(step){
                    eprintln!("Review frame {step}");
                    cx.background_executor()
                        .timer(Duration::from_secs(12))
                        .await;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(120))
                    .await;
                let done = this
                    .update_in(cx, |s, w, cx| {
                        if s.busy || s.shell.working || s.shell.analysis.scanning || s.shell.desk.pending.is_some() {
                            return false;
                        }
                        // A completed camera read or save schedules the new form
                        // for mount in Render. Never inspect the previous controls.
                        if s.shell.camera.awaiting_form() {
                            cx.notify();
                            return false;
                        }
                        // The asynchronous request can finish in the same tick,
                        // before GPUI has painted the newly installed document.
                        if matches!(step, 127 | 128 | 133 | 137 | 148 | 154 | 156 | 158 | 167 | 170 | 174 | 183 | 190 | 195) && s.failed.is_none() && s.viewport.is_none() {
                            cx.notify();
                            return false;
                        }
                        if matches!(step,141..=145) && s.failed.is_none() && !s.variant_mounted(){
                            cx.notify();
                            return false;
                        }
                        if step != 11 {
                            assert!(s.failed.is_none(), "step {step}: {:?}", s.failed)
                        }
                        eprintln!("GPUI {step} {}", s.shell.page.title(s.language));
                        match step {
                            0 => s.go(Page::Docs, w, cx),
                            1 => {
                                s.shell.name = field(w, cx, "原生测试.md");
                                s.create_entry(false, cx)
                            }
                            2 => {
                                s.shell
                                    .buffer
                                    .as_ref()
                                    .unwrap()
                                    .input
                                    .update(cx, |v, cx| v.set_value("中文 · English", w, cx));
                                assert!(s.shell.text_changed(cx));
                                s.save_text(cx)
                            }
                            3 => {
                                assert!(!s.shell.text_changed(cx));
                                s.shell.name = field(w, cx, "已保存.md");
                                s.organize_doc(true, cx)
                            }
                            4 => s.go(Page::Settings, w, cx),
                            5 => {
                                s.change_language(cx);
                                assert!(s.language.0);
                                s.theme(true, w, cx)
                            }
                            6 => s.go(Page::Projects, w, cx),
                            7 => {
                                s.shell.target = field(w, cx, "回归地图");
                                s.shell.project.kind = 1;
                                s.create_project(cx)
                            }
                            8 => {
                                assert_eq!(s.shell.page, Page::Files);
                                assert!(s.shell.project.map);
                                s.go(Page::Actions, w, cx)
                            }
                            9 => {
                                s.change_language(cx);
                                s.theme(false, w, cx);
                                assert!(!s.language.0)
                            }
                            10 => {
                                let folder = s
                                    .shell
                                    .project
                                    .selected
                                    .as_ref()
                                    .unwrap()
                                    .folder_path
                                    .as_ref()
                                    .unwrap();
                                let path = PathBuf::from(folder);
                                assert!(
                                    std::fs::canonicalize(&path).unwrap().starts_with(
                                        std::fs::canonicalize(
                                            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                                                .join("../../tmp")
                                        )
                                        .unwrap()
                                    )
                                );
                                std::fs::write(path.join("package.json"), "{").unwrap();
                                s.build_project(cx)
                            }
                            11 => {
                                assert!(s.failed.is_some());
                                assert!(matches!(
                                    s.shell.project.jobs[0].status,
                                    BuildJobStatus::Failed
                                ));
                                s.go(Page::Packages, w, cx)
                            }
                            12 => s.browse(std::env::var("OPENSCP_DESKTOP_GRAPHICS").unwrap(), cx),
                            13 => s.page_resources(0, Some(0x2f4e681c), cx),
                            14 => {
                                let t = s.shell.browser.current.as_ref().unwrap().resources.items
                                    [0]
                                .tgi
                                .clone();
                                s.inspect(t, 0, false, cx)
                            }
                            15 => {
                                assert!(!s.shell.browser.hex.as_ref().unwrap().bytes.is_empty());
                                s.note(cx)
                            }
                            16 => s.save_text(cx),
                            17 => {
                                assert!(!s.shell.text_changed(cx));
                                s.go(Page::Packages, w, cx)
                            }
                            18 => s.close_browser(cx),
                            19 => s.go(Page::Activity, w, cx),
                            20 => s.go(Page::Editor, w, cx),
                            21 => s.go(Page::Knowledge, w, cx),
                            22 => {
                                s.change_language(cx);
                                s.go(Page::Knowledge, w, cx)
                            }
                            23 => s.go(Page::Distribution, w, cx),
                            24 => s.go(Page::Feedback, w, cx),
                            25 => s.go(Page::Camera, w, cx),
                            26 => {
                                s.shell.target = field(w, cx, "相机测试");
                                s.shell.project.kind = 5;
                                s.create_project(cx)
                            }
                            27 => {
                                assert!(s.shell.project.camera);
                                s.open_camera_project(w, cx)
                            }
                            28 => s.read_camera(
                                PathBuf::from(std::env::var("OPENSCP_DESKTOP_GRAPHICS").unwrap())
                                    .with_file_name("SimCity_App.package")
                                    .display()
                                    .to_string(),
                                cx,
                            ),
                            29 => {
                                s.shell.camera.smoke_edit(w, cx);
                                assert!(s.shell.camera.changed(cx));
                                s.save_camera(cx)
                            }
                            30 => {
                                assert!(!s.shell.camera.changed(cx));
                                s.go(Page::Actions, w, cx)
                            }
                            31 => s.build_project(cx),
                            32 => {
                                if s.shell.project.jobs.iter().any(|j| {
                                    matches!(
                                        j.status,
                                        BuildJobStatus::Queued | BuildJobStatus::Running
                                    )
                                }) {
                                    return false;
                                }
                                assert!(
                                    matches!(
                                        s.shell.project.jobs[0].status,
                                        BuildJobStatus::Finished
                                    ),
                                    "{:?}",
                                    s.shell.project.jobs[0].error
                                );
                                s.go(Page::Overview, w, cx)
                            }

                            33=>{
                                if s.shell.dashboard.scanning{return false}
                                assert!(s.shell.dashboard.stats.as_ref().unwrap().totals.entry_count>0);
                                assert!(s.language.0);s.change_language(cx);s.theme(true,w,cx);
                            }
                            34=>s.show_search(w,cx),
                            35=>{
                                assert_eq!(s.shell.navigation.back,Page::Overview);assert!(!s.shell.desk.projects.is_empty());
                                s.shell.navigation.query.update(cx,|v,cx|v.set_value("raster",w,cx));
                            }
                            36=>s.go(Page::Rendering,w,cx),
                            37=>{assert_eq!(s.shell.support.topic,1);s.go(Page::Engine,w,cx)}
                            38=>{assert_eq!(s.shell.support.topic,2);s.go(Page::Runtime,w,cx)}
                            39=>{
                                let file=root.join("test.jsonl");
                                std::fs::write(&file,"{\"event\":\"raw\"}\nplain error\n").unwrap();
                                s.open_log(file,cx)
                            }
                            40=>{
                                assert_eq!(s.shell.analysis.log.as_ref().unwrap().1.len(),2);
                                s.go(Page::Maps,w,cx)
                            }
                            41=>s.go(Page::Raster,w,cx),
                            42=>{
                                let doc=document::Document::texture("test".into(),8,8,vec![255;256]).unwrap();
                                s.editor=Some(Editor::new(doc));
                                s.shell.tools.instance=field(w,cx,"000000ef");
                                s.write_raster(root.join("a.package"),cx);
                            }
                            43=>{
                                assert!(s.saved);
                                std::fs::copy(root.join("a.package"),root.join("b.package")).unwrap();
                                s.browse(root.join("a.package").display().to_string(),cx)
                            }
                            44=>{
                                let v=s.shell.browser.current.as_ref().unwrap();
                                let doc=document::entry(&s.shell.services.as_ref().unwrap().package(v.package.package_id).unwrap(),0).unwrap();
                                assert_eq!(doc.raster_id.unwrap().instance,0xef);
                                assert!(matches!(doc.content,Content::Texture(bytes) if bytes==vec![255;256]));
                                s.go(Page::Overrides,w,cx)
                            }
                            45=>{
                                s.shell.analysis.game.update(cx,|input,cx|input.set_value(root.display().to_string(),w,cx));
                                s.scan_overrides(cx)
                            }
                            46=>{
                                let report=s.shell.analysis.report.as_ref().unwrap();
                                assert!(report.conflicts.iter().any(|v|v.instance_id==0xef&&v.chain.len()==2&&v.chain.last().unwrap().wins));
                                s.change_language(cx);
                                assert_eq!(Page::Overrides.title(s.language),"Override detection");
                            }
                            47=>{s.change_language(cx);s.go(Page::Overview,w,cx)}
                            48=>{
                                use sc_properties::{Property,PropertyFile,PropType,PropertyEncoding,Kind,Value};
                                let data=PropertyFile{claimed_count:2,values:vec![
                                    Property{hash:1,prop_type:PropType::UInt32,kind:Kind::Scalar(Value::UInt32(7)),encoding:PropertyEncoding::default()},
                                    Property{hash:2,prop_type:PropType::Bool,kind:Kind::Scalar(Value::Bool(true)),encoding:PropertyEncoding::default()}
                                ]}.encode_canonical().unwrap();
                                let tgi=dbpf::ResourceId{type_id:sc_properties::PROPERTY_RESOURCE_TYPE,group:123,instance:543};
                                let package=dbpf::write_uncompressed_overlay(&[dbpf::OverlayEntry::new(tgi,data)]).unwrap();
                                let source=root.join("source.package");
                                std::fs::write(&source,package).unwrap();
                                s.browse(source.display().to_string(),cx)
                            }
                            49=>{
                                let v=&s.shell.browser.current.as_ref().unwrap().resources.items[0];
                                s.inspect(v.tgi.clone(),0,true,cx)
                            }
                            50=>s.edit_properties(w,cx),
                            51=>s.edit_row(0,w,cx),
                            52=>{
                                s.smoke_property_input("42",w,cx);
                                assert!(s.shell.browser.property_changed(cx));
                                s.edit_row(1,w,cx)
                            }
                            53=>s.write_properties(root.join("export.package"),cx),
                            54=>{
                                assert!(s.saved);
                                for (name,target) in [("source.package",7),("export.package",42)]{
                                    let f=dbpf::Package::open(root.join(name)).unwrap();
                                    let data=f.read(&f.entries()[0]).unwrap();
                                    let file=sc_properties::PropertyFile::parse(&data).unwrap();
                                    assert_eq!(file.get(1).unwrap().scalar(),Some(&sc_properties::Value::UInt32(target)));
                                    assert_eq!(file.get(2).unwrap().scalar(),Some(&sc_properties::Value::Bool(true)));
                                }
                            }
                            55=>s.browse(root.join("a.package").display().to_string(),cx),
                            56=>{
                                let v=&s.shell.browser.current.as_ref().unwrap().resources.items[0];
                                s.inspect(v.tgi.clone(),0,false,cx)
                            }
                            57=>{
        let hex=s.shell.browser.hex.as_ref().unwrap();
        assert_eq!(hex.total_length,hex.bytes.len() as u64);
        assert!(hex.bytes.len()<package::RESOURCE_BYTES_MAX);
        s.preview_resource(false,Some(rw4::raster::RasterView::Quantized),cx)
    }
                            58=>s.preview_resource(false,Some(rw4::raster::RasterView::Alpha),cx),
                            59=>s.close_browser(cx),
                            60=>{
                                s.shell.target=field(w,cx,"Native assets");
                                s.shell.description=field(w,cx,"GPUI");
                                s.shell.author=field(w,cx,"Author");
                                s.shell.project.kind=0;
                                s.create_project(cx)
                            }
                            61=>s.go(Page::Workflow,w,cx),
                            62=>{
                                let g=&s.shell.flow.doc.as_ref().unwrap().graph;
                                let i=g.nodes.iter().position(|n|n.kind=="building-asset").unwrap();
                                s.choose_flow_node(i,cx)
                            }
                            63=>{
                                let g=&s.shell.flow.doc.as_ref().unwrap().graph;
                                let target=g.nodes[s.shell.flow.selected].id.clone();
                                s.flow_link("texture-input-1",&target,Some(4),true,cx)
                            }
                            64=>{
                                let g=&s.shell.flow.doc.as_ref().unwrap().graph;
                                assert_eq!(s.shell.flow.form.value["slot4"],"texture-input-1");
                                let i=g.nodes.iter().position(|n|n.kind=="output").unwrap();
                                s.choose_flow_node(i,cx)
                            }
                            65=>s.shell.flow.form.select("/file".into(),w,cx,s.language).unwrap(),
                            66=>{
                                s.shell.flow.form.set_text("out.package",w,cx);
                                assert!(s.shell.other_changed(cx));
                                s.save_flow(cx)
                            }
                            67=>{
                                assert_eq!(s.shell.flow.form.value["file"],"out.package");
                                assert!(!s.shell.flow.changed(cx));
                                s.shell.target=field(w,cx,"Native world");
                                s.shell.project.kind=1;
                                s.create_project(cx)
                            }
                            68=>s.go(Page::Workflow,w,cx),
                            69=>s.initialize_flow("half-coast",cx),
                            70=>s.show_artwork(cx),
                            71=>{
                                let file=root.join("cover.png");
                                ::image::RgbaImage::from_pixel(800,600,::image::Rgba([54,132,79,255])).save(&file).unwrap();
                                s.start_crop(0,file,cx)
                            }
                            72=>s.finish_crop(cx),
                            73=>s.save_flow(cx),
                            74=>{
                                assert!(s.shell.flow.form.value["images"]["thumb"].as_str().unwrap().ends_with(".png"));
                                s.change_language(cx);
                                s.show_artwork(cx)
                            }
                            75=>s.change_language(cx),
                            76=>s.open_cities(cx),
                            77=>{
                                let form=&mut s.shell.flow.cities.as_mut().unwrap().form;
                                form.select("/nameZh".to_owned(),w,cx,s.language).unwrap();
                                form.set_text("测试地区",w,cx);
                                s.save_flow(cx)
                            }
                            78=>{
                                assert_eq!(s.shell.flow.cities.as_ref().unwrap().form.value["nameZh"],"测试地区");
                                s.change_language(cx)
                            }
                            79=>{s.change_language(cx);s.load_flow(cx)}
                            80=>s.open_cities(cx),
                            81=>assert_eq!(s.shell.flow.cities.as_ref().unwrap().form.value["nameZh"],"测试地区"),
                            82=>{
                                let dir=PathBuf::from(std::env::var("OPENSCP_DESKTOP_GRAPHICS").unwrap());
                                let path=dir.parent().unwrap().to_string_lossy().to_string();
                                s.service(cx,move|a|a.block_on(settings_set_game_directory(&a.state,GameDirectoryRequest{path})),|_,_,_|{})
                            }
                            83=>{
                                s.shell.target=field(w,cx,"Native roads");
                                s.shell.project.kind=2;
                                s.create_project(cx)
                            }
                            84=>s.go(Page::Workflow,w,cx),
                            85=>s.road(RoadAction::Create(0,false),cx),
                            86=>s.road(RoadAction::Recipe(1),cx),
                            87=>s.road(RoadAction::Width(0.1),cx),
                            88=>s.road(RoadAction::Mirror(true),cx),
                            89=>s.road(RoadAction::Create(1,true),cx),
                            90=>s.shell.flow.special.as_mut().unwrap().form.select("/unitCost".into(),w,cx,s.language).unwrap(),
                            91=>{
                                s.shell.flow.special.as_ref().unwrap().form.set_text("12.5",w,cx);
                                s.save_flow(cx)
                            }
                            92=>{
                                let v=&s.shell.flow.special.as_ref().unwrap().form.value;
                                assert_eq!(v["unitCost"],12.5);
                                assert_eq!(v["width"],3.1);
                                s.load_flow(cx)
                            }
                            93=>{
                                assert_eq!(s.shell.flow.special.as_ref().unwrap().form.value["unitCost"],12.5);
                                s.shell.target=field(w,cx,"Native numeric");
                                s.shell.project.kind=6;
                                s.create_project(cx)
                            }
                            94=>s.go(Page::Workflow,w,cx),
                            95=>s.numeric_begin("00B1B104:09878A01:1A90129D","Coal plant",w,cx),
                            96=>s.numeric_update(false,cx),
                            97=>{
                                let f=&mut s.shell.flow.special.as_mut().unwrap().form;
                                assert!(f.value["constructionCost"].is_number());
                                f.select("/constructionCost".into(),w,cx,s.language).unwrap()
                            }
                            98=>{
                                s.shell.flow.special.as_ref().unwrap().form.set_text("40042",w,cx);
                                s.save_flow(cx)
                            }
                            99=>s.numeric_update(true,cx),
                            100=>{
                                assert_eq!(s.shell.flow.special.as_ref().unwrap().form.value["constructionCost"],40042.);
                                s.change_language(cx)
                            }
                            101=>s.change_language(cx),
                            102=>{
                                s.shell.target=field(w,cx,"Native filters");
                                s.shell.project.kind=4;
                                s.create_project(cx)
                            }
                            103=>s.go(Page::Workflow,w,cx),
                            104=>s.save_flow(cx),
                            105=>{
                                assert!(s.shell.flow.filters.as_ref().unwrap().collection.is_some());
                                s.filter_command(filters::Operation::Add,cx)
                            }
                            106=>s.filter_command(filters::Operation::Base(2),cx),
                            107=>s.filter_adjust(0,0.5,cx),
                            108=>s.filter_image(root.join("cover.png"),cx),
                            109=>{
                                let f=s.shell.flow.filters.as_mut().unwrap();
                                if f.running{return false}
                                assert!(f.graded.is_some());
                                f.form.select("/en".into(),w,cx,s.language).unwrap()
                            }
                            110=>{
                                s.shell.flow.filters.as_ref().unwrap().form.set_text("Warm city",w,cx);
                                s.save_flow(cx)
                            }
                            111=>s.filter_command(filters::Operation::Paths,cx),
                            112=>s.save_flow(cx),
                            113=>{
                                let data=&s.shell.flow.filters.as_ref().unwrap().collection.as_ref().unwrap().document;
                                let entry=&data["entries"][0];
                                assert_eq!(entry["names"]["en"],"Warm city");
                                assert_eq!(entry["parameters"]["exposure"],0.5);
                                assert_eq!(entry["base"],2);
                                assert!(data["preview"].as_str().unwrap().ends_with(".png"));
                                s.change_language(cx)
                            }
                            114=>s.change_language(cx),
                            115=>{
                                s.shell.target=field(w,cx,"Native EcoMaps");
                                s.shell.project.kind=3;
                                s.create_project(cx)
                            }
                            116=>s.go(Page::Workflow,w,cx),
                            117=>{
                                let terrain=PathBuf::from(std::env::var("OPENSCP_DESKTOP_GRAPHICS").unwrap()).with_file_name("SimCity_RegionTerrain0.package");
                                s.source_fields(serde_json::json!({"packagePath":terrain,"group":"A0B60DDE"}),cx)
                            }
                            118=>{
                                let d=s.shell.flow.fields.doc.as_ref().unwrap();
                                let i=d.sites.iter().position(|site|site.uid=="1031").unwrap();
                                s.choose_grid(i,0,resources::Mode::Paint,cx);
                                s.field_stamp(Vec2::splat(0.42),true,cx);
                                s.field_stamp(Vec2::splat(0.45),false,cx)
                            }
                            119=>{
                                assert_eq!(s.shell.flow.fields.doc.as_ref().unwrap().count(),2);
                                s.field_history(false,cx)
                            }
                            120=>{
                                assert_eq!(s.shell.flow.fields.doc.as_ref().unwrap().count(),0);
                                s.field_history(true,cx)
                            }
                            121=>s.save_flow(cx),
                            122=>{
                                assert!(!s.shell.flow.changed(cx));
                                s.load_flow(cx)
                            }
                            123=>{
                                assert_eq!(s.shell.flow.fields.doc.as_ref().unwrap().count(),2);
                                s.change_language(cx)
                            }
                            124=>s.change_language(cx),
                            125=>{
                                s.shell.target=field(w,cx,"Painted Lot");
                                s.shell.project.kind=0;
                                s.create_project(cx)
                            }
                            126=>s.open_lot(w,cx),
                            127=>{
                                assert!(s.editor.as_ref().is_some_and(|v|v.doc.lot.is_some()));
                                assert!(s.viewport.is_some());
                                s.action(Action::Lot(crate::edit::LotAction::Use(2)),w,cx);
                                s.action(Action::Lot(crate::edit::LotAction::Color([182,109,90])),w,cx);
                                s.action(Action::Lot(crate::edit::LotAction::Raised(true)),w,cx);
                            }
                            128=>{
                                let ed=s.editor.as_mut().unwrap();
                                assert!(ed.doc.lot_atlas.is_some(), "missing shared Lot atlas");
                                ed.radius=30;
                                ed.line(Vec2::new(100.,120.),Vec2::new(408.,400.));
                                ed.finish();
                                assert!(ed.changed());
                                s.action(Action::Undo,w,cx)
                            }
                            129=>s.action(Action::Redo,w,cx),
                            130=>s.action(Action::Save(false),w,cx),
                            131=>{assert!(!s.editor.as_ref().unwrap().changed());s.open_lot(w,cx)}
                            132=>{
                                let ed=s.editor.as_mut().unwrap();
                                assert_eq!(ed.lot_slot,2);
                                ed.sample_lot(Vec2::new(250.,260.));
                                assert_eq!(ed.tool==Tool::Paint,true);
                                let Content::Texture(pixels)=&ed.doc.content else{unreachable!()};
                                assert_eq!(&pixels[(260*512+250)*4..(260*512+250)*4+4],&[0,0,255,0]);
                                s.request(false,move||{
                                    let path=std::env::var("OPENSCP_DESKTOP_GRAPHICS")?;
                                    let file=dbpf::Package::open(path)?;
                                    let index=file.entries().iter().position(|v|v.id.type_id==0x2f4e681b&&v.id.instance==0xabad48b2).unwrap();
                                    Ok(Loaded::Doc(document::entry(&file,index)?))
                                },cx)
                            }
                            133=>{
                                assert!(s.viewport.is_some());
                                assert!(matches!(s.editor.as_ref().unwrap().doc.content,Content::Mesh(_)));
                                s.action(Action::Display(true),w,cx)
                            }
                            134=>{
                                let ed=s.editor.as_mut().unwrap();
                                assert!(ed.white_model&&!ed.geometry_dirty&&ed.dirty.is_none()&&!ed.changed());
                                ed.camera.yaw+=0.5;
                                ed.camera.zoom_at(Vec2::ZERO,90.);
                                s.action(Action::Display(false),w,cx)
                            }
                            135=>{
                                assert!(!s.editor.as_ref().unwrap().white_model);
                                s.go(Page::Overview,w,cx)
                            }
                            136=>s.go(Page::Editor,w,cx),
                            137=>{assert!(s.viewport.is_some());s.change_language(cx)}
                            138=>s.change_language(cx),
                            139=>{
                                s.shell.project.kind=7;
                                s.shell.target=field(w,cx,"Native variant");
                                s.create_project(cx)
                            }
                            140=>s.go(Page::Workflow,w,cx),
                            141=>s.variant_select("1A90129D",cx),
                            142=>s.register_variant(cx),
                            143=>{
                                assert_eq!(s.shell.flow.variant.as_ref().unwrap().document()["vanillaVariant"]["unit"],"00B1B104:40E0C000:94C243EB");
                                s.variant_title("Native plant",w,cx);
                                s.save_flow(cx)
                            }
                            144=>s.load_flow(cx),
                            145=>{
                                assert_eq!(s.shell.flow.variant.as_ref().unwrap().document()["vanillaVariant"]["title"],"Native plant");
                                s.change_language(cx)
                            }
                            146=>s.change_language(cx),
                            147=>s.request(false,move||{
                                let path=PathBuf::from(std::env::var("OPENSCP_DESKTOP_GRAPHICS")?).with_file_name("SimCity_Game.package");
                                let file=dbpf::Package::open(path)?;
                                let index=file.entries().iter().position(|v|v.id.type_id==0x2f4e681b&&v.id.instance==0x4de9912b).unwrap();
                                Ok(Loaded::Doc(document::entry(&file,index)?))
                            },cx),
                            148=>{
                                let ed=s.editor.as_ref().unwrap();
                                let Content::Mesh(mesh)=&ed.doc.content else{unreachable!()};
                                assert!(mesh.parts.iter().any(|p| p.facade.is_some()));
                                assert!(ed.powered&&!ed.relief);
                                s.action(Action::Time(22.),w,cx)
                            }
                            149=>s.action(Action::Power(false),w,cx),
                            150=>s.action(Action::Relief(true),w,cx),
                            151=>{
                                let ed=s.editor.as_ref().unwrap();
                                assert!(ed.time_of_day==22.&&!ed.powered&&ed.relief&&!ed.changed());
                                s.change_language(cx)
                            }
                            152=>s.change_language(cx),
                            153|155=>{
                                if let Some(path)=std::env::var_os("OPENSCP_NATIVE_PROJECT"){
                                    s.load(path.into(),Open::Auto,cx)
                                }
                            }
                            154|156=>{
                                if std::env::var_os("OPENSCP_NATIVE_PROJECT").is_some(){
                                    let ed=s.editor.as_mut().unwrap();
                                    assert!(matches!(ed.doc.content,Content::Height{..})&&ed.doc.project()&&!ed.changed());
                                    ed.camera.pitch=0.78;
                                    ed.camera.yaw=0.32;
                                    s.action(Action::Select(Tool::Raise),w,cx);
                                    assert_eq!(s.editor.as_ref().unwrap().camera.pitch,0.78)
                                }
                            }
                            157=>s.open_project_view("asset.lot.json",w,cx),
                            158=>{
                                let ed=s.editor.as_ref().unwrap();
                                let Content::Scene{units,building,..}=&ed.doc.content else{unreachable!()};
                                assert!(building.is_some());
                                assert_eq!(units.len(),148);
                                assert!(matches!(ed.doc.content,Content::Scene{floor:Some(_),..}));
                                let i=units.iter().position(|u|u.family.starts_with("props:")).unwrap();
                                s.action(Action::ChooseUnit(i),w,cx);
                                s.action(Action::FocusUnit,w,cx)
                            }
                            159=>{
                                s.begin_coordinate(0,w,cx);
                                s.coordinate_text("-12.375",w,cx);
                                assert!(s.finish_coordinate(cx));
                                let ed=s.editor.as_ref().unwrap();
                                let Content::Scene{units,..}=&ed.doc.content else{unreachable!()};
                                assert_eq!(units[ed.selected.unwrap()].position.x,-12.375);
                                s.action(Action::Undo,w,cx);
                                s.action(Action::Rotate(5.),w,cx)
                            }
                            160=>s.action(Action::ScaleUnit(1.1),w,cx),
                            161=>{
                                s.action(Action::Undo,w,cx);
                                s.action(Action::Undo,w,cx);
                                assert!(!s.editor.as_ref().unwrap().changed());
                                s.action(Action::ShowUnits(false),w,cx)
                            }
                            162=>s.action(Action::Display(true),w,cx),
                            163=>{
                                s.action(Action::Display(false),w,cx);
                                s.action(Action::ShowBuilding(false),w,cx);
                                s.action(Action::ShowUnits(true),w,cx)
                            }
                            164=>{
                                let ed=s.editor.as_ref().unwrap();
                                let Content::Scene{units,..}=&ed.doc.content else{unreachable!()};
                                let i=units.iter().position(|u|u.family=="paths").unwrap();
                                s.action(Action::ChooseUnit(i),w,cx);
                                s.action(Action::Nudge(Vec3::new(0.1,0.,0.)),w,cx)
                            }
                            165=>s.action(Action::Save(false),w,cx),
                            166=>s.open_project_view("asset.lot.json",w,cx),
                            167=>{
                                let ed=s.editor.as_ref().unwrap();
                                let Content::Scene{json,building,..}=&ed.doc.content else{unreachable!()};
                                assert!(building.is_some()&&!ed.changed());
                                assert_eq!(json["editor"]["workbench"]["writes"],serde_json::json!(["paths"]));
                                s.change_language(cx)
                            }
                            168=>s.change_language(cx),
                            169=>s.open_lot(w,cx),
                            170=>{
                                let ed=s.editor.as_mut().unwrap();
                                let lot=ed.doc.lot.as_ref().unwrap();
                                assert!(lot.can_apply&&lot.fresh&&!lot.applied);
                                let Content::Texture(mask)=&ed.doc.content else{unreachable!()};
                                assert!(mask.iter().any(|&v|v!=0));
                                assert_eq!(ed.doc.size,[1680,1680]);
                                s.action(Action::Lot(crate::edit::LotAction::Use(2)),w,cx);
                                s.action(Action::Lot(crate::edit::LotAction::Apply),w,cx)
                            }
                            171=>{
                                let ed=s.editor.as_mut().unwrap();
                                ed.line(Vec2::splat(96.),Vec2::splat(320.));
                                ed.finish();
                                s.action(Action::Save(false),w,cx)
                            }
                            172=>assert!(!s.editor.as_ref().unwrap().changed()),
                            173=>s.open_project_view("asset.lot.json",w,cx),
                            174=>{
                                let ed=s.editor.as_ref().unwrap();
                                let Content::Scene{floor:Some(floor),building:Some(_),json,..}=&ed.doc.content else{unreachable!()};
                                assert_eq!(json["editor"]["workbench"]["writes"],serde_json::json!(["paths"]));
                                let index=(128*1680+128)*4;
                                assert_eq!(&floor.mask[index..index+4],&[0,0,255,0]);
                                s.action(Action::ShowGround(false),w,cx)
                            }
                            175=>s.action(Action::ShowGround(true),w,cx),
                            176=>{
                                let ed=s.editor.as_ref().unwrap();
                                let Content::Scene{props:Some(props),..}=&ed.doc.content else{panic!("expected resolved prop models")};
                                eprintln!("Scene instances={} unique models={}",props.count(),props.templates.len());
                                assert!(ed.show_props && props.count()>0 && ed.show_ground && !ed.changed());
                                s.action(Action::ShowProps(false),w,cx)
                            }
                            177=>{
                                let ed=s.editor.as_ref().unwrap();
                                assert!(!ed.show_props && !ed.geometry_dirty && ed.show_ground);
                                s.action(Action::ShowProps(true),w,cx);
                                s.action(Action::Display(true),w,cx)
                            }
                            178=>{
                                let ed=s.editor.as_ref().unwrap();
                                assert!(ed.show_props && ed.white_model && !ed.geometry_dirty && !ed.changed());
                                s.action(Action::Display(false),w,cx)
                            }
                            179=>{
                                s.focus.focus(w);
                                w.defer(cx,|w,cx| {w.dispatch_keystroke(Keystroke::parse("w").unwrap(),cx);})
                            }
                            180=>{
                                assert!(s.editor.as_ref().unwrap().white_model);
                                w.defer(cx,|w,cx|{w.dispatch_keystroke(Keystroke::parse("shift-f12").unwrap(),cx);})
                            }
                            181=>{
                                assert!(s.focus_view&&s.viewport.is_some());
                                w.defer(cx,|w,cx|{w.dispatch_keystroke(Keystroke::parse("escape").unwrap(),cx);})
                            }
                            182=>{
                                assert!(!s.focus_view&&s.viewport.is_some()&&s.editor.as_ref().unwrap().white_model);
                                s.action(Action::New(true),w,cx)
                            }
                            183=>{
                                let ed=s.editor.as_mut().unwrap();
                                assert!(!ed.doc.project()&&ed.doc.size==[1024;2]);
                                ed.cursor=Some(Vec2::splat(512.));
                                ed.sample_terrain();
                                assert!(ed.tool==Tool::Level && ed.terrain.reference().is_some());
                                s.action(Action::Select(Tool::Flatten),w,cx)
                            }
                            184=>{
                                let ed=s.editor.as_mut().unwrap();
                                ed.line(Vec2::splat(430.), Vec2::splat(430.));
                                ed.line(Vec2::splat(430.), Vec2::splat(520.));
                                assert!(ed.flatten_pending()&&!ed.flatten_vertices().is_empty())
                            }
                            185=>{
                                let ed=s.editor.as_mut().unwrap();
                                ed.finish();
                                assert!(ed.changed() && ed.can_undo() && ed.flatten_error().is_none());
                                s.change_language(cx)
                            }
                            186=>{
                                s.action(Action::Undo,w,cx);
                                assert!(!s.editor.as_ref().unwrap().changed());
                                // A naturally flat patch can be unchanged after u16 rounding.
                                // Give the filter a known sharp ridge and verify both undos.
                                s.action(Action::Select(Tool::Raise),w,cx);
                                s.action(Action::Strength(16),w,cx);
                                let ed=s.editor.as_mut().unwrap();
                                ed.line(Vec2::splat(420.),Vec2::splat(420.));
                                ed.finish();
                                assert!(ed.changed());
                                s.action(Action::Select(Tool::Smooth),w,cx)
                            }
                            187=>{
                                let ed=s.editor.as_mut().unwrap();
                                let height=|ed:&Editor|match &ed.doc.content{
                                    Content::Height{data,..}=>data[420*1024+420],_=>unreachable!()
                                };
                                let raised=height(ed);
                                ed.line(Vec2::splat(420.),Vec2::splat(420.));
                                assert!(height(ed)<raised);
                                ed.finish();
                                assert!(ed.changed() && ed.can_undo());
                                s.action(Action::Undo,w,cx)
                            }
                            188=>{
                                assert!(s.editor.as_ref().unwrap().changed());
                                s.action(Action::Undo,w,cx);
                                assert!(!s.editor.as_ref().unwrap().changed());
                                s.change_language(cx)
                            }
                            189=>{
                                let file=PathBuf::from(s.shell.project.selected.as_ref().unwrap().folder_path.as_ref().unwrap()).join("asset.lot.json");
                                let app=s.shell.services.take().unwrap();
                                s.start_services(Some(file),move||Ok(app),cx)
                            }
                            190=>{
                                let ed=s.editor.as_ref().unwrap();
                                let Content::Scene{building:Some(_),props:Some(props),floor:Some(_),..}=&ed.doc.content else{panic!("missing direct scene sources")};
                                assert_eq!(props.count(),17);
                                assert!(!ed.changed() && ed.camera.perspective);
                                s.focus.focus(w);
                                w.defer(cx,|w,cx|{w.dispatch_keystroke(Keystroke::parse("p").unwrap(),cx);});
                            }
                            191=>{
                                let ed=s.editor.as_ref().unwrap();
                                assert!(!ed.camera.perspective && !ed.geometry_dirty && !ed.changed());
                                s.action(Action::Perspective(true),w,cx)
                            }
                            192=>assert!(s.editor.as_ref().unwrap().camera.perspective),
                            193=>{
                                s.shell.target=field(w,cx,"Behavior editor");
                                s.shell.description=field(w,cx,"Local smoke");
                                s.shell.project.kind=0;
                                s.create_project(cx)
                            }
                            194=>{
                                let project=s.shell.project.selected.as_ref().unwrap();
                                assert_eq!(project.name,"Behavior editor");
                                let folder=PathBuf::from(project.folder_path.as_ref().unwrap()).canonicalize().unwrap();
                                assert!(folder.starts_with(root.parent().unwrap().canonicalize().unwrap()));
                                let file=folder.join("asset.lot.json");
                                assert!(!file.exists());
                                let fixture=serde_json::json!({
                                    "editor":{"workbench":{"writes":["terrain"],"modelRemoved":true,"custom":{"keep":19}}},
                                    "units":[{"kind":"prop","bin":3,"transform":{"matrix":[1,0,0,0,1,0,0,0,1,4,5,6]}}]
                                });
                                std::fs::write(file,fixture.to_string()).unwrap();
                                s.open_project_view("asset.lot.json",w,cx)
                            }
                            195=>{
                                assert!(s.editor.as_ref().unwrap().doc.project());
                                s.go(Page::Workflow,w,cx)
                            }
                            196=>s.open_behavior(cx),
                            197=>{
                                assert!(s.shell.flow.behavior.is_some() && !s.shell.flow.changed(cx));
                                s.add_behavior("building-info",cx);
                                s.add_behavior("park",cx);
                                s.add_behavior("park",cx);
                                assert!(s.shell.flow.changed(cx));
                                s.change_language(cx)
                            }
                            198=>s.save_flow(cx),
                            199=>{
                                let data=s.shell.flow.behavior.as_ref().unwrap().authored();
                                assert_eq!(data["logic"]["nodes"].as_array().unwrap().len(),3);
                                assert_eq!(data["logic"]["edges"].as_array().unwrap().len(),3);
                                assert_eq!(data["logic"]["params"]["leaf-park-1"]["residentCapacity"],90);
                                assert!(!s.shell.flow.changed(cx));
                                s.set_recipe_mode(true,cx);
                                s.toggle_recipe("office",true,cx);
                                s.toggle_recipe("tourism",true,cx);
                                s.change_language(cx)
                            }
                            200=>s.save_flow(cx),
                            201=>{
                                let data=s.shell.flow.behavior.as_ref().unwrap().authored();
                                assert!(!s.shell.flow.changed(cx));
                                let pair=serde_json::json!([{"kind":"commercial"},{"kind":"office"}]);
                                assert_eq!(data["megaTower"]["floors"],pair);
                                let Content::Scene{json,..}=&s.editor.as_ref().unwrap().doc.content else{panic!()};
                                assert_eq!(json["editor"]["workbench"]["megaTower"]["floors"],pair);
                                assert_eq!(json["editor"]["workbench"]["logic"],data["logic"]);
                                assert_eq!(json["editor"]["workbench"]["custom"]["keep"],19);
                                s.set_recipe_mode(false,cx);
                                s.save_flow(cx)
                            }
                            202=>{
                                assert!(!s.shell.flow.changed(cx));
                                let ed=s.editor.as_mut().unwrap();
                                ed.cycle_unit(1);
                                assert_eq!(ed.selected, Some(0));
                                ed.translate(glam::Vec3::Y);
                                ed.finish();
                                ed.doc.save(None).unwrap();
                                let file=PathBuf::from(s.shell.project.selected.as_ref().unwrap().folder_path.as_ref().unwrap()).join("asset.lot.json");
                                let scene:serde_json::Value=serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
                                assert_eq!(scene["units"][0]["transform"]["matrix"][10],6.0);
                                let wb=&scene["editor"]["workbench"];
                                assert!(wb.get("megaTower").is_none());
                                assert_eq!(wb["logic"]["params"]["info-1"]["workers"],25);
                                assert_eq!(wb["writes"],serde_json::json!(["terrain","props:3"]));
                                assert_eq!(wb["custom"]["keep"],19);
                            }
                            203..=215=>s.smoke_workspace(step,w,cx),
                            _ => {
                                eprintln!("GPUI shell smoke passed");
                                w.remove_window();
                                return true;
                            }
                        }
                        step += 1;
                        cx.notify();
                        false
                    })
                    .unwrap();
                if done {
                    return;
                }
            }
            panic!("GPUI shell smoke timed out at {step}");
        })
        .detach()
    }
}
