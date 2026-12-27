//! First-run setup: a machine and a starter set of tools from a few choices.
//!
//! Nothing here knows about windows. The setup assistant of the app collects a `MachineSetup` and a `ToolChoice` and applies them;
//! these functions make the machine and the tool list, and are tested on their own.
use crate::model::{Machine, Tool};
use crate::post::Post;
use crate::toollib;

/// A typical machine of a size class: travel, rapid rate and limits to start from. Real machines differ: every value can be changed.
pub struct Preset {
    pub id: &'static str,
    pub label: &'static str,
    /// Travel in X, Y and Z, mm.
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub rapid: f64,
    pub rpm_max: Option<f64>,
    pub feed_max: Option<f64>,
    pub plunge_max: Option<f64>,
    /// "light", "medium" or "heavy" (`feeds::RIGIDITY`).
    pub rigid: &'static str,
}

/// Size classes, not products: the figures are round numbers for the class; check the manual of the machine for its own.
pub const PRESETS: [Preset; 4] = [
    Preset {
        id: "small",
        label: "Small desktop (about 300 × 180 mm, like a 3018)",
        x: 300.0,
        y: 180.0,
        z: 45.0,
        rapid: 2000.0,
        rpm_max: Some(10000.0),
        feed_max: Some(1000.0),
        plunge_max: Some(300.0),
        rigid: "light",
    },
    Preset {
        id: "medium",
        label: "Medium desktop (about 600 × 400 mm, like a 6040)",
        x: 600.0,
        y: 400.0,
        z: 80.0,
        rapid: 3000.0,
        rpm_max: None,
        feed_max: Some(2000.0),
        plunge_max: Some(600.0),
        rigid: "light",
    },
    Preset {
        id: "large",
        label: "Large format (about 1200 × 800 mm)",
        x: 1200.0,
        y: 800.0,
        z: 100.0,
        rapid: 5000.0,
        rpm_max: None,
        feed_max: Some(4000.0),
        plunge_max: Some(1000.0),
        rigid: "medium",
    },
    Preset {
        id: "custom",
        label: "Other: I will type the sizes",
        x: 300.0,
        y: 200.0,
        z: 60.0,
        rapid: 2000.0,
        rpm_max: None,
        feed_max: None,
        plunge_max: None,
        rigid: "light",
    },
];

/// What the assistant asks about the machine.
#[derive(Clone, Debug, PartialEq)]
pub struct MachineSetup {
    pub name: String,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub rapid: f64,
    /// The machine's post: a built-in, `"builtin:<name>"` (`post::Dialect::post_ref`). Kept as it is: a value that is not a post is
    /// refused when the machine exports.
    pub post: String,
    pub rpm_max: Option<f64>,
    pub feed_max: Option<f64>,
    pub plunge_max: Option<f64>,
    pub rigid: String,
    /// Write the G-code in inches.
    pub inches: bool,
    /// Free text kept on the machine (where the figures come from, caveats).
    pub notes: String,
    /// Acceleration in mm/s² (`None` = not known: the time estimate then has no acceleration model).
    pub accel: Option<f64>,
    /// A catalogue machine that is a whole machine folder (`CatalogMachine::base`): what the assistant does not ask (its own post and
    /// that post's settings, the safe Z) comes from it.
    pub base: Option<Machine>,
}

impl MachineSetup {
    pub fn from_preset(p: &Preset) -> MachineSetup {
        MachineSetup {
            name: "My CNC machine".into(),
            x: p.x,
            y: p.y,
            z: p.z,
            rapid: p.rapid,
            post: crate::post::Dialect::Grbl.post_ref(),
            rpm_max: p.rpm_max,
            feed_max: p.feed_max,
            plunge_max: p.plunge_max,
            rigid: p.rigid.into(),
            inches: false,
            notes: String::new(),
            accel: None,
            base: None,
        }
    }

    /// The posts this machine can have besides the built-ins: its own (`"local"`) and that post's name, when it came with one.
    pub fn own_post(&self) -> Option<(String, String)> {
        let b = self.base.as_ref()?;
        let name = crate::post::for_machine(b).ok()?.name().to_string();
        Some((b.post.clone()?, name))
    }

