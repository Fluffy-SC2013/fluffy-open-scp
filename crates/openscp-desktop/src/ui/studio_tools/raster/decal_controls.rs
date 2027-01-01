//! Decal motif selection is independent of the destination material.
use super::*;
use sign::decal;

const SUBJECTS: [(&str, &str); 12] = [
    ("熊猫灯牌", "Panda"),
    ("工业灯塔", "Tech tower"),
    ("汉堡灯牌", "Burger"),
    ("弧形招牌", "Arc lettering"),
    ("耳机猫", "DJ cat"),
    ("火箭", "Rocket"),
    ("拉面", "Ramen"),
    ("港湾夜景", "Harbor"),
    ("浪与帆", "Surf"),
    ("日落山林", "Alpine sunset"),
    ("花叶", "Wildflower"),
    ("喷漆字", "Spray tag"),
];
const FIRST: [usize; 4] = [0, 12, 16, 20];

pub(super) fn name(mode: usize, l: Locale) -> &'static str {
    let (zh, en) = if mode < decal::CLASSIC {
        LAYOUTS[mode]
    } else {
        SUBJECTS[mode - decal::CLASSIC]
    };
    l.t(zh, en)
}

impl Desk {
    fn select_motif(&mut self, mode: usize, w: &mut Window, cx: &mut Context<Studio>) {
        let caption = val(&self.caption, cx);
        let current = caption.split_whitespace().collect::<Vec<_>>().join(" ");
        let original = decal::title(self.mode);
        if decal::text(mode)
            && (current.is_empty()
                || current == original
                || decal::TITLES.contains(&current.as_str())
                || sign::TITLES.contains(&current.as_str()))
        {
            set(&self.caption, decal::title(mode).replace(' ', "\n"), w, cx);
        }
        if mode >= decal::CLASSIC {
            self.palette = [0, 0, 3, 5, 2, 0, 3, 1, 1, 4, 0, 5][mode - decal::CLASSIC];
        } else if self.mode >= decal::CLASSIC {
            self.palette = 0
        }
        self.free = false;
        self.mode = mode;
        self.fold[1] = true;
        cx.notify()
    }
    pub(super) fn motifs(&self, l: Locale, cx: &Context<Studio>) -> Div {
        let mut form = stack().flex_none().gap_1();
        let labels = [
            l.t("经典招牌", "Classic"),
            l.t("图文灯牌", "Emblems"),
            l.t("像素画", "Pixel art"),
            l.t("墙绘", "Murals"),
        ];
        let family = FIRST.iter().rposition(|&start| self.mode >= start).unwrap();
        for pair in 0..2 {
            let mut buttons = row().gap_1();
            for i in pair * 2..pair * 2 + 2 {
                buttons = buttons.child(
                    ctl(
                        ("decal-family", i),
                        labels[i],
                        !self.free && i == family,
                        cx,
                        move |s, w, cx| {
                            let d = &mut s.shell.tools.raster.desk;
                            let mode = if i == family { d.mode } else { FIRST[i] };
                            d.select_motif(mode, w, cx)
                        },
                    )
                    .flex_1()
                    .debug_selector(move || format!("decal-family-{i}")),
                );
            }
            form = form.child(buttons);
        }
        if self.art.is_some() {
            form = form.child(ctl(
                "decal-free",
                l.t("手绘文字", "Free text"),
                self.free,
                cx,
                |s, _, cx| {
                    let d = &mut s.shell.tools.raster.desk;
                    d.free = true;
                    cx.notify();
                },
            ));
        }
        if !self.free && family > 0 {
            form = form.child(div().h(px(4.)));
            for j in 0..2 {
                let mut buttons = row().gap_1();
                for mode in FIRST[family] + 2 * j..FIRST[family] + 2 * j + 2 {
                    buttons = buttons.child(
                        ctl(
                            ("decal-subject", mode),
                            name(mode, l),
                            mode == self.mode,
                            cx,
                            move |s, w, cx| s.shell.tools.raster.desk.select_motif(mode, w, cx),
                        )
                        .flex_1()
                        .debug_selector(move || format!("decal-subject-{mode}")),
                    );
                }
                form = form.child(buttons)
            }
        }
        form
    }
    pub(super) fn adjustments(&self, l: Locale, cx: &Context<Studio>) -> Div {
        let mut form = stack().flex_none().gap_1();
        for (i, (heading, choices, value)) in [
            (
                l.t("构图", "Direction"),
                [
                    l.t("自动", "Auto"),
                    l.t("正向", "Forward"),
                    l.t("反向", "Reverse"),
                ],
                self.options.direction,
            ),
            (
                l.t("装饰", "Detail"),
                [
                    l.t("简约", "Minimal"),
                    l.t("标准", "Normal"),
                    l.t("丰富", "Rich"),
                ],
                self.options.detail,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let mut group = row().gap_1().flex_wrap().child(heading);
            for (j, label) in choices.into_iter().enumerate() {
                group = group.child(
                    ctl(
                        ("decal-adjust", 3 * i + j),
                        label,
                        value == j as u8,
                        cx,
                        move |s, _, cx| {
                            let options = &mut s.shell.tools.raster.desk.options;
                            if i == 0 {
                                options.direction = j as u8
                            } else {
                                options.detail = j as u8
                            }
                            cx.notify();
                        },
                    )
                    .debug_selector(move || format!("decal-adjust-{i}-{j}")),
                );
            }
            form = form.child(group);
        }
        form
    }
}

impl Desk {
    // Keep the inspector and the six candidates on the same recipe after
    // an in-place variation, undo or redo.
    pub(in super::super) fn sync_design(&mut self, w: &mut Window, cx: &mut Context<Studio>) {
        let Some(art) = &self.art else { return };
        let Some(r) = &art.style.recipe else { return };
        self.mode = r.mode;
        self.palette = r.palette;
        self.options = r.options;
        set(&self.seed, r.seed.to_string(), w, cx);
        if decal::text(r.mode) {
            set(&self.caption, r.title().replace(' ', "\n"), w, cx);
        }
        set(&self.name, art.style.name.clone(), w, cx);
        for (i, c) in art.style.colors.into_iter().enumerate() {
            set(&self.colors[i], format!("#{c:06x}"), w, cx);
            self.pickers[i].update(cx, |p, cx| p.set_value(rgb(c), w, cx));
        }
    }
}
