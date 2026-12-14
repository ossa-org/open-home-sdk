use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use serde_json::value::{RawValue, to_raw_value};
use thiserror::Error;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader, BufWriter};
use tokio::sync::{Semaphore, mpsc, oneshot, watch};

const LINE_BYTES: usize = 64 * 1024 * 1024;
const QUEUE: usize = 1024;
const AT_ONCE: usize = 64;

/// Why a request failed. The number is what goes over the wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum FailureCode {
    Unknown,
    Invalid,
    Failed,
    Refused,
    NotFound,
    Unavailable,
    TimedOut,
}

impl FailureCode {
    const ALL: [(Self, i32); 7] = [
        (Self::Unknown, -32601),
        (Self::Invalid, -32602),
        (Self::Failed, -32603),
        (Self::Refused, -32001),
        (Self::NotFound, -32002),
        (Self::Unavailable, -32003),
        (Self::TimedOut, -32004),
    ];

    fn number(self) -> i32 {
        Self::ALL
            .iter()
            .find(|(code, _)| *code == self)
            .map_or(-32603, |(_, number)| *number)
    }

    fn from_number(number: i32) -> Self {
        Self::ALL
            .iter()
            .find(|(_, known)| *known == number)
            .map_or(Self::Failed, |(code, _)| *code)
    }

    /// A stable name for a metric or an interface.
    pub fn name(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Invalid => "invalid",
            Self::Failed => "failed",
            Self::Refused => "refused",
            Self::NotFound => "not-found",
            Self::Unavailable => "unavailable",
            Self::TimedOut => "timed-out",
        }
    }
}

/// A failed request, with words a person can read.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{message}")]
pub struct Failure {
    pub code: FailureCode,
    pub message: String,
}

impl Failure {
    pub fn new(code: FailureCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub fn failed(message: impl fmt::Display) -> Self {
        Self::new(FailureCode::Failed, message.to_string())
    }

    pub fn gone() -> Self {
        Self::new(FailureCode::Unavailable, "the other side is not connected")
    }
}

/// A message that came in.
#[derive(Debug)]
pub struct Request {
    pub method: String,
    params: Option<Box<RawValue>>,
}

impl Request {
    /// Reads the parameters, and says what is wrong with them.
    pub fn read<T: DeserializeOwned>(&self) -> Result<T, Failure> {
        let text = self.params.as_deref().map_or("null", RawValue::get);
        serde_json::from_str(text)
            .map_err(|error| Failure::new(FailureCode::Invalid, error.to_string()))
    }

    pub fn unknown(&self) -> Failure {
        Failure::new(
            FailureCode::Unknown,
            format!("there is no message `{}`", self.method),
        )
    }
}

/// Answers what the other side asks and takes what it tells.
#[async_trait]
pub trait Handler: Send + Sync + 'static {
    async fn ask(&self, request: Request) -> Result<Value, Failure>;
    /// Runs in the order of the messages, so it has to be quick.
    async fn tell(&self, request: Request);
}

#[derive(Serialize)]
struct Outgoing<'a> {
    jsonrpc: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    method: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    params: Option<Box<RawValue>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<Box<RawValue>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<WireError>,
}

#[derive(Deserialize)]
struct Incoming {
    id: Option<u64>,
    method: Option<String>,
    params: Option<Box<RawValue>>,
    result: Option<Box<RawValue>>,
    error: Option<WireError>,
}

#[derive(Serialize, Deserialize)]
struct WireError {
    code: i32,
    message: String,
}

type Answer = Result<Box<RawValue>, Failure>;
type Waiting = Arc<Mutex<HashMap<u64, oneshot::Sender<Answer>>>>;

/// One end of a connection. Both ends can ask and tell at any time.
///
/// It speaks JSON-RPC 2.0, one message a line. Clones share the connection.
#[derive(Clone)]
pub struct Peer {
    queue: mpsc::Sender<Vec<u8>>,
    waiting: Waiting,
    next: Arc<AtomicU64>,
    open: watch::Receiver<bool>,
}

impl fmt::Debug for Peer {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("Peer").finish_non_exhaustive()
    }
}

struct Forget<'a>(&'a Waiting, u64);

impl Drop for Forget<'_> {
    fn drop(&mut self) {
        lock(self.0).remove(&self.1);
    }
}

