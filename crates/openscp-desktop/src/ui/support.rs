use super::*;
use gpui_component::text::TextView;
use gpui_component::{Disableable, input::InputEvent, switch::Switch};
use serde_json::{Value, json};
use service::{distribution as dist, github_feedback as feedback};
#[path = "distribution.rs"]
mod distribution;
pub(super) struct Support {
    pub(super) topic: usize,
    library: distribution::Library,
    status: Value,
    login: Option<(u64, String)>,
    submitted: Option<Published>,
    submitting: bool,
    kind: Kind,
    environment: bool,
    auth_error: Option<String>,
    failure: Option<String>,
    copied: bool,
    paused: bool,
    language: std::cell::Cell<Option<bool>>,
    steps: Entity<InputState>,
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
            submitting: false,
            kind: Kind::Bug,
            environment: true,
            auth_error: None,
            failure: None,
            copied: false,
            paused: false,
            language: Default::default(),
            title: draft_field(w, cx, false, 256),
            body: draft_field(w, cx, true, 58000),
            steps: draft_field(w, cx, true, 5000),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Bug,
    Feature,
    Question,
}
impl Kind {
    fn label(self, l: Locale) -> &'static str {
        match self {
            Self::Bug => l.t("问题反馈", "Bug report"),
            Self::Feature => l.t("功能建议", "Feature request"),
            Self::Question => l.t("使用咨询", "Question"),
        }
    }
}
struct Published {
    number: u64,
    title: String,
    body: String,
}
fn draft_field(
    w: &mut Window,
    cx: &mut Context<Studio>,
    multiple: bool,
    limit: usize,
) -> Entity<InputState> {
    // gpui_component::InputState::validate only supports single-line fields.
    // Browser maxlength counts UTF-16 units, including a pair for astral chars.
    let input = cx.new(|cx| {
        let field = InputState::new(w, cx);
        if multiple {
            field.multi_line(true)
        } else {
            field.validate(move |value, _| value.encode_utf16().count() <= limit)
        }
    });
    cx.subscribe_in(&input, w, move |_, input, event: &InputEvent, w, cx| {
        if matches!(event, InputEvent::Change) {
            if multiple {
                let text = input.read(cx).value();
                if text.len() > limit {
                    let mut rest = limit;
                    let stop = text.char_indices().find_map(|(at, c)| {
                        if rest < c.len_utf16() {
                            Some(at)
                        } else {
                            rest -= c.len_utf16();
                            None
                        }
                    });
                    if let Some(at) = stop {
                        input.update(cx, |entry, cx| {
                            entry.set_value(text[..at].to_owned(), w, cx)
                        });
                    }
                }
            }
            cx.notify();
        }
    })
    .detach();
    input
}
// feedbackDraft.ts, preserving its exact Markdown section order. Preview and
// publication both consume the same string, including the optional OS block.
fn issue_body(
    l: Locale,
    kind: Kind,
    description: &str,
    steps: &str,
    environment: Option<&Value>,
) -> String {
    let mut blocks = vec![
        format!("## {}", kind.label(l)),
        description.trim().to_owned(),
    ];
    if kind == Kind::Bug && !steps.trim().is_empty() {
        blocks.push(format!("## {}", l.t("复现步骤", "Steps to reproduce")));
        blocks.push(steps.trim().to_owned());
    }
    if let Some(env) = environment {
        if let (Some(version), Some(os), Some(arch)) = (
            env["version"].as_str(),
            env["os"].as_str(),
            env["arch"].as_str(),
        ) {
            blocks.push(format!("## {}", l.t("环境信息", "Environment")));
            blocks.push(format!("- OpenSCP: {version}\n- OS: {os} ({arch})"));
        }
    }
    blocks.retain(|s| !s.is_empty());
    blocks.join("\n\n")
}

