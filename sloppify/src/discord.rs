use serde_json::{json, Value};
use std::io::{Read, Write};
#[cfg(unix)]
use std::os::unix::net::UnixStream;
#[cfg(unix)]
use std::path::PathBuf;
use std::sync::mpsc::{channel, Sender};
#[cfg(unix)]
use std::time::Duration;

#[derive(Clone)]
pub struct Presence {
    pub app_id: String,
    pub name: String,
    pub details: String,
    pub state: String,
    pub large_text: String,
    pub large_image: Option<String>,
    pub start: i64,
    pub end: Option<i64>,
    pub status_display: u8,
}

enum Cmd {
    Set(Presence),
    Clear,
    Quit,
}

pub struct Discord {
    tx: Sender<Cmd>,
}

/// How the connection to the discord app looks: a unix socket on linux, a named pipe (opened like a file) on windows.
#[cfg(unix)]
type Stream = UnixStream;
#[cfg(windows)]
type Stream = std::fs::File;

/// Every discord connection that can be opened right now.
#[cfg(unix)]
fn streams() -> Vec<Stream> {
    socket_paths().into_iter().filter_map(|p| UnixStream::connect(p).ok()).collect()
}

#[cfg(windows)]
fn streams() -> Vec<Stream> {
    (0..10)
        .filter_map(|i| {
            std::fs::OpenOptions::new().read(true).write(true).open(format!(r"\\.\pipe\discord-ipc-{i}")).ok()
        })
        .collect()
}

#[cfg(unix)]
fn set_timeouts(s: &Stream) {
    let _ = s.set_read_timeout(Some(Duration::from_secs(3)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(3)));
}

#[cfg(windows)]
fn set_timeouts(_s: &Stream) {}

#[cfg(unix)]
fn socket_paths() -> Vec<PathBuf> {
    let mut bases: Vec<PathBuf> = Vec::new();
    for var in ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"] {
        if let Ok(v) = std::env::var(var) {
            bases.push(PathBuf::from(v));
        }
    }
    bases.push(PathBuf::from("/tmp"));
    let mut out = Vec::new();
    for b in bases {
        for i in 0..10 {
            out.push(b.join(format!("discord-ipc-{i}")));
            out.push(b.join(format!("app/com.discordapp.Discord/discord-ipc-{i}")));
            out.push(b.join(format!("snap.discord/discord-ipc-{i}")));
        }
    }
    out
}

fn frame(op: u32, v: &Value) -> Vec<u8> {
    let body = v.to_string();
    let mut b = Vec::with_capacity(8 + body.len());
    b.extend_from_slice(&op.to_le_bytes());
    b.extend_from_slice(&(body.len() as u32).to_le_bytes());
    b.extend_from_slice(body.as_bytes());
    b
}

fn read_frame(s: &mut Stream) -> std::io::Result<Vec<u8>> {
    let mut h = [0u8; 8];
    s.read_exact(&mut h)?;
    let len = u32::from_le_bytes([h[4], h[5], h[6], h[7]]) as usize;
    let mut body = vec![0u8; len.min(1 << 20)];
    s.read_exact(&mut body)?;
    Ok(body)
}

struct Ipc {
    sock: Stream,
    app_id: String,
    nonce: u64,
}

impl Ipc {
    fn connect(app_id: &str) -> Option<Self> {
        for mut s in streams() {
            set_timeouts(&s);
            if s.write_all(&frame(0, &json!({"v": 1, "client_id": app_id}))).is_err() {
                continue;
            }
            if let Ok(body) = read_frame(&mut s) {
                let v: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
                if v["evt"] == "ERROR" {
                    return None;
                }
                return Some(Self {
                    sock: s,
                    app_id: app_id.to_string(),
                    nonce: 0,
                });
            }
        }
        None
    }

    fn set_activity(&mut self, activity: Value) -> std::io::Result<()> {
        self.nonce += 1;
        let payload = json!({
            "cmd": "SET_ACTIVITY",
            "args": {"pid": std::process::id(), "activity": activity},
            "nonce": self.nonce.to_string(),
        });
        self.sock.write_all(&frame(1, &payload))?;
        read_frame(&mut self.sock).map(|_| ())
    }
}