fn lock(waiting: &Waiting) -> std::sync::MutexGuard<'_, HashMap<u64, oneshot::Sender<Answer>>> {
    waiting.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Peer {
    /// Starts to read and write. The handler gets the peer too, through [`Peer::start_with`].
    pub fn start(
        stream: impl AsyncRead + AsyncWrite + Send + 'static,
        handler: Arc<dyn Handler>,
    ) -> Self {
        Self::start_with(stream, |_| handler)
    }

    pub fn start_with(
        stream: impl AsyncRead + AsyncWrite + Send + 'static,
        handler: impl FnOnce(&Self) -> Arc<dyn Handler>,
    ) -> Self {
        let (reader, writer) = tokio::io::split(stream);
        let (queue, outgoing) = mpsc::channel(QUEUE);
        let (closing, open) = watch::channel(true);
        let peer = Self {
            queue,
            waiting: Waiting::default(),
            next: Arc::default(),
            open,
        };
        let handler = handler(&peer);
        let waiting = peer.waiting.clone();
        let answers = peer.queue.downgrade();
        tokio::spawn(async move {
            tokio::select! {
                () = write_all(writer, outgoing) => {}
                () = read_all(reader, handler, waiting.clone(), answers) => {}
            }
            let _ = closing.send(false);
            lock(&waiting).clear();
        });
        peer
    }

    pub async fn ask<T: DeserializeOwned>(
        &self,
        method: &str,
        params: &impl Serialize,
        deadline: Duration,
    ) -> Result<T, Failure> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (answer, answered) = oneshot::channel();
        lock(&self.waiting).insert(id, answer);
        let _forget = Forget(&self.waiting, id);
        if !*self.open.borrow() {
            return Err(Failure::gone());
        }
        let exchange = async {
            self.send(Some(id), method, params).await?;
            answered.await.map_err(|_| Failure::gone())?
        };
        let answer = tokio::time::timeout(deadline, exchange)
            .await
            .map_err(|_| Failure::new(FailureCode::TimedOut, "there was no answer in time"))??;
        serde_json::from_str(answer.get()).map_err(Failure::failed)
    }

    pub async fn tell(&self, method: &str, params: &impl Serialize) -> Result<(), Failure> {
        self.send(None, method, params).await
    }

    /// Returns once the connection is over.
    pub async fn closed(&self) {
        let mut open = self.open.clone();
        let _ = open.wait_for(|open| !open).await;
    }

    async fn send(
        &self,
        id: Option<u64>,
        method: &str,
        params: &impl Serialize,
    ) -> Result<(), Failure> {
        let line = encode(&Outgoing {
            jsonrpc: "2.0",
            id,
            method: Some(method),
            params: Some(to_raw_value(params).map_err(Failure::failed)?),
            result: None,
            error: None,
        })?;
        self.queue.send(line).await.map_err(|_| Failure::gone())
    }
}

fn encode(message: &Outgoing<'_>) -> Result<Vec<u8>, Failure> {
    let mut line = serde_json::to_vec(message).map_err(Failure::failed)?;
    if line.len() >= LINE_BYTES {
        return Err(Failure::new(
            FailureCode::Invalid,
            "the message is too large",
        ));
    }
    line.push(b'\n');
    Ok(line)
}

async fn write_all(writer: impl AsyncWrite, mut outgoing: mpsc::Receiver<Vec<u8>>) {
    let mut writer = Box::pin(BufWriter::new(writer));
    while let Some(line) = outgoing.recv().await {
        if writer.write_all(&line).await.is_err() {
            return;
        }
        if outgoing.is_empty() && writer.flush().await.is_err() {
            return;
        }
    }
    let _ = writer.flush().await;
}

async fn read_all(
    reader: impl AsyncRead,
    handler: Arc<dyn Handler>,
    waiting: Waiting,
    answers: mpsc::WeakSender<Vec<u8>>,
) {
    let mut reader = Box::pin(BufReader::new(reader));
    let slots = Arc::new(Semaphore::new(AT_ONCE));
    let mut line = Vec::new();
    while let Ok(true) = read_line(&mut reader, &mut line).await {
        let message: Incoming = match serde_json::from_slice(&line) {
            Ok(message) => message,
            Err(error) => {
                tracing::warn!(%error, "a line on the bus is no message");
                continue;
            }
        };
        let Some(method) = message.method else {
            if let Some(answer) = message.id.and_then(|id| lock(&waiting).remove(&id)) {
                let _ = answer.send(match message.error {
                    Some(error) => Err(Failure::new(
                        FailureCode::from_number(error.code),
                        error.message,
                    )),
                    None => Ok(message.result.unwrap_or_else(|| RawValue::NULL.to_owned())),
                });
            }
            continue;
        };
        let request = Request {
            method,
            params: message.params,
        };
        let Some(id) = message.id else {
            handler.tell(request).await;
            continue;
        };
        let Ok(slot) = slots.clone().acquire_owned().await else {
            return;
        };
        let handler = handler.clone();
        let answers = answers.clone();
        tokio::spawn(async move {
            let line = answer(id, handler.ask(request).await);
            if let (Some(answers), Ok(line)) = (answers.upgrade(), line) {
                let _ = answers.send(line).await;
            }
            drop(slot);
        });
    }
}

