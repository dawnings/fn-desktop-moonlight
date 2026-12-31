use fn_shell::*;
use mdns_sd::{ServiceDaemon, ServiceEvent};
use std::{
    env, fs,
    io::Read,
    os::fd::AsRawFd,
    os::unix::process::CommandExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
    rc::Rc,
    time::{Duration, Instant},
};
slint::slint! {export {Stream} from "src/home.slint";}

fn address(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 253
        && s.split('.').all(|l| {
            !l.is_empty()
                && l.len() <= 63
                && !l.starts_with('-')
                && !l.ends_with('-')
                && l.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
}
fn client() -> Option<PathBuf> {
    [
        PathBuf::from(env::var_os("TRIM_APPDEST")?).join("runtime/moonlight"),
        PathBuf::from("/usr/bin/moonlight"),
    ]
    .into_iter()
    .find(|p| p.is_file())
}
fn wayland() -> Result<std::os::fd::OwnedFd> {
    use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, recvmsg};
    request(json!({"op":"handoff"}))?;
    let mut space = [std::mem::MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
    let mut buf = RecvAncillaryBuffer::new(&mut space);
    let mut byte = [0];
    let msg = recvmsg(
        std::io::stdin(),
        &mut [std::io::IoSliceMut::new(&mut byte)],
        &mut buf,
        RecvFlags::CMSG_CLOEXEC,
    )?;
    if msg.bytes == 1 && byte == [b'W'] {
        for c in buf.drain() {
            if let RecvAncillaryMessage::ScmRights(mut f) = c
                && let Some(fd) = f.next()
            {
                return Ok(fd);
            }
        }
    }
    Err("display unavailable".into())
}
fn run(action: &str, host: &str, arg: &str, home: &std::path::Path) -> Result<Child> {
    if !address(host) {
        return Err("host".into());
    }
    let mut c = Command::new(client().ok_or("runtime")?);
    c.env_remove("WAYLAND_SOCKET")
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("TRIM_API_TOKEN")
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_CACHE_HOME", home.join("cache"))
        .env("QT_QPA_PLATFORM", "offscreen")
        .env("SDL_VIDEODRIVER", "wayland")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::null())
        .process_group(0);
    let mut way = None;
    match action {
        "pair" => {
            c.args(["pair", host, "--pin", arg]);
        }
        "list" => {
            c.args(["list", host]).stdout(Stdio::piped());
        }
        "stream" if !arg.is_empty() && !arg.starts_with('-') => {
            way = Some(wayland()?);
            c.args(["stream", host, arg]);
            c.arg("--no-quit-after");
            if let Some(cfg) = fs::read(home.join("video.json"))
                .ok()
                .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            {
                if let Some(r @ ("720" | "1080" | "1440" | "4K")) = cfg["resolution"].as_str() {
                    c.arg(format!("--{r}"));
                }
                if let Some(n @ (30 | 60 | 90 | 120)) = cfg["fps"].as_u64() {
                    c.arg("--fps").arg(n.to_string());
                }
                if let Some(n @ 1..=150) = cfg["bitrate"].as_u64() {
                    c.arg("--bitrate").arg((n * 1000).to_string());
                }
                c.arg(if cfg["multi"] == true {
                    "--multi-controller"
                } else {
                    "--no-multi-controller"
                });
                if cfg["latency"] == "fast" {
                    c.args(["--no-vsync", "--no-frame-pacing"]);
                } else {
                    c.args(["--vsync", "--frame-pacing"]);
                }
            }
        }
        _ => return Err("action".into()),
    }
    let fd = way.as_ref().map(AsRawFd::as_raw_fd);
    if let Some(fd) = fd {
        c.env("WAYLAND_SOCKET", fd.to_string());
    }
    let parent = std::process::id() as i32;
    // Only inherited display fd and death signal are set between fork and exec.
    unsafe {
        c.pre_exec(move || {
            if fd.is_some_and(|n| libc::fcntl(n, libc::F_SETFD, 0) < 0)
                || libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) != 0
                || libc::getppid() != parent
            {
                return Err(std::io::ErrorKind::Interrupted.into());
            }
            Ok(())
        });
    }
    Ok(c.spawn()?)
}
struct Job {
    child: Child,
    started: Instant,
    mode: String,
    reader: Option<std::thread::JoinHandle<String>>,
}
impl Drop for Job {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            // Child owns its process group. Never signal the remote host.
            unsafe {
                libc::kill(-(self.child.id() as i32), libc::SIGKILL);
            }
            let _ = self.child.wait();
        }
    }
}
struct Model {
    hosts: Vec<String>,
    games: Vec<String>,
    host: String,
    pos: usize,
    screen: u8,
    info: String,
    pin: String,
    job: Option<Job>,
    home: PathBuf,
}
impl Model {
    fn start(&mut self, op: &str, arg: String) -> Result<()> {
        if client().is_none() {
            self.info = "未检测到 Moonlight 客户端，请先安装运行组件。".into();
            return Ok(());
        }
        let mut child = run(op, &self.host, &arg, &self.home)?;
        let reader = child.stdout.take().map(|s| {
            std::thread::spawn(move || {
                let mut text = String::new();
                let _ = s.take(1 << 20).read_to_string(&mut text);
                text
            })
        });
        self.job = Some(Job {
            child,
            started: Instant::now(),
            mode: op.into(),
            reader,
        });
        self.info = match op {
            "pair" => "请在 Sunshine 主机的 PIN 页面输入下方配对码。",
            "stream" => "正在启动串流…",
            _ => "正在读取可用游戏…",
        }
        .into();
        Ok(())
    }
    fn tick(&mut self) -> Result<()> {
        let Some(job) = &mut self.job else {
            return Ok(());
        };
        let status = job.child.try_wait()?;
        if status.is_none()
            && (job.mode == "stream"
                || job.started.elapsed()
                    < Duration::from_secs(if job.mode == "pair" { 90 } else { 15 }))
        {
            return Ok(());
        }
        let mut job = self.job.take().unwrap();
        self.pin.clear();
        if job.mode == "stream" {
            slint::quit_event_loop()?;
            return Ok(());
        }
        if !status.is_some_and(|s| s.success()) {
            self.info = "连接未完成，请检查主机、配对状态和网络。".into();
            return Ok(());
        }
        if job.mode == "pair" {
            self.start("list", String::new())?
        } else if let Some(reader) = job.reader.take() {
            self.games = reader
                .join()
                .unwrap_or_default()
                .lines()
                .map(str::trim)
                .filter(|v| !v.is_empty() && !v.starts_with('-') && v.len() <= 512)
                .take(1000)
                .map(String::from)
                .collect();
            if self.games.is_empty() {
                self.info = "主机暂未提供游戏。".into()
            } else {
                self.screen = 3;
                self.pos = 0;
                self.info = "确定开始串流。按主页只断开本机连接，保留主机游戏。".into()
            }
        }
        Ok(())
    }
    fn show(&self, ui: &Stream) {
        let rows = self.rows();
        let start = self.pos / 5 * 5;
        let cells = rows
            .iter()
            .skip(start)
            .take(5)
            .map(|s| s.as_str().into())
            .collect::<Vec<_>>();
        ui.set_rows(Rc::new(slint::VecModel::from(cells)).into());
        ui.set_selected((self.pos % 5) as _);
        ui.set_heading(
            ["选择主机", "添加主机", "连接主机", "我的游戏"][self.screen as usize].into(),
        );
        ui.set_subtitle(format!("{}    /    {}", self.pos + 1, rows.len()).into());
        ui.set_address(if self.host.is_empty() {
            "局域网串流".into()
        } else {
            self.host.as_str().into()
        });
        ui.set_pin(self.pin.as_str().into());
        ui.set_info(self.info.as_str().into());
    }
    fn rows(&self) -> Vec<String> {
        match self.screen {
            0 => std::iter::once("手动添加主机".to_owned())
                .chain(self.hosts.iter().cloned())
                .collect(),
            1 => vec!["输入主机名或 IPv4 地址".into()],
            2 => vec!["浏览游戏".into(), "配对 Sunshine".into()],
            _ => self.games.clone(),
        }
    }
    fn event(&mut self, key: &Value) -> Result<bool> {
        let nav = text_or_key(key);
        if nav == "Back" {
            self.job = None;
            self.pin.clear();
            if self.screen == 0 {
                return Ok(false);
            }
            self.screen = if self.screen == 3 { 2 } else { 0 };
            self.pos = 0;
            self.info = "请选择主机或手动添加。".into();
        } else if self.job.is_none() {
            if self.screen == 1 && key["op"] == "text" {
                self.host = text(key, "text").trim().to_owned()
            }
            match nav {
                "Up" => self.pos = self.pos.saturating_sub(1),
                "Down" => self.pos = (self.pos + 1).min(self.rows().len() - 1),
                "Select" => match self.screen {
                    0 if self.pos == 0 => {
                        self.screen = 1;
                        self.host.clear();
                        self.info = "使用手机遥控键盘输入地址，例如 192.168.1.20。".into()
                    }
                    0 => {
                        self.host = self.hosts[self.pos - 1].clone();
                        self.screen = 2;
                        self.pos = 0;
                        self.info = "已配对的主机可直接浏览游戏。".into()
                    }
                    1 if address(&self.host) => {
                        if !self.hosts.contains(&self.host) {
                            self.hosts.push(self.host.clone())
                        }
                        fs::write(self.home.join("hosts"), self.hosts.join("\n"))?;
                        self.screen = 2;
                        self.info = "首次连接请选择配对 Sunshine。".into()
                    }
                    1 => self.info = "请输入有效的主机名或 IPv4 地址。".into(),
                    2 if self.pos == 1 => {
                        let mut b = [0; 4];
                        fs::File::open("/dev/urandom")?.read_exact(&mut b)?;
                        self.pin = format!("{:04}", u32::from_ne_bytes(b) % 10000);
                        self.start("pair", self.pin.clone())?;
                        if self.job.is_none() {
                            self.pin.clear()
                        }
                    }
                    2 => self.start("list", String::new())?,
                    _ => self.start("stream", self.games[self.pos].clone())?,
                },
                _ => {}
            }
        }
        Ok(true)
    }
}
fn text_or_key(v: &Value) -> &str {
    if v["op"] == "text" && v["done"] == true {
        "Select"
    } else {
        v.as_str().unwrap_or_default()
    }
}
fn main() -> Result<()> {
    let _ = input()?;
    let home = PathBuf::from(env::var("TRIM_PKGVAR")?);
    let hosts = fs::read_to_string(home.join("hosts"))
        .unwrap_or_default()
        .lines()
        .filter(|v| address(v))
        .take(100)
        .map(String::from)
        .collect();
    let model = Rc::new(std::cell::RefCell::new(Model {
        hosts,
        games: vec![],
        host: String::new(),
        pos: 0,
        screen: 0,
        info: "正在发现局域网中的 Sunshine 主机，也可手动输入地址。".into(),
        pin: String::new(),
        job: None,
        home,
    }));
    let ui = Stream::new()?;
    use slint::ComponentHandle;
    let mdns = ServiceDaemon::new().ok();
    let events = mdns
        .as_ref()
        .and_then(|d| d.browse("_nvstream._tcp.local.").ok());
    let weak = ui.as_weak();
    let m = model.clone();
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(150),
        move || {
            let Some(ui) = weak.upgrade() else { return };
            let mut s = m.borrow_mut();
            let mut changed = s.job.is_some();
            if let Some(rx) = &events {
                while let Ok(event) = rx.try_recv() {
                    if let ServiceEvent::ServiceResolved(info) = event {
                        for ip in &info.addresses {
                            if ip.is_ipv4() {
                                let h = ip.to_string();
                                if address(&h) && !s.hosts.contains(&h) && s.hosts.len() < 100 {
                                    s.hosts.push(h);
                                    changed = true;
                                }
                            }
                        }
                    }
                }
            }
            if s.tick().is_err() {
                s.info = "客户端已退出。".into()
            }
            if changed && s.job.is_none() {
                s.show(&ui)
            }
        },
    );
    drive(ui, move |ui, k| {
        let mut s = model.borrow_mut();
        if !s.event(&k)? {
            request(json!({"op":"exit"}))?;
            return Ok(false);
        }
        s.show(ui);
        if s.screen == 1 {
            focus_field("串流主机", "text", "添加主机")?
        } else if s.job.as_ref().is_none_or(|j| j.mode != "stream") {
            request(json!({"op":"ready"}))?
        }
        Ok(true)
    })
}
