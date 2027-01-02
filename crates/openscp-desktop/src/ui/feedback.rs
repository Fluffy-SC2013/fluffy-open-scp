//! Render diagnostics in the current language without changing the recorded
//! error, phase, asset identifiers or raw build and capture logs.
use super::*;

// Some dialogs only report errors inline. Scope collection to the current
// Studio render, restoring the outer scope on re-entry or early return.
use std::collections::HashSet;
type Reports = Option<HashSet<String>>;
thread_local! {
    static REPORTS: std::cell::RefCell<Reports> = const { std::cell::RefCell::new(None) };
}
pub(super) struct Banners(Reports);
impl Banners {
    pub(super) fn begin() -> Self {
        Self(REPORTS.replace(Some(HashSet::new())))
    }
    pub(super) fn finish(self) -> HashSet<String> {
        REPORTS.take().unwrap_or_default()
    }
}
impl Drop for Banners {
    fn drop(&mut self) { REPORTS.set(self.0.take()); }
}
pub(super) fn banner(p: Palette, raw: &str) -> Div {
    REPORTS.with_borrow_mut(|set| {
        if let Some(set) = set { set.insert(raw.to_owned()); }
    });
    div()
        .flex_none()
        .w_full()
        .min_w_0()
        .py_2()
        .px_3()
        .rounded(px(4.))
        .bg(Hsla::from(rgb(p.danger)).opacity(0.10))
        .border_l_2()
        .border_color(rgb(p.danger))
        .text_color(rgb(p.danger))
        .text_size(px(13.))
        .line_height(px(19.))
        .child(message(raw, p.language))
}

#[path = "feedback_behavior.rs"]
mod behavior;
pub(super) use behavior::note as behavior_note;