fn login_done(code: &str) -> bool {
    matches!(
        code,
        "github_auth_expired"
            | "github_auth_denied"
            | "github_auth_cancelled"
            | "github_configuration"
            | "github_auth_failed"
            | "github_auth_required"
            | "github_forbidden"
    )
}
fn feedback_message(l: Locale, code: &str) -> &'static str {
    match code{
        "github_not_configured"=>l.t("GitHub 登录暂未启用，请稍后再试。","GitHub sign-in is not available yet. Try again later."),
"github_network"=>l.t("无法连接 GitHub，请检查网络后重试。","Could not connect to GitHub. Check your connection and retry."),
"github_unavailable"=>l.t("GitHub 暂时不可用，请稍后重试。","GitHub is temporarily unavailable. Try again later."),
"github_internal"=>l.t("反馈服务暂时不可用，请重试。","The feedback service is unavailable. Try again."),
"github_invalid_response"=>l.t("GitHub 返回了无法处理的结果，请重试。","GitHub returned an unexpected response. Try again."),
"github_auth_required"=>l.t("GitHub 登录已失效，请重新登录。","Your GitHub session has expired. Sign in again."),
"github_auth_expired"=>l.t("授权验证码已过期，请重新登录。","The authorization code expired. Sign in again."),
"github_auth_denied"=>l.t("GitHub 授权已取消，可以重新登录。","GitHub authorization was cancelled. You can sign in again."),
"github_auth_cancelled"=>l.t("授权已取消。","Authorization cancelled."),
"github_auth_failed"=>l.t("GitHub 授权失败，请重新登录。","GitHub authorization failed. Sign in again."),
"github_configuration"=>l.t("GitHub 授权配置不可用，请联系维护者。","GitHub authorization is not configured correctly. Contact the maintainer."),
"github_busy"=>l.t("上一项请求尚未完成，请稍候。","A previous request is still running. Please wait."),
"github_forbidden"=>l.t("GitHub 未允许此操作。请确认已授予公开仓库权限，并检查组织访问限制。","GitHub denied this operation. Check public repository authorization and organization access restrictions."),
"github_rate_limited"=>l.t("GitHub 请求过于频繁，请稍后重试。","GitHub is limiting requests. Try again later."),
"github_repository_unavailable"=>l.t("无法向目标仓库提交 Issue，请检查仓库访问权限及 Issues 是否开放。","This repository is unavailable or does not accept issues. Check repository access."),
"github_invalid_issue"=>l.t("请检查标题和正文，或稍后再试。标题最多 256 字，正文最多 65,536 字。","Check the title and body, or try again later. Limits: 256 characters for the title and 65,536 for the body."),
"github_submission_unknown"=>l.t("无法确认 Issue 是否已创建。请先查看仓库 Issues，确认未创建后再重新提交。","The result is uncertain. Check repository issues first, then retry only if no issue was created."),
"github_browser_failed"=>l.t("无法打开浏览器，请重试打开授权页面。","Could not open your browser. Try opening the authorization page again."),
"github_invalid_link"=>l.t("无法打开此 GitHub 链接。","This GitHub link could not be opened."),
        _=>l.t("操作未完成，请重试。","Something went wrong. Try again.")
    }
}
impl Support {
    fn issue(&self, l: Locale, cx: &App) -> (String, String, bool) {
        let title = val(&self.title, cx).trim().to_owned();
        let description = val(&self.body, cx);
        let body = issue_body(
            l,
            self.kind,
            &description,
            &val(&self.steps, cx),
            self.environment.then_some(&self.status),
        );
        let valid = self.submitted.is_none()
            && self.status["user"]["login"].as_str().is_some()
            && !title.is_empty()
            && title.encode_utf16().count() <= 256
            && !description.trim().is_empty()
            && body.encode_utf16().count() <= 65536;
        (title, body, valid)
    }
}

