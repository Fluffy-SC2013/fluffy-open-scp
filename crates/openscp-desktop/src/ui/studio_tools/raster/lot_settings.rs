//! Settings are optional editor metadata. They travel with applied drawings,
//! never with an uncommitted preview or the native LotMask resource.
use super::*;
use plan::{Driveway, Tuning};
use serde_json::Value;

const GATES: [Driveway; 4] = [
    Driveway::Auto,
    Driveway::Left,
    Driveway::Center,
    Driveway::Right,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Settings {
    pub seed: u32,
    pub shares: [u32; 2],
    pub tuning: Tuning,
}
impl Settings {
    pub fn read(lot: &Value) -> Self {
        let v = &lot["autoLayout"];
        let number = |key: &str, min: u32, max: u32, default: u32| {
            v[key]
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .filter(|n| (min..=max).contains(n))
                .unwrap_or(default)
        };
        let choice = |k| {
            let n = number(k, 0, 3, 4);
            (n < 4).then_some(n as usize)
        };
        Self {
            seed: number("seed", 0, u32::MAX, 0),
            shares: [number("green", 0, 100, 26), number("parking", 0, 100, 18)],
            tuning: Tuning {
                driveway: GATES[number("driveway", 0, 3, 0) as usize],
                court: choice("court"),
                paving: choice("paving"),
                court_percent: number("courtPercent", 50, 100, 100),
                spacing_percent: number("spacingPercent", 50, 200, 100),
                clearance: number("clearance", 1, 8, 1),
            },
        }
    }
    pub fn json(self) -> Value {
        let t = self.tuning;
        json!({"seed":self.seed, "green":self.shares[0],"parking":self.shares[1],
            "driveway":GATES.iter().position(|&v|v==t.driveway),
            "court":t.court,"paving":t.paving,"courtPercent":t.court_percent,
            "spacingPercent":t.spacing_percent,"clearance":t.clearance})
    }
}

pub(super) struct Details {
    pub seed: Entity<InputState>,
    pub value: Option<u32>,
    pub driveway: Driveway,
    styles: [Option<usize>; 2],
    controls: [Entity<SliderState>; 3],
    expanded: bool,
}

fn parse_seed(text: &str) -> Option<u32> {
    let text = text.trim();
    text.bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| text.parse().ok())
        .flatten()
}

