//! The test control channel (`--control <port>`), on 127.0.0.1 only.
//!
//! Each line in is a JSON command, `{"op": "...", ...}`. It goes to the
//! interface as an [`Event::Control`] and runs on the interface thread; the
//! reply is one JSON line. The operations are in `App::control` (app.rs).

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc;
use std::time::Duration;

use serde_json::{Value, json};
use tracing::{info, warn};

use crate::engine::{Engine, Event};

pub struct ControlReq {
    pub cmd: Value,
    pub reply: mpsc::Sender<Value>,
}

pub fn start(port: u16, engine: Engine) {
    let spawned = std::thread::Builder::new()
        .name("control".into())
        .spawn(move || {
            let listener = match TcpListener::bind(("127.0.0.1", port)) {
                Ok(l) => l,
                Err(e) => return warn!("Control channel couldn't listen on {port}: {e}"),
            };
            info!("Control channel listening on 127.0.0.1:{port}");
            for stream in listener.incoming().flatten() {
                let engine = engine.clone();
                let _ = std::thread::Builder::new()
                    .name("control-conn".into())
                    .spawn(move || serve(stream, engine));
            }
        });
    if let Err(e) = spawned {
        warn!("Control channel thread didn't start: {e}");
    }
}

fn serve(stream: TcpStream, engine: Engine) {
    let Ok(mut out) = stream.try_clone() else {
        return;
    };
    for line in BufReader::new(stream).lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(cmd) => {
                let (tx, rx) = mpsc::channel();
                engine.send(Event::Control(ControlReq { cmd, reply: tx }));
                rx.recv_timeout(Duration::from_secs(20))
                    .unwrap_or_else(|_| json!({"ok": false, "error": "no reply in 20 s"}))
            }
            Err(e) => json!({"ok": false, "error": format!("not JSON: {e}")}),
        };
        let mut text = reply.to_string();
        text.push('\n');
        if out.write_all(text.as_bytes()).is_err() {
            break;
        }
    }
}
