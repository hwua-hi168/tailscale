#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use eframe::egui;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Serialize, Deserialize, Clone)]
struct NexusConfig {
    version: String,
    #[serde(rename = "ServerURL")]
    server_url: String,
    #[serde(rename = "AuthKey", default)]
    auth_key: String,
    #[serde(rename = "Hostname", default)]
    hostname: String,
    #[serde(rename = "AcceptDNS", default = "yes")]
    accept_dns: bool,
    #[serde(rename = "AcceptRoutes", default = "yes")]
    accept_routes: bool,
    #[serde(rename = "AdvertiseTags", default)]
    advertise_tags: Vec<String>,
    #[serde(rename = "Enabled", default = "yes")]
    enabled: bool,
    #[serde(rename = "Locked", default)]
    locked: bool,
}

fn yes() -> bool {
    true
}

impl Default for NexusConfig {
    fn default() -> Self {
        Self {
            version: "alpha0".to_string(),
            server_url: "https://headscale.hi168.com".to_string(),
            auth_key: String::new(),
            hostname: default_hostname(),
            accept_dns: true,
            accept_routes: true,
            advertise_tags: Vec::new(),
            enabled: true,
            locked: false,
        }
    }
}

fn default_hostname() -> String {
    if let Ok(h) = std::env::var("COMPUTERNAME") {
        if !h.is_empty() {
            return h;
        }
    }
    if let Ok(h) = fs::read_to_string("/etc/hostname") {
        let h = h.trim().to_string();
        if !h.is_empty() {
            return h;
        }
    }
    std::env::var("HOSTNAME").unwrap_or_else(|_| "nexus-client".to_string())
}

fn data_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("NEXUS_TAILSCALE_DATA_DIR") {
        return PathBuf::from(dir);
    }
    #[cfg(windows)]
    {
        if let Ok(p) = std::env::var("LOCALAPPDATA") {
            return PathBuf::from(p).join("NexusTailscale");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".nexus-tailscale");
    }
    std::env::temp_dir().join("nexus-tailscale")
}

fn socket_arg() -> String {
    #[cfg(windows)]
    {
        return "\\\\.\\pipe\\nexus-tailscaled".to_string();
    }
    #[cfg(not(windows))]
    {
        std::env::temp_dir()
            .join("nexus-tailscaled.sock")
            .to_string_lossy()
            .to_string()
    }
}

fn binary_path(name: &str) -> PathBuf {
    let file = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    };
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for p in [dir.join(&file), dir.join("bin").join(&file)] {
                if p.exists() {
                    return p;
                }
            }
        }
    }
    PathBuf::from(file)
}

#[cfg(windows)]
fn hide_console_window(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn hide_console_window(_cmd: &mut Command) {}

#[cfg(windows)]
fn is_elevated() -> bool {
    #[link(name = "shell32")]
    extern "system" {
        fn IsUserAnAdmin() -> i32;
    }
    unsafe { IsUserAnAdmin() != 0 }
}

#[cfg(not(windows))]
fn is_elevated() -> bool {
    true
}

#[cfg(windows)]
fn maybe_relaunch_elevated() {
    if is_elevated() || std::env::var_os("NEXUS_TAILSCALE_NO_ELEVATE").is_some() {
        return;
    }
    if let Ok(exe) = std::env::current_exe() {
        let path = exe.to_string_lossy().replace('\'', "''");
        let script = format!("Start-Process -FilePath '{}' -Verb RunAs -ErrorAction Stop", path);
        let mut cmd = Command::new("powershell.exe");
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
        hide_console_window(&mut cmd);
        if let Ok(status) = cmd.status() {
            if status.success() {
                std::process::exit(0);
            }
        }
    }
}

#[cfg(not(windows))]
fn maybe_relaunch_elevated() {}

fn daemon_log_path() -> PathBuf {
    data_dir().join("tailscaled.log")
}

fn read_log_tail(path: &Path, max_chars: usize) -> String {
    let text = fs::read_to_string(path).unwrap_or_default();
    let trimmed = text.trim();
    if trimmed.chars().count() <= max_chars {
        trimmed.to_string()
    } else {
        let tail: String = trimmed.chars().rev().take(max_chars).collect();
        tail.chars().rev().collect()
    }
}

fn open_daemon_log(path: &Path) -> Option<fs::File> {
    if let Ok(md) = fs::metadata(path) {
        if md.len() > 512 * 1024 {
            let _ = fs::write(path, b"");
        }
    }
    fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .ok()
}

fn run_command_capture_timeout(mut cmd: Command, timeout: Duration) -> Result<Output, String> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return child.wait_with_output().map_err(|e| e.to_string()),
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("命令执行超时（{} 秒）", timeout.as_secs()));
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => return Err(e.to_string()),
        }
    }
}

