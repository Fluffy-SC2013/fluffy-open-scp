//! BuildActionsPanel.vue and src/lib/buildStageLabel.ts. Only translate
//! labels. Keep IDs and raw errors intact in the saved job.
use super::*;
use service::asset_build_m1::events::StageEvent;
pub(super) fn steps(events: &[StageEvent]) -> Vec<&StageEvent> {
    let mut order = Vec::new();
    let mut index = std::collections::HashMap::new();
    for event in events {
        if let Some(&i) = index.get(&event.stage) {
            order[i] = event
        } else {
            index.insert(&event.stage, order.len());
            order.push(event)
        }
    }
    order
}
pub(in crate::ui::shell) fn label(key: &str, l: Locale) -> String {
    match key {
        "map::saved_project" => l.t(
            "编译已保存的地图并校验产物",
            "Build and verify the saved map",
        ),
        "other" => l.t("其他构建步骤", "Additional build step"),
        "distribution::clean" => l.t("清理上次构建产物", "Clean previous build outputs"),
        "numeric::package" => l.t(
            "编译数值资产并校验回读",
            "Compile numeric assets and verify readback",
        ),
        "distribution::package" => l.t("封装发布产物", "Package distribution artifact"),
        "project-preflight" => l.t("校验项目配置", "Validate project configuration"),
        "load-inputs" => l.t("读取构建输入", "Load build inputs"),
        "insert-textures" => l.t("编译纹理", "Compile textures"),
        "insert-model" => l.t("编译建筑模型", "Compile building model"),
        "validate-paths" => l.t("校验路径", "Validate paths"),
        "compute-identity" => l.t("计算资源身份", "Compute resource identities"),
        "property-patches" => l.t("应用属性修改", "Apply property changes"),
        "scene-semantics" => l.t("编译场景配置", "Compile scene configuration"),
        "behavior-bind" => l.t("绑定建筑行为", "Bind building behaviors"),
        "panel-bind" => l.t("构建建筑面板", "Build building panels"),
        "layout-contract" => l.t("校验数据布局", "Validate data layout"),
        "menu-contract" => l.t("校验建筑菜单", "Validate building menu"),
        "delta-audit" => l.t("审计增量修改", "Audit incremental changes"),
        "vanilla-shadow-strip" => l.t("移除原版资源覆盖", "Remove vanilla resource overrides"),
        "material-binding-contract" => l.t("校验材质绑定", "Validate material bindings"),
        "identity-closure" => l.t("整理资源依赖闭包", "Resolve resource dependency closure"),
        "golden-shape" => l.t("校验基准结构", "Validate baseline structure"),
        "materialize-and-link" => l.t(
            "写入资源并生成游戏包",
            "Write resources and generate package",
        ),
        "cache-reuse" => l.t("复用已验证的构建缓存", "Reuse verified build cache"),
        "vanilla-variant" => l.t("构建原版建筑变体", "Build vanilla building variant"),
        "filter::package" => l.t("滤镜与菜单打包", "Compile filters and menu"),
        "camera::package" => l.t(
            "打包摄像机资源并回读验证",
            "Package and verify camera resources",
        ),
        "road::compile" => l.t("构建道路资源包", "Compile road package"),
        "map_resources::preflight" => l.t("校验地图来源", "Validate map source"),
        "map_resources::patch" => l.t("写入资源格", "Edit resource cells"),
        "map_resources::verify" => l.t("回读构建产物", "Verify output"),
        "adapter" => l.t("已保存的建筑场景", "Saved building scene"),
        _ if l.0 => return format!("Build stage {key}"),
        _ => "构建步骤",
    }
    .to_owned()
}
pub(super) fn elapsed(t: u64, l: Locale) -> String {
    match t {
        0..=999 => format!("{t} {}", l.t("毫秒", "ms")),
        1_000..=59_999 => format!("{:.2} {}", t as f64 / 1000., l.t("秒", "s")),
        _ => format!(
            "{} {} {} {}",
            t / 60_000,
            l.t("分", "min"),
            t / 1000 % 60,
            l.t("秒", "s")
        ),
    }
}
pub(super) fn artifact(path: &str) -> Option<String> {
    let path = path.replace('\\', "/");
    let rel = path
        .rfind("/.build/")
        // Camera and road can return a native path under build/ before
        // distribution packaging writes .build/releases/.
        .or_else(|| path.rfind("/build/"))
        .map(|i| &path[i + 1..])
        .unwrap_or(&path);
    ((rel.starts_with(".build/") || rel.starts_with("build/"))
        && !rel
            .split('/')
            .any(|v| matches!(v, "" | "." | "..") || v.contains(':')))
    .then(|| rel.to_string())
}
#[cfg(test)]
mod tests {
    use super::{Locale, artifact, elapsed, label};
    #[test]
    fn studio_history_limits_reveal_to_project_outputs() {
        for p in [
            "D:/old/.build/file.package",
            ".build/file.package",
            r"\\?\D:\mod\.build\file.package",
        ] {
            assert_eq!(artifact(p).as_deref(), Some(".build/file.package"));
        }
        assert_eq!(
            artifact("D:/saved/Studio camera/build/OpenSCP-Camera.package").as_deref(),
            Some("build/OpenSCP-Camera.package")
        );
        for p in [
            "build/../../another_project",
            "package.json",
            ".build/../outside",
            ".build//outside",
            ".build/",
            "..\\outside",
            "other/file",
        ] {
            assert!(artifact(p).is_none())
        }
        assert_eq!(elapsed(60100, Locale(false)), "1 分 0 秒");
        assert_ne!(
            label("behavior-bind", Locale(false)),
            label("behavior-bind", Locale(true))
        );
    }
}
