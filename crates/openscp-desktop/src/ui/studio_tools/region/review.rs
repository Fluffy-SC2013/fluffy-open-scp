//! Exercise the production map preview using a read-only terrain package. Only
//! compiled for an opt-in isolated debug window. Never touches a live project.
use super::*;

impl Studio {
    pub(in crate::ui::shell) fn smoke_map_preview(
        &mut self,
        path: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let m = &mut self.shell.tools.map;
        m.sources.directory = Path::new(&path).parent().unwrap().display().to_string();
        m.sources.paths = vec![path];
        self.go(Page::Maps, w, cx);
        self.map_file(0, cx);
        cx.spawn_in(w, async move |this, cx| {
            let mut step = 0;
            for _ in 0..1200 {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                let result = this.update_in(cx, |s, _, cx| {
                    let m = &mut s.shell.tools.map;
                    assert!(m.loader.error.is_none(), "{:?}", m.loader.error);
                    if m.loader.busy() {
                        return false;
                    }
                    if step == 0 {
                        let idx = m
                            .regions
                            .iter()
                            .position(|r| r.group == "A0B60DDE")
                            .unwrap_or(0);
                        m.select_group(idx, cx);
                        assert!(m.group.is_some());
                        s.render_map(cx);
                        return true;
                    }
                    let Some((shot, _)) = &m.frame else {
                        return false;
                    };
                    if shot.resource != m.resource || shot.camera != m.camera {
                        return false;
                    }
                    match step {
                        1 => {
                            let data = m.preview.as_ref().unwrap();
                            m.selected = data.sites.iter().position(|v| v.kind != "greatwork");
                            assert!(m.selected.is_some());
                        }
                        2 => {
                            m.fullscreen = true;
                            m.resource = Some(0);
                        }
                        3 => {
                            m.resource = None;
                            let target = m.camera.target;
                            let extent = m.preview.as_ref().unwrap().extent;
                            m.camera.target = target + glam::vec3(0., extent * 0.5, -850.);
                            m.camera.radius = 4300.;
                            m.camera.drag(Vec2::new(0., -40.), 768., false);
                        }
                        _ => {}
                    }
                    cx.notify();
                    true
                });
                if matches!(result, Ok(true)) {
                    eprintln!("Map preview frame {step}");
                    step += 1;
                    if step == 5 {
                        return;
                    }
                    cx.background_executor()
                        .timer(Duration::from_millis(2600))
                        .await;
                }
            }
            panic!("Map preview timed out at {step}");
        })
        .detach();
    }
}