pub(super) fn message(raw: &str, l: Locale) -> String {
    let raw = raw.trim();
    let body = raw
        .split_once(" · ")
        .filter(|(code, _)| {
            code.chars()
                .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
        })
        .map_or(raw, |(_, s)| s);
    let stage = raw.split(" · ").next().unwrap_or_default();
    let preview = match stage {
        "package_preview_timeout" => Some(l.t(
            "预览超时。请重试或选择其他资源。",
            "Preview timed out. Retry or select another resource.",
        )),
        "package_preview_frame" => Some(l.t(
            "无法绘制预览。请重新打开模型或选择其他资源。",
            "Could not draw the preview. Reopen the model or select another resource.",
        )),
        "package_preview_read" | "package_preview_model" if body.contains("input.size") => Some(l.t(
            "资源过大，无法预览。请选择其他资源。",
            "This resource is too large to preview. Select another resource.",
        )),
        "package_preview_model" if body.contains("entry.index") || body.contains("mesh.missing") => Some(l.t(
            "找不到可显示的模型。请检查同目录下的游戏资源包，或选择其他模型。",
            "No displayable mesh found. Check the game packages in this folder or select another model.",
        )),
        "package_preview_model" => Some(l.t(
            "无法加载模型。请重试或选择其他模型。",
            "Could not load the model. Retry or select another model.",
        )),
        "package_preview_read" => Some(l.t(
            "无法解析此资源。请重试或选择其他资源。",
            "Could not read this resource. Retry or select another resource.",
        )),
        _ => None,
    };
    if let Some(text) = preview {
        return text.into();
    }
    if let Some(text) = behavior::issue(raw, l).or_else(|| (body != raw).then(|| behavior::issue(body, l)).flatten()) {
        return text;
    }
    if matches!(raw.split(" · ").next(), Some("panel_library_failed" | "panel_preview_failed" | "panel_project_failed")) || matches!(body, "PANEL_REVISION_CONFLICT" | "PANEL_SHELL_INVALID") {
        let text = if body.contains("PANEL_GAME_DATA_REQUIRED") {
            l.t("请先在设置中选择游戏数据目录，再重新加载建筑面板。", "Select the game data folder in Settings, then reload the building panel.")
        } else if body.contains("PANEL_SOURCE_MISSING") || body.contains("PANEL_SOURCES_REQUIRED") {
            l.t("缺少建筑面板所需的资源包。请检查游戏数据目录和项目依赖。", "A required panel package is missing. Check the game data folder and project dependencies.")
        } else if body.contains("PANEL_SOURCE_CHANGED") {
            l.t("面板依赖的游戏包已变更，请核对项目依赖。", "A game package has changed. Check the panel dependencies.")
        } else if body.contains("PANEL_REVISION_CONFLICT") {
            l.t("建筑面板已在其他位置修改，请重新打开项目后再保存。", "The building panel changed externally. Reopen the project before saving.")
        } else if raw.starts_with("panel_preview_failed") {
            l.t("无法预览建筑面板，请检查游戏资源和网页运行环境后重试。", "Panel preview failed. Check the game packages and WebView2, then retry.")
        } else if raw.starts_with("panel_library_failed") || body.contains("PANEL_SHELL_INVALID") {
            l.t("无法加载原版面板控件。请检查游戏数据目录和资源包是否完整。", "Could not load the game controls. Check the game data folder and its packages.")
        } else {
            l.t("无法读写建筑面板配置，请检查项目文件。", "Could not read or write the building panel configuration. Check the project files.")
        };
        return text.to_owned();
    }
    let annex = body.contains("ANNEX ");
    if let Some((_, tail)) = body.split_once("enlarge the Lot to at least ")
        && let Some(size) = tail.split_whitespace().next()
        && size.parse::<f64>().is_ok_and(|n| n.is_finite() && n > 0.)
    {
        let subject = if annex {
            l.t("附楼", "The annex")
        } else {
            l.t("建筑", "The building")
        };
        return if l.0 {
            format!(
                "{subject} would change the parcel footprint. Increase both lot dimensions to at least {size} m before choosing this street edge."
            )
        } else {
            format!(
                "{subject}超出地块范围。请将地块的宽度和进深都扩大到至少 {size} 米，再选择这条临街边。"
            )
        };
    }
    let known = match body {
        "input.size" | "texture.size" | "map.terrain.invalidImageDimensions" => l.t(
            "文件过大或尺寸不支持，高度图须为正方形，最长边 8192 像素",
            "Unsupported size. Heightmaps must be square. Maximum dimension is 8192 px.",
        ),
        "lot.invalid" | "lot.file" | "lot.mask" | "lot.incomplete" => l.t(
            "地块配置或遮罩缺失、无效或过大。",
            "Missing, invalid or oversized Lot metadata or mask.",
        ),
        "lot.project" | "lot.scene" => l.t(
            "项目或场景不支持地面编辑。",
            "This project or scene does not support Lot editing.",
        ),
        "lot.changed" => l.t(
            "地块文件已在外部修改，请重新加载。",
            "Lot files changed externally. Reload to continue.",
        ),
        "lot.rollback" => l.t(
            "无法恢复原文件，请检查地面文件后重试。",
            "Could not restore all files. Check the Lot files before retrying.",
        ),
        "input.unsupported" => l.t(
            "暂不支持预览该资源",
            "Preview unavailable for this resource",
        ),
        "viewport.adapter" | "viewport.surface" | "viewport.window" => l.t(
            "无法创建 DirectX 12 视口",
            "Could not create a DirectX 12 viewport",
        ),
        "viewport.windows" => l.t("此视口需要 Windows", "This viewport requires Windows"),
        "scene.changed" | "mapEditor.projectChanged" => l.t(
            "项目文件已变化，请重新打开项目",
            "Project files changed. Reopen the project.",
        ),
        "mapEditor.heightMismatch" => l.t(
            "高度图回读不一致，项目未更新",
            "Heightmap verification failed. Project unchanged.",
        ),
        "mapEditor.notMap" => l.t(
            "请选择已有地图项目的 package.json",
            "Choose package.json from a saved map project",
        ),
        "mapEditor.invalidGreatWork" => l.t(
            "请在城内陆地选择未被其他伟大工程使用的点位。",
            "Choose a distinct Great Work site on land inside the CityBox.",
        ),
        "mapEditor.greatWorkAccess" => l.t(
            "工程无法接入高速，请移到靠近地面高速的连续陆地上。",
            "Move the site onto land with a clear connection to a ground highway.",
        ),
        "mapEditor.invalidRoute" => l.t(
            "路线无效，请检查控制点位置、高度及数量。",
            "Invalid route. Check control point positions, elevation and count.",
        ),
        "scene.empty" | "scene.units" => {
            l.t("场景没有可移动的单元", "No movable units in this scene")
        }
        "scene.writes" | "scene.bin" | "scene.matrix" => {
            l.t("场景编辑数据无效", "Invalid scene editing data")
        }
        "startup.worker" => l.t(
            "无法准备文件或图形设备，请重新打开。",
            "Could not prepare the file or graphics device. Reopen to retry.",
        ),
        "output.type" => l.t(
            "场景副本请使用 .json，图像请使用 .png",
            "Use .json for scenes and .png for images",
        ),

        "flow.stale" | "lot.stale" => l.t(
            "项目已在外部修改，请重新加载后重试。",
            "The project changed externally. Reload it and try again.",
        ),
        "behavior.missing" => l.t("请先保存建筑场景。", "Save the building scene first."),
        "behavior.invalid" | "flow.invalidConfig" => l.t(
            "场景配置无效，请检查项目设置。",
            "Invalid scene configuration. Check project settings.",
        ),
        "flow.schemaMissing" => l.t(
            "找不到项目配置文件，请检查项目目录。",
            "Project configuration file missing. Check the project folder.",
        ),
        "flow.contentMismatch" => l.t(
            "回读数据与保存内容不一致。",
            "The saved data did not pass verification.",
        ),
        "flow.cycle" => l.t(
            "此连接会形成循环依赖。",
            "This connection would create a dependency cycle.",
        ),
        "flow.invalidLink" | "flow.invalidSlot" => l.t(
            "连接方向或资源类型不匹配。",
            "The connection direction or resource type is incompatible.",
        ),
        _ => return describe(body, l),
    };
    known.to_owned()
}
fn describe(body: &str, l: Locale) -> String {
    let chinese = body.chars().any(|ch| ('一'..='鿿').contains(&ch));
    let lower = body.to_ascii_lowercase();
    let mixed = chinese
        && body
            .split_whitespace()
            .filter(|word| word.chars().all(|c| c.is_ascii_alphabetic()))
            .take(3)
            .count()
            >= 3;
    if !l.0 && chinese && !mixed && !body.contains("] ") {
        return body.to_owned();
    }
    for (markers, zh, en) in [
        (
            &[
                "permission denied",
                "access is denied",
                "os error 5)",
                "拒绝访问",
            ][..],
            "没有访问权限，请检查目录权限和文件占用情况。",
            "Access denied. Check folder permissions and whether the file is in use.",
        ),
        (
            &["os error 32)", "sharing violation", "正在使用"],
            "文件正被其他程序使用，请关闭占用后重试。",
            "The file is in use. Close it and try again.",
        ),
        (
            &[
                "not found",
                "cannot find",
                "no such file",
                "os error 2)",
                "os error 3)",
                "找不到文件",
            ],
            "找不到所需文件或目录，请检查路径。",
            "Required file or folder not found. Check the path.",
        ),
        (
            &["already exists", "os error 183)", "已存在"],
            "目标已存在，请更换名称或位置。",
            "The destination already exists. Choose another name or location.",
        ),
        (
            &["timed out", "timeout", "超时"],
            "操作超时，请稍后重试。",
            "The operation timed out. Try again later.",
        ),
        (
            &[
                "network",
                "connection refused",
                "failed to connect",
                "连接失败",
            ],
            "连接失败，请检查网络和服务状态。",
            "Connection failed. Check the network and service status.",
        ),
        (
            &["street placement", "streetfacing"],
            "临街边与地块配置不匹配，请检查地块尺寸和朝向。",
            "The street edge does not match the lot. Check its size and orientation.",
        ),
        (
            &["lotmask", "lot mask"],
            "地块遮罩缺失或无效，请重新应用地面。",
            "The lot mask is missing or invalid. Apply the ground again.",
        ),
        (
            &["material", "texture"],
            "材质或贴图校验失败，请检查贴图文件和材质槽绑定。",
            "Material or texture validation failed. Check texture files and slot bindings.",
        ),
        (
            &["model", "mesh", "lotm"],
            "模型校验失败，请检查文件、尺寸和导入设置。",
            "Model validation failed. Check the file, dimensions and import settings.",
        ),
        (
            &["scene-semantics", "behavior-bind"],
            "场景配置校验失败，请检查建筑、附楼和行为设置。",
            "Scene validation failed. Check the building, annex and behavior settings.",
        ),
        (
            &["compute-identity", "identity-closure"],
            "无法确定资源标识，请检查项目资源及其引用。",
            "Resource identification failed. Check the project assets and references.",
        ),
        (
            &["readback", "verification failed"],
            "写入结果未通过回读校验，请检查输出文件。",
            "Output verification failed. Check the written files.",
        ),
        (
            &[
                "invalid json",
                "expected value",
                "expected ident",
                "eof while parsing",
            ],
            "配置文件格式不正确或内容不完整。",
            "The configuration file is malformed or incomplete.",
        ),
        (
            &["missing", "required", "preflight"],
            "缺少必填配置或依赖，请检查项目设置。",
            "Required configuration or dependencies are missing. Check project settings.",
        ),
    ] {
        if markers.iter().any(|x| lower.contains(x)) {
            if l.0 && !chinese {
                return body.to_owned();
            }
            return l.t(zh, en).to_owned();
        }
    }
    if l.0 && !chinese && !body.is_empty() {
        return body.to_owned();
    }
    if !l.0 && chinese && !mixed && !body.contains("] ") {
        return body.to_owned();
    }
    l.t(
        "操作未完成，请检查输入和项目配置。",
        "The operation failed. Check the input and project settings.",
    )
    .to_owned()
}