fn run_command_status_timeout(mut cmd: Command, timeout: Duration) -> Result<bool, String> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(st)) => return Ok(st.success()),
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("命令执行超时（{} 秒）", timeout.as_secs()));
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => return Err(e.to_string()),
        }
    }
}

fn run_tailscale_timeout(args: &[String], timeout: Duration) -> Result<Output, String> {
    let ts = binary_path("tailscale");
    let mut cmd = Command::new(&ts);
    cmd.arg(format!("--socket={}", socket_arg()));
    for a in args {
        cmd.arg(a);
    }
    hide_console_window(&mut cmd);
    run_command_capture_timeout(cmd, timeout)
        .map_err(|e| format!("无法执行 {}：{e}", ts.display()))
}

fn run_tailscale(args: &[String]) -> Result<Output, String> {
    run_tailscale_timeout(args, Duration::from_secs(30))
}

fn run_tailscale_status() -> Result<Output, String> {
    run_tailscale_timeout(
        &["status".to_string(), "--json".to_string()],
        Duration::from_secs(4),
    )
}

fn daemon_running() -> bool {
    match run_tailscale_status() {
        Ok(out) => out.status.success(),
        Err(_) => false,
    }
}

#[cfg(windows)]
fn cleanup_stale_windows_tailscale(_tailscaled: &Path) {
    // Avoid PowerShell/WMI here: those can be slow or blocked on some machines.
    // Kill leftover bundled tailscaled processes and remove old/new Wintun PnP
    // devices directly via native Windows tools with hard timeouts.
    let mut kill = Command::new("taskkill.exe");
    kill.args(["/F", "/IM", "tailscaled.exe"]);
    hide_console_window(&mut kill);
    let _ = run_command_status_timeout(kill, Duration::from_secs(4));

    for guid in [
        r"SWD\WINTUN\{37217669-42da-4657-a55b-0d995d328250}", // old Tailscale GUID
        r"SWD\WINTUN\{a1b2c3d4-e5f6-4a7b-8c9d-0e1f2a3b4c5d}", // Nexus-specific GUID
    ] {
        let mut remove = Command::new("pnputil.exe");
        remove.args(["/remove-device", guid]);
        hide_console_window(&mut remove);
        let _ = run_command_status_timeout(remove, Duration::from_secs(4));
    }
}

#[cfg(not(windows))]
fn cleanup_stale_windows_tailscale(_tailscaled: &Path) {}

#[cfg(windows)]
fn ensure_windows_firewall_rules(tailscaled: &Path) {
    let marker = data_dir().join("firewall_program.txt");
    let exe_str = tailscaled.to_string_lossy().to_string();
    if fs::read_to_string(&marker)
        .map(|s| s.trim() == exe_str)
        .unwrap_or(false)
    {
        return;
    }
    let exe = exe_str.replace('"', "");
    let script = format!(
        concat!(
            "netsh advfirewall firewall delete rule name=\"NexusTailscale-Tailscaled-In\" >nul 2>&1 & ",
            "netsh advfirewall firewall delete rule name=\"NexusTailscale-Tailscaled-Out\" >nul 2>&1 & ",
            "netsh advfirewall firewall delete rule name=\"NexusTailscale-UDP41641-In\" >nul 2>&1 & ",
            "netsh advfirewall firewall add rule name=\"NexusTailscale-Tailscaled-In\" dir=in action=allow program=\"{exe}\" enable=yes profile=any >nul & ",
            "netsh advfirewall firewall add rule name=\"NexusTailscale-Tailscaled-Out\" dir=out action=allow program=\"{exe}\" enable=yes profile=any >nul & ",
            "netsh advfirewall firewall add rule name=\"NexusTailscale-UDP41641-In\" dir=in action=allow protocol=UDP localport=41641 enable=yes profile=any >nul"
        ),
        exe = exe
    );
    let mut cmd = Command::new("cmd.exe");
    cmd.args(["/C", &script]);
    hide_console_window(&mut cmd);
    if let Ok(true) = run_command_status_timeout(cmd, Duration::from_secs(8)) {
        let _ = fs::write(&marker, exe_str);
    }
}

