//! Opt-in smoke for real imported building states, isolated by Studio::smoke_shell.
use super::*;

impl Studio {
    pub(in crate::ui::shell) fn studio_asset_visual(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Ok(page) = std::env::var("OPENSCP_ASSET_VISUAL") else {
            return;
        };
        assert!(self.smoke && self.shell_test);
        let b = self.shell.flow.behavior.as_mut().expect("asset editor");
        let project = b.project.clone();
        let mut data = b.draft.data.clone();
        let l = self.language;
        add(&mut data, INFO, l).unwrap();
        let key = add(&mut data, "park", l).unwrap();
        let sheet = (page == "leaf").then(|| fields::sheet::Leaf::open(&data, &key, w, cx, l));
        let base = b.base.clone();
        let file = PathBuf::from(
            std::env::var_os("OPENSCP_STUDIO_MODEL").expect("Select a .lotm fixture"),
        );
        self.service(
            cx,
            move |a| {
                let model = imports::imported(a, &project, Binding::Model(0), file, l)?;
                Binding::Model(0).apply(&mut data, Some(&model));
                parts::place(&mut data, parts::light("Spot"), [5., -1., 5.]);
                parts::place(&mut data, parts::light("Point"), [-5., -1., 5.]);
                let path = paths::create(&mut data, "pedestrian");
                let edge = data["lotSize"][1].as_f64().unwrap_or(32.) as f32 * 0.5;
                for point in [[0., edge, 0.], [0., edge * 0.5, 0.], [0., 0., 0.]] {
                    paths::append(&mut data, path, point);
                }
                let (base, report) = workflow::check_behavior(a, &project, &base, data, true)
                    .map_err(support::invalid)?;
                let assets = Panel::load(a, &project, &base);
                Ok((base, report, assets))
            },
            move |s, (base, report, mut assets), _| {
                let b = s.shell.flow.behavior.as_mut().unwrap();
                b.draft = Draft::new(base.authored.clone());
                b.base = base;
                b.report = Some(report);
                assets.editing_primary = true;
                assets.section = match page.as_str() {
                    "behavior" | "leaf" => Section::Logic,
                    "building" => Section::Properties,
                    "lot" => Section::Model,
                    "material" => Section::Material,
                    "library" => Section::Parts,
                    "schema" => Section::Schema,
                    "menu" => Section::Menu,
                    _ => Section::Scene,
                };
                assets.inspector.tab = match page.as_str() {
                    "transform" => 1,
                    "metadata" => 2,
                    "render" => 3,
                    _ => 0,
                };
                if page != "scene" {
                    assets.inspector.selected = Some(inspector::Unit::Light(0))
                }
                assets.sheet = sheet;
                if assets.section == Section::Logic {
                    b.draft.selected = nodes(&b.draft.data)
                        .iter()
                        .find(|n| n["kind"] == CORE)
                        .map(id)
                        .unwrap()
                        .into();
                }
                b.assets = assets;
            },
        )
    }
}
