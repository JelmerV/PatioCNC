//! Update check: asks GitHub for the latest release and, when it is newer than this build,
//! offers to download it. An AppImage can replace itself; other builds open the release page.
//! Nothing is contacted unless the user chooses "Check for updates" (or turns on the startup check).
use crate::app::Chrome;
use crate::icons::Icon;
use crate::jobs::{Job, Poll};
use crate::panels::dlg_button;
use eframe::egui;
use patiocnc_core::i18n::{tr, tr_f};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// This fork's repository: its releases are the only ones checked (never upstream's).
pub const REPO: &str = "JelmerV/PatioCNC";
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

/// Release notes (GitHub markdown) as plain text: headings without their #, bullets as •, no ** or `, links as their text, and the text of a
/// collapsed section without its tags.
fn plain_notes(md: &str) -> String {
    let mut out = Vec::new();
    for line in md.lines() {
        let t = line.trim_end();
        if matches!(t, "<details>" | "</details>") {
            continue;
        }
        let t = t
            .strip_prefix("<summary>")
            .and_then(|t| t.strip_suffix("</summary>"))
            .unwrap_or(t);
        let t = if t.starts_with('#') {
            t.trim_start_matches('#').trim_start()
        } else {
            t
        };
        let t = match t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) {
            Some(r) => format!("\u{2022} {r}"),
            None => t.to_string(),
        };
        let mut t = t.replace("**", "").replace('`', "");
        // [text](url) -> text
        while let (Some(a), Some(b)) = (t.find('['), t.find("](")) {
            if b < a {
                break;
            }
            let Some(c) = t[b..].find(')') else { break };
            let text = t[a + 1..b].to_string();
            t.replace_range(a..b + c + 1, &text);
        }
        out.push(t);
    }
    out.join("\n")
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    pub page: String,
    pub notes: String,
    /// Download for this platform: (file name, url).
    pub asset: Option<(String, String)>,
}

pub enum Status {
    Idle,
    Checking,
    UpToDate,
    NoReleases,
    Available(Release),
    Downloading(Release),
    Installed(Release),
    Failed(String),
}

enum Msg {
    Checked(Result<Option<Release>, String>),
    Downloaded(Result<(), String>),
}

pub struct Updater {
    pub status: Status,
    pub open: bool,
    pub auto: bool,
    job: Option<Job<Msg>>,
    /// Startup check: stay quiet unless there is something to show.
    silent: bool,
}

impl Updater {
    pub fn new() -> Self {
        Updater {
            status: Status::Idle,
            open: false,
            auto: load_auto(),
            job: None,
            silent: false,
        }
    }

    pub fn check(&mut self, ctx: &egui::Context, silent: bool) {
        if matches!(self.status, Status::Checking | Status::Downloading(_)) {
            return;
        }
        self.status = Status::Checking;
        self.silent = silent;
        self.job = Some(Job::spawn(ctx, "update-check", || {
            Msg::Checked(fetch_latest())
        }));
    }

    fn download(&mut self, ctx: &egui::Context, r: Release) {
        let Some((_, url)) = r.asset.clone() else {
            return;
        };
        let Some(target) = self_update_target() else {
            return;
        };
        self.status = Status::Downloading(r);
        self.job = Some(Job::spawn(ctx, "update-download", move || {
            Msg::Downloaded(install(&url, &target))
        }));
    }

    pub fn poll(&mut self) {
        let Some(job) = &self.job else { return };
        match job.poll() {
            Poll::Ready(Msg::Checked(res)) => {
                self.job = None;
                self.status = match res {
                    Ok(None) => Status::NoReleases,
                    Ok(Some(r)) if is_newer(&r.version, CURRENT) => {
                        self.open = true;
                        Status::Available(r)
                    }
                    Ok(Some(_)) => Status::UpToDate,
                    Err(e) => {
                        if !self.silent {
                            self.open = true;
                        }
                        Status::Failed(e)
                    }
                };
            }
            Poll::Ready(Msg::Downloaded(res)) => {
                self.job = None;
                let rel = match std::mem::replace(&mut self.status, Status::Idle) {
                    Status::Downloading(r) => Some(r),
                    _ => None,
                };
                self.status = match (res, rel) {
                    (Ok(()), Some(r)) => Status::Installed(r),
                    (Err(e), _) => Status::Failed(e),
                    _ => Status::Idle,
                };
            }
            Poll::Running => {}
            Poll::Lost => {
                self.job = None;
                self.status = Status::Failed(tr("The update check stopped unexpectedly.").into());
            }
        }
    }
}

// ---------------------------------------------------------------------------- settings

fn load_auto() -> bool {
    crate::prefs::load().update_check
}

fn save_auto(on: bool) {
    crate::prefs::modify(|s| s.update_check = on);
}

