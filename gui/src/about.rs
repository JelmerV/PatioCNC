//! Help → About: what the app is, its version, licence and links, and a few things that help when reporting a problem.
use eframe::egui;
use patiocnc_core::i18n::{tr, tr_f};

/// This fork's repository (the About window links the repository; the project page is https://jelmerv.github.io/PatioCNC/).
const REPO_URL: &str = "https://github.com/JelmerV/PatioCNC";
/// The upstream project this is a fork of, credited in the window.
const UPSTREAM_URL: &str = "https://github.com/tonyrh/putiacnc";

/// What this build is: a fork, with the upstream's credit and the licence. Not translated: it names the project and the licence as the
/// README and the metainfo do.
pub const FORK_LINE: &str = "A fork of PutiaCNC by tonyrh (github.com/tonyrh/putiacnc), with machine-bound post processors and tool changer support. GPL-3.0-or-later.";

const MARK_WHITE: &[u8] = include_bytes!("../../assets/icons/github-mark-white.png");
const MARK_DARK: &[u8] = include_bytes!("../../assets/icons/github-mark-dark.png");

/// The GitHub mark in the colour that shows on the current theme (loaded once per colour).
fn github_mark(ctx: &egui::Context, dark_theme: bool) -> Option<egui::TextureHandle> {
    let id = egui::Id::new(("github_mark", dark_theme));
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return Some(t);
    }
    let t = png_texture(
        ctx,
        if dark_theme {
            "github-mark-white"
        } else {
            "github-mark-dark"
        },
        if dark_theme { MARK_WHITE } else { MARK_DARK },
    )?;
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    Some(t)
}

fn png_texture(ctx: &egui::Context, name: &str, bytes: &[u8]) -> Option<egui::TextureHandle> {
    let mut reader = png::Decoder::new(bytes).read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    let img = egui::ColorImage::from_rgba_unmultiplied(
        [info.width as usize, info.height as usize],
        &buf[..info.buffer_size()],
    );
    Some(ctx.load_texture(name, img, egui::TextureOptions::LINEAR))
}

/// The operating system as a person would name it ("Fedora Linux 41", "macOS 14.5", "Windows ..."), with the kernel on Linux.
fn os_name() -> String {
    #[cfg(target_os = "linux")]
    {
        let pretty = std::fs::read_to_string("/etc/os-release")
            .ok()
            .and_then(|t| {
                t.lines().find_map(|l| {
                    l.strip_prefix("PRETTY_NAME=")
                        .map(|v| v.trim_matches('"').to_string())
                })
            });
        let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease")
            .ok()
            .map(|k| k.trim().to_string());
        match (pretty, kernel) {
            (Some(p), Some(k)) => format!("{p} (kernel {k})"),
            (Some(p), None) => p,
            (None, Some(k)) => format!("Linux (kernel {k})"),
            _ => "Linux".into(),
        }
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("sw_vers")
            .arg("-productVersion")
            .output()
            .ok()
            .map(|o| format!("macOS {}", String::from_utf8_lossy(&o.stdout).trim()))
            .unwrap_or_else(|| "macOS".into())
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("cmd")
            .args(["/C", "ver"])
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| "Windows".into())
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        std::env::consts::OS.to_string()
    }
}