fn pad(s: &str) -> String {
    let mut s: String = s.chars().take(120).collect();
    while s.chars().count() < 2 {
        s.push(' ');
    }
    s
}

fn activity(p: &Presence) -> Value {
    let mut timestamps = json!({"start": p.start});
    if let Some(e) = p.end {
        timestamps["end"] = json!(e);
    }
    let mut assets = json!({"large_text": pad(&p.large_text)});
    if let Some(img) = &p.large_image {
        assets["large_image"] = json!(img);
    }
    let mut a = json!({
        "type": 2,
        "details": pad(&p.details),
        "state": pad(&p.state),
        "status_display_type": p.status_display,
        "timestamps": timestamps,
        "assets": assets,
        "instance": false,
    });
    if !p.name.trim().is_empty() {
        a["name"] = json!(p.name.trim());
    }
    a
}

impl Discord {
    pub fn new() -> Self {
        let (tx, rx) = channel::<Cmd>();
        std::thread::spawn(move || {
            let mut ipc: Option<Ipc> = None;
            for cmd in rx {
                match cmd {
                    Cmd::Set(p) => {
                        if p.app_id.trim().is_empty() {
                            continue;
                        }
                        if ipc.as_ref().map(|i| i.app_id != p.app_id.trim()).unwrap_or(true) {
                            ipc = Ipc::connect(p.app_id.trim());
                        }
                        let ok = ipc.as_mut().map(|i| i.set_activity(activity(&p)).is_ok());
                        if ok == Some(false) {
                            ipc = Ipc::connect(p.app_id.trim());
                            if let Some(i) = ipc.as_mut() {
                                let _ = i.set_activity(activity(&p));
                            }
                        }
                    }
                    Cmd::Clear => {
                        if let Some(i) = ipc.as_mut() {
                            if i.set_activity(Value::Null).is_err() {
                                ipc = None;
                            }
                        }
                    }
                    Cmd::Quit => {
                        if let Some(i) = ipc.as_mut() {
                            let _ = i.set_activity(Value::Null);
                        }
                        break;
                    }
                }
            }
        });
        Self { tx }
    }

    pub fn set(&self, p: Presence) {
        let _ = self.tx.send(Cmd::Set(p));
    }

    pub fn clear(&self) {
        let _ = self.tx.send(Cmd::Clear);
    }

    pub fn quit(&self) {
        let _ = self.tx.send(Cmd::Quit);
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;

    #[test]
    fn talks_to_a_fake_discord() {
        let dir = std::env::temp_dir().join("sloppify_dc_test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sock = dir.join("discord-ipc-0");
        let listener = UnixListener::bind(&sock).unwrap();
        std::env::set_var("XDG_RUNTIME_DIR", &dir);
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let hello: Value = serde_json::from_slice(&read_frame(&mut s).unwrap()).unwrap();
            assert_eq!(hello["client_id"], "123");
            s.write_all(&frame(1, &json!({"cmd": "DISPATCH", "evt": "READY"}))).unwrap();
            let act: Value = serde_json::from_slice(&read_frame(&mut s).unwrap()).unwrap();
            s.write_all(&frame(1, &json!({"cmd": "SET_ACTIVITY"}))).unwrap();
            act
        });
        let mut ipc = Ipc::connect("123").expect("connects");
        let p = Presence {
            app_id: "123".into(),
            name: "my player".into(),
            details: "Song".into(),
            state: "Artist".into(),
            large_text: "Album".into(),
            large_image: Some("https://example.com/cover.png".into()),
            start: 100,
            end: Some(300),
            status_display: 1,
        };
        ipc.set_activity(activity(&p)).unwrap();
        let got = server.join().unwrap();
        let a = &got["args"]["activity"];
        assert_eq!(got["cmd"], "SET_ACTIVITY");
        assert_eq!(a["type"], 2);
        assert_eq!(a["name"], "my player");
        assert_eq!(a["state"], "Artist");
        assert_eq!(a["status_display_type"], 1);
        assert_eq!(a["assets"]["large_image"], "https://example.com/cover.png");
        assert_eq!(a["timestamps"]["end"], 300);
    }
}
