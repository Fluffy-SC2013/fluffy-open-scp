//! Runtime observer. Vue index.vue keeps the element & network workspaces
//! alive across tab changes. Console is intentionally disabled in the source.
use super::studio_tools::scope::menu;
use super::*;
use crate::ui::path_dialog;
use base64::Engine as _;
use gpui_component::{Sizable, input::InputEvent, switch::Switch, tooltip::Tooltip};
use serde_json::{Value, json};
use service::{
    devtool::{self as api, bridge, runtime},
    runtime_observer as observer,
};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::LazyLock,
};

#[path = "devtool/trace.rs"]
mod trace;
use trace::{Session, string, text};
#[path = "devtool/charts.rs"]
mod charts;
#[cfg(any(test, all(feature = "shell-smoke", debug_assertions)))]
#[path = "devtool/checks.rs"]
mod checks;
#[path = "devtool/elements.rs"]
mod elements;
#[path = "devtool/evidence.rs"]
mod evidence;
#[path = "devtool/logs.rs"]
mod logs;
#[path = "devtool/mechanisms.rs"]
mod mechanisms;
#[path = "devtool/network.rs"]
mod network;
#[path = "devtool/workbench.rs"]
mod workbench;
static LABELS: LazyLock<HashMap<String, [String; 2]>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("devtool/messages.json")).expect("devtool translations")
});
fn msg(l: Locale, key: &str) -> &'static str {
    LABELS
        .get(key)
        .map(|pair| pair[l.0 as usize].as_str())
        .unwrap_or("—")
}
fn message(l: Locale, key: &str, args: &[(&str, String)]) -> String {
    args.iter().fold(msg(l, key).to_owned(), |s, (k, v)| {
        s.replace(&format!("{{{k}}}"), v)
    })
}
fn command(
    id: &'static str,
    label: &'static str,
    enabled: bool,
    primary: bool,
    cx: &Context<Studio>,
    act: impl Fn(&mut Studio, &mut Window, &mut Context<Studio>) + 'static,
) -> Stateful<Div> {
    let mode = matches!(id, "dev-static" | "dev-live");
    let p = *cx.global::<Palette>();
    ctl(id, label, primary && !mode, cx, move |s, w, cx| {
        if enabled {
            act(s, w, cx)
        }
    })
    .debug_selector(move || id.into())
    .when(mode, |v| {
        v.h(px(24.))
            .rounded_none()
            .bg(rgb(if p.dark { 0x192642 } else { p.side }))
            .font_weight(FontWeight::NORMAL)
            .text_color(rgb(if primary { p.ink } else { p.muted }))
    })
    .when(!enabled, |b| b.opacity(0.45).cursor_default())
}
fn tab(
    id: &'static str,
    label: &'static str,
    selected: bool,
    enabled: bool,
    p: Palette,
    cx: &Context<Studio>,
    act: impl Fn(&mut Studio, &mut Window, &mut Context<Studio>) + 'static,
) -> Stateful<Div> {
    row()
        .id(id)
        .debug_selector(move || id.into())
        .flex_none()
        .justify_center()
        .h(px(36.))
        .px(px(16.))
        .border_b_2()
        .border_color(if selected {
            rgb(p.primary).into()
        } else {
            gpui::transparent_black()
        })
        .text_color(rgb(if selected { p.brand } else { p.muted }))
        .child(label)
        .when(!enabled, |b| b.opacity(0.4))
        .when(enabled, |b| {
            b.cursor_pointer().map(crate::ui::pressable)
                .hover(move |h| h.text_color(rgb(p.ink)))
                .on_click(cx.listener(move |s, _, w, cx| {
                    act(s, w, cx);
                    cx.notify()
                }))
        })
}
fn pictogram(name: &str, sz: f32) -> Icon {
    Icon::default()
        .path(format!("lucide/{name}.svg"))
        .size(px(sz))
}
fn tool(
    id: &'static str,
    name: &str,
    title: &'static str,
    enabled: bool,
    active: bool,
    p: Palette,
    cx: &Context<Studio>,
    act: impl Fn(&mut Studio, &mut Window, &mut Context<Studio>) + 'static,
) -> Stateful<Div> {
    row()
        .id(id)
        .debug_selector(move || id.into())
        .size(px(30.))
        .justify_center()
        .rounded(px(4.))
        .flex_none()
        .child(pictogram(name, 16.))
        .tooltip(move |w, cx| Tooltip::new(title).rounded(crate::ui::control_radius()).build(w, cx))
        .when(active, |b| b.bg(rgb(p.active)).text_color(rgb(p.brand)))
        .when(!enabled, |b| b.opacity(0.42))
        .when(enabled, |b| {
            b.cursor_pointer().map(crate::ui::pressable)
                .hover(move |h| h.bg(rgb(p.hover)))
                .on_click(cx.listener(move |s, _, w, cx| {
                    act(s, w, cx);
                    cx.notify()
                }))
        })
}
#[derive(Default)]
struct Elements {
    epoch: u64,
    busy: bool,
    connected: bool,
    session: Option<String>,
    picking: bool,
    error: Option<(&'static str, String)>,
    image: Option<Arc<gpui::Image>>,
    frame: Option<Value>,
    nodes: Vec<Value>,
    children: HashMap<i64, Vec<usize>>,
    by_id: HashMap<i64, usize>,
    expanded: HashSet<usize>,
    selected: Option<usize>,
    hovered: Option<usize>,
    viewport: std::rc::Rc<std::cell::Cell<Option<Bounds<Pixels>>>>,
    reveal: Option<usize>,
    scroll: ScrollHandle,
    bridge: Arc<bridge::DevtoolState>,
    receiver: Arc<runtime::CaptureState>,
}
#[derive(Default)]
struct Analysis {
    session: Option<Arc<Session>>,
    busy: bool,
    error: Option<String>,
    names: [String; 3],
    source: usize,
    category: usize,
    page: usize,
    details: HashSet<String>,
}
#[derive(Default)]
struct Network {
    status: Value,
    history: Vec<Value>,
    error: Option<String>,
    frame: Option<Arc<gpui::Image>>,
    scope: usize,
    section: usize,
    category: usize,
    target: usize,
    profile: usize,
    instance: usize,
    frames: bool,
    follow: bool,
    scroll: ScrollHandle,
    frozen: Option<Vec<Value>>,
    filename: String,
    story: Option<String>,
    page: usize,
    step_page: usize,
    paused: bool,
}
pub(super) struct DevTool {
    network: bool,
    offline: bool,
    locale: Option<bool>,
    version: u64,
    processes: Vec<observer::GameProcess>,
    pid: Option<u32>,
    elements: Elements,
    analysis: Analysis,
    live: Network,
    query: Entity<InputState>,
    json: Entity<InputState>,
    search: Entity<InputState>,
    marker: Entity<InputState>,
    logs: Entity<InputState>,
    mechanisms: Entity<InputState>,
}
impl DevTool {
    pub(super) fn new(w: &mut Window, cx: &mut Context<Studio>) -> Self {
        let d = Self {
            network: false,
            offline: false,
            locale: None,
            version: 0,
            processes: Vec::new(),
            pid: None,
            elements: Default::default(),
            analysis: Default::default(),
            live: Network {
                frames: true,
                follow: true,
                ..Default::default()
            },
            query: field(w, cx, ""),
            json: cx.new(|cx| {
                InputState::new(w, cx)
                    .code_editor("json")
                    .line_number(true)
                    .soft_wrap(false)
            }),
            search: field(w, cx, ""),
            marker: field(w, cx, ""),
            logs: field(w, cx, ""),
            mechanisms: field(w, cx, ""),
        };
        for (i, f) in [&d.query, &d.search, &d.marker, &d.logs, &d.mechanisms]
            .into_iter()
            .enumerate()
        {
            cx.subscribe(f, move |s, _, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    let d = &mut s.shell.devtool;
                    if i == 1 {
                        d.analysis.page = 0
                    }
                    if matches!(i, 3 | 4) {
                        d.live.page = 0;
                        d.live.step_page = 0;
                        d.live.story = None;
                    }
                    cx.notify()
                }
            })
            .detach()
        }
        d
    }
    fn process(&self, live: bool, l: Locale, cx: &Context<Studio>) -> Div {
        let labels = self
            .processes
            .iter()
            .map(|v| format!("{} · PID {}", v.name, v.pid))
            .collect::<Vec<_>>();
        let selected = self.processes.iter().position(|v| Some(v.pid) == self.pid);
        let locked = self.live.status["running"] == true;
        let placeholder = if live { msg(l, "r.noProcesses") } else { "" };
        let name = selected
            .and_then(|i| labels.get(i))
            .cloned()
            .unwrap_or_else(|| placeholder.into());
        if locked || labels.is_empty() {
            let p = *cx.global::<Palette>();
            return row()
                .w(px(if live { 196. } else { 240. }))
                .h(px(28.))
                .max_w_full()
                .px_2()
                .justify_between()
                .border_1()
                .border_color(rgb(p.line))
                .bg(rgb(p.surface))
                .rounded(px(3.))
                .text_size(px(12.))
                .when(live || locked, |r| r.opacity(0.52))
                .child(div().truncate().child(name))
                .child(Icon::new(IconName::ChevronDown).size(px(14.)));
        }
        div().w(px(240.)).max_w_full().child(menu(
            if live {
                "dev-live-process"
            } else {
                "dev-process"
            },
            labels,
            selected,
            placeholder,
            cx,
            |s, i, _, cx| {
                let pid = s.shell.devtool.processes.get(i).map(|v| v.pid);
                s.devtool_pid(pid);
                cx.notify()
            },
        ))
    }
}
impl Studio {
    pub(super) fn mount_devtool(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.shell.page != Page::Runtime {
            return;
        }
        let d = &mut self.shell.devtool;
        let l = self.language;
        if let Some(i) = d.elements.reveal.take() {
            self.select_element(i, true, w, cx);
        }
        let d = &mut self.shell.devtool;
        if d.locale != Some(l.0) {
            d.locale = Some(l.0);
            for (f, key) in [
                (&d.query, "e.search"),
                (&d.search, "d.search"),
                (&d.marker, "d.markerText"),
                (&d.logs, "r.search"),
                (&d.mechanisms, "m.search"),
            ] {
                f.update(cx, |v, cx| v.set_placeholder(msg(l, key), w, cx));
            }
        }
    }
    fn devtool_pid(&mut self, pid: Option<u32>) {
        if self.shell.devtool.pid == pid {
            return;
        }
        let d = &mut self.shell.devtool;
        d.elements = Elements {
            epoch: d.elements.epoch + 1,
            ..Default::default()
        };
        d.pid = pid;
        d.live.frame = None;
    }
    pub(super) fn release_devtool(&mut self) {
        let d = &mut self.shell.devtool;
        d.version += 1;
        d.elements = Elements {
            epoch: d.elements.epoch + 1,
            ..Default::default()
        };
        d.live.frame = None;
        d.live.paused = false;
        d.live.status = Value::Null;
        d.live.history.clear();
    }
    pub(super) fn activate_devtool(&mut self, cx: &mut Context<Self>) {
        if self.smoke {
            return;
        }
        let Some(app) = self.shell.services.clone() else {
            return;
        };
        let d = &mut self.shell.devtool;
        d.version += 1;
        let version = d.version;
        self.poll_observer(app.clone(), version, cx);
        let scan = cx
            .background_executor()
            .spawn(async move { app.block_on(observer::observer_list_processes()) });
        cx.spawn(async move |this, cx| {
            let result = scan.await;
            let _ = this.update(cx, |s, cx| {
                let d = &mut s.shell.devtool;
                if d.version != version || s.shell.page != Page::Runtime {
                    return;
                }
                match result {
                    Ok(processes) => {
                        d.processes = processes;
                        let pid = d
                            .pid
                            .filter(|pid| d.processes.iter().any(|p| p.pid == *pid))
                            .or_else(|| d.processes.first().map(|p| p.pid));
                        d.live.error = None;
                        s.devtool_pid(pid);
                    }
                    Err(e) => d.live.error = Some(error_text(e)),
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn devtool_view(&self, p: Palette, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let l = p.language;
        let d = &self.shell.devtool;
        let mut body = stack()
            .flex_1()
            .p(px(16.))
            .gap_0()
            .text_size(px(13.))
            .child(
                row()
                    .flex_none()
                    .flex_wrap()
                    .gap(px(16.))
                    .child(heading(msg(l, "r.title")).text_size(px(16.)))
                    .child(
                        row()
                            .gap_1()
                            .child(tab(
                                "dev-elements",
                                msg(l, "e.elements"),
                                !d.network,
                                true,
                                p,
                                cx,
                                |s, _, _| s.shell.devtool.network = false,
                            ))
                            .child(tab(
                                "dev-console",
                                msg(l, "e.console"),
                                false,
                                false,
                                p,
                                cx,
                                |_, _, _| {},
                            ))
                            .child(tab(
                                "dev-network",
                                msg(l, "e.network"),
                                d.network,
                                true,
                                p,
                                cx,
                                |s, _, _| {
                                    let d = &mut s.shell.devtool;
                                    d.elements.control(d.pid, "clear", None);
                                    d.network = true
                                },
                            )),
                    ),
            );
        if !d.network {
            return body.child(self.element_view(p, w, cx));
        }
        body = body.child(
            row()
                .justify_end()
                .mb(px(12.))
                .gap_0()
                .child(command(
                    "dev-live",
                    msg(l, "e.capture"),
                    true,
                    !d.offline,
                    cx,
                    |s, _, cx| {
                        s.shell.devtool.offline = false;
                        cx.notify()
                    },
                ))
                .child(command(
                    "dev-static",
                    msg(l, "e.analysis"),
                    true,
                    d.offline,
                    cx,
                    |s, _, cx| {
                        s.shell.devtool.offline = true;
                        cx.notify()
                    },
                )),
        );
        if d.offline {
            body.child(self.diagnostic_view(p, cx))
        } else {
            body.child(self.network_view(p, w, cx))
        }
    }
}