fn answer(id: u64, outcome: Result<Value, Failure>) -> Result<Vec<u8>, Failure> {
    let outcome = outcome.and_then(|value| to_raw_value(&value).map_err(Failure::failed));
    let write = |outcome: Result<Box<RawValue>, Failure>| {
        let (result, error) = match outcome {
            Ok(result) => (Some(result), None),
            Err(failure) => (
                None,
                Some(WireError {
                    code: failure.code.number(),
                    message: failure.message,
                }),
            ),
        };
        encode(&Outgoing {
            jsonrpc: "2.0",
            id: Some(id),
            method: None,
            params: None,
            result,
            error,
        })
    };
    write(outcome).or_else(|failure| write(Err(failure)))
}

/// Reads one line, and fails on one that is longer than any honest message.
async fn read_line(
    reader: &mut (impl AsyncBufReadExt + Unpin),
    line: &mut Vec<u8>,
) -> std::io::Result<bool> {
    line.clear();
    loop {
        let chunk = reader.fill_buf().await?;
        if chunk.is_empty() {
            return Ok(false);
        }
        let end = chunk.iter().position(|byte| *byte == b'\n');
        let taken = end.map_or(chunk.len(), |at| at + 1);
        if line.len() + taken > LINE_BYTES {
            return Err(std::io::Error::other("the message is too large"));
        }
        line.extend_from_slice(&chunk[..taken]);
        reader.consume(taken);
        if end.is_some() {
            return Ok(true);
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    struct Echo;

    #[async_trait]
    impl Handler for Echo {
        async fn ask(&self, request: Request) -> Result<Value, Failure> {
            match request.method.as_str() {
                "echo" => request.read(),
                "slow" => {
                    tokio::time::sleep(Duration::from_secs(60)).await;
                    Ok(Value::Null)
                }
                "refuse" => Err(Failure::new(FailureCode::Refused, "no")),
                _ => Err(request.unknown()),
            }
        }

        async fn tell(&self, _: Request) {}
    }

    const SOON: Duration = Duration::from_secs(5);

    fn pair() -> (Peer, Peer) {
        let (left, right) = tokio::io::duplex(1024);
        (
            Peer::start(left, Arc::new(Echo)),
            Peer::start(right, Arc::new(Echo)),
        )
    }

    #[tokio::test]
    async fn both_sides_can_ask_at_once() {
        let (left, right) = pair();
        let big = json!({ "text": "x".repeat(100_000) });
        let small = json!(2);
        let (one, other) = tokio::join!(
            left.ask::<Value>("echo", &big, SOON),
            right.ask::<Value>("echo", &small, SOON)
        );
        assert_eq!(one, Ok(big));
        assert_eq!(other, Ok(json!(2)));
    }

    #[tokio::test]
    async fn the_kind_of_a_failure_survives_the_wire() {
        let (left, _right) = pair();
        let refused = left.ask::<Value>("refuse", &(), SOON).await;
        assert_eq!(refused, Err(Failure::new(FailureCode::Refused, "no")));
        let unknown = left.ask::<Value>("dance", &(), SOON).await;
        assert_eq!(unknown.expect_err("unknown").code, FailureCode::Unknown);
    }

    #[tokio::test(start_paused = true)]
    async fn a_slow_answer_does_not_hold_up_the_others() {
        let (left, _right) = pair();
        let (slow, quick) = tokio::join!(
            left.ask::<Value>("slow", &(), Duration::from_secs(1)),
            left.ask::<Value>("echo", &1, SOON)
        );
        assert_eq!(slow.expect_err("slow").code, FailureCode::TimedOut);
        assert_eq!(quick, Ok(json!(1)));
        assert!(lock(&left.waiting).is_empty(), "nothing waits for ever");
    }

    #[tokio::test]
    async fn a_broken_connection_ends_every_question() {
        let (left, right) = tokio::io::duplex(1024);
        let peer = Peer::start(left, Arc::new(Echo));
        let asking = peer.ask::<Value>("echo", &(), SOON);
        let breaking = async {
            tokio::task::yield_now().await;
            drop(right);
        };
        let (answer, ()) = tokio::join!(asking, breaking);
        assert_eq!(answer, Err(Failure::gone()));
        peer.closed().await;
        assert_eq!(
            peer.ask::<Value>("echo", &(), SOON).await,
            Err(Failure::gone())
        );
    }

    #[tokio::test]
    async fn a_line_that_is_no_message_is_skipped() {
        let (mut raw, end) = tokio::io::duplex(1024);
        let _peer = Peer::start(end, Arc::new(Echo));
        raw.write_all(b"hello?\n{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"echo\",\"params\":7}\n")
            .await
            .expect("write");
        let mut line = String::new();
        BufReader::new(raw)
            .read_line(&mut line)
            .await
            .expect("read");
        assert_eq!(line, "{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":7}\n");
    }
}
