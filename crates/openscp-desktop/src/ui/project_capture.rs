//! Resolve the same host and component IDs as useAssetCapture.ts from the
//! saved package. Events come exclusively from the archive or an imported log.
use super::*;
#[derive(Default)]
pub(super) struct Targets {
    choices: Vec<(String, Vec<u32>)>,
    error: Option<String>,
}
pub(super) async fn targets(a: &Services, project: &str, jobs: &[BuildJob]) -> Targets {
    let mut paths = Vec::new();
    let mut data = Targets::default();
    if let Ok(summary) = service::mod_project_repo::mod_project_repo_summary(
        &a.state,
        CodeProjectRequest {
            project: project.to_owned(),
        },
    )
    .await
    {
        for release in summary.releases {
            if release
                .relative_path
                .to_ascii_lowercase()
                .ends_with(".package")
            {
                paths.push(release.relative_path)
            }
        }
    }
    if let Some(path) = jobs
        .iter()
        .filter(|j| j.status == BuildJobStatus::Finished)
        .max_by_key(|j| j.submitted_at_ms)
        .and_then(|j| j.result.as_ref())
        .and_then(|v| v["path"].as_str())
        .and_then(stages::artifact)
        && !paths.contains(&path)
    {
        paths.push(path)
    }
    for path in paths.into_iter().take(8) {
        let request = || CodePathRequest {
            project: project.to_owned(),
            relative_path: path.clone(),
        };
        let ids = match code_package_observable_units(&a.state, request(), None).await {
            Ok(ids) => ids,
            Err(err) => {
                data.error = Some(error_text(err));
                continue;
            }
        };
        for host in ids {
            let members = match code_package_observable_units(&a.state, request(), Some(host)).await
            {
                Ok(members) => members,
                Err(err) => {
                    data.error = Some(error_text(err));
                    vec![host]
                }
            };
            data.choices.push((path.clone(), members));
        }
    }
    data
}
type Metric = (&'static str, &'static str, &'static str);
const LAYERS: &[Metric] = &[
    ("coal", "煤炭", "Coal"),
    ("ore", "矿石", "Ore"),
    ("oil", "石油", "Oil"),
    ("cityWaterTable", "地下水", "Water table"),
    ("wind", "风向", "Wind"),
    ("radiation", "辐射", "Radiation"),
    ("groundPollution", "土地污染", "Ground pollution"),
];
const METRICS: &[Metric] = &[
    ("vehicles", "车辆", "Vehicles"),
    ("workers", "劳工", "Workers"),
    ("tourists", "游客", "Tourists"),
    ("lighting", "夜间灯光", "Night lighting"),
    ("utilities", "城市服务", "City services"),
    ("commerce", "零售", "Retail"),
    ("economy", "收支", "Accounts"),
    ("residence", "住宅", "Residence"),
    ("education", "教育", "Education"),
    ("visitors", "访客", "Visitors"),
    ("trees", "绿化", "Trees"),
    ("localBins", "其他本地资源", "Other local resources"),
    ("transactions", "运输事务", "Transport transactions"),
];
// VehicleInventory.vue consumes the latest matching status object. Only
// parse persisted events and explicitly opened JSONL files in the desktop.
#[derive(Default, Clone, Debug, PartialEq)]
pub(in crate::ui::shell) struct Inventory {
    ready: bool,
    matched: bool,
    readings: [Option<u64>; 6],
}
impl Inventory {
    pub(in crate::ui::shell) fn read(lines: &[String], units: &[u32]) -> Self {
        let keys = units
            .iter()
            .map(|id| (format!("{id:08x}"), id.to_string()))
            .collect::<Vec<_>>();
        for line in lines.iter().rev() {
            if !line.contains("\"vehicles\"") {
                continue;
            }
            if !keys.is_empty() {
                let lower = line.to_ascii_lowercase();
                if !keys.iter().any(|(hex, id)| {
                    lower.contains(hex)
                        || lower.split(|c: char| !c.is_ascii_digit()).any(|v| v == id)
                }) {
                    continue;
                }
            }
            let Ok(value) = serde_json::from_str::<serde_json::Value>(line) else {
                continue;
            };
            for path in [
                "/status",
                "/payload/status",
                "/data/status",
                "/detail/status",
                "/data",
                "/payload",
                "/detail",
                "",
            ] {
                let Some(snapshot) = value.pointer(path) else {
                    continue;
                };
                let Some(cars) = snapshot.get("vehicles").filter(|v| v.is_object()) else {
                    continue;
                };
                let counts = &cars["counts"];
                let total = counts
                    .as_object()
                    .filter(|m| !m.is_empty())
                    .and_then(|m| m.values().try_fold(0u64, |n, v| n.checked_add(v.as_u64()?)));
                return Self {
                    ready: snapshot["ready"] == true,
                    matched: snapshot["matched"] == true
                        || snapshot["matched"].as_u64().unwrap_or(0) > 0,
                    readings: [
                        total,
                        total.map(|_| cars["added"].as_u64().unwrap_or(0)),
                        total.map(|_| cars["removed"].as_u64().unwrap_or(0)),
                        counts["carW1"].as_u64(),
                        counts["carW2"].as_u64(),
                        counts["carW3"].as_u64(),
                    ],
                };
            }
        }
        Self::default()
    }
    fn view(&self, p: Palette) -> Div {
        let l = p.language;
        let status = if !self.ready {
            l.t("等待采样", "Waiting for a sample")
        } else if !self.matched {
            l.t("未匹配到建筑实例", "No matching building instance")
        } else {
            match self.readings[0] {
                None => l.t(
                    "匹配的建筑没有车辆库存读数",
                    "No vehicle inventory readings for matched buildings",
                ),
                Some(0) => l.t("库存为空", "Inventory empty"),
                Some(_) => l.t("库存有车", "Vehicles in inventory"),
            }
        };
        let mut readings = row().items_start().flex_wrap().gap_2();
        for (name, amount) in [
            l.t("最后观测库存", "Last observed inventory"),
            l.t("捕获期间库存增加", "Added during capture"),
            l.t("捕获期间库存减少", "Removed during capture"),
            l.t("W1 车辆", "W1 vehicles"),
            l.t("W2 车辆", "W2 vehicles"),
            l.t("W3 车辆", "W3 vehicles"),
        ]
        .into_iter()
        .zip(self.readings)
        {
            readings = readings.child(
                stack()
                    .flex_1()
                    .min_w(px(92.))
                    .gap_1()
                    .child(muted(p, name))
                    .child(amount.map(|v| v.to_string()).unwrap_or_else(|| "—".into())),
            );
        }
        panel(p).flex_none().py_3().gap_2().child(row().child(heading(l.t("车辆","Vehicles"))).child(muted(p,status)))
            .child(readings).child(muted(p,l.t("汇总所有匹配实例的停车库存。增加和减少来自相邻采样的净变化，逐车进出需用送达事务确认。",
            "Parking inventory across matched instances. Additions and removals are net changes between samples. Individual arrivals and departures require transaction evidence.")))
    }
}

fn picker(
    open: Option<&'static str>,
    id: &'static str,
    label: &'static str,
    caption: String,
    options: Stateful<Div>,
    p: Palette,
    cx: &Context<Studio>,
) -> Div {
    let mut field = stack()
        .relative()
        .w(px(280.))
        .max_w_full()
        .gap_1()
        .flex_none()
        .child(muted(p, label))
        .child(
            row()
                .id(id)
                .debug_selector(move || id.into())
                .h(px(30.))
                .px_2()
                .bg(rgb(p.surface))
                .rounded(px(4.))
                .border_1()
                .border_color(rgb(p.line))
                .cursor_pointer().map(crate::ui::pressable)
                .child(div().flex_1().truncate().child(caption))
                .child(Icon::new(IconName::ChevronDown).size(px(13.)))
                .on_click(cx.listener(move |s, _, _, cx| {
                    let a = &mut s.shell.analysis;
                    a.picker = if a.picker == Some(id) { None } else { Some(id) };
                    cx.notify()
                })),
        );
    if open == Some(id) {
        field = field.child(
            deferred(
                div()
                    .absolute()
                    .top(px(54.))
                    .left_0()
                    .w_full()
                    .occlude()
                    .on_mouse_down_out(cx.listener(|s, _, _, cx| {
                        s.shell.analysis.picker = None;
                        cx.notify()
                    }))
                    .child(options),
            )
            .with_priority(2),
        );
    }
    field
}
fn choices(id: &'static str, p: Palette) -> Stateful<Div> {
    stack()
        .id(id)
        .max_h(px(192.))
        .overflow_y_scroll()
        .p_1()
        .rounded(px(4.))
        .shadow_md()
        .bg(rgb(p.surface))
        .border_1()
        .border_color(rgb(p.line))
}
impl Studio {
    pub(super) fn capture_filters(&self, p: Palette, cx: &Context<Self>) -> Div {
        let pr = &self.shell.project;
        let l = p.language;
        let a = &self.shell.analysis;
        let mut pane = stack().gap_2().flex_none();
        if let Some(e) = &pr.targets.error { pane = pane.child(crate::ui::feedback::banner(p,e)); }
        let map = matches!(pr.kind_name.as_str(), "map" | "map_resources");
        if !map {
            let mut selected = if pr.targets.choices.is_empty() {
                l.t("无可观察的建筑", "No available building")
            } else {
                l.t("全部资源", "All resources")
            }
            .to_string();
            let mut menu = choices("capture-buildings", p).child(
                item("all-capture-targets", a.units.is_empty(), cx, |s, _, cx| {
                    let a = &mut s.shell.analysis;
                    a.units.clear();
                    a.filter_logs(cx)
                })
                .child(l.t("全部资源", "All resources")),
            );
            for (i, (path, ids)) in pr.targets.choices.iter().enumerate() {
                let Some(&host) = ids.first() else { continue };
                let title = format!("{} · 0x{host:08X}", path.rsplit('/').next().unwrap_or(path));
                let ids = ids.clone();
                if a.units == ids {
                    selected = title.clone();
                }
                let tip = ids
                    .iter()
                    .map(|id| format!("0x{id:08X}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                menu = menu.child(
                    item(("capture-host", i), a.units == ids, cx, move |s, _, cx| {
                        let a = &mut s.shell.analysis;
                        a.units = ids.clone();
                        a.filter_logs(cx);
                    })
                    .child(div().flex_1().truncate().child(title))
                    .tooltip(move |w, cx| {
                        gpui_component::tooltip::Tooltip::new(tip.clone()).rounded(crate::ui::control_radius()).build(w, cx)
                    }),
                );
            }
            pane = pane.child(
                row()
                    .items_end()
                    .child(picker(
                        a.picker,
                        "capture-host-picker",
                        l.t("最近构建 / 建筑 ID", "Recent builds / Building ID"),
                        selected,
                        menu,
                        p,
                        cx,
                    ))
                    .child(ctl(
                        "reload-capture",
                        l.t("刷新", "Refresh"),
                        false,
                        cx,
                        |s, _, cx| s.refresh(cx),
                    )),
            );
            pane = pane.child(a.inventory.view(p));
        }
        let mut selected = l.t("全部", "All");
        let mut menu = choices("capture-metrics", p);
        for (i, &(key, zh, en)) in std::iter::once(&("", "全部", "All"))
            .chain(if map { LAYERS } else { METRICS })
            .enumerate()
        {
            if a.metric == key {
                selected = l.t(zh, en);
            }
            menu = menu.child(
                item(
                    ("capture-filter", i),
                    a.metric == key,
                    cx,
                    move |s, _, cx| {
                        s.shell.analysis.metric = key;
                        s.shell.analysis.filter_logs(cx)
                    },
                )
                .child(l.t(zh, en))
                .debug_selector(move || format!("capture-filter-{i}").into()),
            );
        }
        pane.child(picker(
            a.picker,
            "capture-metric-picker",
            l.t("筛选观测指标", "Filter metrics"),
            selected.to_string(),
            menu,
            p,
            cx,
        ))
    }
}
#[cfg(test)]
#[::core::prelude::v1::test]
fn studio_vehicle_inventory_uses_latest_matching_saved_sample() {
    let lines=vec![r#"{"id":32,"status":{"ready":true,"matched":true,"vehicles":{"counts":{"carW1":1,"carW2":2,"carW3":4},"added":3,"removed":1}}}"#.into(),
        r#"{"id":33,"vehicles":{"counts":{"carW1":0}}}"#.into(),"bad json".into()];
    let sample = Inventory::read(&lines, &[32]);
    assert!(sample.ready && sample.matched);
    assert_eq!(
        sample.readings,
        [Some(7), Some(3), Some(1), Some(1), Some(2), Some(4)]
    );
    assert_eq!(Inventory::read(&lines, &[55]), Inventory::default());
    assert_eq!(Inventory::read(&lines, &[]).readings[0], Some(0));
}
