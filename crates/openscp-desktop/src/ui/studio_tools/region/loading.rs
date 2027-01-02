//! A map read never owns Studio's global mutation queue. There is one
//! decoding worker and at most one replacement request per panel. A stale
//! worker cannot replace the selected region, cache, or a later error.
use super::{
    Gpu, Page, Panel, Plan, RegionSummaryDto, Studio, map_panel_list_regions, map_panel_region_3d,
    prepare,
};
use gpui::Context;
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::SystemTime,
};

#[derive(Clone, PartialEq, Eq)]
pub(super) struct SourceStamp {
    path: String,
    group: String,
    files: [Option<(u64, SystemTime)>; 7],
}
impl SourceStamp {
    fn read(path: &str, group: &str) -> Option<Self> {
        let input = Path::new(path);
        let dir = input.parent()?;
        let mut files = [None; 7];
        for (i, name) in [
            "",
            "SimCityDataEP1.package",
            "SimCity_Game.package",
            "SimCity_App.package",
            "SimCity_Graphics.package",
            "Locale/zh-tw/Data.package",
            "Locale/en-us/Data.package",
        ]
        .into_iter()
        .enumerate()
        {
            let file = if i == 0 {
                input.to_owned()
            } else {
                dir.join(name)
            };
            match file.metadata() {
                Ok(meta) if meta.is_file() => files[i] = Some((meta.len(), meta.modified().ok()?)),
                Err(e) if i != 0 && e.kind() == std::io::ErrorKind::NotFound => {}
                _ => return None, // A read can still work. Don't trust an unverifiable cache.
            }
        }
        Some(Self {
            path: path.into(),
            group: group.into(),
            files,
        })
    }
}
enum Task {
    Regions(String),
    Render {
        path: String,
        group: String,
        current: Option<SourceStamp>,
        gpu: Option<Gpu>,
    },
}
enum Response {
    Regions(Vec<RegionSummaryDto>),
    Reuse,
    Rendered(Gpu, Box<Plan>, Option<SourceStamp>),
}
type Result = std::result::Result<Response, String>;
struct Request {
    task: Task,
    cancelled: Arc<AtomicBool>,
}
impl Request {
    fn run(self) -> Result {
        let cancel = &self.cancelled;
        let checkpoint = || {
            if cancel.load(Ordering::Acquire) {
                Err(String::new())
            } else {
                Ok(())
            }
        };
        checkpoint()?;
        match self.task {
            Task::Regions(path) => map_panel_list_regions(path).map(Response::Regions),
            Task::Render {
                path,
                group,
                current,
                gpu,
            } => {
                let stamp = SourceStamp::read(&path, &group);
                if stamp.is_some() && stamp == current {
                    return Ok(Response::Reuse);
                }
                let dto = map_panel_region_3d(path.clone(), group.clone())?;
                checkpoint()?;
                let verified =
                    stamp.filter(|v| SourceStamp::read(&path, &group).as_ref() == Some(v));
                let gpu = match gpu {
                    Some(g) => g,
                    None => pollster::block_on(Gpu::new()).map_err(|e| e.to_string())?,
                };
                checkpoint()?;
                let view = prepare(&gpu, dto, cancel).map_err(|e| e.to_string())?;
                checkpoint()?;
                Ok(Response::Rendered(gpu, Box::new(view), verified))
            }
        }
    }
}
#[derive(Default)]
pub(super) struct Loader {
    active: Option<Arc<AtomicBool>>,
    queued: Option<Task>,
    pub error: Option<String>,
    pub stamp: Option<SourceStamp>,
}
impl Drop for Loader {
    fn drop(&mut self) {
        self.cancel();
    }
}
impl Loader {
    pub fn busy(&self) -> bool {
        self.queued.is_some()
            || self
                .active
                .as_ref()
                .is_some_and(|v| !v.load(Ordering::Acquire))
    }
    pub fn cancel(&mut self) {
        if let Some(flag) = &self.active {
            flag.store(true, Ordering::Release);
        }
        self.queued = None;
    }
    pub fn reset(&mut self) {
        self.cancel();
        self.stamp = None;
        self.error = None;
    }
    fn queue(&mut self, task: Task) -> Option<Request> {
        self.cancel();
        self.error = None;
        self.queued = Some(task);
        self.take_next()
    }
    fn take_next(&mut self) -> Option<Request> {
        if self.active.is_some() {
            return None;
        }
        let task = self.queued.take()?;
        let cancelled = Arc::new(AtomicBool::new(false));
        self.active = Some(cancelled.clone());
        Some(Request { task, cancelled })
    }
    fn finish(&mut self) -> bool {
        self.active
            .take()
            .is_some_and(|flag| !flag.load(Ordering::Acquire))
    }
}

