//! Localize workbench diagnostics at display time, including replay from the inbox.
use super::Locale;

pub(super) fn issue(raw: &str, l: Locale) -> Option<String> {
    let s = raw.split_once("OFFICE_PARAMETER: ").map_or(raw, |(_, s)| s);
    if let Some(tail) = raw.split_once("BUILDING_WORKFORCE: ").map(|(_, text)| text) {
        if tail.starts_with("controlnet ") {
            return Some(l.t("控制网是唯一用工模块，各档岗位须与建筑人数相同。留空可自动分配。",
                "The control network must use all workers in each tier. Leave counts blank for automatic allocation.").into());
        }
        let tier = match tail.split_whitespace().next()? {
            "w1" => l.t("低收入", "low-wealth"),
            "w2" => l.t("中收入", "medium-wealth"),
            "w3" => l.t("高收入", "high-wealth"),
            _ => return None,
        };
        return Some(if l.0 {
            format!(
                "Allocated jobs exceed the available {tier} workers. Reduce the manual values or clear a field for automatic allocation."
            )
        } else {
            format!(
                "各模块分配的{tier}岗位合计超过了建筑的{tier}劳工人数。请调低手填人数或留空自动分配。"
            )
        });
    }
    if raw.contains("partial allocation requires a menu office component") {
        return Some(l.t("当前办公与建筑共用岗位。若要单独分配部分岗位，请先配置建筑菜单。","Office jobs share the building payroll. Configure a menu before allocating a separate office share.").into());
    }
    if raw.contains("missing building workforce")
        || raw.contains("configure the building's workforce")
    {
        return Some(
            l.t(
                "请先在建筑信息中填写劳工人数。",
                "Set the workforce under Building information first.",
            )
            .into(),
        );
    }
    if let Some(id) = raw.strip_prefix("? · ") {
        return Some(format!(
            "{} · {id}",
            l.t("未知行为包", "Unknown behavior bundle")
        ));
    }
    if raw.matches(" · ").count() >= 3 && raw.contains(" / ") {
        return Some(l.t("同一组件中的两个行为使用了相同的行为槽，请移除其中一个或修改组合。","Two behaviors on one component use the same slot. Remove one or change the combination.").into());
    }
    if let Some((tier, _)) = s.split_once(" exceeds building allocation") {
        let tier = match tier {
            "w1" => l.t("低收入", "low-wealth"),
            "w2" => l.t("中收入", "medium-wealth"),
            "w3" => l.t("高收入", "high-wealth"),
            _ => return None,
        };
        return Some(if l.0 {
            format!(
                "Office jobs exceed the available {tier} workers. Reduce the allocation or increase this tier under Building information."
            )
        } else {
            format!(
                "办公分配的{tier}岗位超过了建筑的{tier}劳工人数。请调低办公分配，或在建筑信息中增加这一档的人数。"
            )
        });
    }
    if let Some((_, range)) = raw.split_once("openingMinimum ")
        && let Some((min, max)) = range.split_once("..")
        && let (Ok(min), Ok(max)) = (min.parse::<u64>(), max.parse::<u64>())
    {
        return Some(if max == 0 {
            l.t(
                "没有岗位时，最小开工人数只能填 0 或留空。",
                "With no jobs, set the opening minimum to 0 or leave it blank.",
            )
            .into()
        } else if l.0 {
            format!("Minimum workers to open must be between {min} and {max}.")
        } else {
            format!("最小开工人数应为 {min} 到 {max} 之间的整数。")
        });
    }
    if let Some((_, tail)) = raw.split_once("paths[")
        && let Some((index, _)) = tail.split_once(']')
        && let Ok(index) = index.parse::<usize>()
    {
        let n = index.saturating_add(1);
        return Some(if l.0 {
            format!("Check the type and entry of path {n}.")
        } else {
            format!("请检查第 {n} 条路径的类型和入口设置。")
        });
    }
    let label = match s {
        "missing workforce" | "missing building workforce" => l.t(
            "办公岗位缺少劳工配置。请先在建筑信息中填写劳工人数。",
            "Office jobs require a workforce. Set the worker count under Building information.",
        ),
        "allocation/totalJobs" | "allocation" => l.t(
            "请检查办公岗位分配。至少需要一个岗位，各档人数不能超过建筑对应的劳工人数。",
            "Allocate at least one office job and stay within each building workforce tier.",
        ),
        _ if s.contains("totalJobs exceeds 100000") => l.t(
            "劳工总数不能超过 100000 人。",
            "Total workers cannot exceed 100,000.",
        ),
        _ if s.contains("schedule values") || s.contains("semantics.labor.schedule") => l.t(
            "排班需要填写八个 0 到 999 之间的整数。",
            "Enter eight shift sizes from 0 to 999.",
        ),
        _ if s.contains("semantics.labor") || s.contains("workers (") => l.t(
            "请填写非负整数的劳工总数，或填齐三档劳工人数。",
            "Enter a non-negative worker total or fill all three workforce tiers.",
        ),
        _ if s.contains("BEHAVIOR_LEAF_CONFLICT") || s.contains("OFFICE_CONFLICT") => l.t(
            "行为重复或冲突，请检查同一行为核心下的配置。",
            "Check this behavior core for duplicate or incompatible behaviors.",
        ),
        _ if s.contains("not attached") => l.t(
            "存在未连接的节点，请检查建筑信息和行为核心的连接。",
            "Check the connections of the building information and behavior core nodes.",
        ),
        _ if s.contains("BEHAVIOR_LEAF_LIMIT") => l.t(
            "行为数量超出上限，请移除多余的行为。",
            "Too many behaviors. Remove extra behaviors.",
        ),
        _ if s.contains("BEHAVIOR_BIN_CHECK") => l.t(
            "行为槽检查失败，请检查行为类型与参数。",
            "Behavior slot check failed. Check behavior types and parameters.",
        ),
        _ if s.contains("parameters are missing or invalid") => l.t(
            "行为节点缺少参数或参数无效。",
            "A behavior node has missing or invalid parameters.",
        ),
        _ if s.contains("地面初始化失败") || s.contains("Could not initialize ground.") => l
            .t(
                "场景已保存，地面初始化失败。",
                "The scene was saved, but ground initialization failed.",
            ),
        _ if s.contains("移除模型文件失败") || s.contains("model removal failed") => l.t(
            "场景已保存，移除模型文件失败。",
            "The scene was saved, but model removal failed.",
        ),
        _ => return None,
    };
    Some(label.into())
}

