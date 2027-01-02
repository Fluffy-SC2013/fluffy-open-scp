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
    let executor = cx.background_executor();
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
