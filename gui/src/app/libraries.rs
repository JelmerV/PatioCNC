//! Tool libraries and machine definitions, their on-disk stores, and manager UI state.

use crate::machmgr::MachTab;
use patiocnc_core::machines::{Machines, Store};
use patiocnc_core::model::Machine;
use patiocnc_core::toollib::ToolLibs;

/// Tool libraries and machine catalogue owned by [`crate::app::App`].
pub struct Libraries {
    // Tool manager
    pub tool_libs: ToolLibs,
    /// Words typed in the tool manager's search box.
    pub tool_query: String,
    pub tool_sel: String,
    pub tool_msg: String,
    /// The tool list that opened the tool library: it gets a cutter added there.
    pub tool_for: Option<crate::toolmgr::Wanted>,
    /// The cutters made since the tool library opened.
    pub tools_added: Vec<String>,
    pub confirm_tool_del: bool,
    pub confirm_lib_del: bool,
    /// The "add a ready-made library" window of the tool manager is open.
    pub ready_open: bool,
    pub lib_name_buf: String,
    pub libs_dirty: bool,
    /// A setup import left the open project using its own tool copies.
    pub keep_project_tools: bool,
    /// A project opened with tools the library did not have: the question, until it is answered (`toolask`).
    pub tool_question: Option<Vec<patiocnc_core::toolswap::Row>>,
    /// The tools of the open project that the answer replaced.
    pub replaced_tools: Vec<crate::toolask::Replaced>,

    // Machine manager
    pub machines: Machines,
    /// The machine folders on disk (`<config dir>/machines/`) the list is read from and saved to.
    pub mach_store: Store,
    pub mach_sel: String,
    pub mach_msg: String,
    pub confirm_mach_del: bool,
    /// The text box for pasting a Grbl `$$` dump into the machine manager (`None` = closed).
    pub grbl_paste: Option<String>,
    pub machines_dirty: bool,
    /// A setup import left the open project using its own machine copy.
    pub keep_project_machine: bool,
    /// The machine manager's tab: the machine, its post, its tool rack.
    pub mach_tab: MachTab,
    /// "Customise" found a `post.toml` in the machine's folder: the Post tab asks whether to replace it or use it.
    pub customise_ask: bool,
    /// A project opened whose copy of its machine's own post differs from the installed machine's: the question, until it is answered.
    pub post_question: Option<crate::postask::Question>,
    /// "Keep the project's post": the project's machine copy whose post stays on the project, for as long as it has that machine and nobody
    /// changes the machine's post.
    pub kept_post: Option<Machine>,
    /// A machine file read and waiting in the import window.
    pub mach_import: Option<crate::machimport::Pending>,
}

impl Libraries {
    pub fn load() -> Self {
        let loaded = crate::machmgr::load_machines();
        Self {
            tool_libs: crate::toolmgr::load_tool_libs(),
            tool_query: String::new(),
            tool_sel: String::new(),
            tool_msg: String::new(),
            tool_for: None,
            tools_added: Vec::new(),
            confirm_tool_del: false,
            confirm_lib_del: false,
            ready_open: false,
            lib_name_buf: String::new(),
            libs_dirty: false,
            keep_project_tools: false,
            tool_question: None,
            replaced_tools: Vec::new(),
            machines: loaded.machines,
            mach_store: loaded.store,
            mach_sel: String::new(),
            mach_msg: loaded.notes.join(" "),
            confirm_mach_del: false,
            grbl_paste: None,
            machines_dirty: false,
            keep_project_machine: false,
            mach_tab: MachTab::default(),
            customise_ask: false,
            post_question: None,
            kept_post: None,
            mach_import: None,
        }
    }
}
