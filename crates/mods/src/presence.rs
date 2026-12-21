//! A Rich Presence that changes over time, for plugins such as
//! MusicRichPresence.
//!
//! It talks to this Discord's Rich Presence pipe the way CustomRPC does (see
//! [`rpc`](crate::rpc)), from a thread of its own: every so often it asks the
//! plugin for the activity and sends it when it changed. One thread reads and
//! writes, because a synchronous pipe can't do both at once.

use std::io::{Read, Write};
use std::time::Duration;

use serde_json::{Value, json};

use crate::rpc::{OP_CLOSE, OP_FRAME, OP_PING, OP_PONG, frame, read_frame};

/// Keeps a Rich Presence as application `client_id`, asking `next` for the
/// activity every `every` (`None` clears it). `name` is for the log.
pub fn keep(
    name: &'static str,
    client_id: String,
    every: Duration,
    next: impl FnMut() -> Option<Value> + Send + 'static,
) -> Result<(), String> {
    std::thread::Builder::new()
        .name(format!("ashcord-{name}"))
        .spawn(move || run(name, &client_id, every, next))
        .map(|_| ())
        .map_err(|e| format!("couldn't start the {name} thread: {e}"))
}

#[cfg(all(windows, target_arch = "x86_64"))]
fn run(name: &str, client_id: &str, every: Duration, mut next: impl FnMut() -> Option<Value>) {
    let mut wait = Duration::from_secs(3);
    loop {
        std::thread::sleep(wait);
        let Some(mut pipe) = crate::rpc::connect_own_pipe() else {
            wait = (wait * 2).min(Duration::from_secs(30));
            continue;
        };
        if let Err(e) = crate::rpc::handshake(&mut pipe, client_id) {
            log::warn!("{name}: {e}");
            wait = Duration::from_secs(60);
            continue;
        }
        log::info!("{name}: connected");
        let mut sent: Option<Option<Value>> = None;
        let mut nonce = 0u64;
        loop {
            let activity = next();
            if sent.as_ref() != Some(&activity) {
                nonce += 1;
                if let Err(e) = set(&mut pipe, activity.as_ref(), nonce) {
                    log::warn!("{name}: {e}");
                    break;
                }
                sent = Some(activity);
            }
            std::thread::sleep(every);
        }
        wait = Duration::from_secs(15);
    }
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
fn run(name: &str, _: &str, _: Duration, _: impl FnMut() -> Option<Value>) {
    log::warn!("{name}: Rich Presence needs Windows x64");
}

/// Sets `activity` (or clears it) and waits for Discord's answer.
fn set(pipe: &mut (impl Read + Write), activity: Option<&Value>, nonce: u64) -> Result<(), String> {
    let io = |e: std::io::Error| e.to_string();
    let nonce = format!("ashcord-presence-{nonce}");
    let command = json!({
        "cmd": "SET_ACTIVITY",
        "args": { "pid": std::process::id(), "activity": activity },
        "nonce": nonce,
    });
    pipe.write_all(&frame(OP_FRAME, &command)).map_err(io)?;
    loop {
        let (op, body) = read_frame(pipe).map_err(io)?;
        match op {
            OP_PING => pipe.write_all(&frame(OP_PONG, &body)).map_err(io)?,
            OP_CLOSE => return Err("Discord closed the connection".into()),
            OP_FRAME if body.get("nonce").and_then(Value::as_str) == Some(&nonce) => {
                if body.get("evt").and_then(Value::as_str) == Some("ERROR") {
                    let msg = body
                        .pointer("/data/message")
                        .and_then(Value::as_str)
                        .unwrap_or("?");
                    return Err(format!("Discord rejected the activity: {msg}"));
                }
                return Ok(());
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pipe that answers from a script and records what was written.
    struct Fake {
        answers: std::io::Cursor<Vec<u8>>,
        written: Vec<u8>,
    }

    impl Read for Fake {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            self.answers.read(buf)
        }
    }

    impl Write for Fake {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.written.extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    fn fake(frames: &[(u32, Value)]) -> Fake {
        let answers = frames.iter().flat_map(|(op, v)| frame(*op, v)).collect();
        Fake {
            answers: std::io::Cursor::new(answers),
            written: Vec::new(),
        }
    }

    #[test]
    fn waits_for_its_answer_and_answers_pings() {
        let mut pipe = fake(&[
            (OP_PING, json!({"x": 1})),
            (OP_FRAME, json!({"nonce": "other"})),
            (
                OP_FRAME,
                json!({"nonce": "ashcord-presence-7", "evt": null}),
            ),
        ]);
        set(&mut pipe, Some(&json!({"details": "a"})), 7).unwrap();
        let mut written = std::io::Cursor::new(pipe.written);
        let (op, sent) = read_frame(&mut written).unwrap();
        assert_eq!(op, OP_FRAME);
        assert_eq!(sent["args"]["activity"]["details"], "a");
        assert_eq!(read_frame(&mut written).unwrap().0, OP_PONG);
    }

    #[test]
    fn reports_rejections_and_closes() {
        let mut rejected = fake(&[(
            OP_FRAME,
            json!({"nonce": "ashcord-presence-1", "evt": "ERROR", "data": {"message": "bad"}}),
        )]);
        assert!(set(&mut rejected, None, 1).unwrap_err().contains("bad"));
        let mut closed = fake(&[(OP_CLOSE, json!({}))]);
        assert!(set(&mut closed, None, 1).is_err());
    }
}