impl Shell {
    pub(crate) fn other_changed(&self, cx: &App) -> bool {
        self.flow.changed(cx)
            || self.tools.raster_dirty()
            || self.browser.property_changed(cx)
            || self.camera.changed(cx)
            || self.support.library.changed(cx)
            || (self.support.submitted.is_none()
                && (!val(&self.support.title, cx).is_empty()
                    || !val(&self.support.body, cx).is_empty()
                    || !val(&self.support.steps, cx).is_empty()))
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
        // The navigation already owns one tab per article. Let the article
        // heading and wide Markdown tables occupy the whole reading surface.
        let topics = [
            article!("file-types"),
            article!("rendering"),
            article!("engine"),
        ];
        let current = self.shell.support.topic;
        if current == 0
            && let Some((before, table, after)) = type_table(topics[0])
        {
            // Markdown's automatic column weights clip 0xXXXXXXXX, especially
            // in Chinese. Keep the exact ID selectable by click-to-copy and
            // wrap the two description columns at the available width.
            let mut grid = stack()
                .flex_none()
                .w_full()
                .min_w(px(720.))
                .rounded(px(4.))
                .border_1()
                .border_color(rgb(p.line));
            for (i, row_data) in table.lines().enumerate() {
                if i == 1 {
                    continue;
                }
                let Some(cells) = type_row(row_data) else {
                    continue;
                };
                let mut line = div()
                    .flex()
                    .w_full()
                    .flex_none()
                    .min_h(px(32.))
                    .border_b_1()
                    .border_color(rgb(p.line))
                    .when(i == 0, |d| {
                        d.bg(rgb(p.surface)).font_weight(FontWeight::SEMIBOLD)
                    })
                    .hover(move |d| d.bg(rgb(p.hover)));
                for (j, text) in cells.into_iter().enumerate() {
                    let mut cell = div()
                        .py(px(6.))
                        .px(px(8.))
                        .min_w_0()
                        .when(j > 0, |d| d.border_l_1().border_color(rgb(p.line)));
                    cell = match j {
                        0 => cell.w(px(115.)).flex_none().when(i != 0, |d| {
                            d.font_family("Consolas").text_color(rgb(p.brand))
                        }),
                        1 => cell.w(px(162.)).flex_none(),
                        _ => cell.flex_1(),
                    };
                    line = if j == 0 && i != 0 {
                        let id = text.clone();
                        line.child(
                            cell.id(("type-id", i))
                                .cursor_pointer()
                                .child(text)
                                .tooltip(move |w, cx| {
                                    gpui_component::tooltip::Tooltip::new(
                                        l.t("复制类型 ID", "Copy type ID"),
                                    )
                                    .build(w, cx)
                                })
                                .on_click(move |_, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(id.clone()))
                                }),
                        )
                    } else {
                        line.child(cell.child(text))
                    };
                }
                grid = grid.child(line);
            }
            let intro = TextView::markdown(("types-intro", usize::from(l.0)), before, w, cx)
                .selectable(true);
            let details = TextView::markdown(("types-detail", usize::from(l.0)), after, w, cx)
                .selectable(true);
            return stack().flex_1().child(
                scroll("file-types")
                    .p(px(16.))
                    .gap(px(12.))
                    .child(div().flex_none().child(intro))
                    .child(
                        div()
                            .id("table-x")
                            .overflow_x_scroll()
                            .flex_none()
                            .w_full()
                            .child(grid),
                    )
                    .child(div().flex_none().child(details)),
            );
        }
        stack().flex_1().p_4().pb_5().child(
            div().flex_1().min_h_0().child(
                TextView::markdown(
                    ("knowledge", current * 2 + usize::from(l.0)),
                    topics[current],
                    w,
                    cx,
                )
                .selectable(true)
                .scrollable(true),
            ),
        )
    }
    pub(super) fn cancel_feedback_login(&mut self) {
        if let Some((id, _)) = self.shell.support.login.take()
            && let Some(a) = &self.shell.services
        {
            let _ = feedback::feedback_github_cancel(&a.feedback, id);
        }
    }

    pub(super) fn feedback_status(&mut self, cx: &mut Context<Self>) {
        self.service(
            cx,
            |a| {
                Ok(feedback::feedback_github_status(&a.feedback)
                    .and_then(|v| serde_json::to_value(v).map_err(invalid)))
            },
            |s, result, _| {
                let d = &mut s.shell.support;
                match result {
                    Ok(v) => {
                        d.status = v;
                        d.auth_error = None;
                    }
                    Err(e) => d.auth_error = Some(e.code),
                }
            },
        )
    }
    fn feedback_link(&mut self, kind: &'static str, number: Option<u64>, cx: &mut Context<Self>) {
        self.service(
            cx,
            move |_| Ok(feedback::feedback_github_open(kind.into(), number)),
            |s, result, _| s.shell.support.auth_error = result.err().map(|e| e.code),
        )
    }
    fn login(&mut self, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        self.cancel_feedback_login();
        self.shell.support.auth_error = None;
        self.service(
            cx,
            |a| Ok(a.block_on(feedback::feedback_github_start(&a.feedback))),
            |s, res, cx| match res {
                Ok(flow) => {
                    let d = &mut s.shell.support;
                    d.login = Some((flow.id, flow.user_code));
                    d.paused = false;
                    d.copied = false;
                    if s.shell.page != Page::Feedback {
                        s.cancel_feedback_login();
                        return;
                    }
                    s.poll_login(flow.id, flow.interval, cx);
                    s.feedback_link("authorize", None, cx)
                }
                Err(e) => s.shell.support.auth_error = Some(e.code),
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
                        s.shell.page == Page::Feedback
                            && s.shell.support.login.as_ref().is_some_and(|v| v.0 == id)
                    })
                    .unwrap_or(false)
                {
                    return;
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
                    let d = &mut s.shell.support;
                    if d.login.as_ref().map(|v| v.0) != Some(id) {
                        return;
                    }
                    match result {
                        Ok(v) => {
                            d.login = None;
                            d.status["user"] = v["user"].clone();
                            d.auth_error = None;
                            if d.failure.as_deref() == Some("github_auth_required") {
                                d.failure = None;
                            }
                        }
                        Err(e) => {
                            let done = login_done(&e.code);
                            d.auth_error = Some(e.code);
                            d.paused = !done;
                            if done {
                                s.cancel_feedback_login();
                            }
                        }
                    }
                    cx.notify()
                });
                return;
            }
        })
        .detach()
    }
    fn confirm_feedback(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let l = self.language;
        let d = &self.shell.support;
        let (title, body, valid) = d.issue(l, cx);
        if !valid || self.shell.working {
            return;
        }
        let retry = d.failure.as_deref() == Some("github_submission_unknown");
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
                    if s.shell.page != Page::Feedback
                        || s.shell.working
                        || s.shell.support.submitted.is_some()
                    {
                        return;
                    }
                    s.shell.support.failure = None;
                    s.shell.support.submitting = true;
                    s.service(
                        cx,
                        move |a| {
                            let result = serde_json::from_value(
                                json!({"title":title,"body":body,"retryUncertain":retry}),
                            )
                            .map_err(invalid)
                            .and_then(|request| {
                                a.block_on(feedback::feedback_github_create_issue(
                                    &a.feedback,
                                    request,
                                ))
                            });
                            Ok((result, title, body))
                        },
                        |s, (result, title, body), cx| {
                            let d = &mut s.shell.support;
                            d.submitting = false;
                            match result {
                                Ok(issue) => {
                                    d.submitted = Some(Published {
                                        number: issue.number,
                                        title,
                                        body,
                                    })
                                }
                                Err(e) => {
                                    let refresh = e.code == "github_auth_required";
                                    d.failure = Some(e.code);
                                    if refresh {
                                        s.feedback_status(cx);
                                    }
                                }
                            }
                        },
                    )
                });
            }
        })
        .detach()
    }
    fn connection(&self, p: Palette, cx: &Context<Self>) -> Div {
        let d = &self.shell.support;
        let l = self.language;
        let user = d.status["user"]["login"].as_str();
        let enabled = d.status["configured"] == true && !self.shell.working;
        let mut header=row().flex_wrap().child(Icon::default().path("lucide/CircleUserRound.svg").size(px(18.)))
            .child(heading(user.map(|n|format!("@{n}")).unwrap_or_else(||l.t("尚未连接 GitHub","GitHub not connected").into())))
            .child(muted(p,if user.is_some(){l.t("本次会话已连接，退出应用后需重新登录。","Connected for this session. Sign in again after restarting the app.")}
                else{l.t("使用自己的 GitHub 账户提交反馈，授权时需允许公开仓库访问（public_repo）。","Submit with your GitHub account. Authorization requires public repository access (public_repo).")}).flex_1());
        if user.is_some() {
            header = header.child(ctl(
                "disconnect",
                l.t("断开连接", "Disconnect"),
                false,
                cx,
                |s, _, cx| {
                    s.service(
                        cx,
                        |a| Ok(feedback::feedback_github_disconnect(&a.feedback)),
                        |s, result, cx| match result {
                            Ok(()) => s.feedback_status(cx),
                            Err(e) => s.shell.support.auth_error = Some(e.code),
                        },
                    )
                },
            ));
        } else if d.login.is_none() {
            header = header.child(
                ctl(
                    "login",
                    l.t("登录 GitHub", "Sign in to GitHub"),
                    true,
                    cx,
                    move |s, _, cx| {
                        if enabled {
                            s.login(cx)
                        }
                    },
                )
                .when(!enabled, |b| b.opacity(0.5).cursor_default()),
            );
        }
        let mut card = panel(p).p_3().flex_none().child(header);
        if let Some((id, code)) = &d.login {
            let id = *id;
            let text = code.clone();
            let mut links = row()
                .flex_wrap()
                .child(heading(code.clone()))
                .child(ctl(
                    "copy-device",
                    if d.copied {
                        l.t("已复制", "Copied")
                    } else {
                        l.t("复制验证码", "Copy code")
                    },
                    false,
                    cx,
                    move |s, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                        s.shell.support.copied = true;
                        cx.notify()
                    },
                ))
                .child(ctl(
                    "authorize",
                    l.t("打开授权页面", "Open authorization page"),
                    false,
                    cx,
                    |s, _, cx| s.feedback_link("authorize", None, cx),
                ));
            if d.paused {
                links = links.child(ctl(
                    "retry-auth",
                    l.t("重试", "Retry"),
                    false,
                    cx,
                    move |s, _, cx| {
                        s.shell.support.paused = false;
                        s.shell.support.auth_error = None;
                        s.poll_login(id, 1, cx);
                        cx.notify()
                    },
                ));
            }
            card=card.child(heading(l.t("在 GitHub 输入此验证码","Enter this code on GitHub")))
                .child(muted(p,l.t("在浏览器中确认 OpenSCP 的授权请求，然后返回此页面。验证码将在 15 分钟内失效。",
                    "Approve OpenSCP in your browser, then return here. The code expires within 15 minutes.")))
                .child(links.child(ctl("cancel-login",l.t("取消","Cancel"),false,cx,|s,_,cx|{
                    s.cancel_feedback_login();
                    s.shell.support.auth_error=None;
                    cx.notify()
                })));
        } else if !d.status.is_null() && d.status["configured"] != true {
            card = card.child(muted(p, feedback_message(l, "github_not_configured")));
        }
        card
    }
    fn feedback_form(&self, p: Palette, valid: bool, cx: &Context<Self>) -> Div {
        let d = &self.shell.support;
        let l = self.language;
        let mut kinds = row().flex_wrap();
        for (i, kind) in [Kind::Bug, Kind::Feature, Kind::Question]
            .into_iter()
            .enumerate()
        {
            kinds = kinds.child(ctl(
                ("feedback-kind", i),
                kind.label(l),
                d.kind == kind,
                cx,
                move |s, _, cx| {
                    if !s.shell.support.submitting {
                        s.shell.support.kind = kind;
                        cx.notify()
                    }
                },
            ));
        }
        let field = |key: &'static str| {
            muted(p, key)
                .w(px(if l.0 { 114. } else { 70. }))
                .flex_none()
                .pt_1()
        };
        let mut form = panel(p)
            .p_3()
            .child(heading(l.t("新建反馈", "New feedback")).text_size(px(16.)))
            .child(
                row()
                    .border_t_1()
                    .border_color(rgb(p.line))
                    .pt_3()
                    .child(field(l.t("反馈类型", "Type")))
                    .child(kinds.flex_1()),
            )
            .child(
                row()
                    .items_start()
                    .child(field(l.t("标题 *", "Title *")))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&d.title).disabled(d.submitting)),
                    ),
            )
            .child(
                row()
                    .items_start()
                    .child(field(l.t("详细说明 *", "Description *")))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h(px(158.))
                            .child(Input::new(&d.body).h_full().disabled(d.submitting)),
                    ),
            );
        if d.kind == Kind::Bug {
            form = form.child(
                row()
                    .items_start()
                    .child(field(l.t("复现步骤", "Steps to reproduce")))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h(px(88.))
                            .child(Input::new(&d.steps).h_full().disabled(d.submitting)),
                    ),
            );
        }
        let retry = d.failure.as_deref() == Some("github_submission_unknown");
        let submit = if d.submitting {
            l.t("正在提交…", "Submitting…")
        } else if retry {
            l.t("确认未创建，重新提交", "Confirmed not created, retry")
        } else {
            l.t("提交 Issue", "Submit issue")
        };
        let disabled = self.shell.working || !valid;
        form.child(row().child(Switch::new("attach-environment").checked(d.environment).disabled(d.submitting)
            .on_click(cx.listener(|s,on:&bool,_,cx|{
                s.shell.support.environment=*on;
                cx.notify()
            }))).child(muted(p,l.t("附加 OpenSCP 版本和操作系统","Include OpenSCP version and operating system"))))
            .child(row().border_t_1().border_color(rgb(p.line)).pt_3()
                .child(muted(p,if d.status["user"]["login"].is_string(){
                    l.t("提交内容将在 GitHub 公开显示。请勿填写密码或令牌。","This will be public on GitHub. Do not include passwords or tokens.")
                }else{l.t("填写后登录 GitHub 即可提交。","Sign in to GitHub when you are ready to submit.")}).flex_1())
                .child(ctl("submit",submit,true,cx,move|s,w,cx|if !disabled{s.confirm_feedback(w,cx)})
                    .when(disabled,|b|b.opacity(0.5).cursor_default())))
    }
    pub(super) fn feedback_view(&self, p: Palette, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let l = self.language;
        let d = &self.shell.support;
        if d.language.replace(Some(l.0)) != Some(l.0) {
            for (input,text) in [
                (&d.title,l.t("简要描述问题或建议","Summarize the problem or suggestion")),
                (&d.body,l.t("说明遇到的问题、预期结果或希望改进的功能，支持 Markdown。","Describe the problem, expected result or improvement. Markdown is supported.")),
                // gpui-component 0.5.1 reuses the full placeholder run length
                // for every line. A newline panics inside DirectWrite on Windows.
                (&d.steps,l.t("1. 打开…   2. 执行…   3. 出现…","1. Open…   2. Run…   3. Observe…"))
            ]{
                input.update(cx,|v,cx|v.set_placeholder(text,w,cx));
            }
        }
        let (title, body, valid) = d.issue(l, cx);
        let mut view = scroll("feedback")
            .gap_3()
            .px_4()
            .py_3()
            .child(
                row()
                    .justify_between()
                    .child(heading(l.t("反馈与建议", "Feedback")).text_size(px(18.)))
                    .child(ctl(
                        "issues",
                        l.t("查看已有 Issues", "View existing issues"),
                        false,
                        cx,
                        |s, _, cx| s.feedback_link("issues", None, cx),
                    )),
            )
            .child(
                row()
                    .flex_wrap()
                    .child(muted(p, l.t("提交到", "Repository")))
                    .child(div().child(feedback::REPOSITORY))
                    .child(muted(p, l.t("公开仓库", "Public repository"))),
            )
            .child(self.connection(p, cx));
        if let Some(code) = d.failure.as_deref().or(d.auth_error.as_deref()) {
            let mut error = row().child(
                muted(p, feedback_message(l, code))
                    .text_color(rgb(p.danger))
                    .flex_1(),
            );
            if code == "github_submission_unknown" {
                error = error.child(ctl(
                    "check-issues",
                    l.t("查看已有 Issues", "View existing issues"),
                    false,
                    cx,
                    |s, _, cx| s.feedback_link("issues", None, cx),
                ));
            }
            if d.status.is_null() {
                error = error.child(ctl(
                    "retry-status",
                    l.t("重试", "Retry"),
                    false,
                    cx,
                    |s, _, cx| s.feedback_status(cx),
                ));
            }
            view = view.child(error);
        }
        let (title, body, show_body) = if let Some(issue) = &d.submitted {
            let n = issue.number;
            view = view.child(
                panel(p).p_3().flex_none().child(
                    row()
                        .flex_wrap()
                        .child(
                            heading(format!("{} #{n}", l.t("已创建 Issue", "Created issue")))
                                .flex_1(),
                        )
                        .child(ctl(
                            "submitted",
                            l.t("打开 Issue", "Open issue"),
                            true,
                            cx,
                            move |s, _, cx| s.feedback_link("issue", Some(n), cx),
                        ))
                        .child(ctl(
                            "new-feedback",
                            l.t("继续反馈", "New feedback"),
                            false,
                            cx,
                            |s, w, cx| {
                                let d = &mut s.shell.support;
                                d.kind = Kind::Bug;
                                d.environment = true;
                                d.failure = None;
                                d.submitted = None;
                                for input in [&d.title, &d.body, &d.steps] {
                                    input.update(cx, |v, cx| v.set_value("", w, cx));
                                }
                                cx.notify()
                            },
                        )),
                ),
            );
            (issue.title.clone(), issue.body.clone(), true)
        } else {
            (title, body, !val(&d.body, cx).trim().is_empty())
        };
        let mut preview = panel(p)
            .p_3()
            .child(heading(l.t("提交预览", "Submission preview")).text_size(px(16.)))
            .child(
                heading(if title.is_empty() {
                    l.t("反馈标题", "Feedback title").to_owned()
                } else {
                    title
                })
                .pt_3()
                .border_t_1()
                .border_color(rgb(p.line)),
            );
        preview = if show_body {
            let height = (body.lines().count() as f32 * 22. + 140.).clamp(220., 550.);
            preview.child(
                div().h(px(height)).child(
                    TextView::markdown("feedback-body", body, w, cx)
                        .selectable(true)
                        .scrollable(true),
                ),
            )
        } else {
            preview.child(muted(
                p,
                l.t(
                    "填写详细说明后，可在这里预览将提交的内容。",
                    "Enter a description to preview what will be submitted.",
                ),
            ))
        };
        if d.submitted.is_some() {
            view = view.child(preview.flex_none());
        } else {
            let form = self.feedback_form(p, valid, cx);
            view = if f32::from(w.viewport_size().width) > 1100. {
                view.child(
                    div()
                        .flex()
                        .gap_3()
                        .items_start()
                        .flex_none()
                        .child(form.flex_1())
                        .child(preview.w(relative(0.46)).flex_none()),
                )
            } else {
                view.child(form.flex_none()).child(preview.flex_none())
            };
        }
        stack().flex_1().child(view)
    }
}