impl Panel {
    pub(super) fn select_group(&mut self, i: usize, cx: &mut Context<Studio>) {
        if i >= self.regions.len() {
            return;
        }
        if self.group != Some(i) {
            self.reset(cx);
            self.group = Some(i);
        }
        self.guide_selected(i);
        cx.notify();
    }
}
impl Studio {
    pub(in crate::ui::shell::studio_tools) fn map_file(
        &mut self,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        let m = &mut self.shell.tools.map;
        let Some(path) = m.sources.paths.get(index).cloned() else {
            return;
        };
        m.reset(cx);
        m.regions.clear();
        m.restart_guide();
        m.sources.selected = index;
        self.queue_region(Task::Regions(path), cx);
    }
    pub(super) fn render_map(&mut self, cx: &mut Context<Self>) {
        let m = &self.shell.tools.map;
        let Some(entry) = m.group.and_then(|i| m.regions.get(i)) else {
            return;
        };
        let Some(path) = m.sources.current() else {
            return;
        };
        let current = m.preview.as_ref().and(m.loader.stamp.clone());
        self.queue_region(
            Task::Render {
                path,
                group: entry.group.clone(),
                current,
                gpu: self.gpu.clone(),
            },
            cx,
        );
    }
    fn queue_region(&mut self, task: Task, cx: &mut Context<Self>) {
        cx.notify();
        let Some(mut request) = self.shell.tools.map.loader.queue(task) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            loop {
                let result = crate::ui::shell::packages::preview_job::draw(
                    cx.background_executor(),
                    move || request.run().map_err(anyhow::Error::msg),
                )
                .await
                .map_err(|e| e.to_string());
                let next = this.update(cx, |s, cx| s.finish_region(result, cx));
                let Ok(Some(work)) = next else {
                    break;
                };
                request = work;
            }
        })
        .detach();
    }
    fn finish_region(&mut self, result: Result, cx: &mut Context<Self>) -> Option<Request> {
        let m = &mut self.shell.tools.map;
        if self.shell.page != Page::Maps {
            m.loader.cancel();
        }
        if m.loader.finish() {
            match result {
                Ok(Response::Regions(list)) => m.regions = list,
                Ok(Response::Reuse) => {
                    if let Some(data) = &m.preview {
                        m.camera = data.home();
                        m.guide_rendered();
                    }
                    m.selected = None;
                    m.drag = None;
                }
                Ok(Response::Rendered(gpu, view, stamp)) => {
                    self.gpu.get_or_insert(gpu);
                    let index = m.group;
                    m.reset(cx);
                    m.group = index;
                    m.camera = view.home();
                    m.preview = Some(*view);
                    m.loader.stamp = stamp;
                    m.guide_rendered();
                }
                Err(error) => m.loader.error = Some(error),
            }
            cx.notify();
        }
        m.loader.take_next()
    }
}

#[cfg(test)]
pub(super) fn check_cache_hit(path: &str, group: &str) {
    let current = SourceStamp::read(path, group).expect("source fingerprint");
    let mut altered = current.clone();
    altered.files[4] = None;
    assert!(altered != current);
    let mut loader = Loader::default();
    let req = loader
        .queue(Task::Render {
            path: path.into(),
            group: group.into(),
            current: Some(current),
            gpu: None,
        })
        .unwrap();
    let start = std::time::Instant::now();
    assert!(matches!(req.run(), Ok(Response::Reuse)));
    eprintln!("map metadata cache lookup {:?}", start.elapsed());
}
#[cfg(test)]
mod tests {
    use super::{Loader, Ordering, Task};
    #[test]
    fn superseded_work_does_not_accumulate_or_commit() {
        let mut loader = Loader::default();
        let first = loader.queue(Task::Regions("A".into())).unwrap();
        for id in 0..50 {
            assert!(loader.queue(Task::Regions(id.to_string())).is_none());
        }
        assert!(first.cancelled.load(Ordering::Acquire));
        assert!(first.run().is_err());
        assert!(!loader.finish());
        let last = loader.take_next().unwrap();
        assert!(matches!(last.task,Task::Regions(name) if name=="49"));
        assert!(loader.finish());
        assert!(!loader.busy() && loader.take_next().is_none());
    }
}
#[cfg(all(
    test,
    feature = "overview-tests",
    feature = "shell-smoke",
    debug_assertions
))]
mod headless {
    use super::super::{Locale, Palette, apply_controls};
    use super::{Ordering, Page, RegionSummaryDto, Response, Studio, Task};
    use gpui::{AppContext, TestAppContext, px, size};

