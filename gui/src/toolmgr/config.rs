//! Where the app keeps its settings, the import of PutiaCNC's folder, and the tool libraries file.
use patiocnc_core::toollib::ToolLibs;
use std::path::PathBuf;

#[cfg(not(test))]
pub fn config_dir() -> Option<PathBuf> {
    patiocnc_core::machines::config_dir()
}

/// Tests never touch the user's real config folder, and never each other's: each test gets its own temporary one.
///
/// `cargo test` runs all the GUI's tests as threads of one process, each on a thread named after the test, while
/// nextest gives each test a process of its own. A folder per process let tests running side by side read the
/// settings, machines and tool libraries another test had just written (`App::new` loads them, every frame saves the
/// settings), which made layout and banner tests fail now and then under `cargo test` only. The folder is per process
/// and per test thread; a thread the test starts itself gets one of its own too, so pass a path to it instead.
///
/// The process part is the process id and the time the process first asked, not the id alone: ids come back (Linux counts to
/// 32768 by default and nextest starts a process per test), and the folders are left behind, so a test given the id of an earlier
/// run of itself read the settings that run had saved and failed now and then under nextest.
#[cfg(test)]
pub fn config_dir() -> Option<PathBuf> {
    static RUN: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let run = RUN.get_or_init(|| {
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        format!("{}-{t}", std::process::id())
    });
    let thread = std::thread::current();
    let name = match thread.name() {
        Some(n) => n
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect::<String>(),
        None => format!("{:?}", thread.id())
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .collect(),
    };
    Some(
        std::env::temp_dir()
            .join(format!("patiocnc-gui-test-{run}"))
            .join(name),
    )
}

/// The first start imports PutiaCNC's config folder into PatioCNC's (rebrand decision D5). Tests never import: they have folders
/// of their own.
#[cfg(not(test))]
pub fn import_legacy_config() -> Option<Result<patiocnc_core::legacy::ConfigImport, String>> {
    patiocnc_core::legacy::import_config_on_first_start()
}

#[cfg(test)]
pub fn import_legacy_config() -> Option<Result<patiocnc_core::legacy::ConfigImport, String>> {
    None
}

/// What the banner says after the first start imported (or failed to import) PutiaCNC's config folder.
pub fn legacy_import_message(
    r: &Result<patiocnc_core::legacy::ConfigImport, String>,
) -> (crate::app::Level, String) {
    use patiocnc_core::i18n::tr_f;
    match r {
        Ok(i) if i.left_out.is_empty() => (
            crate::app::Level::Info,
            tr_f("Imported your setup from PutiaCNC ({folder}). The PutiaCNC folder was not changed.", &[("folder", &i.from.display())]),
        ),
        Ok(i) => (
            crate::app::Level::Warning,
            tr_f("Imported your setup from PutiaCNC ({folder}). The PutiaCNC folder was not changed. Not imported: {list}", &[("folder", &i.from.display()), ("list", &i.left_out.join(" "))]),
        ),
        Err(e) => (
            crate::app::Level::Warning,
            tr_f("Could not import your setup from PutiaCNC: {e} PatioCNC starts with a new setup; the PutiaCNC folder was not changed.", &[("e", e)]),
        ),
    }
}

pub fn libs_path() -> Option<PathBuf> {
    config_dir().map(|d| d.join("tool-libraries.json"))
}

pub fn load_tool_libs() -> ToolLibs {
    libs_path()
        .and_then(|p| crate::prefs::read_config(&p, ToolLibs::from_json))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests;