#[cfg(not(windows))]
fn ensure_windows_firewall_rules(_tailscaled: &Path) {}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars).collect();
        out.push('…');
        out
    }
}

fn first_error_line(log: &str) -> String {
    for line in log.lines() {
        let l = line.trim();
        if l.is_empty() {
            continue;
        }
        let low = l.to_lowercase();
        if low.contains("error")
            || low.contains("fatal")
            || low.contains("failed")
            || low.contains("gave up")
            || low.contains("giving up")
        {
            return truncate_chars(l, 220);
        }
    }
    truncate_chars(log.trim(), 220)
}

fn friendly_daemon_error(log: &str) -> String {
    let low = log.to_lowercase();
    if low.contains("stub device creation")
        || low.contains("0x800700b7")
        || low.contains("cannot create a file when that file already exists")
        || low.contains("文件已存在")
    {
        "检测到残留的 Tailscale 虚拟网卡且无法自动移除。请重启电脑后重试，或到「设备管理器 → 网络适配器」卸载 Tailscale 后重试。".to_string()
    } else if low.contains("requires wintun.dll") {
        "缺少 wintun.dll：请将压缩包完整解压，并确保 wintun.dll 与 tailscaled.exe 位于同一目录。".to_string()
    } else if low.contains("access is denied")
        || low.contains("拒绝访问")
        || low.contains("requires administrator")
    {
        "tailscaled 需要管理员权限：请在 UAC 弹窗中点击「是」，或右键「以管理员身份运行」。".to_string()
    } else if low.contains("safesocket.listen") {
        format!("tailscaled 无法监听本地通信管道：{}", first_error_line(log))
    } else if low.contains("error")
        || low.contains("fatal")
        || low.contains("failed")
        || low.contains("wintun")
    {
        format!(
            "tailscaled 启动失败：{}\n日志：%LOCALAPPDATA%\\NexusTailscale\\tailscaled.log",
            first_error_line(log)
        )
    } else {
        "tailscaled 启动超时。请确认已以管理员身份运行，且 tailscale.exe、tailscaled.exe、wintun.dll 在同一目录。".to_string()
    }
}

