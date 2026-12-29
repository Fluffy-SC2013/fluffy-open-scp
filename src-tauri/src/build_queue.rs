//! P2 构建队列 + 事件总线(2026-11-04,用户路线图第 4 点)。
//!
//! 职责:场景编辑器提交打包任务后即可关闭编辑器,由后台单工作线程静默
//! 构建;每个阶段边界经 `build-queue:event`(tauri emit)推送实时进度,
//! 任务元数据+阶段事件持久化到 `<root>/.build/queue/<job>.json`,供
//! OpenSCP Actions 页查看运行列表与详情(对标 GitHub Actions)。
//!
//! 架构口径(用户指令 2026-11-04):分层解耦/函数式/无副作用——队列本身
//! 是唯一的副作用边界,构建执行委托给 asset_build_m1::build_from_schema;
//! 事件经 `progress` 通道从责任链流出(见 stages.rs 的 BuildContext)。

use crate::asset_build_m1::events::StageEvent;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex, OnceLock,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use crate::host::AppHandle;
#[cfg(tauri_host)]
use tauri::Emitter;

pub const BUILD_QUEUE_EVENT: &str = "build-queue:event";
const BUILD_TIMEOUT_MS: u64 = 45 * 60_000;
const TIMEOUT_ERROR: &str = "BUILD_QUEUE_TIMEOUT";
const INTERRUPTED_ERROR: &str = "BUILD_QUEUE_INTERRUPTED";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BuildJobStatus {
    Queued,
    Running,
    Finished,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildJob {
    pub id: String,
    pub project_root: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    game_data: Option<PathBuf>,
    pub schema: String,
    pub status: BuildJobStatus,
    pub submitted_at_ms: u64,
    #[serde(default)]
    pub started_at_ms: Option<u64>,
    pub finished_at_ms: Option<u64>,
    #[serde(default)]
    pub duration_ms: Option<u64>,
    /// 迭代号(s 计数)由提交方解析写入;队列只记录展示名。
    pub label: Option<String>,
    pub error: Option<String>,
    pub events: Vec<StageEvent>,
    /// 构建摘要(成功时):包路径/资源数/sha256 等(M1BuildResult 子集)。
    pub result: Option<Json>,
}

impl BuildJob {
    fn deadline(&self) -> u64 {
        self.submitted_at_ms.saturating_add(BUILD_TIMEOUT_MS)
    }

    fn is_pending(&self) -> bool {
        matches!(
            self.status,
            BuildJobStatus::Queued | BuildJobStatus::Running
        )
    }

    fn new(root: &str, schema: String, label: Option<String>) -> Self {
        Self {
            id: format!(
                "b{:016x}-{:03}",
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0),
                JOB_SEQ.fetch_add(1, Ordering::Relaxed)
            ),
            project_root: root.to_string(),
            game_data: None,
            schema,
            status: BuildJobStatus::Queued,
            submitted_at_ms: now_ms(),
            started_at_ms: None,
            finished_at_ms: None,
            duration_ms: None,
            label,
            error: None,
            events: Vec::new(),
            result: None,
        }
    }
}

static JOB_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Default)]
pub struct BuildQueueManager {
    jobs: Mutex<Vec<BuildJob>>,
    queue: Mutex<VecDeque<String>>,
    ready: Condvar,
    app: OnceLock<AppHandle>,
}