// ---------------------------------------------------------------------------- network

fn agent(read_secs: u64) -> Result<ureq::Agent, String> {
    let tls = native_tls::TlsConnector::new()
        .map_err(|e| tr_f("TLS is not available: {e}", &[("e", &e)]))?;
    Ok(ureq::AgentBuilder::new()
        .tls_connector(Arc::new(tls))
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(read_secs))
        .user_agent(&format!("PatioCNC/{CURRENT}"))
        .build())
}

fn fetch_latest() -> Result<Option<Release>, String> {
    let url = std::env::var("PATIOCNC_UPDATE_URL").unwrap_or_else(|_| latest_url());
    match agent(20)?
        .get(&url)
        .set("Accept", "application/vnd.github+json")
        .call()
    {
        Ok(resp) => {
            let body = resp
                .into_string()
                .map_err(|e| tr_f("Could not read the answer: {e}", &[("e", &e)]))?;
            parse_release(&body).map(Some)
        }
        Err(ureq::Error::Status(404, _)) => Ok(None),
        Err(ureq::Error::Status(403, _)) | Err(ureq::Error::Status(429, _)) => {
            Err(tr("GitHub is limiting requests right now. Try again later.").into())
        }
        Err(ureq::Error::Status(c, _)) => {
            Err(tr_f("GitHub answered with an error ({c}).", &[("c", &c)]))
        }
        Err(e) => Err(tr_f("Could not reach GitHub: {e}", &[("e", &e)])),
    }
}

/// Where GitHub answers with this repository's latest release.
fn latest_url() -> String {
    format!("https://api.github.com/repos/{REPO}/releases/latest")
}

/// Path of the running AppImage, when this is one (the only build that can replace itself).
fn self_update_target() -> Option<PathBuf> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .filter(|p| p.is_file())
}

pub fn can_self_update(r: &Release) -> bool {
    self_update_target().is_some()
        && r.asset
            .as_ref()
            .is_some_and(|(n, _)| n.ends_with(".AppImage"))
}

fn install(url: &str, target: &std::path::Path) -> Result<(), String> {
    use std::io::Read;
    let resp = agent(120)?
        .get(url)
        .call()
        .map_err(|e| tr_f("Download failed: {e}", &[("e", &e)]))?;
    enum ErrKind {
        Io(std::io::Error),
        Msg(String),
    }
    impl From<std::io::Error> for ErrKind {
        fn from(e: std::io::Error) -> Self {
            Self::Io(e)
        }
    }
    patiocnc_core::persist::write_atomic_with(target, |f| -> Result<(), ErrKind> {
        let n = std::io::copy(&mut resp.into_reader().take(500 * 1024 * 1024), f)
            .map_err(|e| ErrKind::Msg(tr_f("Download failed: {e}", &[("e", &e)])))?;
        if n < 1024 * 1024 {
            return Err(ErrKind::Msg(
                tr("The downloaded file is too small to be the app.").into(),
            ));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            f.set_permissions(std::fs::Permissions::from_mode(0o755))?;
        }
        Ok(())
    })
    .map_err(|e| match e {
        ErrKind::Msg(m) => m,
        ErrKind::Io(e) => tr_f("Could not replace the AppImage: {e}", &[("e", &e)]),
    })
}

// ---------------------------------------------------------------------------- pure helpers

fn version_parts(s: &str) -> Vec<u64> {
    s.trim()
        .trim_start_matches(['v', 'V'])
        .split(['.', '-', '+'])
        .map_while(|p| p.parse::<u64>().ok())
        .collect()
}

/// True when `a` is a higher version than `b` ("v0.2.0" > "0.1.9").
pub fn is_newer(a: &str, b: &str) -> bool {
    let (mut x, mut y) = (version_parts(a), version_parts(b));
    let n = x.len().max(y.len());
    x.resize(n, 0);
    y.resize(n, 0);
    x > y
}

pub fn pick_asset(assets: &[(String, String)], os: &str) -> Option<(String, String)> {
    let suffixes: &[&str] = match os {
        "windows" => &[".msi", ".exe", ".zip"],
        "macos" => &[".dmg", ".zip"],
        _ => &[".AppImage"],
    };
    suffixes
        .iter()
        .find_map(|s| {
            assets
                .iter()
                .find(|(n, _)| n.to_lowercase().ends_with(&s.to_lowercase()))
        })
        .cloned()
}