    /// Whether the machine can be set to inches: a post of its own writes millimetres only.
    pub fn takes_inches(&self) -> bool {
        self.base.as_ref().is_none_or(|b| {
            writes_inches(&Machine {
                post: Some(self.post.clone()),
                ..b.clone()
            })
        })
    }

    /// The machine, with a new id and every value in range.
    pub fn into_machine(&self) -> Machine {
        let mut m = self.base.clone().unwrap_or_default();
        m.id = String::new();
        m.name = self.name.clone();
        m.x = self.x;
        m.y = self.y;
        m.z = self.z;
        m.rapid = self.rapid;
        // another post than the one it came with keeps only the settings that post has too
        if self.base.is_none() {
            m.post = Some(self.post.clone());
            m.safe = Some(5.0);
        } else if m.post.as_ref() != Some(&self.post) {
            crate::machines::set_post(&mut m, &self.post);
        }
        m.rpm_max = self.rpm_max;
        m.feed_max = self.feed_max;
        m.plunge_max = self.plunge_max;
        m.rigid = self.rigid.clone();
        // in inches a machine whose post writes millimetres only could not export
        m.inches = Some(self.inches && writes_inches(&m));
        m.notes = self.notes.clone();
        // a known acceleration is modelled in the time estimate, so the correction that stood in for it goes back to 1
        if let Some(a) = self.accel.filter(|a| a.is_finite() && *a > 0.0) {
            m.accel = Some(a);
            m.tsc = 1.0;
        }
        crate::machines::normalize(&mut m);
        m
    }
}

fn writes_inches(m: &Machine) -> bool {
    crate::post::for_machine(m).map_or(true, |p| p.writes_inches())
}

/// Which starter tools to put in the tool list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToolChoice {
    /// The straight bits come in inch sizes (1/8″, 1/4″) instead of metric ones.
    pub inch_sizes: bool,
    /// V-bits and engraving bits.
    pub vbits: bool,
    /// Ball nose bits, for relief carving.
    pub ball: bool,
    /// A 1″ surfacing bit.
    pub surfacing: bool,
    /// The pens and markers of the plotter library.
    pub pens: bool,
}

impl Default for ToolChoice {
    fn default() -> Self {
        ToolChoice {
            inch_sizes: false,
            vbits: true,
            ball: false,
            surfacing: false,
            pens: false,
        }
    }
}

fn pens() -> Vec<Tool> {
    #[derive(serde::Deserialize)]
    struct File {
        tools: Vec<Tool>,
    }
    toollib::BUNDLED
        .iter()
        .find(|(n, _)| *n == "Pens and markers")
        .and_then(|(_, j)| serde_json::from_str::<File>(j).ok())
        .map(|f| f.tools)
        .unwrap_or_default()
}

/// The starter tools, cutters first (a new operation takes the first tool, so a pen must never be first), each with a fresh id.
pub fn starter_tools(c: ToolChoice) -> Vec<Tool> {
    let all = toollib::seed_tools();
    let pick = |names: &[&str]| -> Vec<Tool> {
        names
            .iter()
            .filter_map(|n| all.iter().find(|t| t.name == *n).cloned())
            .collect()
    };
    let mut v = if c.inch_sizes {
        pick(&[
            "1/8″ flat end mill",
            "1/4″ flat end mill",
            "1/8″ downcut end mill",
            "1/4″ downcut end mill",
        ])
    } else {
        pick(&[
            "1 mm flat end mill",
            "2 mm flat end mill",
            "3 mm flat end mill",
            "4 mm flat end mill",
            "6 mm flat end mill",
            "8 mm flat end mill",
        ])
    };
    if c.vbits {
        v.extend(pick(if c.inch_sizes {
            &[
                "60° V-bit (1/4″)",
                "90° V-bit (1/4″)",
                "30° engraving bit (1/8″)",
            ]
        } else {
            &["90° V-bit (6 mm)", "30° engraving bit (1/8″)"]
        }));
    }
    if c.ball {
        v.extend(pick(if c.inch_sizes {
            &["1/8″ ball nose", "1/4″ ball nose"]
        } else {
            &["1.5 mm ball nose", "3 mm ball nose", "6 mm ball nose"]
        }));
    }
    if c.surfacing {
        v.extend(pick(&["1″ surfacing bit"]));
    }
    if c.pens {
        v.extend(pens());
    }
    for t in &mut v {
        t.id = toollib::new_id("t");
    }
    v
}