impl BuildQueueManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// 启动时注入 app 句柄并拉起唯一工作线程。
    pub fn start(self: &Arc<Self>, app: AppHandle) {
        if self.app.set(app).is_err() {
            return;
        }
        let manager = Arc::clone(self);
        std::thread::Builder::new()
            .name("openscp-build-queue".into())
            .spawn(move || {
                loop {
                    let job_id = manager.next_job();
                    manager.run_job(&job_id);
                }
            })
            .expect("spawn build queue worker");
        let manager = Arc::clone(self);
        std::thread::Builder::new()
            .name("openscp-build-timeout".into())
            .spawn(move || {
                loop {
                    manager.expire_live_jobs(now_ms());
                    std::thread::sleep(Duration::from_secs(1));
                }
            })
            .expect("spawn build queue watchdog");
    }

    fn next_job(&self) -> String {
        let queue = self.queue.lock().expect("build queue poisoned");
        let mut queue = self
            .ready
            .wait_while(queue, |queue| queue.is_empty())
            .expect("build queue poisoned");
        queue.pop_front().expect("nonempty build queue")
    }

    /// 提交构建任务(幂等入口:编辑器/Actions 页/命令行共用)。
    pub fn enqueue(
        &self,
        project_root: &str,
        schema: String,
        label: Option<String>,
        game_data: Option<PathBuf>,
    ) -> Result<String, String> {
        if self.app.get().is_none() {
            return Err("build queue worker is not running".into());
        }
        self.recover_orphaned_jobs(project_root);
        let mut job = BuildJob::new(project_root.trim(), schema, label);
        job.game_data = game_data;
        let id = job.id.clone();
        let mut jobs = self.jobs.lock().expect("build queue jobs poisoned");
        self.persist(&job).map_err(|error| error.to_string())?;
        self.emit_status(&job);
        jobs.push(job);
        self.queue
            .lock()
            .expect("build queue poisoned")
            .push_back(id.clone());
        self.ready.notify_one();
        Ok(id)
    }

    fn record_project_rejection(
        &self,
        project_root: &str,
        label: Option<String>,
        started: u64,
        error: &crate::activity::CommandError,
    ) -> std::io::Result<()> {
        let mut job = BuildJob::new(project_root.trim(), String::new(), label);
        let finished = now_ms();
        job.submitted_at_ms = started;
        job.started_at_ms = Some(started);
        let mut event = crate::asset_build_m1::events::failed(
            "project-preflight",
            &error.message,
            finished.saturating_sub(started),
        );
        event.detail = serde_json::json!({ "code": error.code, "message": error.message });
        job.events.push(event);
        fail_job(&mut job, finished, &error.message);
        self.persist(&job)?;
        self.emit_status(&job);
        Ok(())
    }

    /// 某项目的运行列表(内存态 + 已持久化历史)。
    pub fn list(&self, project_root: &str) -> Vec<BuildJob> {
        let root = project_root.trim();
        self.expire_live_jobs(now_ms());
        self.recover_orphaned_jobs(root);
        let mut seen = std::collections::BTreeMap::new();
        {
            let jobs = self.jobs.lock().expect("build queue jobs poisoned");
            for job in jobs
                .iter()
                .filter(|j| same_project_root(&j.project_root, root))
            {
                seen.insert(job.id.clone(), job.clone());
            }
        }
        for path in persisted_jobs(root) {
            if let Ok(job) = serde_json::from_str::<BuildJob>(
                &std::fs::read_to_string(&path).unwrap_or_default(),
            ) {
                match seen.get(&job.id) {
                    // Disk terminal state must win over a stale in-memory
                    // Queued/Running snapshot — otherwise Actions keeps a
                    // multi-hour "排队中" after we already failed the job on disk.
                    Some(existing) if status_rank(existing.status) >= status_rank(job.status) => {}
                    _ => {
                        seen.insert(job.id.clone(), job);
                    }
                }
            }
        }
        // Keep memory in sync when disk won with Failed/Finished.
        {
            let mut jobs = self.jobs.lock().expect("build queue jobs poisoned");
            for job in jobs
                .iter_mut()
                .filter(|j| same_project_root(&j.project_root, root))
            {
                if let Some(canonical) = seen.get(&job.id) {
                    if status_rank(canonical.status) > status_rank(job.status) {
                        *job = canonical.clone();
                    }
                }
            }
        }
        seen.into_values().collect()
    }

    fn expire_live_jobs(&self, now: u64) {
        let mut jobs = self.jobs.lock().expect("build queue jobs poisoned");
        for job in jobs
            .iter_mut()
            .filter(|job| job.is_pending() && job.deadline() <= now)
        {
            self.queue
                .lock()
                .expect("build queue poisoned")
                .retain(|id| id != &job.id);
            fail_job(job, job.deadline(), TIMEOUT_ERROR);
            self.publish(job);
        }
    }

    /// A job from a previous session has no worker to resume it.
    fn recover_orphaned_jobs(&self, project_root: &str) {
        let jobs = self.jobs.lock().expect("build queue jobs poisoned");
        let now = now_ms();
        for path in persisted_jobs(project_root.trim()) {
            let Ok(raw) = std::fs::read_to_string(&path) else {
                continue;
            };
            let Ok(mut job) = serde_json::from_str::<BuildJob>(&raw) else {
                continue;
            };
            if !job.is_pending() || jobs.iter().any(|live| live.id == job.id) {
                continue;
            }
            let deadline = job.deadline();
            if deadline <= now {
                fail_job(&mut job, deadline, TIMEOUT_ERROR);
            } else {
                fail_job(&mut job, now, INTERRUPTED_ERROR);
            }
            // Use the directory being recovered, even if the project was moved.
            job.project_root = project_root.trim().to_string();
            self.publish(&job);
        }
    }

    /// 单任务详情(含全部阶段事件)。
    pub fn detail(&self, project_root: &str, job_id: &str) -> Option<BuildJob> {
        let root = project_root.trim();
        self.expire_live_jobs(now_ms());
        self.recover_orphaned_jobs(root);
        {
            let jobs = self.jobs.lock().expect("build queue jobs poisoned");
            if let Some(job) = jobs
                .iter()
                .find(|j| j.id == job_id && same_project_root(&j.project_root, root))
            {
                return Some(job.clone());
            }
        }
        let path = persisted_job_path(root, job_id)?;
        let disk = serde_json::from_str::<BuildJob>(&std::fs::read_to_string(path).ok()?).ok()?;
        Some(disk)
    }

    fn start_job(&self, job_id: &str, now: u64) -> Option<BuildJob> {
        let mut jobs = self.jobs.lock().expect("build queue jobs poisoned");
        let job = jobs
            .iter_mut()
            .find(|job| job.id == job_id && job.status == BuildJobStatus::Queued)?;
        let deadline = job.deadline();
        if deadline <= now {
            fail_job(job, deadline, TIMEOUT_ERROR);
            self.publish(job);
            return None;
        }
        job.status = BuildJobStatus::Running;
        job.started_at_ms = Some(now);
        self.publish(job);
        Some(job.clone())
    }

    fn run_job(&self, job_id: &str) {
        let Some(job) = self.start_job(job_id, now_ms()) else {
            return;
        };
        let (tx, rx) = mpsc::channel::<StageEvent>();
        let outcome = std::thread::scope(|scope| {
            scope.spawn(move || {
                while let Ok(event) = rx.recv() {
                    let mut jobs = self.jobs.lock().expect("build queue jobs poisoned");
                    let Some(job) = jobs
                        .iter_mut()
                        .find(|job| job.id == job_id && job.status == BuildJobStatus::Running)
                    else {
                        break;
                    };
                    if let Some(app) = self.app.get() {
                        let payload = serde_json::json!({
                            "jobId": job_id,
                            "label": job.label,
                            "totalStages": stage_count(&job.schema),
                            "event": event,
                        });
                        let _ = app.emit(BUILD_QUEUE_EVENT, payload);
                    }
                    job.events.push(event);
                }
            });
            let root = Path::new(&job.project_root);
            std::panic::catch_unwind(|| {
                let progress = tx.clone();
                let clean_stage = "distribution::clean";
                let clean_started = crate::asset_build_m1::events::started(clean_stage, Json::Null);
                let _ = progress.send(clean_started.clone());
                if let Err(error) = crate::distribution::cleanup::prepare(root) {
                    let _ = progress.send(crate::asset_build_m1::events::failed(clean_stage, &error, 0));
                    return Err(error);
                }
                let clean_finished = crate::asset_build_m1::events::finished(clean_stage, Json::Null, 0);
                let _ = progress.send(clean_finished.clone());
                let mut result = if crate::mod_flow::map_project::is_schema(&job.schema) {
                    crate::mod_flow::map_sources::with_installation(job.game_data.as_deref(), ||
                        crate::mod_flow::map_project::build_saved(root, &job.schema, tx))
                } else if crate::map_resources::is_schema(&job.schema) {
                    crate::map_resources::build(root, &job.schema, tx)
                } else if crate::picture_filter::is_schema(&job.schema) {
                    crate::picture_filter::build(root, &job.schema, tx)
                } else if crate::numeric_mod::is_schema(&job.schema) {
                    crate::numeric_mod::build(root, &job.schema, tx)
                } else if crate::city_camera::project::is_schema(&job.schema) {
                    crate::city_camera::project::build(root, &job.schema, tx)
                } else if crate::road_asset::is_schema(&job.schema) {
                    crate::road_asset::build(root, &job.schema, Some(tx))
                } else {
                    crate::asset_build_m1::build_from_schema_for_installation(
                        root, &job.schema, Some(tx), job.game_data.as_deref(),
                    )
                }?;
                result.events.splice(0..0, [clean_started, clean_finished]);
                let stage = "distribution::package";
                let started = crate::asset_build_m1::events::now_ms();
                let event = crate::asset_build_m1::events::started(stage, Json::Null);
                let _ = progress.send(event.clone());
                result.events.push(event);
                match crate::distribution::finalize_for_installation(root, &result, job.game_data.as_deref()) {
                    Ok(release) => {
                        let event = crate::asset_build_m1::events::finished(stage, serde_json::json!({"release":release}), crate::asset_build_m1::events::now_ms().saturating_sub(started));
                        let _ = progress.send(event.clone());
                        result.events.push(event);
                        Ok(result)
                    }
                    Err(error) => {
                        let _ = progress.send(crate::asset_build_m1::events::failed(stage, &error, crate::asset_build_m1::events::now_ms().saturating_sub(started)));
                        Err(error)
                    }
                }
            })
            .unwrap_or_else(|_| Err(INTERRUPTED_ERROR.into()))
        });
        self.finish_job(job_id, now_ms(), outcome);
    }

    fn finish_job(
        &self,
        job_id: &str,
        now: u64,
        outcome: Result<crate::asset_build_m1::M1BuildResult, String>,
    ) {
        let mut jobs = self.jobs.lock().expect("build queue jobs poisoned");
        let Some(job) = jobs
            .iter_mut()
            .find(|job| job.id == job_id && job.status == BuildJobStatus::Running)
        else {
            return;
        };
        let deadline = job.deadline();
        if deadline <= now {
            fail_job(job, deadline, TIMEOUT_ERROR);
        } else {
            match outcome {
                Ok(result) => {
                    job.status = BuildJobStatus::Finished;
                    job.finished_at_ms = Some(now);
                    job.duration_ms = job.started_at_ms.map(|started| now.saturating_sub(started));
                    job.result = Some(result_summary(&result));
                    job.events = result.events;
                }
                Err(error) => fail_job(job, now, &error),
            }
        }
        self.publish(job);
    }

    fn persist(&self, job: &BuildJob) -> std::io::Result<()> {
        let dir = Path::new(&job.project_root).join(".build").join("queue");
        std::fs::create_dir_all(&dir)?;
        let path = dir.join(format!("{}.json", job.id));
        let bytes = serde_json::to_vec_pretty(job)?;
        crate::atomic_fs::write_atomic(&path, &bytes, true)
    }

    fn publish(&self, job: &BuildJob) {
        if let Err(error) = self.persist(job) {
            eprintln!("[build queue] persist {}: {error}", job.id);
        }
        self.emit_status(job);
    }

    fn emit_status(&self, job: &BuildJob) {
        if let Some(app) = self.app.get() {
            let payload = serde_json::json!({
                "jobId": job.id,
                "status": job.status,
                "label": job.label,
                "error": job.error,
                "startedAtMs": job.started_at_ms,
                "finishedAtMs": job.finished_at_ms,
                "durationMs": job.duration_ms,
                "totalStages": stage_count(&job.schema),
            });
            let _ = app.emit(BUILD_QUEUE_EVENT, payload);
        }
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn fail_job(job: &mut BuildJob, finished: u64, error: &str) {
    job.status = BuildJobStatus::Failed;
    job.finished_at_ms = Some(finished);
    job.duration_ms =
        Some(finished.saturating_sub(job.started_at_ms.unwrap_or(job.submitted_at_ms)));
    job.error = Some(error.to_string());
}

fn normalize_root(root: &str) -> String {
    let trimmed = root.trim().trim_end_matches(['/', '\\']);
    let mut out = String::with_capacity(trimmed.len());
    for ch in trimmed.chars() {
        out.push(if cfg!(windows) && ch == '/' { '\\' } else { ch });
    }
    if cfg!(windows) {
        out.make_ascii_lowercase();
    }
    out
}

fn same_project_root(left: &str, right: &str) -> bool {
    normalize_root(left) == normalize_root(right)
}

fn status_rank(status: BuildJobStatus) -> u8 {
    match status {
        BuildJobStatus::Queued => 0,
        BuildJobStatus::Running => 1,
        BuildJobStatus::Finished | BuildJobStatus::Failed => 2,
    }
}

fn persisted_jobs(project_root: &str) -> Vec<PathBuf> {
    let dir = Path::new(project_root).join(".build").join("queue");
    let mut out = Vec::new();
    if let Ok(read) = std::fs::read_dir(&dir) {
        for entry in read.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("json") {
                out.push(path);
            }
        }
    }
    out
}