fn ensure_daemon(data: &Path) -> Result<(), String> {
    if daemon_running() {
        return Ok(());
    }
    let _ = fs::create_dir_all(data.join("state"));
    let tailscaled = binary_path("tailscaled");
    #[cfg(windows)]
    {
        let dll = tailscaled.with_file_name("wintun.dll");
        if !dll.exists() && !Path::new(r"C:\Windows\System32\wintun.dll").exists() {
            return Err(format!(
                "缺少 wintun.dll：请确认 {} 与程序位于同一目录（Release 压缩包已包含）",
                dll.display()
            ));
        }
    }
    let logpath = data.join("tailscaled.log");
    let _ = fs::write(&logpath, b"");
    #[cfg(windows)]
    {
        // Kill leftover tailscaled processes from this bundle and remove stale
        // Tailscale/Wintun adapters before starting a new daemon. This recovers
        // from the common "stub device creation: file already exists" error.
        cleanup_stale_windows_tailscale(&tailscaled);
        ensure_windows_firewall_rules(&tailscaled);
    }
    let mut cmd = Command::new(&tailscaled);
    cmd.arg(format!("--socket={}", socket_arg()))
        .arg(format!("--statedir={}", data.join("state").display()))
        .stdin(Stdio::null());
    #[cfg(windows)]
    {
        // Custom named pipes are only accepted by tailscaled on Windows when
        // explicitly started in dev mode; without this flag tailscaled exits
        // immediately with "--socket ... is not under ProtectedPrefix".
        cmd.arg("--windows-mode=dev");
    }
    if let Some(logfile) = open_daemon_log(&logpath) {
        match logfile.try_clone() {
            Ok(outfile) => {
                cmd.stdout(Stdio::from(outfile));
                cmd.stderr(Stdio::from(logfile));
            }
            Err(_) => {
                cmd.stdout(Stdio::null());
                cmd.stderr(Stdio::null());
            }
        }
    } else {
        cmd.stdout(Stdio::null());
        cmd.stderr(Stdio::null());
    }
    hide_console_window(&mut cmd);
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("无法启动 {}（请以管理员/root 身份运行）: {e}", tailscaled.display()))?;

    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(12) {
        if daemon_running() {
            return Ok(());
        }
        if let Ok(Some(_)) = child.try_wait() {
            break;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    let _ = child.kill();
    let _ = child.wait();
    #[cfg(windows)]
    cleanup_stale_windows_tailscale(&tailscaled);
    let tail = read_log_tail(&logpath, 4000);
    Err(friendly_daemon_error(&tail))
}

enum ConnectMsg {
    Progress(String),
    Done(Result<String, String>),
}

fn do_connect(
    tx: &mpsc::Sender<ConnectMsg>,
    server_url: String,
    auth_key: String,
    hostname: String,
    tags: String,
    accept_routes: bool,
    accept_dns: bool,
) -> Result<String, String> {
    let progress = |msg: &str| {
        let _ = tx.send(ConnectMsg::Progress(msg.to_string()));
    };
    let dir = data_dir();
    progress("正在清理旧进程并启动 tailscaled…");
    let mut daemon_result = ensure_daemon(&dir);
    #[cfg(windows)]
    {
        let retry = match &daemon_result {
            Err(e) => e.contains("残留") || e.contains("超时"),
            Ok(()) => false,
        };
        if retry {
            progress("首次启动失败，正在自动清理并重试启动 tailscaled…");
            daemon_result = ensure_daemon(&dir);
        }
    }
    daemon_result?;
    progress("tailscaled 已启动，正在连接 Headscale…");
    let mut args = vec![
        "up".to_string(),
        format!("--login-server={}", server_url.trim()),
    ];
    if !auth_key.trim().is_empty() {
        args.push(format!("--auth-key={}", auth_key.trim()));
    }
    if !hostname.trim().is_empty() {
        args.push(format!("--hostname={}", hostname.trim()));
    }
    args.push(format!("--accept-routes={accept_routes}"));
    args.push(format!("--accept-dns={accept_dns}"));
    if !tags.trim().is_empty() {
        args.push(format!("--advertise-tags={}", tags.trim()));
    }
    let clean_error = |raw: &str| -> String {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            "连接失败".to_string()
        } else {
            truncate_chars(trimmed, 500)
        }
    };
    match run_tailscale(&args) {
        Ok(out) if out.status.success() => {
            std::thread::sleep(Duration::from_millis(800));
            Ok("连接请求已发送，正在等待 Headscale 确认…".to_string())
        }
        Ok(out) => {
            let err = format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            if err.contains("force-reauth") || err.contains("without --force-reauth") {
                let mut retry = args.clone();
                retry.push("--force-reauth".to_string());
                match run_tailscale(&retry) {
                    Ok(out2) if out2.status.success() => {
                        std::thread::sleep(Duration::from_millis(800));
                        Ok("已强制重新认证并连接".to_string())
                    }
                    Ok(out2) => Err(clean_error(&format!(
                        "{}{}",
                        String::from_utf8_lossy(&out2.stdout),
                        String::from_utf8_lossy(&out2.stderr)
                    ))),
                    Err(e) => Err(e),
                }
            } else {
                Err(clean_error(&err))
            }
        }
        Err(e) => Err(e),
    }
}

struct NexusApp {
    server_url: String,
    auth_key: String,
    hostname: String,
    tags: String,
    accept_routes: bool,
    accept_dns: bool,
    status: String,
    detail: String,
    connected: bool,
    busy: bool,
    elevated: bool,
    connect_rx: Option<Receiver<ConnectMsg>>,
    connect_started: Option<Instant>,
}

