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
        .find(|j| j.status == BuildJobStatus::Finished)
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
impl Studio {
    pub(super) fn capture_filters(&self, p: Palette, cx: &Context<Self>) -> Div {
        let pr = &self.shell.project;
        let l = p.language;
        let analysis = &self.shell.analysis;
        let mut pane = stack().gap_1().flex_none();
        let map = matches!(pr.kind_name.as_str(), "map" | "map_resources");
        if !map {
            if let Some(error) = &pr.targets.error {
                pane = pane.child(muted(p, error.clone()).text_color(rgb(p.danger)))
            }
            let mut choices = row().flex_wrap().child(ctl(
                "all-capture-targets",
                l.t("全部资源", "All resources"),
                analysis.units.is_empty(),
                cx,
                |s, _, cx| {
                    s.shell.analysis.units.clear();
                    s.shell.analysis.filter_logs(cx)
                },
            ));
            for (i, (path, ids)) in pr.targets.choices.iter().enumerate() {
                let ids = ids.clone();
                let Some(&host) = ids.first() else { continue };
                let title = format!("{} · 0x{host:08X}", path.rsplit('/').next().unwrap_or(path));
                let tip = ids
                    .iter()
                    .map(|id| format!("0x{id:08X}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                choices = choices.child(
                    ctl(
                        ("capture-host", i),
                        title,
                        analysis.units == ids,
                        cx,
                        move |s, _, cx| {
                            s.shell.analysis.units = ids.clone();
                            s.shell.analysis.filter_logs(cx)
                        },
                    )
                    .tooltip(move |w, cx| {
                        gpui_component::tooltip::Tooltip::new(tip.clone()).build(w, cx)
                    }),
                );
            }
            if !pr.targets.choices.is_empty() {
                pane = pane.child(choices)
            } else {
                pane = pane.child(muted(
                    p,
                    l.t(
                        "尚无可识别的建筑构建产物。",
                        "No saved building package was found.",
                    ),
                ))
            }
        }
        let mut metrics = row().flex_wrap();
        for (i, &(key, zh, en)) in std::iter::once(&("", "全部", "All"))
            .chain(if map { LAYERS } else { METRICS })
            .enumerate()
        {
            metrics = metrics.child(
                ctl(
                    ("capture-filter", i),
                    l.t(zh, en),
                    analysis.metric == key,
                    cx,
                    move |s, _, cx| {
                        s.shell.analysis.metric = key;
                        s.shell.analysis.filter_logs(cx)
                    },
                )
                .debug_selector(move || format!("capture-filter-{i}").into()),
            );
        }
        pane.child(metrics)
    }
}
