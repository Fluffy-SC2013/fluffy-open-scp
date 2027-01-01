//! Navbar notifications track live builds independently of the selected tab.
use super::*;
use std::collections::HashSet;
#[derive(Default)]
pub(in crate::ui) struct Notices {
    pub(in crate::ui) open: bool,
    entries: Vec<Notice>,
    dismissed: HashSet<String>,
}
struct Notice {
    id: String,
    label: String,
    status: BuildJobStatus,
    error: Option<String>,
    time: u64,
    unread: bool,
    stage: Option<String>,
}
impl Notices {
    fn clear(&mut self) {
        self.dismissed.extend(self.entries.drain(..).map(|v| v.id))
    }
    pub(super) fn unread(&self) -> usize {
        self.entries.iter().filter(|v| v.unread).count()
    }
    pub(super) fn toggle(&mut self) {
        self.open = !self.open;
        if self.open {
            for entry in &mut self.entries {
                entry.unread = false;
            }
        }
    }
    fn update(&mut self, job: &BuildJob) {
        if self.dismissed.contains(&job.id) {
            return;
        }
        let mut unread = !self.open;
        if let Some(idx) = self.entries.iter().position(|v| v.id == job.id) {
            let previous = self.entries.remove(idx);
            unread = previous.unread || unread && previous.status != job.status;
        }
        let item = Notice {
            id: job.id.clone(),
            label: job.label.clone().unwrap_or_else(|| job.id.clone()),
            status: job.status,
            error: job.error.clone(),
            time: job
                .finished_at_ms
                .or(job.started_at_ms)
                .unwrap_or(job.submitted_at_ms),
            stage: job.events.last().map(|e| format!("{}", e.stage)),
            unread,
        };
        self.entries.insert(0, item);
        self.entries.truncate(40);
    }
}
impl Studio {
    pub(super) fn track_build(&mut self, job: &BuildJob, cx: &mut Context<Self>) {
        self.shell.notices.update(job);
        let Some(app) = self.shell.services.clone() else {
            return;
        };
        if !matches!(job.status, BuildJobStatus::Queued | BuildJobStatus::Running) {
            return;
        }
        let root = job.project_root.clone();
        let id = job.id.clone();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(800))
                    .await;
                if this.upgrade().is_none() {
                    break;
                }
                let a = app.clone();
                let root = root.clone();
                let job_id = id.clone();
                let task = cx
                    .background_executor()
                    .spawn(async move { a.queue().detail(&root, &job_id) });
                let Some(job) = task.await else { break };
                let done = matches!(
                    job.status,
                    BuildJobStatus::Finished | BuildJobStatus::Failed
                );
                if this
                    .update(cx, |s, cx| {
                        s.shell.notices.update(&job);
                        // Completed jobs remain visible on Actions after switching projects.
                        if let Some(row) = s.shell.project.jobs.iter_mut().find(|j| j.id == job.id)
                        {
                            *row = job;
                        }
                        cx.notify();
                    })
                    .is_err()
                    || done
                {
                    break;
                }
            }
        })
        .detach()
    }
    pub(super) fn notices_panel(&self, p: Palette, cx: &Context<Self>) -> Div {
        let l = p.language;
        let mut rows = stack()
            .id("notices-list")
            .max_h(px(390.))
            .overflow_y_scroll();
        let items = &self.shell.notices.entries;
        for item in items {
            let (label, color) = match item.status {
                BuildJobStatus::Queued => (l.t("排队中", "Queued"), p.muted),
                BuildJobStatus::Running => (l.t("构建中", "Running"), p.brand),
                BuildJobStatus::Finished => (l.t("构建完成", "Finished"), 0x47c876),
                BuildJobStatus::Failed => (l.t("构建失败", "Failed"), p.danger),
            };
            let time = chrono::DateTime::from_timestamp_millis(item.time as i64)
                .map(|v| {
                    v.with_timezone(&chrono::Local)
                        .format("%H:%M:%S")
                        .to_string()
                })
                .unwrap_or_default();
            rows = rows.child(
                stack()
                    .flex_none()
                    .p_3()
                    .gap_1()
                    .border_t_1()
                    .border_color(rgb(p.line))
                    .child(
                        row()
                            .child(div().rounded(gpui::px(2.)).size(px(7.)).bg(rgb(color)))
                            .child(div().flex_1().truncate().child(item.label.clone()))
                            .child(muted(p, label).text_color(rgb(color))),
                    )
                    .when_some(item.error.clone(), |d, msg| {
                        d.child(crate::ui::feedback::banner(p, &msg))
                    })
                    .child(muted(
                        p,
                        format!("{}   {}", item.stage.as_deref().map(|k| workbench::stages::label(k,l)).unwrap_or_default(), time),
                    )),
            );
        }
        if items.is_empty() {
            rows = rows.child(
                muted(p, l.t("暂无通知", "No notifications"))
                    .py_5()
                    .text_center(),
            );
        }
        panel(p)
            .absolute()
            .top(px(36.))
            .right(px(180.))
            .w(px(320.))
            .p_0()
            .gap_0()
            .shadow_lg()
            .occlude()
            .on_mouse_down_out(cx.listener(|s, e: &MouseDownEvent, w, cx| {
                let x = w.viewport_size().width - e.position.x;
                if e.position.y > px(36.) || x < px(218.) || x > px(246.) {
                    s.shell.notices.open = false;
                    cx.notify()
                }
            }))
            .child(
                row()
                    .justify_between()
                    .p_3()
                    .child(heading(l.t("通知", "Notifications")))
                    .when(!items.is_empty(), |d| {
                        d.child(
                            ctl(
                                "clear-notices",
                                l.t("清空", "Clear"),
                                false,
                                cx,
                                |s, _, cx| {
                                    s.shell.notices.clear();
                                    cx.notify()
                                },
                            )
                            .border_0(),
                        )
                    }),
            )
            .child(rows)
    }
}