/// Installed memory in GiB, where the system says so cheaply.
fn memory_gib() -> Option<f64> {
    #[cfg(target_os = "linux")]
    {
        let t = std::fs::read_to_string("/proc/meminfo").ok()?;
        let kb: f64 = t
            .lines()
            .find_map(|l| l.strip_prefix("MemTotal:"))?
            .trim()
            .trim_end_matches("kB")
            .trim()
            .parse()
            .ok()?;
        Some(kb / 1024.0 / 1024.0)
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

/// A folder as it is shown in a window: under the user's home folder it starts with "~", as in a Linux or macOS shell (a Windows path is shown whole).
pub fn home_short(path: &str) -> String {
    if cfg!(windows) {
        return path.to_string();
    }
    hide_home(path, std::env::var("HOME").ok().as_deref())
}

/// A path with the user's home folder written as "~", so a pasted report does not carry the user name.
pub(crate) fn hide_home(path: &str, home: Option<&str>) -> String {
    let Some(h) = home
        .map(|h| h.trim_end_matches(['/', '\\']))
        .filter(|h| !h.is_empty())
    else {
        return path.to_string();
    };
    match path.strip_prefix(h) {
        Some(rest) if rest.is_empty() || rest.starts_with(['/', '\\']) => format!("~{rest}"),
        _ => path.to_string(),
    }
}

/// Version, system and config folder as plain text, for bug reports. No user or computer name is included.
pub fn version_info(ctx: &egui::Context, gl: &str) -> String {
    let home = std::env::var("HOME")
        .ok()
        .or_else(|| std::env::var("USERPROFILE").ok());
    let dir = crate::toolmgr::config_dir()
        .map(|d| hide_home(&d.display().to_string(), home.as_deref()))
        .unwrap_or_else(|| "unknown".into());
    let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let mut out = format!(
        "PatioCNC {} ({} {}, {} build)\n",
        crate::update::CURRENT,
        std::env::consts::OS,
        std::env::consts::ARCH,
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        }
    );
    out += &format!("System: {}\n", os_name());
    let session = [
        var("XDG_SESSION_TYPE").or_else(|| var("WAYLAND_DISPLAY").map(|_| "wayland".into())),
        var("XDG_CURRENT_DESKTOP"),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(", ");
    if !session.is_empty() {
        out += &format!("Session: {session}\n");
    }
    let cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);
    out += &format!(
        "CPU: {cores} threads{}\n",
        memory_gib()
            .map(|g| format!(", {g:.1} GiB memory"))
            .unwrap_or_default()
    );
    let r = ctx.screen_rect();
    out += &format!(
        "Window: {:.0} x {:.0} points, scale {:.2}\n",
        r.width(),
        r.height(),
        ctx.pixels_per_point()
    );
    if !gl.is_empty() {
        out += &format!("Graphics: {gl}\n");
    }
    if let Some(l) = var("LANG") {
        out += &format!("Locale: {l}\n");
    }
    out += &format!("Config folder: {dir}");
    out
}

/// The OpenGL renderer and version, as the driver names them.
pub fn gl_summary(gl: &eframe::glow::Context) -> String {
    use eframe::glow::HasContext;
    // SAFETY: plain driver queries on the context eframe made current for this thread
    unsafe {
        format!(
            "{} (OpenGL {})",
            gl.get_parameter_string(eframe::glow::RENDERER),
            gl.get_parameter_string(eframe::glow::VERSION)
        )
    }
}

pub fn window(ctx: &egui::Context, open: &mut bool, gl_info: &str) {
    if !*open {
        return;
    }
    let mut close = false;
    egui::Window::new("About PatioCNC").frame(crate::csd::dialog_frame(ctx)).constrain_to(crate::csd::dialog_bounds(ctx)).title_bar(false).collapsible(false).movable(false).resizable(false)
        .pivot(egui::Align2::CENTER_CENTER).current_pos(crate::csd::spot(ctx, "About PatioCNC", ctx.screen_rect().center())).show(ctx, crate::csd::trapped(|ui| {
        ui.set_width(500.0);
        if crate::csd::dialog_header(ui, tr("About PatioCNC"), true) { close = true; }
        crate::csd::scroll(ui, 90.0, |ui| {
        ui.add_space(10.0);
        let head = ui.horizontal(|ui| {
            ui.add_space(6.0);
            crate::theme::mark(ui, 64.0, crate::theme::mark_ink(ui.visuals().dark_mode));
            ui.add_space(12.0);
            ui.vertical(|ui| {
                ui.label(egui::RichText::new("PatioCNC").heading().size(crate::theme::font_size(ui.ctx(), crate::theme::type_scale::TITLE)));
                ui.label(tr_f("Version {v}", &[("v", &crate::update::CURRENT)]));
                ui.weak(tr("Design and CAM software for CNC routers. From design to machining."));
            });
        }).response;
        // the whole top block is a link to the repository
        let link = ui.interact(head.rect, egui::Id::new("about_head"), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(REPO_URL);
        if link.clicked() { let _ = open::that_detached(REPO_URL); }
        ui.add_space(10.0);
        ui.add(egui::Label::new(tr("Draw or import shapes, add operations, preview the cut in 3D and write the G-code. Free software under the GNU General Public License, version 3 or later: you may use, study, share and change it.")).wrap(true));
        ui.add_space(6.0);
        // the fork and its upstream: the words are the maintainer's, the upstream address opens its repository
        let fork = ui.add(egui::Label::new(egui::RichText::new(FORK_LINE).weak()).wrap(true).sense(egui::Sense::click()))
            .on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(UPSTREAM_URL);
        if fork.clicked() { let _ = open::that_detached(UPSTREAM_URL); }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let mark = github_mark(ctx, ui.visuals().dark_mode);
            let github = match &mark { Some(t) => egui::Button::image_and_text(egui::Image::new(egui::load::SizedTexture::new(t.id(), egui::vec2(16.0, 16.0))), format!(" {}", tr("Source code"))), None => egui::Button::new(tr("Source code")) };
            if ui.add(github).on_hover_text(tr("The source code, on GitHub")).clicked() { let _ = open::that_detached(REPO_URL); }
            if ui.button(tr("Report a problem")).on_hover_text(tr("Opens the problem form on GitHub (an account is needed to post)")).clicked() { let _ = open::that_detached(format!("{REPO_URL}/issues/new?template=bug_report.yml")); }
            if ui.button(tr("Copy system info")).on_hover_text(tr("Version, system, display and graphics driver, and config folder, for a bug report (no user or computer name)")).clicked() { let t = version_info(ctx, gl_info); ctx.output_mut(|o| o.copied_text = t); }
        });
        ui.add_space(8.0);
        egui::CollapsingHeader::new(egui::RichText::new(tr("Notices")).small().weak()).default_open(false).show(ui, |ui| {
            ui.add(egui::Label::new(egui::RichText::new(tr("Amana Tool, Bosch, CMT, Diablo, Freud and Whiteside are trademarks of their owners. PatioCNC is not affiliated with or endorsed by them; the names only say which bits the ready-made libraries match. Dimensions come from the makers' published catalogs; feeds, speeds and notes are conservative starting values, not the makers' recommendations.")).small().weak()).wrap(true));
            ui.add_space(4.0);
            ui.add(egui::Label::new(egui::RichText::new(tr("Built with Rust and the egui toolkit. The interface fonts are Inter (Rasmus Andersson) and IBM Plex Mono (IBM), under the SIL Open Font License 1.1; the fallback fonts are the ones bundled with egui. The single-line text fonts are the Hershey fonts (created by Dr. A. V. Hershey at the U.S. National Bureau of Standards; data format by James Hurt, Cognition, Inc.). The GitHub logo is from GitHub\u{2019}s Octicons (MIT licence, copyright GitHub Inc.).")).small().weak()).wrap(true));
        });
        ui.add_space(6.0);
        });
    }));
    if close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        *open = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_links_this_repository_and_credits_upstream() {
        assert_eq!(
            REPO_URL,
            format!("https://github.com/{}", crate::update::REPO)
        );
        assert!(
            FORK_LINE.starts_with("A fork of PutiaCNC by tonyrh (github.com/tonyrh/putiacnc)")
                && FORK_LINE.ends_with("GPL-3.0-or-later.")
        );
        assert!(
            UPSTREAM_URL.ends_with("github.com/tonyrh/putiacnc") && !REPO_URL.contains("tonyrh")
        );
        assert_eq!(REPO_URL, "https://github.com/JelmerV/PatioCNC");
    }

    #[test]
    fn version_info_names_the_system_and_leaves_out_who_and_where() {
        let t = version_info(&egui::Context::default(), "Test GPU (OpenGL 4.6)");
        for want in [
            "PatioCNC ",
            "System: ",
            "CPU: ",
            "Window: ",
            "Graphics: Test GPU (OpenGL 4.6)",
            "Config folder: ",
        ] {
            assert!(t.contains(want), "missing {want:?} in\n{t}");
        }
        let host = std::fs::read_to_string("/etc/hostname").unwrap_or_default();
        if !host.trim().is_empty() {
            assert!(
                !t.contains(host.trim()),
                "the computer's name must not be in the text"
            );
        }
        // without a driver name there is no Graphics line
        assert!(!version_info(&egui::Context::default(), "").contains("Graphics:"));
    }
}

#[cfg(test)]
mod home_tests {
    use super::hide_home;

    #[test]
    fn home_becomes_a_tilde() {
        assert_eq!(
            hide_home("/home/anna/.config/patiocnc", Some("/home/anna")),
            "~/.config/patiocnc"
        );
        assert_eq!(
            hide_home("/home/anna/.config/patiocnc", Some("/home/anna/")),
            "~/.config/patiocnc"
        );
        assert_eq!(hide_home("/home/anna", Some("/home/anna")), "~");
        assert_eq!(
            hide_home(
                "C:\\Users\\Anna\\AppData\\patiocnc",
                Some("C:\\Users\\Anna")
            ),
            "~\\AppData\\patiocnc"
        );
    }

    #[test]
    fn other_paths_are_left_alone() {
        assert_eq!(
            hide_home("/home/annabel/x", Some("/home/anna")),
            "/home/annabel/x"
        );
        assert_eq!(
            hide_home("/etc/patiocnc", Some("/home/anna")),
            "/etc/patiocnc"
        );
        assert_eq!(hide_home("/etc/patiocnc", None), "/etc/patiocnc");
        assert_eq!(hide_home("/etc/patiocnc", Some("")), "/etc/patiocnc");
    }
}
