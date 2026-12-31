//! Never compute a route or coastline in callbacks on the UI thread.
use super::{Context, Studio, toast::Notice};

impl Studio {
    pub(super) fn refresh_transport(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        let Some((token, input)) = self.editor.as_mut().and_then(|ed| ed.begin_transport()) else {
            return;
        };
        let task = cx
            .background_executor()
            .spawn(async move { input.compile() });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |studio, cx| {
                let Some(editor) = studio.editor.as_mut() else {
                    return;
                };
                if let Some(problem) = editor.finish_transport(token, result) {
                    studio.toast(transport_warning(&problem), cx);
                }
                // Also reschedule the latest revision when a stale job finished.
                cx.notify();
            });
        })
        .detach();
    }
}

fn transport_warning(problem: &str) -> Notice {
    match problem.split(':').next().unwrap_or(problem) {
        "mapEditor.exitClearance" => Notice::Warning(
            "高速出口空间不足，请将出口移离端点或其他出口。",
            "Move the highway exit farther from the ends or other exits.",
        ),
        "mapEditor.exitFacesAway" => Notice::Warning(
            "高速出口背向城市，请切换出口方向或位置。",
            "The highway exit faces away from the city. Change its side or position.",
        ),
        "mapEditor.exitNeedsGround" => Notice::Warning(
            "高速出口需放在地面路段，请移出桥梁或隧道。",
            "Place the highway exit on a ground section outside a bridge or tunnel.",
        ),
        "mapEditor.invalidExit" => Notice::Warning(
            "无法连接高速出口，请检查所选道路和城市。",
            "The highway exit cannot connect. Check the selected road and city.",
        ),
        "mapEditor.noConnectedShore" => Notice::Warning(
            "当前没有能接入主航道的近岸航线，请检查水深及主航道位置。",
            "No nearshore route can reach the main lane. Check water depth and lane placement.",
        ),
        "mapEditor.invalidGreatWork" => Notice::Warning(
            "请在城内陆地选择未被其他伟大工程使用的点位。",
            "Choose a distinct Great Work site on land inside the CityBox.",
        ),
        "mapEditor.greatWorkAccess" => Notice::Warning(
            "伟大工程无法接入高速公路，请靠近地面路段放置。",
            "The Great Works site cannot connect. Move it near a ground highway section.",
        ),
        "map.routes.limitExceeded" => Notice::Warning(
            "路线采样超出上限，请缩短或简化路线。",
            "The route sample limit has been exceeded. Shorten or simplify the route.",
        ),
        "map.routes.zeroLength" => Notice::Warning(
            "路线的控制点重合，请移动或删除重复点。",
            "Route control points overlap. Move or delete the duplicate points.",
        ),
        "map.routes.reentry" | "map.routes.outside" => Notice::Warning(
            "路线在地图范围外或多次穿过边界，请调整控制点。",
            "A route is outside the map or crosses its boundary repeatedly. Adjust the control points.",
        ),
        _ => Notice::Warning(
            "路网与航线预览未完成，请检查路线和地形设置。",
            "Transport preview is incomplete. Check the route and terrain settings.",
        ),
    }
}