pub fn parse_release(json: &str) -> Result<Release, String> {
    let v: serde_json::Value = serde_json::from_str(json)
        .map_err(|_| tr("GitHub sent an answer I could not read.").to_string())?;
    let tag = v
        .get("tag_name")
        .and_then(|t| t.as_str())
        .ok_or(tr("The latest release has no version tag."))?;
    let assets: Vec<(String, String)> = v
        .get("assets")
        .and_then(|a| a.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| {
                    Some((
                        x.get("name")?.as_str()?.to_string(),
                        x.get("browser_download_url")?.as_str()?.to_string(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(Release {
        version: tag.trim_start_matches(['v', 'V']).to_string(),
        page: v
            .get("html_url")
            .and_then(|u| u.as_str())
            .map(String::from)
            .unwrap_or_else(|| format!("https://github.com/{REPO}/releases")),
        notes: v
            .get("body")
            .and_then(|b| b.as_str())
            .unwrap_or("")
            .trim()
            .to_string(),
        asset: pick_asset(&assets, std::env::consts::OS),
    })
}

// ---------------------------------------------------------------------------- window

pub fn window(ctx: &egui::Context, chrome: &mut Chrome) {
    let accent = chrome.theme.accent();
    let up = &mut chrome.updater;
    if !up.open {
        return;
    }
    let (mut do_check, mut do_download, mut close) = (false, None::<Release>, false);
    let mut auto = up.auto;
    egui::Window::new("Check for updates")
        .frame(crate::csd::dialog_frame(ctx))
        .constrain_to(crate::csd::dialog_bounds(ctx))
        .title_bar(false)
        .collapsible(false)
        .movable(false)
        .resizable(false)
        .pivot(egui::Align2::CENTER_CENTER)
        .current_pos(crate::csd::spot(
            ctx,
            "Check for updates",
            ctx.content_rect().center(),
        ))
        .show(
            ctx,
            crate::csd::trapped(|ui| {
                ui.set_width(crate::csd::dialog_w(420.0));
                if crate::csd::dialog_header(ui, tr("Check for updates"), true) {
                    close = true;
                }
                crate::csd::scroll(ui, 96.0, |ui| {
                    ui.label(tr_f("You are using PatioCNC {v}.", &[("v", &CURRENT)]));
                    ui.add_space(6.0);
                    match &up.status {
                        Status::Idle => {
                            ui.weak(tr("Not checked yet."));
                        }
                        Status::Checking => {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(tr("Checking for updates…"));
                            });
                        }
                        Status::UpToDate => {
                            ui.label(tr("You have the latest version."));
                        }
                        Status::NoReleases => {
                            ui.label(tr("No releases have been published yet."));
                        }
                        Status::Failed(e) => {
                            crate::msg::line(ui, crate::app::Level::Error, e.as_str());
                        }
                        Status::Downloading(r) => {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(tr_f("Downloading {v}…", &[("v", &r.version)]));
                            });
                        }
                        Status::Installed(r) => {
                            ui.label(tr_f(
                                "Version {v} is installed. Restart PatioCNC to use it.",
                                &[("v", &r.version)],
                            ));
                        }
                        Status::Available(r) => {
                            ui.strong(tr_f("Version {v} is available.", &[("v", &r.version)]));
                            if !r.notes.is_empty() {
                                ui.add_space(4.0);
                                egui::ScrollArea::vertical()
                                    .max_height(150.0)
                                    .show(ui, |ui| {
                                        ui.add(egui::Label::new(plain_notes(&r.notes)).wrap());
                                    });
                            }
                            ui.add_space(8.0);
                            ui.allocate_ui_with_layout(
                                egui::vec2(ui.available_width(), 32.0),
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    if can_self_update(r) {
                                        if dlg_button(
                                            ui,
                                            Icon::Import,
                                            tr("Download and install"),
                                            Some(accent),
                                            Some(ui.visuals().selection.stroke.color),
                                            true,
                                        )
                                        .on_hover_text(tr(
                                            "Replaces this AppImage with the new version",
                                        ))
                                        .clicked()
                                        {
                                            do_download = Some(r.clone());
                                        }
                                    } else if let Some((name, url)) = &r.asset {
                                        if dlg_button(
                                            ui,
                                            Icon::Import,
                                            tr("Download"),
                                            Some(accent),
                                            Some(ui.visuals().selection.stroke.color),
                                            true,
                                        )
                                        .on_hover_text(name.as_str())
                                        .clicked()
                                        {
                                            let _ = open::that_detached(url);
                                        }
                                    }
                                    if dlg_button(
                                        ui,
                                        Icon::Export,
                                        tr("Release page"),
                                        None,
                                        None,
                                        false,
                                    )
                                    .clicked()
                                    {
                                        let _ = open::that_detached(&r.page);
                                    }
                                },
                            );
                        }
                    }
                    ui.add_space(8.0);
                    ui.separator();
                    crate::widgets::check(
                        ui,
                        &mut auto,
                        tr("Check for updates when PatioCNC starts"),
                    );
                    ui.add_space(2.0);
                    ui.add_space(6.0);
                    ui.allocate_ui_with_layout(
                        egui::vec2(ui.available_width(), 32.0),
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            let busy =
                                matches!(up.status, Status::Checking | Status::Downloading(_));
                            if dlg_button(ui, Icon::Close, tr("Close"), None, None, false).clicked()
                            {
                                close = true;
                            }
                            crate::widgets::why_ui(
                                ui.add_enabled_ui(!busy, |ui| {
                                    if dlg_button(
                                        ui,
                                        Icon::Redo,
                                        tr("Check again"),
                                        None,
                                        None,
                                        false,
                                    )
                                    .clicked()
                                    {
                                        do_check = true;
                                    }
                                }),
                                busy.then(|| tr("Busy: wait for the check or download to finish")),
                            );
                        },
                    );
                    ui.add_space(4.0);
                });
            }),
        );
    if auto != up.auto {
        up.auto = auto;
        save_auto(auto);
    }
    if do_check {
        up.check(ctx, false);
    }
    if let Some(r) = do_download {
        up.download(ctx, r);
    }
    if close {
        up.open = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_order() {
        assert!(is_newer("v0.2.0", "0.1.9"));
        assert!(is_newer("0.1.10", "0.1.9"));
        assert!(is_newer("1.0", "0.9.9"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("v0.1.0", "0.1.0"));
        assert!(!is_newer("0.0.9", "0.1.0"));
        assert!(is_newer("0.1.1", "0.1"));
    }

    #[test]
    fn only_this_repositorys_releases_are_checked() {
        assert_eq!(
            latest_url(),
            "https://api.github.com/repos/JelmerV/PatioCNC/releases/latest"
        );
        // a release without a page links this repository's releases
        let r = parse_release(r#"{"tag_name":"v0.8.0","assets":[]}"#).unwrap();
        assert_eq!(
            (r.version.as_str(), r.page.as_str(), r.asset),
            (
                "0.8.0",
                "https://github.com/JelmerV/PatioCNC/releases",
                None
            )
        );
    }

    #[test]
    fn release_json() {
        let j = r#"{"tag_name":"v0.2.0","html_url":"https://github.com/x/y/releases/tag/v0.2.0","body":" Fixes \n","assets":[
            {"name":"PatioCNC-0.2.0-x86_64.AppImage","browser_download_url":"https://e/a.AppImage"},
            {"name":"PatioCNC-0.2.0.zip","browser_download_url":"https://e/a.zip"}]}"#;
        let r = parse_release(j).unwrap();
        assert_eq!(r.version, "0.2.0");
        assert_eq!(r.notes, "Fixes");
        let a = [
            ("a.zip".to_string(), "z".to_string()),
            ("b.AppImage".to_string(), "i".to_string()),
        ];
        assert_eq!(pick_asset(&a, "linux").unwrap().1, "i");
        assert_eq!(pick_asset(&a, "windows").unwrap().1, "z");
        assert!(pick_asset(&a, "macos").is_some());
        assert!(parse_release("{}").is_err());
        assert!(parse_release("nope").is_err());
    }

    /// Serves `body` once on a local port and returns its URL.
    fn serve(body: Vec<u8>) -> String {
        use std::io::{Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/f.AppImage", l.local_addr().unwrap());
        std::thread::spawn(move || {
            if let Ok((mut s, _)) = l.accept() {
                let mut buf = [0u8; 2048];
                let _ = s.read(&mut buf);
                let _ = write!(
                    s,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = s.write_all(&body);
            }
        });
        url
    }

    #[test]
    fn install_replaces_the_file() {
        let dir = std::env::temp_dir().join(format!("patio-upd-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("PatioCNC.AppImage");
        std::fs::write(&target, b"old").unwrap();
        install(&serve(vec![7u8; 2 * 1024 * 1024]), &target).unwrap();
        assert_eq!(std::fs::metadata(&target).unwrap().len(), 2 * 1024 * 1024);
        assert!(!dir.join("PatioCNC.AppImage.new").exists());
        // too small a file is refused and the old one is kept
        std::fs::write(&target, b"old").unwrap();
        assert!(install(&serve(vec![1u8; 100]), &target).is_err());
        assert_eq!(std::fs::read(&target).unwrap(), b"old");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn release_notes_lose_their_markdown() {
        let t = plain_notes("## What's new\n\n### New\n- **Tour.** See [the page](https://x.y/z) and `code`.\n\n**Full changelog:** https://x");
        assert_eq!(
            t,
            "What's new\n\nNew\n\u{2022} Tour. See the page and code.\n\nFull changelog: https://x"
        );
        let t = plain_notes("- **Linux x64:** [AppImage](https://x)\n<details>\n<summary>What's new</summary>\n\n- Tour\n</details>");
        assert_eq!(
            t,
            "\u{2022} Linux x64: AppImage\nWhat's new\n\n\u{2022} Tour"
        );
    }
}