impl NexusApp {
    fn new() -> Self {
        let elevated = is_elevated();
        let mut app = Self {
            server_url: "https://headscale.hi168.com".to_string(),
            auth_key: String::new(),
            hostname: default_hostname(),
            tags: String::new(),
            accept_routes: true,
            accept_dns: true,
            status: if elevated { "未连接".to_string() } else { "需要管理员权限".to_string() },
            detail: if elevated {
                "请粘贴平台生成的接入密钥，然后点击「连接」".to_string()
            } else {
                "Tailscale TUN 需要管理员权限：请右键「以管理员身份运行」本程序，或在 UAC 弹窗中允许提权".to_string()
            },
            connected: false,
            busy: false,
            elevated,
            connect_rx: None,
            connect_started: None,
        };
        if elevated {
            app.refresh_status();
        }
        app
    }

    fn load_config(&mut self, path: &Path) -> Result<(), String> {
        let data = fs::read_to_string(path).map_err(|e| format!("读取配置失败: {e}"))?;
        let cfg: NexusConfig = serde_json::from_str(&data).map_err(|e| format!("配置格式错误: {e}"))?;
        if !cfg.server_url.trim().is_empty() {
            self.server_url = cfg.server_url;
        }
        if !cfg.auth_key.trim().is_empty() {
            self.auth_key = cfg.auth_key;
        }
        if !cfg.hostname.trim().is_empty() {
            self.hostname = cfg.hostname;
        }
        if !cfg.advertise_tags.is_empty() {
            self.tags = cfg.advertise_tags.join(",");
        }
        self.accept_routes = cfg.accept_routes;
        self.accept_dns = cfg.accept_dns;
        Ok(())
    }

