//! Non-modal, window-relative walkthroughs. Features supply typed targets and
//! decide when an action succeeded. The card itself never dispatches a command from JSON.
use super::*;
use gpui_component::tooltip::Tooltip;
use serde::Deserialize;
use std::{cell::Cell, rc::Rc};

pub(super) fn button(
    id: &'static str,
    l: Locale,
    cx: &Context<Studio>,
    start: fn(&mut Studio, &mut Window, &mut Context<Studio>),
) -> Stateful<Div> {
    ctl(id, l.t("示教", "Tour"), true, cx, start)
        .debug_selector(move || id.into())
        .flex_row_reverse()
        .gap(px(6.))
        .child(Icon::default().path("lucide/Lightbulb.svg").size(px(14.)))
}

pub(super) fn config_path(smoke: bool, name: &str) -> Option<PathBuf> {
    (!smoke)
        .then(preferences)
        .flatten()
        .and_then(|p| p.parent().map(|dir| dir.join("tours").join(name)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Text {
    #[serde(rename = "zh-CN")]
    zh: String,
    #[serde(rename = "en-US")]
    en: String,
}
impl Text {
    fn get(&self, l: Locale) -> &str {
        if l.0 { &self.en } else { &self.zh }
    }
    fn valid(&self) -> bool {
        !self.zh.trim().is_empty() && !self.en.trim().is_empty()
    }
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Placement {
    Top,
    #[default]
    Bottom,
    Left,
    Right,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Step<T> {
    pub target: T,
    title: Text,
    body: Text,
    #[serde(default)]
    placement: Placement,
    image: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Tour<T> {
    pub steps: Vec<Step<T>>,
    #[serde(skip)]
    pub index: usize,
    #[serde(skip)]
    folder: Option<PathBuf>,
}

impl<T: serde::de::DeserializeOwned> Tour<T> {
    pub fn load(file: Option<PathBuf>, default: &str) -> anyhow::Result<Self> {
        let input = match file.as_ref().map(std::fs::read_to_string) {
            Some(Ok(text)) => Some(text),
            Some(Err(e)) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => None,
        };
        let mut tour: Self = serde_json::from_str(input.as_deref().unwrap_or(default))?;
        tour.folder = file.and_then(|mut path| path.pop().then_some(path));
        anyhow::ensure!(!tour.steps.is_empty(), "empty tour");
        for step in &tour.steps {
            anyhow::ensure!(step.title.valid() && step.body.valid(), "empty translation");
            if let Some(name) = &step.image {
                let path = std::path::Path::new(name);
                anyhow::ensure!(
                    path.file_name()
                        .is_some_and(|part| part == path.as_os_str())
                        && matches!(
                            path.extension().and_then(|v| v.to_str()),
                            Some("png" | "jpg" | "jpeg")
                        )
                        && tour
                            .folder
                            .as_ref()
                            .is_some_and(|dir| dir.join(name).is_file()),
                    "invalid tour image"
                );
            }
        }
        Ok(tour)
    }
}

#[derive(Clone, Copy)]
pub(super) enum Command {
    Close,
    Previous,
    Next,
}

/// The anchor is measured in the same prepaint pass as the popover. Never
/// cache window coordinates across scrolling, split-pane drags or DPI changes.
#[derive(Clone, Copy)]
struct TargetBounds {
    bounds: Bounds<Pixels>,
    placement: Option<Placement>,
}

#[derive(Clone, Default)]
pub(super) struct Anchor(Rc<Cell<Option<TargetBounds>>>);
impl Anchor {
    #[cfg(test)]
    pub fn bounds(&self) -> Option<Bounds<Pixels>> {
        self.0.get().map(|t| t.bounds)
    }

    pub fn mark<E: ParentElement + Styled>(&self, element: E) -> E {
        self.measure(element, None)
    }

    // Point from the side of an open menu so the remaining rows stay clickable.
    pub fn mark_menu_item<E: ParentElement + Styled>(&self, element: E) -> E {
        self.measure(element, Some(Placement::Left))
    }

    fn measure<E: ParentElement + Styled>(&self, element: E, placement: Option<Placement>) -> E {
        let slot = self.0.clone();
        element.relative().child(
            canvas(
                move |bounds, w, _| {
                    let visible = bounds.intersect(&w.content_mask().bounds);
                    if visible.size.width > px(0.) && visible.size.height > px(0.) {
                        slot.set(Some(TargetBounds { bounds: visible, placement }));
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        )
    }
}

impl<T> Tour<T> {
    pub fn current(&self) -> &T {
        &self.steps[self.index].target
    }

    pub fn overlay(
        &self,
        anchor: Anchor,
        hint: Option<String>,
        action: Option<&'static str>,
        w: &Window,
        cx: &Context<Studio>,
        dispatch: fn(&mut Studio, Command, &mut Window, &mut Context<Studio>),
    ) -> Deferred {
        let p = *cx.global::<Palette>();
        let l = p.language;
        let step = &self.steps[self.index];
        let placement = step.placement;
        let viewport = w.viewport_size();
        let white = Theme::global(cx).colors.primary_foreground;
        let close = l.t("关闭引导", "Close guide");
        let progress = format!("{} / {}", self.index + 1, self.steps.len());
        let mut dots = row().gap(px(6.)).flex_1();
        if self.steps.len() <= 8 {
            for i in 0..self.steps.len() {
                dots = dots.child(
                    div()
                        .size(px(6.))
                        .rounded_full()
                        .bg(white.opacity(if i == self.index { 1. } else { 0.38 })),
                );
            }
        } else {
            dots = dots.child(div().text_size(px(12.)).child(progress));
        }
        let mut footer = row().flex_none().gap(px(8.)).child(dots);
        if self.index > 0 {
            footer = footer.child(
                ctl_with_hover(
                    "tour-previous",
                    l.t("上一步", "Previous"),
                    false,
                    white.opacity(0.16),
                    cx,
                    move |s, w, cx| dispatch(s, Command::Previous, w, cx),
                )
                .debug_selector(|| "tour-previous".into())
                .bg(rgb(p.primary))
                .text_color(white)
                .border_color(white.opacity(0.5)),
            );
        }
        if let Some(label) = action {
            footer = footer.child(
                ctl_with_hover(
                    "tour-next",
                    label,
                    false,
                    white.opacity(0.9),
                    cx,
                    move |s, w, cx| dispatch(s, Command::Next, w, cx),
                )
                .debug_selector(|| "tour-next".into())
                .bg(white)
                .border_color(white)
                .text_color(rgb(p.primary))
                .font_weight(FontWeight::SEMIBOLD),
            );
        }
        let image = step
            .image
            .as_ref()
            .and_then(|file| self.folder.as_ref().map(|dir| dir.join(file)));
        let mut card = stack()
            .id(("product-tour", self.index))
            .debug_selector(|| "tour-card".into())
            .occlude()
            .w(px(if image.is_some() { 420. } else { 312. }).min(viewport.width - px(24.)))
            .p(px(16.))
            .gap(px(12.))
            .rounded(crate::ui::control_radius())
            .bg(rgb(p.primary))
            .text_color(white)
            .shadow_lg()
            .child(
                row()
                    .items_start()
                    .flex_none()
                    .child(
                        heading(step.title.get(l).to_owned())
                            .line_height(px(22.))
                            .min_w_0()
                            .flex_1(),
                    )
                    .child(
                        row()
                            .id("tour-close")
                            .debug_selector(|| "tour-close".into())
                            .size(px(22.))
                            .flex_none()
                            .justify_center()
                            .cursor_pointer()
                            .rounded(crate::ui::control_radius())
                            .map(crate::ui::pressable)
                            .hover(move |d| d.bg(white.opacity(0.16)))
                            .tooltip(move |w, cx| {
                                Tooltip::new(close)
                                    .rounded(crate::ui::control_radius())
                                    .build(w, cx)
                            })
                            .child(Icon::new(IconName::Close).size(px(16.)))
                            .on_click(
                                cx.listener(move |s, _, w, cx| dispatch(s, Command::Close, w, cx)),
                            ),
                    ),
            )
            .child(
                stack()
                    .id("tour-description")
                    .overflow_y_scroll()
                    .gap(px(10.))
                    .max_h((viewport.height - px(140.)).max(px(52.)))
                    .when_some(image, |d, path| {
                        d.child(
                            img(path)
                                .w_full()
                                .h(px(120.))
                                .flex_none()
                                .object_fit(ObjectFit::Contain),
                        )
                    })
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(13.))
                            .line_height(px(20.))
                            .child(hint.unwrap_or_else(|| step.body.get(l).to_owned())),
                    ),
            )
            .child(footer)
            .into_any_element();

        deferred(
            canvas(
                move |_, w, cx| {
                    let size = card.layout_as_root(
                        size(AvailableSpace::MaxContent, AvailableSpace::MaxContent),
                        w,
                        cx,
                    );
                    let measured = anchor.0.get();
                    let placement = measured.and_then(|t| t.placement).unwrap_or(placement);
                    let target = measured.map(|t| t.bounds);
                    let (origin, arrow) = position(placement, target, size, w.viewport_size());
                    card.prepaint_at(origin, w, cx);
                    (card, target, arrow)
                },
                move |_, (mut card, target, arrow), w, cx| {
                    if let Some(bounds) = target {
                        w.paint_quad(
                            outline(bounds, rgb(p.ring), BorderStyle::Solid)
                                .corner_radii(crate::ui::control_radius())
                                .border_widths(px(2.)),
                        );
                    }
                    card.paint(w, cx);
                    if let Some([a, b, c]) = arrow {
                        let mut path = PathBuilder::fill();
                        path.move_to(a);
                        path.line_to(b);
                        path.line_to(c);
                        path.close();
                        if let Ok(path) = path.build() {
                            w.paint_path(path, rgb(p.primary));
                        }
                    }
                },
            )
            .absolute()
            .inset_0(),
        )
    }
}

type Arrow = [Point<Pixels>; 3];
fn position(
    preferred: Placement,
    target: Option<Bounds<Pixels>>,
    size: Size<Pixels>,
    viewport: Size<Pixels>,
) -> (Point<Pixels>, Option<Arrow>) {
    use Placement::*;
    let margin = px(12.);
    let gap = px(11.);
    let max_x = (viewport.width - size.width - margin).max(margin);
    let max_y = (viewport.height - size.height - margin).max(margin);
    let Some(t) = target else {
        return (point(max_x, max_y), None);
    };
    let center = t.center();
    let x = (center.x - size.width * 0.5).clamp(margin, max_x);
    let y = (center.y - size.height * 0.5).clamp(margin, max_y);
    let order = match preferred {
        Top => [Top, Bottom, Right, Left],
        Bottom => [Bottom, Top, Right, Left],
        Right => [Right, Left, Bottom, Top],
        Left => [Left, Right, Bottom, Top],
    };
    for side in order {
        let origin = match side {
            Right => point(t.right() + gap, y),
            Left => point(t.left() - gap - size.width, y),
            Top => point(x, t.top() - gap - size.height),
            Bottom => point(x, t.bottom() + gap),
        };
        if origin.x < margin || origin.y < margin || origin.x > max_x || origin.y > max_y {
            continue;
        }
        let pad = px(15.);
        let ax = center.x.clamp(x + pad, x + size.width - pad);
        let ay = center.y.clamp(y + pad, y + size.height - pad);
        let (base, tip, offset) = match side {
            Bottom => (
                point(ax, origin.y + px(1.)),
                point(ax, origin.y - px(8.)),
                point(px(8.), px(0.)),
            ),
            Top => (
                point(ax, origin.y + size.height - px(1.)),
                point(ax, origin.y + size.height + px(8.)),
                point(px(8.), px(0.)),
            ),
            Right => (
                point(origin.x + px(1.), ay),
                point(origin.x - px(8.), ay),
                point(px(0.), px(8.)),
            ),
            Left => (
                point(origin.x + size.width - px(1.), ay),
                point(origin.x + size.width + px(8.), ay),
                point(px(0.), px(8.)),
            ),
        };
        return (origin, Some([base - offset, tip, base + offset]));
    }
    (
        point(
            x,
            if center.y < viewport.height * 0.5 {
                max_y
            } else {
                margin
            },
        ),
        None,
    )
}

#[cfg(test)]
mod tests {
    use super::{Placement, Tour, position};
    use gpui::{Bounds, point, px, size};

    #[test]
    fn tour_flips_and_stays_on_screen() {
        let window = size(px(960.), px(600.));
        let card = size(px(312.), px(170.));
        for (x, y) in [(12., 12.), (800., 545.), (400., 245.)] {
            let t = Bounds::new(point(px(x), px(y)), size(px(132.), px(34.)));
            for side in [
                Placement::Top,
                Placement::Bottom,
                Placement::Right,
                Placement::Left,
            ] {
                let (pt, arrow) = position(side, Some(t), card, window);
                let b = Bounds::new(pt, card);
                assert!(arrow.is_some() && !b.intersects(&t));
                assert!(b.left() >= px(12.) && b.right() <= px(948.));
                assert!(b.top() >= px(12.) && b.bottom() <= px(588.));
            }
        }
    }

    #[test]
    fn tour_rejects_empty_steps_missing_translation_and_invalid_media() {
        let step = r#"{"steps":[{"target":"item","title":{"zh-CN":"标题","en-US":"Title"},"body":{"zh-CN":"说明","en-US":"Body"}}]}"#;
        assert!(Tour::<String>::load(None, step).is_ok());
        for bad in [
            r#"{"steps":[]}"#.to_owned(),
            step.replace("Title", " "),
            step.replace("en-US", "fr"),
            step.replace(
                r#""target":"item""#,
                r#""target":"item","image":"../bad.png""#,
            ),
        ] {
            assert!(Tour::<String>::load(None, &bad).is_err());
        }
    }
}