/// A ready-made machine of the catalogue (`libraries/machines.json`): the published figures (`source`), a field left out where the maker publishes none.
#[derive(Clone, Debug, serde::Deserialize)]
pub struct CatalogMachine {
    pub maker: String,
    pub model: String,
    /// Travel in mm.
    pub x: f64,
    pub y: f64,
    pub z: f64,
    /// The maker's top speed, used as the rapid rate (`None` = not published: 2000 mm/min).
    #[serde(default)]
    pub rapid: Option<f64>,
    /// Top speed of the spindle that comes with the machine.
    #[serde(default)]
    pub rpm_max: Option<f64>,
    /// The post the machine's controller takes: `"builtin:<name>"`.
    pub post: String,
    /// Our own estimate of the stiffness (`feeds::RIGIDITY`), not the maker's.
    #[serde(default)]
    pub rigid: String,
    /// The factory acceleration (`$120`) in mm/s², where a published settings listing gives one (`accel_source` says where).
    #[serde(default)]
    pub accel: Option<f64>,
    #[serde(default)]
    pub accel_source: String,
    /// The page the figures come from: the maker's, or another published one (`note` says whose).
    pub source: String,
    #[serde(default)]
    pub note: String,
    /// The machine itself when the entry is a machine folder with its own post (`PACKAGES`), not a line of `machines.json`. Its travel
    /// and rapid rate are then those of one machine of several sizes sold, for the person to check.
    #[serde(skip)]
    pub base: Option<Machine>,
}

/// A machine folder (`machine.json` and `post.toml`) that is part of the program and listed in the catalogue.
struct Package {
    maker: &'static str,
    model: &'static str,
    folder: &'static str,
    machine: &'static str,
    post: &'static str,
    source: &'static str,
    note: &'static str,
}

const PACKAGES: [Package; 1] = [Package {
    maker: "TX-35",
    model: "ATC",
    folder: "tx35",
    machine: include_str!("../examples/machines/tx35/machine.json"),
    post: include_str!("../examples/machines/tx35/post.toml"),
    source: "https://github.com/JelmerV/patiocnc/blob/main/examples/machines/tx35/README.md",
    note: "The work area and rapid rate are one TX-35's, and other sizes are sold: change them if yours differs. Then give every tool \
           its slot in the Tool rack tab of File → Machines: the export stops at a tool without one. The post follows the machine's \
           VCarve post and has not been tried on the machine yet: do an air cut first.",
}];

impl Package {
    /// The catalogue entry; `None` when the folder does not read (a test holds every package to it). The tool rack is left empty: which
    /// tool sits in which slot is each changer's own, and a made-up slot would fetch the wrong tool.
    fn entry(&self) -> Option<CatalogMachine> {
        let files = [("post.toml".to_string(), self.post.to_string())].into();
        let label = format!("{}/{}", crate::machines::MACHINES_DIR, self.folder);
        let (mut m, _) =
            crate::machines::parse_folder(self.machine, self.folder, &label, files).ok()?;
        m.tool_table.clear();
        Some(CatalogMachine {
            maker: self.maker.into(),
            model: self.model.into(),
            x: m.x,
            y: m.y,
            z: m.z,
            rapid: Some(m.rapid),
            rpm_max: m.rpm_max,
            post: m.post.clone()?,
            rigid: m.rigid.clone(),
            accel: None,
            accel_source: String::new(),
            source: self.source.into(),
            note: self.note.into(),
            base: Some(m),
        })
    }
}

#[derive(serde::Deserialize)]
struct CatalogFile {
    machines: Vec<CatalogMachine>,
}

/// The machines of the catalogue, makers in alphabetical order.
pub fn catalog() -> &'static [CatalogMachine] {
    static C: std::sync::OnceLock<Vec<CatalogMachine>> = std::sync::OnceLock::new();
    C.get_or_init(|| {
        let mut v = serde_json::from_str::<CatalogFile>(include_str!("../libraries/machines.json"))
            .map(|f| f.machines)
            .unwrap_or_default();
        v.extend(PACKAGES.iter().filter_map(Package::entry));
        v.sort_by_key(|m| m.maker.to_lowercase()); // stable: a maker's models keep the file's order
        v
    })
}

