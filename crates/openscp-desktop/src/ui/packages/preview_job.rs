//! Isolate fallible resource work from GPUI's task callbacks. A timed-out
//! read may finish in the background, but can never install its late result.
use super::{CommandError, Context, Studio, Tgi, error_text};
use std::{
    future::poll_fn,
    panic::{AssertUnwindSafe, catch_unwind},
    pin::pin,
    task::Poll,
    time::Duration,
};

pub(super) const READ: &str = "package_preview_read";
pub(super) const MODEL: &str = "package_preview_model";
pub(super) const FRAME: &str = "package_preview_frame";

fn failure(code: &str, selected: Option<&Tgi>, detail: &str) -> CommandError {
    let message = if let Some(t) = selected {
        format!(
            "{:08X}:{:08X}:{:08X} | {detail}",
            t.type_id, t.group, t.instance
        )
    } else {
        detail.to_owned()
    };
    CommandError {
        code: code.into(),
        message,
    }
}

pub(super) fn frame_error(selected: Option<&Tgi>, error: anyhow::Error) -> CommandError {
    failure(FRAME, selected, &error.to_string())
}

pub(super) fn run<T>(
    stage: &'static str,
    selected: Option<&Tgi>,
    work: impl FnOnce() -> Result<T, CommandError>,
) -> Result<T, CommandError> {
    // Unwind only library/decoder work. Never resume a partially mutated UI.
    match catch_unwind(AssertUnwindSafe(work)) {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(e)) => Err(failure(stage, selected, &error_text(e))),
        Err(payload) => {
            let detail = payload
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| payload.downcast_ref::<&str>().copied())
                .unwrap_or("unknown preview panic");
            Err(failure(stage, selected, &format!("panic: {detail}")))
        }
    }
}

async fn with_deadline<T>(
    job: impl Future<Output = Result<T, CommandError>>,
    deadline: impl Future<Output = ()>,
    stage: &'static str,
    selected: Option<Tgi>,
) -> Result<T, CommandError> {
    let mut job = pin!(job);
    let mut deadline = pin!(deadline);
    poll_fn(move |cx| {
        if let Poll::Ready(result) = job.as_mut().poll(cx) {
            return Poll::Ready(result);
        }
        deadline
            .as_mut()
            .poll(cx)
            .map(|()| Err(failure("package_preview_timeout", selected.as_ref(), stage)))
    })
    .await
}

pub(super) fn spawn<T, F>(
    cx: &Context<Studio>,
    stage: &'static str,
    selected: Option<&Tgi>,
    work: F,
) -> impl Future<Output = Result<T, CommandError>> + use<T, F>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, CommandError> + Send + 'static,
{
    spawn_on(cx.background_executor(), stage, selected, work)
}

// Renderers use anyhow (including recoverable draft errors). Preserve their
// own errors while containing panics and bounding the wait on the UI side.
pub(in crate::ui::shell) fn draw<T, F>(
    executor: &gpui::BackgroundExecutor,
    work: F,
) -> impl Future<Output = anyhow::Result<T>> + use<T, F>
where
    T: Send + 'static,
    F: FnOnce() -> anyhow::Result<T> + Send + 'static,
{
    let job = spawn_on(executor, FRAME, None, move || Ok(work()));
    async move { job.await.map_err(|e| anyhow::Error::msg(error_text(e)))? }
}

pub(in crate::ui::shell) fn prepare<T>(
    work: impl FnOnce() -> Result<T, CommandError>,
) -> Result<T, CommandError> {
    run(FRAME, None, || Ok(work()))?
}

fn spawn_on<T, F>(
    executor: &gpui::BackgroundExecutor,
    stage: &'static str,
    selected: Option<&Tgi>,
    work: F,
) -> impl Future<Output = Result<T, CommandError>> + use<T, F>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, CommandError> + Send + 'static,
{
    let id = selected.cloned();
    let job = executor.spawn(async move { run(stage, id.as_ref(), work) });
    with_deadline(
        job,
        executor.timer(Duration::from_secs(45)),
        stage,
        selected.cloned(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::{pending, ready};
    #[cfg(all(feature = "overview-tests", feature = "shell-smoke", debug_assertions))]
    #[test]
    fn preview_job_worker_failure_does_not_abort_next_frame() {
        let mut cx = gpui::TestAppContext::single();
        let executor = cx.background_executor.clone();
        let failed = draw(&executor, || -> anyhow::Result<()> {
            panic!("invalid draw")
        });
        cx.run_until_parked();
        let diagnostic = pollster::block_on(failed).unwrap_err().to_string();
        assert!(diagnostic.contains(FRAME) && diagnostic.contains("invalid draw"));
        let next = draw(&executor, || Ok(42));
        cx.run_until_parked();
        assert_eq!(pollster::block_on(next).unwrap(), 42);
    }

    #[test]
    fn preview_job_deadline_and_recovery() {
        let timed = pollster::block_on(with_deadline(
            pending::<Result<(), _>>(),
            ready(()),
            MODEL,
            None,
        ));
        assert_eq!(timed.unwrap_err().code, "package_preview_timeout");
        let result = pollster::block_on(with_deadline(ready(Ok(7)), ready(()), READ, None));
        assert_eq!(result.unwrap(), 7);
    }
}
