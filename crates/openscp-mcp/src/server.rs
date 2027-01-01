use crate::{
    config::Host,
    protocol::{self, Action, Session, error},
};
use openscp_sdk::{
    extension_host::ToolContext,
    extensions::{MAX_TOOL_BYTES, parse_tool_message},
};
use serde_json::Value;
use std::{
    collections::{HashMap, VecDeque},
    io::{self, BufRead, Read, Write},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

const MAX_ACTIVE: usize = 4;
const CALLS_PER_SECOND: usize = 32;

/// Clip before allocating. A bad line must not desynchronize the next message.
fn read_request(input: &mut impl BufRead) -> io::Result<Option<Result<Value, Value>>> {
    let mut bytes = Vec::new();
    let n = input
        .by_ref()
        .take(MAX_TOOL_BYTES as u64 + 2)
        .read_until(b'\n', &mut bytes)?;
    if n == 0 {
        return Ok(None);
    }
    if bytes.last() == Some(&b'\n') {
        bytes.pop();
        if bytes.last() == Some(&b'\r') {
            bytes.pop();
        }
    } else if n > MAX_TOOL_BYTES {
        input.skip_until(b'\n')?;
    }
    if bytes.len() > MAX_TOOL_BYTES {
        return Ok(Some(Err(error(&Value::Null, -32600, "Request too large"))));
    }
    Ok(Some(
        parse_tool_message(&bytes).map_err(|_| error(&Value::Null, -32700, "Parse error")),
    ))
}

struct Pending<'a> {
    context: Arc<ToolContext<'a>>,
    cancelled: bool,
}

/// Lock cancellation and response publication together, never hold the lock during a tool call.
struct Channel<'a, W> {
    writer: W,
    pending: HashMap<Value, Pending<'a>>,
    failure: Option<io::Error>,
}

impl<W: Write> Channel<'_, W> {
    fn send(&mut self, message: &Value) -> io::Result<()> {
        serde_json::to_writer(&mut self.writer, message)?;
        self.writer.write_all(b"\n")?;
        self.writer.flush()
    }

    fn cancel(&mut self, id: &Value) {
        if let Some(task) = self.pending.get_mut(id) {
            task.cancelled = true;
            task.context.cancel();
        }
    }

    fn finish(&mut self, id: &Value, response: &Value) {
        if let Some(task) = self.pending.remove(id)
            && !task.cancelled
            && self.failure.is_none()
            && let Err(e) = self.send(response)
        {
            self.failure = Some(e);
        }
    }
}

pub fn serve(host: &Host, mut input: impl BufRead, output: impl Write + Send) -> io::Result<()> {
    let channel = Mutex::new(Channel {
        writer: output,
        pending: HashMap::new(),
        failure: None,
    });
    let mut session = Session::default();
    let mut recent = VecDeque::new();
    let mut serial = 0u64;
    thread::scope(|scope| -> io::Result<()> {
        while let Some(message) = read_request(&mut input)? {
            let mut state = channel.lock().unwrap();
            if let Some(failure) = state.failure.take() {
                return Err(failure);
            }
            let request = match message {
                Ok(request) => request,
                Err(reply) => {
                    state.send(&reply)?;
                    continue;
                }
            };
            if state.pending.contains_key(&request["id"]) {
                state.send(&error(&Value::Null, -32600, "Duplicate active request ID"))?;
                continue;
            }
            match session.handle(host, request) {
                Action::Ignore => {}
                Action::Cancel(id) => state.cancel(&id),
                Action::Reply(reply) => state.send(&reply)?,
                Action::Call {
                    id,
                    mode,
                    name,
                    arguments,
                } => {
                    let now = Instant::now();
                    while recent
                        .front()
                        .is_some_and(|t| now.duration_since(*t) >= Duration::from_secs(1))
                    {
                        recent.pop_front();
                    }
                    if recent.len() >= CALLS_PER_SECOND || state.pending.len() >= MAX_ACTIVE {
                        state.send(&error(&id, -32000, "Tool invocation limit reached"))?;
                        continue;
                    }
                    recent.push_back(now);
                    let Ok(ctx) = host.context() else {
                        state.send(&error(&id, -32603, "Tool context unavailable"))?;
                        continue;
                    };
                    let ctx = Arc::new(ctx);
                    state.pending.insert(
                        id.clone(),
                        Pending {
                            context: ctx.clone(),
                            cancelled: false,
                        },
                    );
                    serial += 1;
                    let call_id = serial;
                    let channel = &channel;
                    drop(state);
                    thread::Builder::new().spawn_scoped(scope, move || {
                        let response =
                            protocol::invoke(&ctx, mode, &id, call_id, &name, &arguments);
                        channel.lock().unwrap().finish(&id, &response);
                    })?;
                }
            }
        }
        Ok(())
    })?;
    channel.into_inner().unwrap().failure.map_or(Ok(()), Err)
}

#[cfg(test)]
mod tests {
    use super::*;
    use openscp_sdk::extensions::ToolError;
    use serde_json::json;

    #[test]
    fn cancellation_suppresses_only_the_matching_inflight_reply() {
        let host = Host::parse(["--allow-read".into()].into_iter())
            .unwrap()
            .unwrap();
        let first = Arc::new(host.context().unwrap());
        let second = Arc::new(host.context().unwrap());
        let mut channel = Channel {
            writer: Vec::new(),
            pending: HashMap::from([
                (
                    json!(1),
                    Pending {
                        context: first.clone(),
                        cancelled: false,
                    },
                ),
                (
                    json!("1"),
                    Pending {
                        context: second.clone(),
                        cancelled: false,
                    },
                ),
            ]),
            failure: None,
        };
        let message =
            json!({"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":1}});
        let Action::Cancel(id) = Session::default().handle(&host, message) else {
            panic!("missing cancellation")
        };
        channel.cancel(&id);
        assert_eq!(first.checkpoint(), Err(ToolError::Cancelled));
        assert!(second.checkpoint().is_ok());
        channel.finish(&id, &json!({"id":1}));
        channel.finish(&json!("1"), &json!({"id":"1"}));
        assert!(channel.pending.is_empty());
        assert_eq!(
            serde_json::from_slice::<Value>(&channel.writer).unwrap(),
            json!({"id":"1"})
        );
    }
}