#[cfg(test)]
mod feedback_tests {
    use super::{Kind, Locale, issue_body, login_done};
    #[test]
    fn body_uses_preview_order_and_explicit_environment_switch() {
        let env = serde_json::json!({"version":"1","os":"windows","arch":"x86_64"});
        assert_eq!(
            issue_body(Locale(false), Kind::Bug, "  描述  ", "测试", Some(&env)),
            "## 问题反馈\n\n描述\n\n## 复现步骤\n\n测试\n\n## 环境信息\n\n- OpenSCP: 1\n- OS: windows (x86_64)"
        );
        assert_eq!(
            issue_body(Locale(true), Kind::Question, "Why?", "hidden", None),
            "## Question\n\nWhy?"
        );
        assert_eq!(
            issue_body(Locale(true), Kind::Feature, "Text", "", Some(&env)),
            "## Feature request\n\nText\n\n## Environment\n\n- OpenSCP: 1\n- OS: windows (x86_64)"
        );
        assert!(login_done("github_auth_denied"));
        assert!(!login_done("github_network"));
    }
}

fn type_row(line: &str) -> Option<[String; 4]> {
    let mut parts = line
        .trim_matches('|')
        .splitn(4, '|')
        .map(|s| s.trim().replace('`', "").replace("**", ""));
    Some([parts.next()?, parts.next()?, parts.next()?, parts.next()?])
}
fn type_table(src: &str) -> Option<(&str, &str, &str)> {
    let start = src.find("\n|")? + 1;
    let rest = &src[start..];
    let mut end = 0;
    for row in rest.split_inclusive('\n') {
        if !row.starts_with('|') {
            break;
        }
        type_row(row.trim_end())?;
        end += row.len();
    }
    Some((&src[..start], &rest[..end], &rest[end..]))
}
