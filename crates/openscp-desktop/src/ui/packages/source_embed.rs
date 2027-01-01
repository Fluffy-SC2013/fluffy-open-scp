//! Per-instance state for read-only code outside the package browser.
//! The source reader owns all drawing, selection, shortcuts, search and copy.
use super::*;
use serde_json::Value;

#[derive(Clone, PartialEq)]
enum Document {
    Json(Arc<Value>),
    Text(&'static str, SharedString),
    Event(SharedString),
}

impl Document {
    fn indexed(&self) -> Source {
        match self {
            Self::Json(value) => Source::indexed(
                "json",
                serde_json::to_string_pretty(value).expect("JSON value"),
                "",
                0,
                true,
            ),
            Self::Text(lang, text) => Source::indexed(lang, text.to_string(), "", 0, true),
            Self::Event(line) => match serde_json::from_str::<Value>(line) {
                Ok(value) => Self::Json(Arc::new(value)).indexed(),
                Err(_) => Source::indexed("text", line.to_string(), "", 0, false),
            },
        }
    }
}

#[derive(IntoElement)]
pub(in crate::ui::shell) struct CodePreview {
    id: SharedString,
    document: Document,
}

impl CodePreview {
    pub(in crate::ui::shell) fn json(
        id: impl Into<SharedString>,
        value: impl Into<Arc<Value>>,
    ) -> Self {
        Self {
            id: id.into(),
            document: Document::Json(value.into()),
        }
    }
    pub(in crate::ui::shell) fn text(
        id: impl Into<SharedString>,
        lang: &'static str,
        text: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            document: Document::Text(lang, text.into()),
        }
    }
    pub(in crate::ui::shell) fn event(
        id: impl Into<SharedString>,
        line: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            document: Document::Event(line.into()),
        }
    }
    // Inside a scrollable page the virtual list needs its own bounded viewport.
    pub(in crate::ui::shell) fn bounded(self, height: f32) -> Div {
        stack()
            .w_full()
            .min_w_0()
            .flex_none()
            .h(px(height))
            .child(self)
    }
}

struct Embedded {
    id: SharedString,
    document: Document,
    source: Option<Source>,
    reader: Reader,
    focus: FocusHandle,
    generation: u64,
}

impl Embedded {
    fn load(&mut self, cx: &mut Context<Self>) {
        self.reader = Reader::default();
        self.source = None;
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        let doc = self.document.clone();
        let index = cx.background_executor().spawn(async move { doc.indexed() });
        cx.spawn(async move |this, cx| {
            let source = index.await;
            let _ = this.update(cx, |state, cx| {
                if state.generation == generation {
                    state.source = Some(source);
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

impl Host for Embedded {
    fn source(&self) -> Option<(&Source, &Reader)> {
        Some((self.source.as_ref()?, &self.reader))
    }
    fn edit(&mut self) -> Option<(&Source, &mut Reader)> {
        Some((self.source.as_ref()?, &mut self.reader))
    }
    fn focus(&self) -> &FocusHandle {
        &self.focus
    }
    fn generation(&self) -> u64 {
        self.generation
    }
}

impl Render for Embedded {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = *cx.global::<Palette>();
        let Some(src) = &self.source else {
            return muted(p, p.language.t("加载中…", "Loading…"));
        };
        src.view(p, cx, &self.reader, &self.focus, self.id.clone())
    }
}

impl RenderOnce for CodePreview {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = w.use_keyed_state(self.id.clone(), cx, |_, cx| {
            let mut view = Embedded {
                id: self.id.clone(),
                document: self.document.clone(),
                source: None,
                reader: Reader::default(),
                focus: cx.focus_handle(),
                generation: 0,
            };
            view.load(cx);
            view
        });
        if state.read(cx).document != self.document {
            state.update(cx, |view, cx| {
                view.document = self.document;
                view.load(cx);
            });
        }
        stack()
            .id(self.id)
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .child(state)
    }
}
