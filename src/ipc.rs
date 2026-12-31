//! Private, versioned provider RPC over Linux abstract Unix sockets.
//! Both endpoints check the kernel peer UID before exchanging a single byte.
use serde_json::Value;
#[allow(unused_imports)]
use serde_json::json;
use std::{io, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::UnixStream,
};
const LIMIT: usize = 64 << 20;
fn denied() -> io::Error {
    io::ErrorKind::PermissionDenied.into()
}
#[cfg(target_os = "linux")]
fn addr(name: &str) -> io::Result<std::os::unix::net::SocketAddr> {
    use std::os::linux::net::SocketAddrExt;
    std::os::unix::net::SocketAddr::from_abstract_name(format!("fn-desktop.v1.{name}").as_bytes())
}
fn verify(s: &UnixStream, service: &str) -> io::Result<()> {
    let key = format!("FN_{}_USER", service.to_uppercase());
    let name = std::env::var(key).unwrap_or_else(|_| match service {
        "desktop" => "fn-desktop".into(),
        _ => format!("fn-desktop-{service}"),
    });
    let uid = s.peer_cred()?.uid();
    if uid != 0
        && std::fs::read_to_string("/etc/passwd")?.lines().any(|line| {
            let mut parts = line.split(':');
            parts.next() == Some(&name)
                && parts.nth(1).and_then(|s| s.parse::<u32>().ok()) == Some(uid)
        })
    {
        Ok(())
    } else {
        Err(denied())
    }
}
async fn read(s: &mut UnixStream, max: usize) -> io::Result<Value> {
    let size = s.read_u32().await? as usize;
    if size > max {
        return Err(denied());
    }
    let mut buf = vec![0; size];
    s.read_exact(&mut buf).await?;
    Ok(serde_json::from_slice(&buf)?)
}
async fn write(s: &mut UnixStream, v: &Value) -> io::Result<()> {
    let buf = serde_json::to_vec(v)?;
    if buf.len() > LIMIT {
        return Err(denied());
    }
    s.write_u32(buf.len() as u32).await?;
    s.write_all(&buf).await
}
#[cfg(target_os = "linux")]
fn connect(name: &str) -> io::Result<UnixStream> {
    let s = std::os::unix::net::UnixStream::connect_addr(&addr(name)?)?;
    s.set_nonblocking(true)?;
    UnixStream::from_std(s)
}
#[cfg(not(target_os = "linux"))]
fn connect(_: &str) -> io::Result<UnixStream> {
    Err(denied())
}
#[allow(dead_code)]
pub async fn request(name: &str, q: Value) -> Result<Value, &'static str> {
    let timeout = match q["op"].as_str() {
        Some("ping" | "get" | "replace" | "logout") => 3,
        Some("list") => 590,
        _ => 50,
    };
    let answer = tokio::time::timeout(Duration::from_secs(timeout), async {
        let name = name.to_string();
        let mut s = tokio::task::spawn_blocking(move || {
            let s = connect(&name)?;
            verify(&s, &name)?;
            Ok::<_, io::Error>(s)
        })
        .await??;
        write(&mut s, &q).await?;
        read(&mut s, LIMIT).await
    })
    .await
    .map_err(|_| "timeout")?
    .map_err(|_| "unavailable")?;
    if let Some(error) = answer["error"].as_str() {
        return Err([
            "signature",
            "access",
            "denied",
            "limited",
            "credentials",
            "login",
            "setup",
            "disk",
            "timeout",
            "api",
            "original",
            "invalid",
        ]
        .into_iter()
        .find(|e| *e == error)
        .unwrap_or("unavailable"));
    }
    answer.get("data").cloned().ok_or("unavailable")
}
#[cfg(target_os = "linux")]
#[allow(dead_code)]
pub async fn serve<F, Fut>(name: &str, handle: F) -> io::Result<()>
where
    F: Fn(Value) -> Fut + Clone + Send + 'static,
    Fut: Future<Output = Result<Value, &'static str>> + Send + 'static,
{
    if unsafe { libc::geteuid() } == 0 {
        return Err(denied());
    }
    let socket = std::os::unix::net::UnixListener::bind_addr(&addr(name)?)?;
    socket.set_nonblocking(true)?;
    let listener = tokio::net::UnixListener::from_std(socket)?;
    let jobs = std::sync::Arc::new(tokio::sync::Semaphore::new(10));
    loop {
        let (mut s, _) = listener.accept().await?;
        if verify(&s, "desktop").is_err() {
            continue;
        }
        let Ok(permit) = jobs.clone().try_acquire_owned() else {
            continue;
        };
        let run = handle.clone();
        tokio::spawn(async move {
            let _permit = permit;
            let Ok(Ok(q)) =
                tokio::time::timeout(Duration::from_secs(5), read(&mut s, 2 << 20)).await
            else {
                return;
            };
            if q["op"] == "wayland" && q["version"] == 2 {
                use std::os::fd::AsRawFd;
                let Ok(Ok(wl)) =
                    tokio::time::timeout(Duration::from_secs(3), receive_wayland(&s)).await
                else {
                    return;
                };
                let wl_fd = wl.as_raw_fd();
                use std::os::fd::OwnedFd;
                let Ok(socket) = s.into_std() else { return };
                if socket.set_nonblocking(false).is_err() {
                    return;
                }
                let Ok(output) = socket.try_clone() else {
                    return;
                };
                let Ok(exe) = std::env::current_exe() else {
                    return;
                };
                let mut child = tokio::process::Command::new(exe.with_file_name("surface"));
                child
                    .stdin(OwnedFd::from(socket))
                    .stdout(OwnedFd::from(output))
                    .kill_on_drop(true);
                let scale = q["scale"].as_f64().unwrap_or(1.).clamp(0.25, 4.);
                child
                    .env_remove("TRIM_API_TOKEN")
                    .env_remove("DISPLAY")
                    .env_remove("WAYLAND_DISPLAY")
                    .env("WAYLAND_SOCKET", wl_fd.to_string())
                    .env("SLINT_BACKEND", "winit-software")
                    .env("SLINT_SCALE_FACTOR", scale.to_string());
                if let Some(tmp) = std::env::var_os("TRIM_PKGTMP") {
                    child.env("XDG_RUNTIME_DIR", tmp);
                }
                // SAFETY: only async-signal-safe syscalls between fork and exec.
                let parent = std::process::id() as libc::pid_t;
                unsafe {
                    child.pre_exec(move || {
                        if libc::fcntl(wl_fd, libc::F_SETFD, 0) < 0
                            || libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM) != 0
                            || libc::getppid() != parent
                        {
                            return Err(io::ErrorKind::Interrupted.into());
                        }
                        Ok(())
                    });
                }
                if let Ok(mut process) = child.spawn() {
                    drop(wl);
                    let _ = process.wait().await;
                }
                return;
            }
            let response = if q["op"] == "ping" {
                json!({"data":true})
            } else {
                match run(q).await {
                    Ok(data) => json!({"data":data}),
                    Err(e) => json!({"error":e}),
                }
            };
            let _ = tokio::time::timeout(Duration::from_secs(10), write(&mut s, &response)).await;
        });
    }
}
#[cfg(not(target_os = "linux"))]
#[allow(dead_code)]
pub async fn serve<F, Fut>(_: &str, _: F) -> io::Result<()>
where
    F: Fn(Value) -> Fut,
    Fut: Future<Output = Result<Value, &'static str>>,
{
    let _ = json!(null);
    Err(denied())
}

