#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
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

fn run_tailscale(args: &[String]) -> Result<Output, String> {
    let ts = binary_path("tailscale");
    let mut cmd = Command::new(&ts);
    cmd.arg(format!("--socket={}", socket_arg()));
    for a in args {
        cmd.arg(a);
    }
    cmd.stdin(Stdio::null());
    cmd.output().map_err(|e| format!("无法执行 {}: {e}", ts.display()))
}

fn run_tailscale_status() -> Result<Output, String> {
    run_tailscale(&["status".to_string(), "--json".to_string()])
}

fn daemon_running() -> bool {
    match run_tailscale_status() {
        Ok(out) => out.status.success(),
        Err(_) => false,
    }
}

fn ensure_daemon(data: &Path) -> Result<(), String> {
    if daemon_running() {
        return Ok(());
    }
    let _ = fs::create_dir_all(data.join("state"));
    let tailscaled = binary_path("tailscaled");
    let mut cmd = Command::new(&tailscaled);
    cmd.arg(format!("--socket={}", socket_arg()))
        .arg(format!("--statedir={}", data.join("state").display()))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.spawn()
        .map_err(|e| format!("无法启动 {}（请以管理员/root 身份运行）: {e}", tailscaled.display()))?;

    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(8) {
        if daemon_running() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    Err("tailscaled 启动超时，请确认以管理员/root 身份运行，且目录中同时包含 tailscale 与 tailscaled".to_string())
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
}

impl NexusApp {
    fn new() -> Self {
        let mut app = Self {
            server_url: "https://headscale.hi168.com".to_string(),
            auth_key: String::new(),
            hostname: default_hostname(),
            tags: String::new(),
            accept_routes: true,
            accept_dns: true,
            status: "未连接".to_string(),
            detail: "请粘贴平台生成的接入密钥，然后点击「连接」".to_string(),
            connected: false,
            busy: false,
        };
        app.refresh_status();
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
                        self.detail = "tailscaled 尚未启动；点击「连接」将由客户端自动启动".to_string();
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
        if self.server_url.trim().is_empty() {
            self.detail = "控制服务器地址不能为空".to_string();
            return;
        }
        if self.auth_key.trim().is_empty() && !self.connected {
            self.detail = "请先粘贴接入密钥（可在云端互联「添加设备」中复制）".to_string();
            return;
        }
        self.busy = true;
        let dir = data_dir();
        if let Err(e) = self.save_config() {
            self.detail = e;
            self.busy = false;
            return;
        }
        if let Err(e) = ensure_daemon(&dir) {
            self.detail = e;
            self.busy = false;
            return;
        }
        let mut args = vec!["up".to_string(), format!("--login-server={}", self.server_url.trim())];
        if !self.auth_key.trim().is_empty() {
            args.push(format!("--auth-key={}", self.auth_key.trim()));
        }
        if !self.hostname.trim().is_empty() {
            args.push(format!("--hostname={}", self.hostname.trim()));
        }
        args.push(format!("--accept-routes={}", self.accept_routes));
        args.push(format!("--accept-dns={}", self.accept_dns));
        if !self.tags.trim().is_empty() {
            args.push(format!("--advertise-tags={}", self.tags.trim()));
        }
        match run_tailscale(&args) {
            Ok(out) if out.status.success() => {
                self.status = "已发起连接".to_string();
                self.detail = "连接请求已发送，正在等待 Headscale 确认…".to_string();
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
                            self.status = "已发起连接".to_string();
                            self.detail = "已强制重新认证并连接".to_string();
                        }
                        Ok(out2) => {
                            self.detail = format!(
                                "{}{}",
                                String::from_utf8_lossy(&out2.stdout),
                                String::from_utf8_lossy(&out2.stderr)
                            );
                        }
                        Err(e) => self.detail = e,
                    }
                } else {
                    self.detail = if err.trim().is_empty() { "连接失败".to_string() } else { err.trim().to_string() };
                }
            }
            Err(e) => self.detail = e,
        }
        std::thread::sleep(Duration::from_millis(800));
        self.busy = false;
        self.refresh_status();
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
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_space(8.0);
            ui.heading("Nexus 自建版 Tailscale");
            ui.label("通过 Headscale + WireGuard/Tailscale 安全访问云端资源（无需命令行）");
            ui.add_space(10.0);

            egui::Grid::new("config_grid")
                .num_columns(2)
                .spacing([12.0, 10.0])
                .show(ui, |ui| {
                    ui.label("控制服务器");
                    ui.add(egui::TextEdit::singleline(&mut self.server_url).desired_width(420.0));
                    ui.end_row();

                    ui.label("接入密钥");
                    ui.add(egui::TextEdit::singleline(&mut self.auth_key).password(true).desired_width(420.0).hint_text("粘贴云端互联「添加设备」生成的密钥"));
                    ui.end_row();

                    ui.label("设备主机名");
                    ui.add(egui::TextEdit::singleline(&mut self.hostname).desired_width(420.0));
                    ui.end_row();

                    ui.label("标签（可选）");
                    ui.add(egui::TextEdit::singleline(&mut self.tags).desired_width(420.0).hint_text("例如 tag:ns-6，多个用逗号分隔"));
                    ui.end_row();
                });
            ui.checkbox(&mut self.accept_routes, "接受路由（--accept-routes，访问集群网段必选）");
            ui.checkbox(&mut self.accept_dns, "使用 Headscale DNS");
            ui.add_space(8.0);

            ui.horizontal(|ui| {
                if ui.add_enabled(!self.busy, egui::Button::new("连接")).clicked() {
                    self.connect();
                }
                if ui.add_enabled(!self.busy, egui::Button::new("断开")).clicked() {
                    self.disconnect();
                }
                if ui.add_enabled(!self.busy, egui::Button::new("刷新状态")).clicked() {
                    self.refresh_status();
                }
            });
            ui.add_space(12.0);
            ui.separator();
            ui.label(format!("当前状态：{}", self.status));
            ui.add(egui::Label::new(self.detail.clone()).wrap());
            ui.add_space(8.0);
            ui.label("使用提示：");
            ui.label("1. 从 GitHub Release 下载对应平台压缩包并解压，保持 tailscale、tailscaled 与本程序在同一目录；");
            ui.label("2. 在云端互联页面点击「添加设备」，复制接入密钥粘贴到上方，或下载配置文件后拖入本窗口；");
            ui.label("3. Windows 请以管理员身份运行本程序；Linux/macOS 请使用 root/sudo 启动；");
            ui.label("4. 点击「连接」即可自动启动 tailscaled 并加入 Headscale，无需在命令行执行任何命令；");
            ui.label("5. 开源项目：https://github.com/hwua-hi168/tailscale");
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

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([760.0, 640.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Nexus Tailscale",
        options,
        Box::new(|cc| {
            configure_fonts(&cc.egui_ctx);
            Ok(Box::new(NexusApp::new()))
        }),
    )
}