fn persisted_job_path(project_root: &str, job_id: &str) -> Option<PathBuf> {
    let path = Path::new(project_root)
        .join(".build")
        .join("queue")
        .join(format!("{job_id}.json"));
    path.is_file().then_some(path)
}

/// M1BuildResult → Actions 页摘要(去重字段,避免整包序列化)。
fn result_summary(result: &crate::asset_build_m1::M1BuildResult) -> Json {
    let mut summary = serde_json::json!({
        "path": result.path,
        "sha256": result.sha256,
        "buildHash": result.build_hash,
        "resourceCount": result.resource_count,
        "scope": result.scope,
        "deltaMode": result.delta_mode,
        "menuInstance": result.menu_instance,
        "scene": result.scene,
        "startedAtMs": result.started_at_ms,
        "finishedAtMs": result.finished_at_ms,
        "durationMs": result.duration_ms,
    });
    if result.requires_panel_runtime { summary["requiresPanelRuntime"] = serde_json::json!(true); }
    if let Some(event) = result.events.iter().rev().find(|event|event.stage=="distribution::package" && matches!(event.kind, crate::asset_build_m1::events::StageEventKind::Finished)) {
        summary["distribution"] = event.detail["release"].clone();
    }
    summary
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestProject(PathBuf);

    impl TestProject {
        fn new() -> Self {
            Self(std::env::temp_dir().join(format!(
                "openscp-queue-{}-{}",
                std::process::id(),
                JOB_SEQ.fetch_add(1, Ordering::Relaxed)
            )))
        }

        fn root(&self) -> &str {
            self.0.to_str().unwrap()
        }
    }

    impl Drop for TestProject {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn actions_project_entry_routes_existing_filters_before_road_validation() {
        use crate::picture_filter::tests::Fixture;
        let fixture = Fixture::new();
        fixture.saved();
        let store = sc_store::Store::open(fixture.0.join("entry.sqlite")).unwrap();
        let manager = BuildQueueManager::new();
        for explicit_kind in [true, false] {
            let path = fixture.0.join("package.json");
            let mut manifest: Json = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            if explicit_kind {
                manifest["build"] = serde_json::json!({"kind":"picture_filter","schema":crate::picture_filter::SCHEMA_PATH});
            } else {
                manifest.as_object_mut().unwrap().remove("build");
            }
            std::fs::write(path, serde_json::to_vec(&manifest).unwrap()).unwrap();
            // A manager without a desktop worker must reach enqueue, rather than road validation.
            let error = enqueue_project(&manager, &store, fixture.0.to_str().unwrap(), None).unwrap_err();
            assert_eq!(error.code, "build_queue_enqueue_failed");
            assert_eq!(error.message, "build queue worker is not running");
        }
        std::fs::write(fixture.0.join(crate::picture_filter::SCHEMA_PATH), b"invalid").unwrap();
        let error = enqueue_project(&manager, &store, fixture.0.to_str().unwrap(), None).unwrap_err();
        assert_eq!(error.code, "filter_project_invalid");
    }

    #[test]
    fn picture_filter_projects_use_actions_and_keep_build_and_publish_failures() {
        use crate::picture_filter::{self,tests::Fixture};
        for mode in ["enabled","disabled","invalid-source","bad-artwork"] {
            let fixture=Fixture::new();let saved=fixture.saved();
            let mut manifest:Json=serde_json::from_slice(&std::fs::read(fixture.0.join("package.json")).unwrap()).unwrap();
            manifest["distribution"]=serde_json::json!({"scmod":if mode=="disabled"{"disabled"}else{"enabled"}});
            if mode=="bad-artwork"{manifest["avatar"]=serde_json::json!("../missing.png");}
            std::fs::write(fixture.0.join("package.json"),serde_json::to_vec(&manifest).unwrap()).unwrap();
            let raw=picture_filter::project_schema(&fixture.0).unwrap().unwrap();assert_eq!(native_stage_count(&raw),1);
            let manager=BuildQueueManager::new();let root=fixture.0.to_str().unwrap();let job=BuildJob::new(root,raw,None);let id=job.id.clone();manager.jobs.lock().unwrap().push(job);
            if mode=="invalid-source"{let path=crate::mod_flow::safe_path(&fixture.0,saved["document"]["source"]["bundle"].as_str().unwrap()).unwrap();std::fs::write(path,b"changed").unwrap();}
            manager.run_job(&id);let jobs=manager.jobs.lock().unwrap();let job=jobs.iter().find(|job|job.id==id).unwrap();let failed=mode=="invalid-source"||mode=="bad-artwork";
            assert_eq!(job.status,if failed{BuildJobStatus::Failed}else{BuildJobStatus::Finished});
            if failed {let phase=if mode=="invalid-source"{"filter::package"}else{"distribution::package"};assert!(job.events.iter().any(|e|e.stage==phase&&matches!(e.kind,crate::asset_build_m1::events::StageEventKind::Failed)));assert!(job.error.is_some());}else{assert_eq!(job.result.as_ref().unwrap()["scope"],"picture_filter");}
            assert_eq!(fixture.0.join(".build/releases/latest.json").exists(),mode=="enabled");
        }
    }

    #[test]
    fn camera_projects_build_in_actions_and_preserve_failure_phase() {
        use crate::city_camera::project::{self,tests::Fixture};
        use serde_json::json;
        for mode in ["enabled","disabled","invalid-source","bad-artwork"] {
            let fixture=Fixture::new();let saved=project::save(&fixture.0,&fixture.payload()).unwrap();
            let mut manifest:Json=serde_json::from_slice(&std::fs::read(fixture.0.join("package.json")).unwrap()).unwrap();
            manifest["distribution"]=json!({"scmod":if mode=="disabled"{"disabled"}else{"enabled"}});
            if mode=="bad-artwork"{manifest["avatar"]=json!("../missing.png");}
            std::fs::write(fixture.0.join("package.json"),serde_json::to_vec(&manifest).unwrap()).unwrap();
            let raw=project::project_schema(&fixture.0).unwrap().unwrap();assert_eq!(native_stage_count(&raw),1);
            let manager=BuildQueueManager::new();let root=fixture.0.to_str().unwrap();let job=BuildJob::new(root,raw,None);let id=job.id.clone();manager.jobs.lock().unwrap().push(job);
            if mode=="invalid-source"{std::fs::write(saved["sourcePath"].as_str().unwrap(),b"changed").unwrap();}
            manager.run_job(&id);
            let jobs=manager.jobs.lock().unwrap();let job=jobs.iter().find(|job|job.id==id).unwrap();
            let failed=mode=="invalid-source"||mode=="bad-artwork";
            assert_eq!(job.status,if failed{BuildJobStatus::Failed}else{BuildJobStatus::Finished});
            if failed {
                let phase=if mode=="invalid-source"{"camera::package"}else{"distribution::package"};
                assert!(job.events.iter().any(|event|event.stage==phase&&matches!(event.kind,crate::asset_build_m1::events::StageEventKind::Failed)));
                assert!(job.error.is_some());
            } else {assert_eq!(job.result.as_ref().unwrap()["scope"],"camera");}
            assert_eq!(fixture.0.join(".build/releases/latest.json").exists(),mode=="enabled");
        }
    }

    #[test]
    fn numeric_projects_use_saved_assets_and_publish_or_preserve_failure_phase() {
        use crate::numeric_mod::{self,tests::Fixture};
        for mode in ["enabled","disabled","source-drift","bad-artwork"] {
            let fixture=Fixture::new();fixture.saved_project();
            let mut manifest:Json=serde_json::from_slice(&std::fs::read(fixture.0.join("package.json")).unwrap()).unwrap();
            manifest["distribution"]=serde_json::json!({"scmod":if mode=="disabled"{"disabled"}else{"enabled"}});
            if mode=="bad-artwork"{manifest["avatar"]=serde_json::json!("../missing.png");}
            std::fs::write(fixture.0.join("package.json"),serde_json::to_vec(&manifest).unwrap()).unwrap();
            let raw=numeric_mod::project_schema(&fixture.0).unwrap().unwrap();assert_eq!(native_stage_count(&raw),1);
            let manager=BuildQueueManager::new();let job=BuildJob::new(fixture.0.to_str().unwrap(),raw,None);let id=job.id.clone();manager.jobs.lock().unwrap().push(job);
            if mode=="source-drift" {
                let view=numeric_mod::read(&fixture.0).unwrap();
                std::fs::write(fixture.0.join(view["assets"][0]["source"].as_str().unwrap()),b"changed").unwrap();
            }
            manager.run_job(&id);let jobs=manager.jobs.lock().unwrap();let job=jobs.iter().find(|job|job.id==id).unwrap();
            let failed=mode=="source-drift"||mode=="bad-artwork";
            assert_eq!(job.status,if failed{BuildJobStatus::Failed}else{BuildJobStatus::Finished});
            if failed {
                let phase=if mode=="source-drift"{"numeric::package"}else{"distribution::package"};
                assert!(job.events.iter().any(|e|e.stage==phase&&matches!(e.kind,crate::asset_build_m1::events::StageEventKind::Failed)));assert!(job.error.is_some());
            } else {assert_eq!(job.result.as_ref().unwrap()["scope"],"numeric_tuning");}
            assert_eq!(fixture.0.join(".build/releases/latest.json").exists(),mode=="enabled");
        }
    }

    #[test]
    fn saved_egb_actions_support_native_and_scmod_and_record_publication_failures() {
        use crate::mod_flow::{digest, dispatch};
        use serde_json::json;
        for mode in ["enabled", "disabled", "bad-artwork"] {
            let project = TestProject::new();
            std::fs::create_dir_all(project.0.join("schemas/map_resources")).unwrap();
            let file = project.0.join("city.egb");
            let state = sc_properties::region_state::RegionState { version: 20, environment: 7,
                maps: vec![sc_properties::region_state::StateMap { id: 0xd779c976, size: 128, values: vec![1; 128*128] }], curves: vec![], units: vec![] };
            let mut bytes = sc_properties::region_state::write_state(&state).unwrap();
            for word in [0u32, 0, 3, 1, 0x3136055a, 90, 0, 0] { bytes.extend_from_slice(&word.to_be_bytes()); }
            std::fs::write(&file, &bytes).unwrap();
            let source = json!({"packagePath":"","group":"","egbFile":file});
            let preview = dispatch(&project.0, "EGB", "map-resource-preview", source.clone(), None).unwrap();
            let schema = json!({"$schema":"openscp.map-resources","version":1,"source":source,"fingerprint":preview["fingerprint"],
                "strokes":[{"site":"snapshot","layer":0xd779c976u32,"center":[0,0],"radius":48,"value":32768}]});
            dispatch(&project.0, "EGB", "map-resource-save", json!({"revision":null,"schema":schema}), None).unwrap();
            let mut manifest = json!({"name":"Queue EGB","version":"1.0.0","mod_type":"map_resources","distribution":{"scmod":if mode=="disabled" {"disabled"} else {"enabled"}}});
            if mode=="bad-artwork" { manifest["avatar"] = json!("../missing.png"); }
            std::fs::write(project.0.join("package.json"), serde_json::to_vec(&manifest).unwrap()).unwrap();
            let raw = crate::map_resources::project_schema(&project.0).unwrap().unwrap();
            let old = project.0.join(".build").join("a".repeat(64));
            std::fs::create_dir_all(&old).unwrap(); std::fs::write(old.join("old.package"), b"old").unwrap();
            std::fs::create_dir_all(project.0.join(".build/releases")).unwrap();
            std::fs::write(project.0.join(".build/releases/old.scmod"), b"old").unwrap();
            let manager = BuildQueueManager::new();
            let job = BuildJob::new(project.root(), raw, None);
            manager.jobs.lock().unwrap().push(job.clone());
            manager.run_job(&job.id);
            assert!(!old.exists());
            assert!(!project.0.join(".build/releases/old.scmod").exists());
            let disk: BuildJob = serde_json::from_slice(&std::fs::read(project.0.join(format!(".build/queue/{}.json",job.id))).unwrap()).unwrap();
            assert_eq!(digest(&std::fs::read(&file).unwrap()), digest(&bytes));
            if mode=="bad-artwork" {
                assert_eq!(disk.status, BuildJobStatus::Failed);
                assert!(disk.error.is_some());
                assert!(disk.events.iter().any(|e|e.stage=="distribution::package" && matches!(e.kind, crate::asset_build_m1::events::StageEventKind::Failed)));
            } else {
                assert_eq!(disk.status, BuildJobStatus::Finished, "{:?}", disk.error);
                let result = disk.result.unwrap();
                assert!(Path::new(result["path"].as_str().unwrap()).is_file());
                assert_eq!(result["distribution"].is_null(), mode=="disabled");
            }
        }
    }

    #[test]
    fn deadline_expires_running_and_queued_jobs_but_preserves_fresh_work() {
        let project = TestProject::new();
        let manager = BuildQueueManager::new();
        let running = BuildJob::new(project.root(), String::new(), None);
        let mut queued = running.clone();
        queued.id.push_str("-queued");
        let mut fresh = running.clone();
        fresh.id.push_str("-fresh");
        fresh.submitted_at_ms = running.deadline() - 1;
        for job in [&running, &queued, &fresh] {
            manager.persist(job).unwrap();
            manager.jobs.lock().unwrap().push(job.clone());
        }
        manager
            .queue
            .lock()
            .unwrap()
            .extend([queued.id.clone(), fresh.id.clone()]);

        manager
            .start_job(&running.id, running.submitted_at_ms)
            .unwrap();
        manager.expire_live_jobs(running.deadline());
        assert_eq!(*manager.queue.lock().unwrap(), VecDeque::from([fresh.id]));
        assert!(manager.start_job(&queued.id, running.deadline()).is_none());
        manager.finish_job(
            &running.id,
            running.deadline() + 1,
            Err("late error".into()),
        );

        for id in [running.id, queued.id] {
            let path = persisted_job_path(project.root(), &id).unwrap();
            let job: BuildJob = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
            assert_eq!(job.status, BuildJobStatus::Failed);
            assert_eq!(job.error.as_deref(), Some(TIMEOUT_ERROR));
            assert_eq!(job.duration_ms, Some(BUILD_TIMEOUT_MS));
        }
    }

    #[test]
    fn a_project_rejection_has_a_persisted_actions_record() {
        let project = TestProject::new();
        let manager = BuildQueueManager::new();
        let error = crate::activity::CommandError::new(
            "asset_logic_invalid",
            "asset.lot.json: BEHAVIOR_LEAF_CONFLICT: office/commercial (office, retail)",
        );
        manager.record_project_rejection(project.root(), None, now_ms(), &error).unwrap();
        let jobs = BuildQueueManager::new().list(project.root());
        let job = &jobs[0];
        assert_eq!(job.status, BuildJobStatus::Failed);
        assert_eq!(job.error.as_deref(), Some(error.message.as_str()));
        assert_eq!(job.events[0].stage, "project-preflight");
        assert_eq!(job.events[0].detail["code"], "asset_logic_invalid");
        assert!(job.result.is_none());
    }

    #[test]
    fn reloading_old_queue_history_persists_the_timeout() {
        let project = TestProject::new();
        let mut old = BuildJob::new(project.root(), String::new(), None);
        old.submitted_at_ms = now_ms() - BUILD_TIMEOUT_MS - 60_000;
        BuildQueueManager::new().persist(&old).unwrap();

        let jobs = BuildQueueManager::new().list(project.root());
        assert_eq!(jobs[0].status, BuildJobStatus::Failed);
        assert_eq!(jobs[0].error.as_deref(), Some(TIMEOUT_ERROR));
        let path = persisted_job_path(project.root(), &old.id).unwrap();
        let disk: BuildJob = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(disk.finished_at_ms, Some(old.deadline()));
        assert_eq!(disk.status, BuildJobStatus::Failed);
    }
}

fn stage_count(schema: &str) -> usize {
    native_stage_count(schema) + 2
}

fn native_stage_count(schema: &str) -> usize {
    if crate::mod_flow::map_project::is_schema(schema) {
        1
    } else if crate::map_resources::is_schema(schema) {
        crate::map_resources::STAGES
    } else if crate::picture_filter::is_schema(schema) {
        1
    } else if crate::numeric_mod::is_schema(schema) {
        1
    } else if crate::city_camera::project::is_schema(schema) {
        1
    } else if crate::road_asset::is_schema(schema) {
        1
    } else {
        crate::asset_build_m1::stages::CHAIN.len()
    }
}

// ---- tauri 命令层(前端 Actions 页/api 的唯一入口) ----

/// 一键构建：从项目内唯一的 `openscp.asset` schema 自动入队（不再粘贴）。
#[cfg_attr(tauri_host, tauri::command)]
pub async fn build_queue_enqueue_project(
    queue: crate::host::State<'_, Arc<BuildQueueManager>>,
    state: crate::host::State<'_, crate::activity::AppState>,
    root: String,
    label: Option<String>,
) -> Result<Json, crate::activity::CommandError> {
    let started = now_ms();
    let result = enqueue_project(&queue, &state.store, &root, label.clone());
    if let Err(error) = &result
        && Path::new(&root).is_dir()
        && let Err(log_error) = queue.record_project_rejection(&root, label, started, error)
    {
        return Err(crate::activity::CommandError::new(
            &error.code,
            format!("{}\nBUILD_QUEUE_LOG_WRITE_FAILED: {log_error}", error.message),
        ));
    }
    result
}

fn enqueue_project(
    queue: &BuildQueueManager,
    store: &sc_store::Store,
    root: &str,
    label: Option<String>,
) -> Result<Json, crate::activity::CommandError> {
    let root_path = Path::new(root);
    crate::mod_project::sync_project_metadata_for_build(store, root_path)?;
    let map_game_data = store.app_settings().map_err(crate::activity::CommandError::from)?
        .and_then(|settings| settings.game_data_path).map(PathBuf::from);
    if let Some(raw) = crate::mod_flow::map_sources::with_installation(map_game_data.as_deref(), ||
        crate::mod_flow::map_project::project_schema(root_path))
        .map_err(|e| crate::activity::CommandError::new("map_schema_invalid", e))?
    {
        let job = queue.enqueue(root, raw, label, map_game_data)
            .map_err(|e| crate::activity::CommandError::new("build_queue_enqueue_failed", e))?;
        return Ok(serde_json::json!({"jobId":job,"schema":"package.json","logic":null}));
    }
    if let Some(raw) = crate::numeric_mod::project_schema(root_path)
        .map_err(|error|crate::activity::CommandError::new("numeric_project_invalid",error))? {
        let job=queue.enqueue(root,raw,label,None).map_err(|error|crate::activity::CommandError::new("build_queue_enqueue_failed",error))?;
        return Ok(serde_json::json!({"jobId":job,"schema":crate::numeric_mod::SCHEMA_PATH,"logic":null}));
    }
    if let Some(raw) = crate::picture_filter::project_schema(root_path)
        .map_err(|error|crate::activity::CommandError::new("filter_project_invalid",error))? {
        let job=queue.enqueue(root,raw,label,None).map_err(|error|crate::activity::CommandError::new("build_queue_enqueue_failed",error))?;
        return Ok(serde_json::json!({"jobId":job,"schema":crate::picture_filter::SCHEMA_PATH,"logic":null}));
    }
    if let Some(raw) = crate::city_camera::project::project_schema(root_path)
        .map_err(|error| crate::activity::CommandError::new("camera_project_invalid",error))? {
        let job=queue.enqueue(root,raw,label,None).map_err(|error|crate::activity::CommandError::new("build_queue_enqueue_failed",error))?;
        return Ok(serde_json::json!({"jobId":job,"schema":crate::city_camera::project::SCHEMA_PATH,"logic":null}));
    }
    if let Some(raw) = crate::map_resources::project_schema(root_path)
        .map_err(|e| crate::activity::CommandError::new("map_resources_schema_invalid", e))?
    {
        let job = queue.enqueue(root, raw, label, None)
            .map_err(|e| crate::activity::CommandError::new("build_queue_enqueue_failed", e))?;
        return Ok(serde_json::json!({ "jobId": job, "schema": crate::map_resources::SCHEMA_PATH, "logic": null }));
    }
    if let Some((path, raw)) = crate::asset_build_m1::vanilla_variant_project_schema(root_path)
        .map_err(|error| crate::activity::CommandError::new("vanilla_variant_schema_invalid", error))?
    {
        let job = queue.enqueue(root, raw, label, None)
            .map_err(|error| crate::activity::CommandError::new("build_queue_enqueue_failed", error))?;
        return Ok(serde_json::json!({ "jobId": job, "schema": path, "logic": null }));
    }
    if let Some((path, raw)) = crate::road_asset::project_schema(root_path)
        .map_err(|error| crate::activity::CommandError::new("road_schema_invalid", error))?
    {
        let job = queue.enqueue(root, raw, label, None)
            .map_err(|error| crate::activity::CommandError::new("build_queue_enqueue_failed", error))?;
        return Ok(serde_json::json!({ "jobId": job, "schema": path, "logic": null }));
    }
    let candidate = crate::mod_flow::map_sources::with_installation(map_game_data.as_deref(), || {
        crate::asset_build_m1::schema_discovery::discover_or_adapt(root_path)
    })
        .map_err(|e| crate::activity::CommandError::new("asset_schema_missing", e))?;
    // 工作台逻辑图 → schema 语义覆盖（菜单/建筑信息/行为）。文档是权威输入：
    // 编译诊断在入队前 fail-closed，错误点名节点 id，不进入构建队列。
    let mut schema: Json = serde_json::from_str(&candidate.raw).map_err(|error| {
        crate::activity::CommandError::new(
            "asset_schema_invalid",
            format!("{}: {error}", candidate.path),
        )
    })?;
    let mut logic_summary = Json::Null;
    if let Some(compiled) = crate::asset_build_m1::workbench_logic::overlay_document_on_schema(
        root_path,
        &mut schema,
        &candidate.document,
    )
    .map_err(|errors| {
        crate::activity::CommandError::new(
            "asset_logic_invalid",
            format!("{}: {}", candidate.document, errors.join("; ")),
        )
    })? {
        logic_summary = serde_json::json!({
            "menu": compiled.menu.is_some(),
            "labor": compiled.labor.is_some(),
            "behaviors": compiled.behaviors.len(),
            "warnings": compiled.warnings,
        });
    }
    let composed = serde_json::to_string(&schema).map_err(|error| {
        crate::activity::CommandError::new("asset_schema_invalid", error.to_string())
    })?;
    let nodes = schema.pointer("/semantics/behaviors").and_then(Json::as_array)
        .map(Vec::as_slice).unwrap_or_default();
    let fusion = nodes.iter().find(|node| node["type"] == "fusion-power");
    let station = nodes.iter().any(|node| node["type"] == "controlnet");
    let game_data = if station || fusion.is_some() {
        let invalid = |error| crate::activity::CommandError::new("asset_logic_invalid", error);
        let mut plan = crate::asset_build_m1::plan::plan_from_schema(&composed).map_err(invalid)?;
        crate::asset_build_m1::panel::attach(root_path, &mut plan).map_err(invalid)?;
        let path = store.app_settings().map_err(crate::activity::CommandError::from)?
            .and_then(|settings| settings.game_data_path).map(PathBuf::from)
            .ok_or_else(|| invalid(if fusion.is_some() {
                "FUSION_EP1: game data directory".into()
            } else { "CONTROLNET_EP1: game data directory".into() }))?;
        if let Some(node) = fusion {
            let network = node["params"]["requiresControlNet"].as_bool().unwrap_or(true);
            crate::asset_build_m1::behavior_fusion::verify_installation(&path, network).map_err(invalid)?;
        }
        if station {
            crate::asset_build_m1::behavior_controlnet::verify_installation(&path).map_err(invalid)?;
        }
        Some(path)
    } else { map_game_data };
    let job = queue
        .enqueue(root, composed, label, game_data)
        .map_err(|e| crate::activity::CommandError::new("build_queue_enqueue_failed", e))?;
    Ok(serde_json::json!({
        "jobId": job,
        "schema": candidate.path,
        "logic": logic_summary,
    }))
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn build_queue_list(
    queue: crate::host::State<'_, Arc<BuildQueueManager>>,
    root: String,
) -> Result<Vec<BuildJob>, crate::activity::CommandError> {
    Ok(queue.list(&root))
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn build_queue_detail(
    queue: crate::host::State<'_, Arc<BuildQueueManager>>,
    root: String,
    jobId: String,
) -> Result<Option<BuildJob>, crate::activity::CommandError> {
    Ok(queue.detail(&root, &jobId))
}
