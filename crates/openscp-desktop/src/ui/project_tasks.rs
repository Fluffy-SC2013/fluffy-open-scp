//! Mirrors ProjectTaskPicker.vue and the corresponding studio-setup messages.
//! Legacy projects keep their manifest kind even when it is absent here.
use super::*;
pub(super) const TASKS: [&str; 6] = [
    "assets",
    "picture_filter",
    "camera",
    "map",
    "map_resources",
    "road",
];
pub(super) fn task_text(kind: &str, l: Locale) -> (&'static str, &'static str, &'static str) {
    match kind {
        "assets" => (
            l.t("建筑与资产", "Buildings and assets"),
            l.t(
                "导入模型，编辑材质、Lot 地面、菜单和建筑功能。",
                "Import models and edit materials, Lot ground, menus and building behavior.",
            ),
            l.t(
                "创建后进入工作台导入资产；资源编号与构建文件由程序组织。",
                "Import an asset in the workbench after creation. OpenSCP organizes resource IDs and build files.",
            ),
        ),
        "picture_filter" => (
            l.t("画面滤镜", "Picture filters"),
            l.t(
                "添加游戏菜单中的滤镜，调整颜色与中英文名称。",
                "Add filters to the game menu and edit colors and Chinese/English names.",
            ),
            l.t(
                "创建后建立源文件副本，再在同一集合内添加多个滤镜。",
                "Capture source files after creation, then add multiple filters within the same collection.",
            ),
        ),
        "camera" => (
            l.t("摄像机", "Camera"),
            l.t("调整游戏镜头距离、角度和移动效果。", "Adjust game camera distance, angles and movement."),
            l.t(
                "创建后读取摄像机源配置，再编辑和保存镜头。",
                "Read the source camera configuration after creation, then edit and save camera profiles.",
            ),
        ),
        "map" => (
            l.t("创建新地图（全图扩展）", "New map (full-map expansion)"),
            l.t(
                "生成或导入地形，绘制交通与资源，编辑单座城市。",
                "Generate or import terrain, draw routes and resources, and edit a single city.",
            ),
            l.t(
                "仅支持单城，区域和 CityBox 均固定为 8192×8192 米。这条路线需要扩展运行环境；不保证官方 EXE 可载入。",
                "Only one city is supported. Both the region and CityBox are fixed at 8192×8192 m. This workflow needs an expanded runtime; loading with the official EXE is not guaranteed.",
            ),
        ),
        "map_resources" => (
            l.t("修改地图资源", "Edit map resources"),
            l.t(
                "修改已有地图或存档中的矿产、水、森林与风向。",
                "Edit minerals, water, forests and wind in an existing map or save.",
            ),
            l.t(
                "创建后选择地图包、存档或 EGB，再选择要编辑的城市与资源层。",
                "Choose a map package, save or EGB after creation, then select a city and available resource layer.",
            ),
        ),
        "road" => (
            l.t("道路", "Roads"),
            l.t(
                "选择道路配方，编辑断面、路灯、成本和菜单。",
                "Choose a road recipe and edit its cross section, streetlights, cost and menu.",
            ),
            l.t(
                "创建后先选配方；自定义断面和 frontage 的运行要求以构建检查为准。",
                "Start with a recipe after creation. Build checks determine runtime requirements for custom sections and frontage.",
            ),
        ),
        _ => (
            l.t("请选择创作任务", "Choose a task"),
            l.t(
                "选择任务并填写必填项，OpenSCP 会创建项目文件和默认配置。",
                "Choose a task and complete the required fields. OpenSCP creates the project files and default configuration.",
            ),
            "",
        ),
    }
}