#[cfg(target_os = "linux")]
async fn receive_wayland(s: &UnixStream) -> io::Result<std::os::fd::OwnedFd> {
    use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, ReturnFlags, recvmsg};
    use std::io::IoSliceMut;
    s.async_io(tokio::io::Interest::READABLE, || {
        let mut space = [std::mem::MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
        let mut buf = RecvAncillaryBuffer::new(&mut space);
        let mut tag = [0u8];
        let msg = recvmsg(
            s,
            &mut [IoSliceMut::new(&mut tag)],
            &mut buf,
            RecvFlags::CMSG_CLOEXEC,
        )?;
        if msg.bytes != 1 || tag != [b'W'] || msg.flags.contains(ReturnFlags::CTRUNC) {
            return Err(denied());
        }
        let mut fds = Vec::new();
        for c in buf.drain() {
            if let RecvAncillaryMessage::ScmRights(list) = c {
                fds.extend(list)
            }
        }
        if fds.len() != 1 {
            return Err(denied());
        }
        let wl = std::os::unix::net::UnixStream::from(fds.pop().unwrap());
        wl.peer_addr()?;
        let mut cred = libc::ucred {
            pid: 0,
            uid: 0,
            gid: 0,
        };
        let mut n = std::mem::size_of_val(&cred) as libc::socklen_t;
        use std::os::fd::AsRawFd;
        // SAFETY: live fd and writable, correctly sized credential structure.
        if unsafe {
            libc::getsockopt(
                wl.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_PEERCRED,
                (&mut cred as *mut libc::ucred).cast(),
                &mut n,
            )
        } != 0
            || cred.uid != s.peer_cred()?.uid()
        {
            return Err(denied());
        }
        Ok(wl.into())
    })
    .await
}