#[cfg(test)]
mod tests {
    use super::{Locale, message};
    #[test]
    fn studio_feedback_translates_recorded_errors_when_language_changes() {
        let raw = "[compute-identity] ANNEX Oracle-D: [scene-semantics] street placement: the game would change the parcel footprint to fit the model bounds; enlarge the Lot to at least 136.78 on both axes before selecting this edge";
        let zh = message(raw, Locale(false));
        assert!(
            zh.contains("附楼")
                && zh.contains("136.78 米")
                && !zh.chars().any(|c| c.is_ascii_alphabetic())
        );
        assert!(message(raw, Locale(true)).contains("both lot dimensions"));
        for code in [
            "lot.changed",
            "READ_FAILED · Access is denied. (os error 5)",
            "unrecognized exception",
            "package_preview_read · internal_error · decoder",
            "package_preview_model · entry.index",
            "package_preview_frame · failed",
            "package_preview_timeout · package_preview_model",
            "panel_library_failed · PANEL_GAME_DATA_REQUIRED",
            "panel_project_failed · PANEL_REVISION_CONFLICT",
            "panel_preview_failed · PANEL_SHELL_INVALID",
        ] {
            let localized = message(code, Locale(false));
            assert!(
                !localized.chars().any(|c| c.is_ascii_alphabetic()),
                "{localized}"
            );
            assert_ne!(localized, message(code, Locale(true)));
        }
        assert_eq!(message("请选择临街边。", Locale(false)), "请选择临街边。");
    }
}