    fn save_config(&self) -> Result<PathBuf, String> {
        let dir = data_dir();
        fs::create_dir_all(&dir).map_err(|e| format!("创建目录失败: {e}"))?;
        let tags = self
            .tags
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>();
        let cfg = NexusConfig {
            version: "alpha0".to_string(),
            server_url: self.server_url.trim().to_string(),
            auth_key: self.auth_key.trim().to_string(),
            hostname: self.hostname.trim().to_string(),
            accept_dns: self.accept_dns,
            accept_routes: self.accept_routes,
            advertise_tags: tags,
            enabled: true,
            locked: false,
        };
        let path = dir.join("nexus-tailscale.json");
        let body = serde_json::to_string_pretty(&cfg).map_err(|e| e.to_string())?;
        fs::write(&path, body).map_err(|e| format!("写入配置失败: {e}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
        }
        Ok(path)
    }

    fn refresh_status(&mut self) {
        let _ = self.save_config();
        match run_tailscale_status() {
            Ok(out) => {
                if !out.status.success() {
                    let err = String::from_utf8_lossy(&out.stderr);
                    let msg = err.trim();
                    if msg.contains("failed to connect") || msg.contains("dial") || msg.contains("Cannot connect") {
                        self.connected = false;
                        self.status = "未启动".to_string();
                        let log_tail = read_log_tail(&daemon_log_path(), 4000);
                        let low = log_tail.to_lowercase();
                        self.detail = if log_tail.is_empty()
                            || (!low.contains("error")
                                && !low.contains("fatal")
                                && !low.contains("failed")
                                && !low.contains("wintun")
                                && !low.contains("rejected"))
                        {
                            "tailscaled 尚未启动；点击「连接」将由客户端自动启动".to_string()
                        } else {
                            friendly_daemon_error(&log_tail)
                        };
                    } else {
                        self.connected = false;
                        self.status = "未连接".to_string();
                        self.detail = if msg.is_empty() { "请点击「连接」".to_string() } else { msg.to_string() };
                    }
                    return;
                }
                let text = String::from_utf8_lossy(&out.stdout);
                match serde_json::from_str::<Value>(&text) {
                    Ok(v) => {
                        let backend = v["BackendState"].as_str().unwrap_or("Unknown");
                        let self_node = &v["Self"];
                        let ips = self_node["TailscaleIPs"]
                            .as_array()
                            .map(|a| a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(", "))
                            .unwrap_or_default();
                        let peers = v["Peer"].as_object().map(|m| m.len()).unwrap_or(0);
                        self.connected = backend == "Running";
                        let state_cn = match backend {
                            "Running" => "已连接",
                            "Starting" => "正在连接",
                            "Stopped" => "已停止",
                            "NeedsLogin" => "等待登录",
                            "NoState" => "未初始化",
                            other => other,
                        };
                        self.status = state_cn.to_string();
                        self.detail = format!(
                            "状态: {}  |  Tailscale IP: {}  |  节点数: {}",
                            backend,
                            if ips.is_empty() { "-" } else { &ips },
                            peers
                        );
                    }
                    Err(_) => {
                        self.detail = text.trim().to_string();
                    }
                }
            }
            Err(e) => {
                self.connected = false;
                self.status = "未启动".to_string();
                self.detail = e;
            }
        }
    }

    fn connect(&mut self) {
        if self.busy {
            return;
        }
        if !self.elevated {
            self.status = "需要管理员权限".to_string();
            self.detail = "Tailscale TUN 需要管理员权限：请关闭本程序后右键「以管理员身份运行」，或在 UAC 弹窗中允许提权".to_string();
            return;
        }
        if self.server_url.trim().is_empty() {
            self.detail = "控制服务器地址不能为空".to_string();
            return;
        }
        if self.auth_key.trim().is_empty() && !self.connected {
            self.detail = "请先粘贴接入密钥（可在云端互联「添加设备」中复制）".to_string();
            return;
        }
        if let Err(e) = self.save_config() {
            self.detail = e;
            return;
        }
        self.busy = true;
        self.connect_started = Some(Instant::now());
        self.status = "连接中…".to_string();
        self.detail = "正在清理旧网络环境、启动 tailscaled 并连接 Headscale，请稍候…".to_string();
        let (tx, rx) = mpsc::channel();
        self.connect_rx = Some(rx);
        let server_url = self.server_url.trim().to_string();
        let auth_key = self.auth_key.trim().to_string();
        let hostname = self.hostname.trim().to_string();
        let tags = self.tags.trim().to_string();
        let accept_routes = self.accept_routes;
        let accept_dns = self.accept_dns;
        std::thread::spawn(move || {
            let res = do_connect(&tx, server_url, auth_key, hostname, tags, accept_routes, accept_dns);
            let _ = tx.send(ConnectMsg::Done(res));
        });
    }

    fn disconnect(&mut self) {
        self.busy = true;
        match run_tailscale(&["down".to_string()]) {
            Ok(out) if out.status.success() => {
                self.status = "已断开".to_string();
                self.detail = "已断开 Tailscale 连接".to_string();
            }
            Ok(out) => {
                self.detail = format!(
                    "{}{}",
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                );
            }
            Err(e) => self.detail = e,
        }
        self.busy = false;
        self.refresh_status();
    }
}

impl eframe::App for NexusApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.busy {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        if self.busy && self.connect_rx.is_some() {
            if let Some(started) = self.connect_started {
                if started.elapsed() > Duration::from_secs(60) {
                    self.connect_rx = None;
                    self.busy = false;
                    self.connect_started = None;
                    self.status = "连接超时".to_string();
                    self.detail = "连接操作超过 60 秒已取消。请确认已允许管理员权限、未被杀毒/防火墙拦截，并查看 %LOCALAPPDATA%\\NexusTailscale\\tailscaled.log".to_string();
                }
            }
        }
        if self.connect_rx.is_some() {
            let mut done: Option<Result<String, String>> = None;
            if let Some(rx) = &self.connect_rx {
                loop {
                    match rx.try_recv() {
                        Ok(ConnectMsg::Progress(msg)) => {
                            self.detail = msg;
                        }
                        Ok(ConnectMsg::Done(res)) => {
                            done = Some(res);
                            break;
                        }
                        Err(TryRecvError::Empty) => break,
                        Err(TryRecvError::Disconnected) => {
                            done = Some(Err("连接线程异常退出，请重试".to_string()));
                            break;
                        }
                    }
                }
            }
            if let Some(res) = done {
                self.connect_rx = None;
                self.busy = false;
                self.connect_started = None;
                match res {
                    Ok(msg) => {
                        self.status = "已发起连接".to_string();
                        self.detail = msg;
                        self.refresh_status();
                    }
                    Err(e) => {
                        self.status = "未连接".to_string();
                        self.detail = e;
                    }
                }
            }
        }
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if let Some(path) = dropped.first() {
            match self.load_config(path) {
                Ok(()) => {
                    self.status = "已导入配置".to_string();
                    self.detail = format!("已从 {} 导入配置，点击「连接」开始组网", path.display());
                }
                Err(e) => self.detail = e,
            }
        }
        let panel_frame = egui::Frame::default()
            .fill(egui::Color32::from_rgb(245, 247, 251))
            .inner_margin(egui::Margin::symmetric(24.0, 20.0));
        egui::CentralPanel::default().frame(panel_frame).show(ctx, |ui| {
            ui.label(
                egui::RichText::new("Nexus 自建版 Tailscale")
                    .size(24.0)
                    .strong()
                    .color(egui::Color32::from_rgb(15, 23, 42)),
            );
            ui.label(
                egui::RichText::new("通过 Headscale + WireGuard/Tailscale 安全访问云端资源")
                    .color(egui::Color32::from_rgb(100, 116, 139)),
            );
            ui.add_space(14.0);

            egui::Frame::group(ui.style())
                .fill(egui::Color32::WHITE)
                .stroke(egui::Stroke::new(
                    1.0_f32,
                    egui::Color32::from_rgb(226, 232, 240),
                ))
                .rounding(egui::Rounding::same(12.0))
                .inner_margin(egui::Margin::symmetric(18.0, 16.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    egui::Grid::new("config_grid")
                        .num_columns(2)
                        .spacing([16.0, 12.0])
                        .show(ui, |ui| {
                            ui.label(egui::RichText::new("控制服务器").strong());
                            ui.add(
                                egui::TextEdit::singleline(&mut self.server_url)
                                    .desired_width(520.0),
                            );
                            ui.end_row();

                            ui.label(egui::RichText::new("接入密钥").strong());
                            ui.add(
                                egui::TextEdit::singleline(&mut self.auth_key)
                                    .password(true)
                                    .desired_width(520.0)
                                    .hint_text("粘贴云端互联「添加设备」生成的密钥"),
                            );
                            ui.end_row();

                            ui.label(egui::RichText::new("设备主机名").strong());
                            ui.add(
                                egui::TextEdit::singleline(&mut self.hostname)
                                    .desired_width(520.0),
                            );
                            ui.end_row();

                            ui.label(egui::RichText::new("标签（可选）").strong());
                            ui.add(
                                egui::TextEdit::singleline(&mut self.tags)
                                    .desired_width(520.0)
                                    .hint_text("例如 tag:ns-6，多个用逗号分隔"),
                            );
                            ui.end_row();
                        });
                    ui.add_space(4.0);
                    ui.checkbox(
                        &mut self.accept_routes,
                        "接受路由（--accept-routes，访问集群网段必选）",
                    );
                    ui.checkbox(&mut self.accept_dns, "使用 Headscale DNS");
                });

            ui.add_space(14.0);
            ui.horizontal(|ui| {
                let connect_label = if self.busy { "连接中…" } else { "连接" };
                let connect_btn = egui::Button::new(
                    egui::RichText::new(connect_label)
                        .strong()
                        .color(egui::Color32::WHITE),
                )
                .fill(if self.busy {
                    egui::Color32::from_rgb(148, 163, 184)
                } else {
                    egui::Color32::from_rgb(37, 99, 235)
                })
                .min_size(egui::vec2(112.0, 34.0));
                if ui.add_enabled(!self.busy, connect_btn).clicked() {
                    self.connect();
                }
                let disconnect_btn = egui::Button::new("断开").min_size(egui::vec2(84.0, 34.0));
                if ui.add_enabled(!self.busy, disconnect_btn).clicked() {
                    self.disconnect();
                }
                let refresh_btn = egui::Button::new("刷新状态").min_size(egui::vec2(96.0, 34.0));
                if ui.add_enabled(!self.busy, refresh_btn).clicked() {
                    self.refresh_status();
                }
                if self.busy {
                    ui.spinner();
                }
            });
            ui.add_space(14.0);

            let (status_color, status_bg, status_border) = if self.busy {
                (
                    egui::Color32::from_rgb(29, 78, 216),
                    egui::Color32::from_rgb(239, 246, 255),
                    egui::Color32::from_rgb(191, 219, 254),
                )
            } else if self.connected {
                (
                    egui::Color32::from_rgb(21, 128, 61),
                    egui::Color32::from_rgb(240, 253, 244),
                    egui::Color32::from_rgb(187, 247, 208),
                )
            } else {
                (
                    egui::Color32::from_rgb(71, 85, 105),
                    egui::Color32::from_rgb(248, 250, 252),
                    egui::Color32::from_rgb(226, 232, 240),
                )
            };
            egui::Frame::group(ui.style())
                .fill(status_bg)
                .stroke(egui::Stroke::new(1.0_f32, status_border))
                .rounding(egui::Rounding::same(12.0))
                .inner_margin(egui::Margin::symmetric(18.0, 14.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(format!("当前状态：{}", self.status))
                                .strong()
                                .size(16.0)
                                .color(status_color),
                        );
                        if self.busy {
                            ui.spinner();
                            if let Some(started) = self.connect_started {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "已等待 {} 秒",
                                        started.elapsed().as_secs()
                                    ))
                                    .color(egui::Color32::from_rgb(100, 116, 139)),
                                );
                            }
                        }
                    });
                    ui.add_space(4.0);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(self.detail.clone())
                                .color(egui::Color32::from_rgb(51, 65, 85)),
                        )
                        .wrap(),
                    );
                });

            ui.add_space(10.0);
            egui::CollapsingHeader::new(egui::RichText::new("使用说明").strong())
                .default_open(false)
                .show(ui, |ui| {
                    ui.label("1. 完整解压压缩包，保持 tailscale、tailscaled（Windows 还需 wintun.dll）与本程序在同一目录；");
                    ui.label("2. 在云端互联页面点击「添加设备」，复制接入密钥粘贴到上方，或下载配置文件后拖入本窗口；");
                    ui.label("3. Windows 会自动请求管理员权限；Linux/macOS 请使用 root/sudo 启动；");
                    ui.label("4. 点击「连接」即可自动启动 tailscaled 并加入 Headscale，无需在命令行执行任何命令；");
                    ui.hyperlink_to(
                        "5. 开源项目：https://github.com/hwua-hi168/tailscale",
                        "https://github.com/hwua-hi168/tailscale",
                    );
                });
        });
    }
}

