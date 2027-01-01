//! Local notification history. Replay the same small mutations used by the UI.
//! Only the background writer touches the journal after startup.
use super::{BuildJob, BuildJobStatus, Locale, toast};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashSet, VecDeque},
    io::{BufRead, Write},
    path::Path,
    sync::mpsc,
};

#[derive(Default, Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(super) enum Tab {
    #[default]
    All,
    Builds,
    Other,
    Archive,
}
impl Tab {
    pub(super) fn matches(self, item: &Entry) -> bool {
        match self {
            Self::Archive => item.archived,
            Self::All => !item.archived,
            Self::Builds => !item.archived && item.body.build(),
            Self::Other => !item.archived && !item.body.build(),
        }
    }
    pub(super) fn title(self, l: Locale) -> &'static str {
        match self {
            Self::All => l.t("全部", "All"),
            Self::Builds => l.t("构建", "Builds"),
            Self::Other => l.t("其他", "Other"),
            Self::Archive => l.t("归档", "Archive"),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(super) enum Tone {
    Success,
    Info,
    Warning,
    Error,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(super) enum Body {
    Build {
        id: String,
        label: String,
        status: BuildJobStatus,
        error: Option<String>,
        stage: Option<String>,
    },
    Text {
        zh: String,
        en: String,
        tone: Tone,
        build: bool,
    },
    Error {
        raw: String,
        build: bool,
    },
}
impl Body {
    fn build(&self) -> bool {
        match self {
            Self::Build { .. } => true,
            Self::Text { build, .. } | Self::Error { build, .. } => *build,
        }
    }
    pub(super) fn error(&self) -> Option<&str> {
        match self {
            Self::Build { error, .. } => error.as_deref(),
            Self::Error { raw, .. } => Some(raw),
            _ => None,
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Entry {
    pub id: usize,
    pub time: i64,
    pub body: Body,
    pub archived: bool,
    pub unread: bool,
}
#[derive(Serialize, Deserialize)]
enum Event {
    Post(Entry),
    Read(Tab),
    Archive { tab: Tab, id: Option<usize> },
}

#[derive(Default)]
pub(in crate::ui) struct Notices {
    pub(in crate::ui) open: bool,
    pub(super) tab: Tab,
    pub(super) entries: VecDeque<Entry>,
    pub(super) more: usize,
    serial: usize,
    journal: Option<mpsc::Sender<Event>>,
    visible: HashSet<String>,
}

impl Notices {
    pub(in crate::ui::shell) fn load(root: &Path) -> Self {
        let mut inbox = Self::default();
        let path = root.join("native-inbox.jsonl");
        if let Ok(file) = std::fs::File::open(&path) {
            for line in std::io::BufReader::new(file).lines().map_while(Result::ok) {
                if let Ok(event) = serde_json::from_str(&line) {
                    inbox.apply(&event);
                }
            }
        }
        let (tx, rx) = mpsc::channel();
        let worker = std::thread::Builder::new()
            .name("inbox-writer".into())
            .spawn(move || {
                for event in rx {
                    let result = (|| -> std::io::Result<()> {
                        let mut bytes = serde_json::to_vec(&event)?;
                        bytes.push(b'\n');
                        std::fs::OpenOptions::new()
                            .create(true)
                            .append(true)
                            .open(&path)?
                            .write_all(&bytes)
                    })();
                    if let Err(e) = result {
                        eprintln!("inbox: {e}");
                    }
                }
            });
        if worker.is_ok() {
            inbox.journal = Some(tx);
        }
        inbox
    }

    pub(in crate::ui::shell) fn attach(&mut self, mut loaded: Self) {
        for mut item in self.entries.drain(..).rev() {
            item.id = loaded.serial + 1;
            loaded.record(Event::Post(item));
        }
        *self = loaded;
    }
    fn record(&mut self, event: Event) {
        self.apply(&event);
        if let Some(tx) = &self.journal {
            let _ = tx.send(event);
        }
    }
    fn apply(&mut self, event: &Event) {
        match event {
            Event::Post(entry) => {
                if entry.id <= self.serial {
                    self.entries.retain(|e| e.id != entry.id);
                }
                self.serial = self.serial.max(entry.id);
                self.entries.push_front(entry.clone());
            }
            Event::Read(tab) => {
                for e in self.entries.iter_mut().filter(|e| tab.matches(e)) {
                    e.unread = false;
                }
            }
            Event::Archive { tab, id } => {
                for e in self
                    .entries
                    .iter_mut()
                    .filter(|e| tab.matches(e) && id.is_none_or(|id| e.id == id))
                {
                    e.archived = *tab != Tab::Archive;
                    e.unread = false;
                }
            }
        }
    }
    pub(super) fn archive(&mut self, id: Option<usize>) {
        self.record(Event::Archive { tab: self.tab, id });
    }
    pub(in crate::ui::shell) fn unread(&self) -> usize {
        self.entries
            .iter()
            .filter(|v| v.unread && !v.archived)
            .count()
    }
    pub(super) fn select(&mut self, tab: Tab) {
        self.tab = tab;
        self.more = 0;
        if self.entries.iter().any(|e| e.unread && tab.matches(e)) {
            self.record(Event::Read(tab));
        }
    }
    pub(in crate::ui::shell) fn toggle(&mut self) {
        self.open = !self.open;
        if self.open {
            self.select(Tab::All);
        }
    }
    fn post(&mut self, body: Body) {
        let unread = !self.open
            || !(self.tab == Tab::All
                || self.tab
                    == if body.build() {
                        Tab::Builds
                    } else {
                        Tab::Other
                    });
        self.record(Event::Post(Entry {
            id: self.serial + 1,
            time: chrono::Utc::now().timestamp_millis(),
            body,
            unread,
            archived: false,
        }));
    }
    pub(in crate::ui::shell) fn toast(&mut self, notice: &toast::Notice, build: bool) {
        let (tone, zh, en) = match notice {
            toast::Notice::Saved => (Tone::Success, "已保存", "Saved"),
            toast::Notice::Info(zh, en) => (Tone::Info, *zh, *en),
            toast::Notice::Success(zh, en) => (Tone::Success, *zh, *en),
            toast::Notice::Warning(zh, en) => (Tone::Warning, *zh, *en),
            toast::Notice::Error(raw) => {
                if build
                    && self.entries.front().is_some_and(|e| {
                        e.body.build()
                            && e.body
                                .error()
                                .is_some_and(|err| !err.is_empty() && raw.ends_with(err))
                    })
                {
                    return;
                }
                self.post(Body::Error {
                    raw: raw.clone(),
                    build,
                });
                return;
            }
        };
        self.post(Body::Text {
            zh: zh.into(),
            en: en.into(),
            tone,
            build,
        });
    }
    pub(in crate::ui::shell) fn banners(
        &mut self,
        messages: HashSet<String>,
        failed: Option<&str>,
    ) -> bool {
        let mut changed = false;
        for raw in &messages {
            if !self.visible.contains(raw) && Some(raw.as_str()) != failed && !raw.is_empty() {
                self.post(Body::Error {
                    raw: raw.clone(),
                    build: false,
                });
                changed = true;
            }
        }
        self.visible = messages;
        changed
    }
    pub(super) fn update(&mut self, job: &BuildJob) {
        let prior = self
            .entries
            .iter()
            .find(|e| matches!(&e.body,Body::Build{id,..} if id==&job.id));
        let body = Body::Build {
            id: job.id.clone(),
            label: job.label.clone().unwrap_or_else(|| job.id.clone()),
            status: job.status,
            error: job.error.clone(),
            stage: job.events.last().map(|e| e.stage.to_string()),
        };
        if prior.is_some_and(|e| e.body == body) {
            return;
        }
        let changed =
            prior.is_none_or(|e| !matches!(&e.body,Body::Build{status,..} if *status==job.status));
        let mut item = Entry {
            id: prior.map_or(self.serial + 1, |e| e.id),
            body,
            time: job
                .finished_at_ms
                .or(job.started_at_ms)
                .unwrap_or(job.submitted_at_ms) as i64,
            archived: prior.is_some_and(|e| e.archived),
            unread: prior.is_some_and(|e| e.unread),
        };
        if changed && !item.archived {
            item.unread = !self.open || !self.tab.matches(&item);
        }
        self.record(Event::Post(item));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn inbox_keeps_toasts_and_errors_across_archive_and_journal_replay() {
        let (tx, rx) = mpsc::channel();
        let mut n = Notices {
            journal: Some(tx),
            ..Default::default()
        };
        n.toast(&toast::Notice::Saved, false);
        n.toast(&toast::Notice::Info("排队", "Queued"), true);
        n.toast(&toast::Notice::Error("lot.changed".into()), false);
        assert!(n.banners(HashSet::from(["input.size".into()]), None));
        assert!(!n.banners(HashSet::from(["input.size".into()]), None));
        assert_eq!(n.unread(), 4);
        n.toggle();
        assert_eq!(n.unread(), 0);
        n.select(Tab::Builds);
        n.archive(None);
        n.toast(&toast::Notice::Saved, false);
        assert_eq!(n.unread(), 1);
        drop(n);
        let mut loaded = Notices::default();
        for event in rx {
            let raw = serde_json::to_string(&event).unwrap();
            loaded.apply(&serde_json::from_str(&raw).unwrap());
        }
        assert_eq!(loaded.unread(), 1);
        assert_eq!(
            loaded
                .entries
                .iter()
                .filter(|e| Tab::Archive.matches(e))
                .count(),
            1
        );
        assert_eq!(
            loaded
                .entries
                .iter()
                .filter(|e| Tab::Other.matches(e))
                .count(),
            4
        );
        loaded.select(Tab::Archive);
        loaded.archive(Some(2));
        assert!(loaded.entries.iter().any(|e| Tab::Builds.matches(e)));
    }

    #[test]
    fn inbox_replaces_job_status_without_repeating_the_failure() {
        let mut job: BuildJob = serde_json::from_value(json!({
            "projectRoot":"test","submittedAtMs":10,"schema":"","id":"a",
            "events":[],"status":"running"
        }))
        .unwrap();
        let mut n = Notices::default();
        n.update(&job);
        n.update(&job);
        job.status = BuildJobStatus::Failed;
        job.error = Some("build stopped".into());
        n.update(&job);
        n.toast(&toast::Notice::Error("build stopped".into()), true);
        assert_eq!(n.entries.len(), 1);
        assert_eq!(n.entries[0].body.error(), Some("build stopped"));
        assert_eq!(n.unread(), 1);
    }
}