pub(in crate::ui) fn note(raw: &str, l: Locale) -> String {
    if let Some(s) = issue(raw, l) {
        return s;
    }
    let text = match raw {
        s if s.contains("explicit shift schedule applied") => {
            l.t("已应用自定义排班。", "Custom shift schedule applied.")
        }
        s if s.contains("utilities inherit the donor loop") => l.t(
            "水电等公共服务沿用原版建筑设置。",
            "Utilities use the original building settings.",
        ),
        s if s.starts_with("loop Labor:") => l.t(
            "已配置劳工通勤和人行路径。",
            "Worker commuting and pedestrian paths are configured.",
        ),
        s if s.starts_with("labor loop:") => l.t(
            "已配置招聘和建筑开工规则。",
            "Hiring and opening rules are configured.",
        ),
        s if s.starts_with("family=generic:") => l.t(
            "通用建筑沿用公园基础模板。",
            "This generic building uses the park base template.",
        ),
        s if s.starts_with("copan-plop-base-") => l.t(
            "已应用可放置建筑模板。",
            "Placeable building template applied.",
        ),
        s if s.starts_with("parent template ") => {
            l.t("已应用母版建筑设置。", "Parent building settings applied.")
        }
        s if s.starts_with("tourism:") => l.t(
            "已应用原版地标观光设置。",
            "Native landmark tourism settings applied.",
        ),
        s if s.starts_with("family=education:") => l.t("教育建筑采用原版小学模板。","Education uses the elementary school template."),
        s if s.starts_with("family=park-tourism:") => l.t("已在公园基础上配置观光行为。","Tourism is configured on the park."),
        s if s.starts_with("family=park:") || s.starts_with("native park core:") => l.t("已配置公园的到访与快乐度规则。","Park visits and happiness are configured."),
        s if s.starts_with("family=tourism:") || s.contains("Tokyo Tower 084DB48F") => l.t("观光建筑采用原版地标模板。","Tourism uses the native landmark template."),
        s if s.starts_with("native-crown-tourism:") => l.t("已配置观光设施的游客接待规则。","Visitor intake is configured for tourism."),
        s if s.starts_with("Ground mall payroll") => l.t("商业与办公共用建筑岗位。","Retail and office share the building workforce."),
        s if s.starts_with("authored parking and base staffing") => l.t("停车场与主楼共用通勤设置。","Parking and the main building share commuter settings."),
        s if s.starts_with("managed-building-container/") => l.t("主楼统一管理附属组件和建筑统计。","The main building manages components and building statistics."),
        s if s.contains("identity owned by park/education leaf") => l.t("建筑类型由公园或教育模块决定，已忽略观光模板选择。","The park or school determines the building type. The tourism template selection was ignored."),
        s if s.starts_with("loop ") && s.contains(": bundles ") => l.t("已配置行为所需的资源和运行规则。","Required behavior resources and rules are configured."),
        _ => return super::message(raw, l),
    };
    text.into()
}

#[cfg(test)]
mod tests {
    use super::{Locale, note};
    #[test]
    fn studio_feedback_behavior_switches_at_display_time() {
        for s in [
            "labor: explicit shift schedule applied",
            "core-1: utilities inherit the donor loop",
            "loop Labor: bundles",
            "labor loop: category",
            "family=generic: refuse",
            "copan-plop-base-v10",
            "asset_behavior_bin_check_failed · OFFICE_PARAMETER: missing workforce",
            "OFFICE_PARAMETER: w1 exceeds building allocation",
            "logic node info-1: openingMinimum 1..250",
        ] {
            let zh = note(s, Locale(false));
            let en = note(s, Locale(true));
            assert!(!zh.chars().any(|c| c.is_ascii_alphabetic()), "{zh}");
            assert!(en.is_ascii(), "{en}");
            assert!(!zh.contains("操作未完成"), "{s}");
        }
    }
}
