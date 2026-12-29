use super::*;
use gpui_component::text::TextView;
use serde_json::{Value, json};
use service::{distribution as dist, github_feedback as feedback};
#[path = "distribution.rs"]
mod distribution;
pub(super) struct Support {
    pub(super) topic: usize,
    library: distribution::Library,
    status: Value,
    login: Option<(u64, String)>,
    submitted: Option<u64>,
    title: Entity<InputState>,
    body: Entity<InputState>,
}
impl Support {
    pub fn new(w: &mut Window, cx: &mut Context<Studio>) -> Self {
        Self {
            topic: 0,
            library: distribution::Library::new(w, cx),
            status: Value::Null,
            login: None,
            submitted: None,
            title: field(w, cx, ""),
            body: cx.new(|cx| InputState::new(w, cx).multi_line(true)),
        }
    }
}
impl Shell {
    pub(crate) fn other_changed(&self, cx: &App) -> bool {
        self.flow.changed(cx)
            || self.browser.property_changed(cx)
            || self.camera.changed(cx)
            || self.support.library.changed(cx)
            || !val(&self.support.title, cx).is_empty()
            || !val(&self.support.body, cx).is_empty()
    }
}
pub(super) fn invalid(e: impl std::fmt::Display) -> CommandError {
    CommandError {
        code: "invalid_data".into(),
        message: e.to_string(),
    }
}
impl Studio {
    pub(super) fn knowledge_view(&self, p: Palette, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let l = self.language;
        macro_rules! article {
            ($topic:literal) => {
                l.t(
                    include_str!(concat!(
                        "../../../../src/assets/knowledge/",
                        $topic,
                        ".zh-CN.md"
                    )),
                    include_str!(concat!(
                        "../../../../src/assets/knowledge/",
                        $topic,
                        ".en-US.md"
                    )),
                )
            };
        }
        let topics = [
            (l.t("文件类型", "File types"), article!("file-types")),
            (l.t("渲染", "Rendering"), article!("rendering")),
            (l.t("引擎", "Engine"), article!("engine")),
        ];
        let current = self.shell.support.topic;
        let mut tabs = row();
        for (index, (title, _)) in topics.iter().enumerate() {
            tabs = tabs.child(ctl(
                ("topic", index),
                *title,
                index == current,
                cx,
                move |s, w, cx| {
                    s.go(
                        [Page::Knowledge, Page::Rendering, Page::Engine][index],
                        w,
                        cx,
                    )
                },
            ))
        }
        panel(p).flex_1().child(tabs).child(
            div().flex_1().min_h_0().child(
                TextView::markdown(
                    ("knowledge", current * 2 + usize::from(l.0)),
                    topics[current].1,
                    w,
                    cx,
                )
                .selectable(true)
                .scrollable(true),
            ),
        )
    }
    pub(super) fn feedback_status(&mut self, cx: &mut Context<Self>) {
        self.service(
            cx,
            |a| {
                serde_json::to_value(feedback::feedback_github_status(&a.feedback)?)
                    .map_err(invalid)
            },
            |s, v, _| s.shell.support.status = v,
        )
    }
    fn feedback_link(&mut self, kind: &'static str, number: Option<u64>, cx: &mut Context<Self>) {
        self.service(
            cx,
            move |_| feedback::feedback_github_open(kind.into(), number),
            |_, _, _| {},
        )
    }
    fn login(&mut self, cx: &mut Context<Self>) {
        self.service(
            cx,
            |a| {
                let v = a.block_on(feedback::feedback_github_start(&a.feedback))?;
                Ok((v.id, v.user_code, v.interval))
            },
            |s, (id, code, delay), cx| {
                s.shell.support.login = Some((id, code));
                s.poll_login(id, delay, cx)
            },
        )
    }
    fn poll_login(&self, id: u64, delay: u64, cx: &mut Context<Self>) {
        let Some(a) = self.shell.services.clone() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let mut wait = delay;
            loop {
                cx.background_executor()
                    .timer(Duration::from_secs(wait.max(1)))
                    .await;
                if !this
                    .update(cx, |s, _| {
                        s.shell.support.login.as_ref().is_some_and(|v| v.0 == id)
                    })
                    .unwrap_or(false)
                {
                    break;
                }
                let app = a.clone();
                let result = cx
                    .background_executor()
                    .spawn(async move {
                        app.block_on(feedback::feedback_github_poll(&app.feedback, id))
                            .and_then(|v| serde_json::to_value(v).map_err(invalid))
                    })
                    .await;
                if let Ok(v) = &result
                    && v["status"] == "pending"
                {
                    wait = v["retryAfter"].as_u64().unwrap_or(delay);
                    continue;
                }
                let _ = this.update(cx, |s, cx| {
                    if s.shell.support.login.as_ref().is_some_and(|v| v.0 == id) {
                        s.shell.support.login = None;
                        match result {
                            Ok(v) => s.shell.support.status["user"] = v["user"].clone(),
                            Err(e) => s.failed = Some(error_text(e)),
                        }
                        cx.notify()
                    }
                });
                break;
            }
        })
        .detach()
    }
    fn confirm_feedback(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let l = self.language;
        let d = &self.shell.support;
        let title = val(&d.title, cx);
        let body = val(&d.body, cx);
        let q = w.prompt(
            PromptLevel::Warning,
            l.t(
                "在 GitHub 上公开发布此反馈？",
                "Publish this issue publicly on GitHub?",
            ),
            Some(&title),
            &[l.t("取消", "Cancel"), l.t("发布", "Publish")],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if let Ok(1) = q.await {
                let _ = this.update(cx, |s, cx| {
                    s.service(
                        cx,
                        move |a| {
                            let request = serde_json::from_value(
                                json!({"title":title,"body":body,"retryUncertain":false}),
                            )
                            .map_err(invalid)?;
                            a.block_on(feedback::feedback_github_create_issue(&a.feedback, request))
                        },
                        |s, v, _| s.shell.support.submitted = Some(v.number),
                    )
                });
            }
        })
        .detach()
    }
    pub(super) fn feedback_view(&self, p: Palette, cx: &Context<Self>) -> Div {
        let l = self.language;
        let d = &self.shell.support;
        let mut bar = row()
            .child(heading(feedback::REPOSITORY).truncate().flex_1())
            .child(ctl(
                "issues",
                l.t("查看议题", "View issues"),
                false,
                cx,
                |s, _, cx| s.feedback_link("issues", None, cx),
            ));
        let user = d.status["user"]["login"].as_str();
        if let Some(name) = user {
            bar = bar.child(name.to_string()).child(ctl(
                "disconnect",
                l.t("断开连接", "Disconnect"),
                false,
                cx,
                |s, _, cx| {
                    s.service(
                        cx,
                        |a| feedback::feedback_github_disconnect(&a.feedback),
                        |s, _, cx| s.feedback_status(cx),
                    )
                },
            ))
        } else if let Some((id, code)) = &d.login {
            let id = *id;
            bar = bar
                .child(heading(code.clone()))
                .child(ctl(
                    "authorize",
                    l.t("设备授权", "Authorize device"),
                    true,
                    cx,
                    |s, _, cx| s.feedback_link("authorize", None, cx),
                ))
                .child(ctl(
                    "cancel",
                    l.t("取消", "Cancel"),
                    false,
                    cx,
                    move |s, _, cx| {
                        s.service(
                            cx,
                            move |a| feedback::feedback_github_cancel(&a.feedback, id),
                            |s, _, _| s.shell.support.login = None,
                        )
                    },
                ))
        } else if d.status["configured"] == true {
            bar = bar.child(ctl(
                "login",
                l.t("连接 GitHub", "Connect GitHub"),
                true,
                cx,
                |s, _, cx| s.login(cx),
            ))
        } else if !d.status.is_null() {
            bar = bar.child(muted(
                p,
                l.t("未配置 GitHub 登录", "GitHub sign-in unavailable"),
            ))
        }
        let mut view = panel(p)
            .flex_1()
            .child(bar)
            .child(muted(p, l.t("标题", "Title")))
            .child(Input::new(&d.title))
            .child(muted(
                p,
                l.t("问题描述和复现步骤", "Description and steps to reproduce"),
            ))
            .child(div().min_h_0().flex_1().child(Input::new(&d.body).h_full()));
        if let Some(n) = d.submitted {
            view = view.child(ctl(
                "submitted",
                format!("{} #{n}", l.t("查看已发布议题", "View issue")),
                false,
                cx,
                move |s, _, cx| s.feedback_link("issue", Some(n), cx),
            ))
        } else if user.is_some() {
            view = view.child(ctl(
                "submit",
                l.t("发布公开议题", "Publish public issue"),
                true,
                cx,
                |s, w, cx| s.confirm_feedback(w, cx),
            ))
        }
        view
    }
}