/// The makers of the catalogue, once each.
pub fn makers() -> Vec<&'static str> {
    let mut v: Vec<&str> = Vec::new();
    for m in catalog() {
        if !v.contains(&m.maker.as_str()) {
            v.push(&m.maker);
        }
    }
    v
}

impl CatalogMachine {
    pub fn name(&self) -> String {
        format!("{} {}", self.maker, self.model)
    }

    /// The figures are published for this very model (`source`); `false` = one machine's, sold in several sizes, so the person has to check them.
    pub fn published(&self) -> bool {
        self.base.is_none()
    }

    /// The answers the assistant would collect for this machine.
    pub fn setup(&self) -> MachineSetup {
        let mut notes = if self.published() {
            format!("Figures from: {}", self.source)
        } else {
            format!("About this machine: {}", self.source)
        };
        if self.rpm_max.is_some() {
            notes.push_str(
                "\nThe spindle limit is for the spindle supplied; change it if you fit another.",
            );
        }
        if !self.note.is_empty() {
            notes.push('\n');
            notes.push_str(&self.note);
        }
        if let Some(a) = self.accel {
            notes.push_str(&format!("\nAcceleration {a} mm/s²: the factory value in a published settings listing ({}); check it against your own $$ listing.", self.accel_source));
        }
        MachineSetup {
            name: self.name(),
            x: self.x,
            y: self.y,
            z: self.z,
            rapid: self.rapid.unwrap_or(2000.0),
            post: self.post.clone(),
            rpm_max: self.rpm_max,
            feed_max: None,
            plunge_max: None,
            rigid: if self.rigid.is_empty() {
                "light".into()
            } else {
                self.rigid.clone()
            },
            inches: false,
            notes,
            accel: self.accel,
            base: self.base.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where the sources give a Shapeoko different sizes the catalogue has the smaller one: no 33 in side is larger than 838 mm.
    #[test]
    fn the_shapeoko_3_4_and_pro_have_the_smaller_published_size() {
        let m: Vec<_> = (catalog().iter())
            .filter(|e| e.maker == "Carbide 3D" && !e.model.contains("5 Pro"))
            .collect();
        assert_eq!(m.len(), 8);
        for e in m {
            assert!(e.x <= 838.0 && e.y <= 838.0, "{}", e.name());
        }
    }

    #[test]
    fn openbuilds_lead_presets_have_conservative_travel_and_grblhal() {
        let m: Vec<_> = catalog()
            .iter()
            .filter(|e| e.maker == "OpenBuilds")
            .collect();
        assert_eq!(m.len(), 2);
        let l1010 = m.iter().find(|e| e.model == "LEAD 1010").unwrap();
        // Easel has 730 in X and 810 in Y, the maker's own controller profile the other way round
        assert_eq!((l1010.x, l1010.y, l1010.z), (730.0, 730.0, 90.0));
        assert_eq!(
            (l1010.rapid, l1010.accel, l1010.rpm_max),
            (Some(2500.0), Some(150.0), None)
        );
        assert_eq!(l1010.post, "builtin:grblhal");
        let l1515 = m.iter().find(|e| e.model == "LEAD 1515").unwrap();
        assert_eq!((l1515.x, l1515.y, l1515.z), (1170.0, 1250.0, 90.0));
        assert_eq!(
            (l1515.rapid, l1515.accel, l1515.rpm_max),
            (Some(3500.0), Some(350.0), None)
        );
        assert_eq!(l1515.post, "builtin:grblhal");
    }

    #[test]
    fn twotrees_presets_match_published_specs() {
        let m: Vec<_> = catalog().iter().filter(|e| e.maker == "TwoTrees").collect();
        assert_eq!(m.len(), 4);
        let p450 = m.iter().find(|e| e.model == "TTC450 Pro").unwrap();
        assert_eq!((p450.x, p450.y, p450.z), (460.0, 460.0, 80.0));
        assert_eq!(
            (p450.rapid, p450.rpm_max, p450.post.as_str()),
            (Some(800.0), Some(8000.0), "builtin:grbl")
        );
        let u450 = m.iter().find(|e| e.model == "TTC450 Ultra").unwrap();
        assert_eq!((u450.x, u450.y, u450.z), (460.0, 460.0, 100.0));
        assert_eq!(
            (u450.rapid, u450.rpm_max, u450.post.as_str()),
            (Some(3000.0), Some(12000.0), "builtin:grbl")
        );
        let m6050 = m.iter().find(|e| e.model == "TTC6050").unwrap();
        assert_eq!((m6050.x, m6050.y, m6050.z), (600.0, 500.0, 100.0));
        assert_eq!(
            (m6050.rapid, m6050.rpm_max, m6050.post.as_str()),
            (Some(5000.0), Some(12000.0), "builtin:grbl")
        );
        let h40 = m.iter().find(|e| e.model == "TTC-H40").unwrap();
        assert_eq!((h40.x, h40.y, h40.z), (1000.0, 1000.0, 100.0));
        assert_eq!(
            (h40.rapid, h40.rpm_max, h40.post.as_str()),
            (Some(1800.0), None, "builtin:grbl")
        );
    }

    #[test]
    fn the_catalogue_loads_and_every_entry_makes_a_sound_machine() {
        let c = catalog();
        assert!(c.len() >= 15, "{}", c.len());
        let mut names = std::collections::HashSet::new();
        for e in c {
            assert!(names.insert(e.name()), "{} twice", e.name());
            assert!(e.source.starts_with("https://"), "{}", e.name());
            assert!(
                e.base.is_some() || crate::post::Dialect::from_ref(&e.post).is_some(),
                "{}: post {:?}",
                e.name(),
                e.post
            );
            assert!(
                e.rigid.is_empty() || crate::feeds::RIGIDITY.iter().any(|r| r.0 == e.rigid),
                "{}",
                e.name()
            );
            assert!(
                e.x >= 100.0 && e.y >= 100.0 && e.z >= 20.0 && e.x <= 5000.0,
                "{} has odd travel",
                e.name()
            );
            assert!(
                e.rapid.is_none_or(|r| (500.0..=30000.0).contains(&r)),
                "{}",
                e.name()
            );
            let m = e.setup().into_machine();
            assert_eq!((m.x, m.y, m.z), (e.x, e.y, e.z));
            assert_eq!(m.name, e.name());
            assert!(m.notes.contains(&e.source));
            assert!(m.feed_max.is_none(), "a top speed is not a cutting limit");
            // an acceleration comes with where it was read, and is modelled in the time estimate (so the correction goes back to 1)
            assert_eq!(
                e.accel.is_some(),
                !e.accel_source.is_empty(),
                "{}",
                e.name()
            );
            assert!(
                e.accel.is_none_or(|a| (5.0..=5000.0).contains(&a)),
                "{}",
                e.name()
            );
            assert_eq!(m.accel, e.accel);
            if e.accel.is_some() {
                assert!(
                    m.tsc == 1.0 && m.notes.contains(&e.accel_source),
                    "{}",
                    e.name()
                );
            }
        }
        let mk = makers();
        assert!(mk.contains(&"Genmitsu") && mk.contains(&"NymoLabs"));
        let mut sorted = mk.clone();
        sorted.sort_by_key(|m| m.to_lowercase());
        assert_eq!(mk, sorted);
    }

    #[test]
    fn the_tx35_comes_with_its_own_post_and_no_made_up_tool_slots() {
        assert_eq!(
            catalog().iter().filter(|c| c.base.is_some()).count(),
            PACKAGES.len()
        );
        let c = catalog().iter().find(|c| c.name() == "TX-35 ATC").unwrap();
        assert!(!c.published());
        let mut s = c.setup();
        assert_eq!(s.own_post(), Some(("local".into(), "TX-35 ATC".into())));
        assert_eq!((s.x, s.y, s.z, s.rapid), (2100.0, 3100.0, 200.0, 25000.0));
        s.x = 1300.0;
        s.inches = true;
        assert!(!s.takes_inches());
        let m = s.into_machine();
        // the very post of the example folder, ready to export
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/machines/tx35");
        let (example, _) = crate::machines::read_folder(&dir, "machines/tx35").unwrap();
        assert_eq!(m.post_package, example.post_package);
        assert_eq!(m.post_props, example.post_props);
        assert_eq!(
            (m.post.as_deref(), m.safe, m.tsc),
            (Some("local"), Some(14.28), 1.2)
        );
        assert!(crate::machines::post_issues(&m).is_empty());
        assert_eq!(m.x, 1300.0);
        assert_eq!(m.inches, Some(false), "its post writes millimetres only");
        assert!(m.tool_table.is_empty() && m.notes.contains("other sizes"));
        assert!(
            !m.id.is_empty() && m.id != s.into_machine().id,
            "adding it twice gives two machines"
        );
        // another controller chosen: that post, without the settings only the TX-35's has
        s.post = "builtin:mach".into();
        assert!(s.takes_inches());
        let m = s.into_machine();
        assert_eq!(
            (m.post.as_deref(), m.inches),
            (Some("builtin:mach"), Some(true))
        );
        assert!(!m.post_props.contains_key("preselect_next_tool"));
        assert!(crate::machines::post_issues(&m).is_empty());
    }

    #[test]
    fn every_preset_makes_a_machine_in_range() {
        for p in &PRESETS {
            let m = MachineSetup::from_preset(p).into_machine();
            assert!(
                !m.id.is_empty() && m.x > 0.0 && m.y > 0.0 && m.z > 0.0 && m.rapid > 0.0,
                "{}",
                p.id
            );
            assert_eq!(m.post.as_deref(), Some("builtin:grbl"));
            assert_eq!(m.inches, Some(false));
            assert!(
                crate::feeds::RIGIDITY.iter().any(|r| r.0 == m.rigid),
                "{}",
                p.id
            );
        }
    }

    #[test]
    fn what_was_typed_ends_up_on_the_machine_and_nonsense_is_repaired() {
        let mut s = MachineSetup::from_preset(&PRESETS[0]);
        s.name = "  Workshop router ".into();
        s.post = "builtin:fluidnc".into();
        s.x = 1250.0;
        s.rpm_max = Some(18000.0);
        s.inches = true;
        let m = s.into_machine();
        assert_eq!(m.name, "Workshop router");
        assert_eq!(
            (m.x, m.rpm_max, m.inches, m.post.as_deref()),
            (1250.0, Some(18000.0), Some(true), Some("builtin:fluidnc"))
        );
        s.x = -5.0;
        s.name = String::new();
        s.rpm_max = Some(0.0);
        let m = s.into_machine();
        assert!(m.x > 0.0 && !m.name.is_empty() && m.rpm_max.is_none());
        // a post value that is not a post is kept as it is, never read as GRBL: the machine cannot export until a post is chosen
        s.post = "fluidnc".into();
        let m = s.into_machine();
        assert_eq!(m.post.as_deref(), Some("fluidnc"));
        assert!(crate::post::for_machine(&m)
            .unwrap_err()
            .contains("\"fluidnc\""));
    }

    #[test]
    fn starter_tools_put_cutters_first_and_every_choice_has_something() {
        for inch in [false, true] {
            let t = starter_tools(ToolChoice {
                inch_sizes: inch,
                ..Default::default()
            });
            assert!(t.len() >= 4, "{inch}: {}", t.len());
            assert!(t.iter().all(|x| x.shape != "pen"));
            assert!(t[0].shape == "flat");
            let ids: std::collections::HashSet<_> = t.iter().map(|x| x.id.clone()).collect();
            assert_eq!(ids.len(), t.len(), "ids are unique");
        }
        let all = starter_tools(ToolChoice {
            inch_sizes: false,
            vbits: true,
            ball: true,
            surfacing: true,
            pens: true,
        });
        assert!(
            all.iter().any(|t| t.shape == "pen")
                && all.iter().any(|t| t.shape == "vbit")
                && all.iter().any(|t| t.shape == "ball")
                && all.iter().any(|t| t.dia > 25.0)
        );
        assert_ne!(
            all[0].shape, "pen",
            "the first tool, which a new operation takes, is a cutter"
        );
        // the sizes follow the choice
        assert!(starter_tools(ToolChoice {
            inch_sizes: true,
            ..Default::default()
        })
        .iter()
        .any(|t| t.name == "1/4″ flat end mill"));
        assert!(starter_tools(ToolChoice::default())
            .iter()
            .any(|t| t.name == "6 mm flat end mill"));
    }

    #[test]
    fn the_starter_tools_make_a_usable_library() {
        let mut libs = toollib::ToolLibs::default();
        libs.libs[0].tools = starter_tools(ToolChoice::default());
        let before = libs.libs[0].tools.len();
        libs.repair();
        assert_eq!(libs.libs[0].tools.len(), before);
        assert!(libs
            .current()
            .tools
            .iter()
            .all(|t| t.dia > 0.0 && t.feed > 0.0));
    }
}
