//! A request belongs to a single resource, not the global queue of mutations.
//! Show the destination on the click itself, even while its Property is still
//! resolving aliases. Closing or switching targets invalidates the ticket.
use super::*;

pub(super) struct Loading {
    expanded: bool,
    lod: Option<usize>,
    phase: Phase,
}

enum Phase {
    Resolving,
    Opening(Arc<()>),
    Failed(String),
}

impl Loading {
    pub(super) fn resolving(lod: Option<usize>) -> Self {
        Self {
            expanded: lod.is_none(),
            lod,
            phase: Phase::Resolving,
        }
    }
    pub(super) fn expanded(&self) -> bool {
        self.expanded
    }
    pub(super) fn waiting(&self) -> Option<Option<usize>> {
        matches!(self.phase, Phase::Resolving).then_some(self.lod)
    }
    pub(super) fn fail(&mut self, message: String) {
        self.phase = Phase::Failed(message);
    }
    pub(super) fn failed(&self) -> bool {
        matches!(self.phase, Phase::Failed(_))
    }
    pub(super) fn error(&self) -> Option<&str> {
        match &self.phase {
            Phase::Failed(reason) => Some(reason),
            _ => None,
        }
    }
    fn current(&self, ticket: &Arc<()>) -> bool {
        matches!(&self.phase, Phase::Opening(id) if Arc::ptr_eq(id,ticket))
    }
    pub(super) fn display(&self, p: Palette, cx: &Context<Studio>) -> Div {
        let l = p.language;
        let name = self.lod.map_or_else(
            || l.t("资产预览器", "Asset Viewer").to_string(),
            |i| format!("LOD{}", i + 1),
        );
        let title = deck::title(p, name).min_w_0().flex_1().truncate();
        let bar = if self.expanded {
            deck::toolbar(p).child(title).child(
                ctl(
                    "loading-close",
                    l.t("关闭", "Close"),
                    false,
                    cx,
                    |s, _, cx| s.close_asset_viewer(cx),
                )
                .debug_selector(|| "loading-close".into()),
            )
        } else {
            deck::toolbar(p)
                .child(
                    ctl(
                        "loading-back",
                        l.t("返回", "Back"),
                        false,
                        cx,
                        |s, _, cx| s.cancel_preview(cx),
                    )
                    .debug_selector(|| "loading-back".into()),
                )
                .child(title)
        };
        let body = stack()
            .flex_1()
            .min_h_0()
            .items_center()
            .justify_center()
            .debug_selector(|| "asset-loading".into());
        let body = if let Phase::Failed(message) = &self.phase {
            body.gap_2()
                .p_3()
                .child(heading(l.t("预览加载失败", "Could not load preview")))
                .child(crate::ui::feedback::banner(p, &message))
                .child(ctl(
                    "load-dismiss",
                    l.t("返回", "Back"),
                    false,
                    cx,
                    |s, _, cx| s.cancel_preview(cx),
                ))
        } else {
            body.child(logo(p))
        };
        stack()
            .size_full()
            .flex_1()
            .bg(rgb(p.bg))
            .child(bar)
            .child(body)
    }
}

pub(super) fn logo(p: Palette) -> impl IntoElement {
    startup_loading(
        "asset-loading-logo",
        p,
        p.language.t("正在加载预览…", "Loading preview…"),
    )
}

impl Studio {
    pub(super) fn cancel_preview(&mut self, cx: &mut Context<Self>) {
        self.shell.browser.deck.loading = None;
        cx.notify();
    }
    pub(super) fn load_preview(
        &mut self,
        expanded: bool,
        lod: Option<usize>,
        cx: &mut Context<Self>,
        work: impl FnOnce(&Services) -> Result<model::Panel, CommandError> + Send + 'static,
        apply: impl FnOnce(&mut Self, model::Panel, &mut Context<Self>) + 'static,
    ) {
        let Some(app) = self.shell.services.clone() else {
            self.cancel_preview(cx);
            self.start(cx);
            return;
        };
        let deck = &mut self.shell.browser.deck;
        let ticket = Arc::new(());
        deck.loading = Some(Loading {
            expanded,
            lod,
            phase: Phase::Opening(ticket.clone()),
        });
        self.failed = None;
        self.saved = false;
        cx.notify();
        // Keep the property session alive until its last reader is finished.
        let aliases = deck.prop.scene.clone();
        let guard = Arc::downgrade(&ticket);
        let weak = guard.clone();
        drop(ticket);
        let job = preview_job::spawn(cx, preview_job::MODEL, self.shell.browser.selected.as_ref(), move || {
            let _aliases = aliases;
            if weak.strong_count() == 0 {
                return Ok(None);
            }
            work(&app).map(Some)
        });
        cx.spawn(async move |this, cx| {
            let Some(result) = job.await.transpose() else { return };
            let Some(ticket) = guard.upgrade() else {
                return;
            };
            let _ = this.update(cx, |s, cx| {
                let load = &mut s.shell.browser.deck.loading;
                let Some(active) = load.as_mut().filter(|x| x.current(&ticket)) else {
                    return;
                };
                if s.shell.page != Page::Packages {
                    *load = None;
                    return;
                }
                match result {
                    Ok(panel) => {
                        *load = None;
                        apply(s, panel, cx);
                        s.probe_model_export(cx);
                    }
                    Err(e) => active.fail(error_text(e)),
                }
                cx.notify();
            });
        })
        .detach();
    }
}