fn configure_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    // Bundle an open-source CJK fallback font so Chinese UI text does not
    // render as tofu boxes on Windows/macOS/Linux without system CJK fonts.
    fonts.font_data.insert(
        "nexus_cjk".to_owned(),
        egui::FontData::from_static(include_bytes!("../assets/DroidSansFallbackFull.ttf")),
    );
    fonts
        .families
        .entry(egui::FontFamily::Proportional)
        .or_default()
        .push("nexus_cjk".to_owned());
    fonts
        .families
        .entry(egui::FontFamily::Monospace)
        .or_default()
        .push("nexus_cjk".to_owned());
    ctx.set_fonts(fonts);
}

fn configure_style(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(10.0, 8.0);
    style.spacing.button_padding = egui::vec2(14.0, 6.0);
    style.visuals = egui::Visuals::light();
    style.visuals.panel_fill = egui::Color32::from_rgb(245, 247, 251);
    style.visuals.window_fill = egui::Color32::WHITE;
    style.visuals.extreme_bg_color = egui::Color32::from_rgb(248, 250, 252);
    style.visuals.faint_bg_color = egui::Color32::from_rgb(248, 250, 252);
    style.visuals.override_text_color = Some(egui::Color32::from_rgb(30, 41, 59));
    style.visuals.selection.bg_fill = egui::Color32::from_rgb(37, 99, 235);
    style.visuals.hyperlink_color = egui::Color32::from_rgb(37, 99, 235);
    let rounding = egui::Rounding::same(8.0);
    style.visuals.widgets.inactive.rounding = rounding;
    style.visuals.widgets.hovered.rounding = rounding;
    style.visuals.widgets.active.rounding = rounding;
    style.visuals.widgets.open.rounding = rounding;
    ctx.set_style(style);
}

fn main() -> eframe::Result<()> {
    maybe_relaunch_elevated();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([840.0, 640.0])
            .with_min_inner_size([720.0, 520.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Nexus Tailscale",
        options,
        Box::new(|cc| {
            configure_fonts(&cc.egui_ctx);
            configure_style(&cc.egui_ctx);
            Ok(Box::new(NexusApp::new()))
        }),
    )
}