impl Details {
    pub fn new(w: &mut Window, cx: &mut Context<Studio>) -> Self {
        let seed = field(w, cx, "0");
        cx.subscribe(
            &seed,
            |s, input, event: &gpui_component::input::InputEvent, cx| {
                if !matches!(event, gpui_component::input::InputEvent::Change) {
                    return;
                }
                let ui = &mut s.shell.tools.raster.desk.planner;
                if !ui.enabled || ui.details.seed != input {
                    return;
                }
                let value = parse_seed(&val(&input, cx));
                if ui.details.value != value {
                    ui.details.value = value;
                    s.raster_plan(cx);
                }
            },
        )
        .detach();
        let controls = [
            (50., 100., 5., 100.),
            (50., 200., 5., 100.),
            (1., 8., 1., 1.),
        ]
        .map(|(lo, hi, step, v)| {
            cx.new(|_| {
                SliderState::new()
                    .min(lo)
                    .max(hi)
                    .step(step)
                    .default_value(v)
            })
        });
        for control in &controls {
            cx.subscribe(control, |s, _, _: &SliderEvent, cx| {
                if s.shell.tools.raster.desk.planner.enabled {
                    s.raster_plan(cx);
                }
            })
            .detach();
        }
        Self {
            seed,
            value: Some(0),
            driveway: Driveway::Auto,
            styles: [None; 2],
            controls,
            expanded: false,
        }
    }
    pub fn restore(&mut self, settings: Settings, w: &mut Window, cx: &mut Context<Studio>) {
        let t = settings.tuning;
        self.value = Some(settings.seed);
        set(&self.seed, settings.seed.to_string(), w, cx);
        self.driveway = t.driveway;
        self.styles = [t.court, t.paving];
        for (field, value) in
            self.controls
                .iter()
                .zip([t.court_percent, t.spacing_percent, t.clearance])
        {
            field.update(cx, |slider, cx| slider.set_value(value as f32, w, cx));
        }
    }
    pub fn tuning(&self, cx: &App) -> Tuning {
        let [court_percent, spacing_percent, clearance] = self
            .controls
            .each_ref()
            .map(|s| s.read(cx).value().start() as u32);
        Tuning {
            driveway: self.driveway,
            court: self.styles[0],
            paving: self.styles[1],
            court_percent,
            spacing_percent,
            clearance,
        }
    }
    pub fn editor(&self, p: Palette, cx: &Context<Studio>) -> Div {
        let l = p.language;
        let seed = self.value.unwrap_or_default();
        let mut form = stack()
            .flex_none()
            .gap_2()
            .child(l.t("布局种子", "Layout seed"))
            .child(
                row()
                    .gap_1()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .debug_selector(|| "lot-seed".into())
                            .child(Input::new(&self.seed).small()),
                    )
                    .child(
                        ctl("lot-prev", "−", false, cx, move |s, w, cx| {
                            s.lot_seed(seed.wrapping_sub(1), w, cx)
                        })
                        .debug_selector(|| "lot-prev".into()),
                    )
                    .child(
                        ctl("lot-next", "+", false, cx, move |s, w, cx| {
                            s.lot_seed(seed.wrapping_add(1), w, cx)
                        })
                        .debug_selector(|| "lot-next".into()),
                    )
                    .child(ctl(
                        "lot-random",
                        l.t("随机", "Random"),
                        false,
                        cx,
                        |s, w, cx| s.lot_seed(uuid::Uuid::new_v4().as_u128() as u32, w, cx),
                    )),
            );
        if self.value.is_none() {
            form = form.child(muted(
                p,
                l.t(
                    "请输入 0 到 4294967295 的整数。",
                    "Enter an integer from 0 to 4294967295.",
                ),
            ));
        }
        let caption = if self.expanded {
            l.t("收起微调", "Hide details")
        } else {
            l.t("微调庭院与铺装", "Fine-tune layout")
        };
        form = form.child(
            ctl("lot-details", caption, false, cx, |s, _, cx| {
                let d = &mut s.shell.tools.raster.desk.planner.details;
                d.expanded = !d.expanded;
                cx.notify()
            })
            .debug_selector(|| "lot-details".into()),
        );
        if !self.expanded {
            return form;
        }
        for (i, (label, names)) in [
            (
                l.t("庭院", "Courtyard"),
                [
                    l.t("圆坛", "Round bed"),
                    l.t("切角池", "Cut-corner pool"),
                    l.t("双庭", "Twin beds"),
                    l.t("圆池", "Round pool"),
                ],
            ),
            (
                l.t("铺装", "Paving"),
                [
                    l.t("菱格", "Diamond"),
                    l.t("方格", "Square"),
                    l.t("镶边", "Border"),
                    l.t("折线", "Chevron"),
                ],
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let mut choices = row().flex_wrap().gap_1();
            for (j, name) in std::iter::once(l.t("自动", "Auto"))
                .chain(names)
                .enumerate()
            {
                let style = j.checked_sub(1);
                choices = choices.child(
                    ctl(
                        ("lot-detail", i * 5 + j),
                        name,
                        self.styles[i] == style,
                        cx,
                        move |s, _, cx| {
                            s.shell.tools.raster.desk.planner.details.styles[i] = style;
                            s.raster_plan(cx)
                        },
                    )
                    .debug_selector(move || format!("lot-detail-{i}-{j}")),
                );
            }
            form = form.child(label).child(choices);
        }
        for (i, (name, unit)) in [
            (l.t("庭院尺度", "Courtyard scale"), "%"),
            (l.t("拼花间距", "Pattern spacing"), "%"),
            (l.t("建筑退距", "Building clearance"), " m"),
        ]
        .into_iter()
        .enumerate()
        {
            let slider = &self.controls[i];
            let value = slider.read(cx).value().start();
            form = form
                .child(format!("{name} · {value:.0}{unit}"))
                .child(Slider::new(slider));
        }
        form.child(muted(p,l.t(
            "空间或材质不足时，水池会改为花坛或留作通道。",
            "If space or materials are limited, a pool may become a flower bed or a clear path.",
        )))
    }
}

impl Studio {
    pub(in super::super) fn lot_seed(&mut self, seed: u32, w: &mut Window, cx: &mut Context<Self>) {
        let details = &mut self.shell.tools.raster.desk.planner.details;
        details.value = Some(seed);
        set(&details.seed, seed.to_string(), w, cx);
        self.raster_plan(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::{Settings, parse_seed};
    use serde_json::json;
    #[test]
    fn invalid_or_missing_layout_metadata_cannot_break_the_editor() {
        for s in ["", "  ", "-1", "+2", "1.5", "4294967296", "1e5"] {
            assert_eq!(parse_seed(s), None);
        }
        assert_eq!(parse_seed(" 000000 "), Some(0));
        assert_eq!(parse_seed("4294967295"), Some(u32::MAX));
        let defaults = Settings::read(&json!({}));
        let invalid = json!({"autoLayout":{"seed":4294967296u64, "green":999, "parking":-1,
            "driveway":9,"court":-1,"paving":"a","courtPercent":0,"spacingPercent":201,"clearance":0}});
        assert_eq!(Settings::read(&invalid), defaults);
        assert_eq!(
            Settings::read(&json!({"autoLayout":defaults.json()})),
            defaults
        );
    }
}
