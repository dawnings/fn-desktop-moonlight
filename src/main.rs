#[path = "../../飞牛桌面/sdk/admin/gateway.rs"]
mod gateway;
mod ipc;
use serde_json::{Value, json};
use std::{fs, io::Read, process::Stdio, sync::Arc};
fn address(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 253
        && s.split('.').all(|v| {
            !v.is_empty()
                && v.len() <= 63
                && !v.starts_with('-')
                && !v.ends_with('-')
                && v.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
}
#[tokio::main]
async fn main() -> std::io::Result<()> {
    let state = Arc::new(tokio::sync::Mutex::new("idle"));
    let run = move |q: Value| {
        let state = state.clone();
        async move {
            match q["op"].as_str() {
                Some("registration") => {
                    return serde_json::from_str(include_str!("../registration.json"))
                        .map_err(|_| "invalid");
                }
                Some("admin.settings") => (),
                _ => return Err("invalid"),
            }
            let mut status = state.lock().await;
            let home = std::path::PathBuf::from(std::env::var_os("TRIM_PKGVAR").ok_or("disk")?);
            let file = home.join("hosts");
            let settings = home.join("video.json");
            let mut hosts: Vec<String> = fs::read_to_string(&file)
                .unwrap_or_default()
                .lines()
                .filter(|h| address(h))
                .take(100)
                .map(String::from)
                .collect();
            let mut cfg:Value=fs::read(&settings).ok().and_then(|v|serde_json::from_slice(&v).ok()).unwrap_or_else(||json!({"resolution":"1080","fps":60,"bitrate":20,"latency":"fast","multi":true}));
            let d = &q["data"];
            let host = d["host"].as_str().unwrap_or_default();
            match d["action"].as_str() {
                None if d.is_null() => (),
                Some("save")
                    if matches!(
                        d["resolution"].as_str(),
                        Some("720" | "1080" | "1440" | "4K")
                    ) && matches!(d["fps"].as_u64(), Some(30 | 60 | 90 | 120))
                        && matches!(d["bitrate"].as_u64(), Some(1..=150))
                        && matches!(d["latency"].as_str(), Some("fast" | "smooth"))
                        && d["multi"].is_boolean() =>
                {
                    cfg = d.clone();
                    fs::write(home.join("video.new"), cfg.to_string())
                        .and_then(|_| fs::rename(home.join("video.new"), settings))
                        .map_err(|_| "disk")?
                }
                Some("add" | "remove") if address(host) => {
                    hosts.retain(|h| h != host);
                    if d["action"] == "add" {
                        if hosts.len() >= 100 {
                            return Err("invalid");
                        }
                        hosts.push(host.into())
                    }
                    fs::write(home.join("hosts.new"), hosts.join("\n"))
                        .and_then(|_| fs::rename(home.join("hosts.new"), file))
                        .map_err(|_| "disk")?
                }
                Some("status") => return Ok(json!({"status":*status})),
                Some("pair") if *status != "pending" && hosts.iter().any(|h| h == host) => {
                    let mut b = [0; 4];
                    fs::File::open("/dev/urandom")
                        .and_then(|mut f| f.read_exact(&mut b))
                        .map_err(|_| "disk")?;
                    let pin = format!("{:04}", u32::from_ne_bytes(b) % 10000);
                    let cli = std::env::current_exe()
                        .map_err(|_| "disk")?
                        .with_file_name("runtime/moonlight");
                    let mut cmd = tokio::process::Command::new(if cli.is_file() {
                        cli
                    } else {
                        "/usr/bin/moonlight".into()
                    });
                    cmd.args(["pair", host, "--pin", &pin])
                        .env("HOME", &home)
                        .env("XDG_CONFIG_HOME", home.join("config"))
                        .env("XDG_CACHE_HOME", home.join("cache"))
                        .env("QT_QPA_PLATFORM", "offscreen")
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .kill_on_drop(true);
                    #[cfg(target_os = "linux")]
                    unsafe {
                        cmd.pre_exec(|| {
                            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) == 0 {
                                Ok(())
                            } else {
                                Err(std::io::Error::last_os_error())
                            }
                        });
                    }
                    let mut child = cmd.spawn().map_err(|_| "runtime")?;
                    *status = "pending";
                    let s = state.clone();
                    tokio::spawn(async move {
                        let done =
                            tokio::time::timeout(std::time::Duration::from_secs(90), child.wait())
                                .await;
                        *s.lock().await = if matches!(done,Ok(Ok(exit)) if exit.success()) {
                            "paired"
                        } else {
                            "failed"
                        };
                    });
                    return Ok(json!({"pin":pin}));
                }
                _ => return Err("invalid"),
            }
            cfg["hosts"] = json!(hosts);
            Ok(cfg)
        }
    };
    tokio::select! {v=ipc::serve("stream",run.clone())=>v,v=gateway::serve("stream","肥牛串流",include_str!("../admin.js"),run)=>v}
}