    fn entry(group: &str) -> RegionSummaryDto {
        RegionSummaryDto {
            group: group.into(),
            display_name: None,
            display_name_en: None,
            numeric_id: "1".into(),
            plot_count: 1,
        }
    }

    #[test]
    fn map_read_cancellation_reselection_and_retry() {
        let mut app = TestAppContext::single();
        app.update(|cx| {
            gpui_component::init(cx);
            apply_controls(Palette::new(Locale(false), true), cx);
        });
        let mut owner = None;
        let (_, cx) = app.add_window_view(|w, cx| {
            let view = cx.new(|cx| {
                let mut s = Studio::new(w, cx);
                s.smoke = true;
                s.shell.compact = true;
                s.shell.page = Page::Maps;
                let m = &mut s.shell.tools.map;
                m.sources.paths = vec!["test.package".into()];
                m.regions = vec![entry("00000001"), entry("00000002")];
                m.group = Some(0);
                s
            });
            owner = Some(view.clone());
            gpui_component::Root::new(view, w, cx)
        });
        let view = owner.unwrap();
        cx.simulate_resize(size(px(1410.), px(920.)));
        // Hold the worker at the queue boundary to deliberately deliver an
        // old response only *after* navigating away and coming back.
        let first = cx.update(|_, cx| {
            view.update(cx, |s, cx| {
                let m = &mut s.shell.tools.map;
                let job = m.loader.queue(Task::Regions("old.package".into())).unwrap();
                s.navigate(Page::Knowledge, cx);
                job
            })
        });
        cx.run_until_parked();
        assert!(first.cancelled.load(Ordering::Acquire));
        cx.update(|_,cx|view.update(cx,|s,cx|{
            s.navigate(Page::Maps,cx);
            assert!(s.finish_region(Ok(Response::Regions(vec![entry("BAD")])),cx).is_none());
            assert_eq!(s.shell.tools.map.regions[0].group,"00000001");
            let m=&mut s.shell.tools.map;
            let old=m.loader.queue(Task::Render{path:"test.package".into(),group:"00000001".into(),current:None,gpu:None}).unwrap();
            m.select_group(1,cx);
            s.render_map(cx);
            assert!(!s.shell.working&&!s.shell.reading&&s.shell.services.is_none());
            assert!(old.cancelled.load(Ordering::Acquire));
            let next=s.finish_region(Err("stale response".into()),cx).unwrap();
            assert!(matches!(next.task,Task::Render{path,group,..} if path=="test.package"&&group=="00000002"));
            assert!(s.shell.tools.map.loader.error.is_none());
            assert!(s.finish_region(Err("decode failed".into()),cx).is_none());
            assert!(s.failed.is_none()&&!s.shell.working);
        }));
        cx.run_until_parked();
        let retry = cx
            .debug_bounds("map-retry")
            .expect("map-scoped retry button");
        // Keep the queue occupied so retry can be driven via the real button
        // without opening a package, GPU, or service on this TestPlatform.
        cx.update(|_, cx| {
            view.update(cx, |s, _| {
                let m = &mut s.shell.tools.map;
                assert_eq!(m.loader.error.as_deref(), Some("decode failed"));
                assert!(!m.loader.busy());
                m.loader.active = Some(std::sync::Arc::new(std::sync::atomic::AtomicBool::new(
                    true,
                )));
            })
        });
        cx.simulate_click(retry.center(), Default::default());
        cx.run_until_parked();
        cx.update(|_, cx| {
            view.update(cx, |s, cx| {
                let m = &s.shell.tools.map;
                assert!(m.loader.busy() && m.loader.error.is_none());
                assert_eq!(m.group, Some(1));
                let next = s.finish_region(Err("cancelled".into()), cx).unwrap();
                assert!(matches!(next.task,Task::Render{group,..} if group=="00000002"));
                // A fresh package selection supersedes the retry; even a late
                // success cannot replace that package's region list.
                s.map_file(0, cx);
                let next = s.finish_region(Ok(Response::Reuse), cx).unwrap();
                assert!(matches!(next.task,Task::Regions(name) if name=="test.package"));
                assert!(
                    s.finish_region(Ok(Response::Regions(vec![entry("00000003")])), cx)
                        .is_none()
                );
                let m = &s.shell.tools.map;
                assert_eq!(m.regions[0].group, "00000003");
                assert!(!m.loader.busy() && m.loader.error.is_none() && m.group.is_none());
                assert!(!s.shell.working && s.failed.is_none());
            })
        });
    }
}
