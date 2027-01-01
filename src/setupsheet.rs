//! The setup sheet: one printable page for the person standing at the machine. The stock and where the work zero goes (with a picture),
//! the tools in the order they are used, the operations with their depths and times, what to do before starting and what to watch for.
//! It is a self-contained HTML page (no outside files) laid out for A4 or Letter paper: open it in a browser and print it or save it as PDF.
use crate::checks::{job, Finding};
use crate::i18n::{tr, tr_f};
use crate::model::{Operation, ProjectData, Stock};
use crate::modes::{XyZero, ZZero};
use crate::program::{NumberFrom, ToolUse};
use crate::shapes;
use crate::sheets::{self, SheetOutput};
use crate::summary::{describe, duration};
use crate::toolpath::{Output, Timing};
use crate::Units;

/// What the sheet needs besides the project: the program's version. The date is the browser's own, in the person's language and time zone.
pub struct SheetInfo {
    pub version: String,
}

const COLORS: [&str; 8] = [
    "#2b6cd4", "#e07b1a", "#2a9d5c", "#b8438f", "#7a5cc7", "#c4a000", "#d1453b", "#168b96",
];

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn kind_name(k: crate::opkind::OpKind) -> &'static str {
    tr(k.name_key())
}

fn shape_name(s: &str) -> &str {
    crate::toollib::SHAPES
        .iter()
        .find(|(k, _)| *k == s)
        .map_or(s, |(_, n)| tr(n))
}

pub(crate) fn zero_name(zero: XyZero) -> &'static str {
    match zero {
        XyZero::LowerRight => tr("lower-right corner"),
        XyZero::UpperLeft => tr("upper-left corner"),
        XyZero::UpperRight => tr("upper-right corner"),
        XyZero::Center => tr("center"),
        XyZero::LowerLeft => tr("lower-left corner"),
    }
}

/// A length in the display units: "12 mm" or "0.472 in".
fn len(mm: f64, units: Units) -> String {
    match units {
        Units::Metric => format!("{} mm", trim(mm, 2)),
        Units::Imperial => format!("{} in", trim(mm / 25.4, 3)),
    }
}

/// A feed in the display units: "800 mm/min" or "31.5 in/min".
fn feed(mm_min: f64, units: Units) -> String {
    match units {
        Units::Metric => format!("{} mm/min", trim(mm_min, 0)),
        Units::Imperial => format!("{} in/min", trim(mm_min / 25.4, 1)),
    }
}

fn trim(v: f64, dec: usize) -> String {
    let s = format!("{:.*}", dec, v);
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

/// Combine tool usage across the programs of the sheets, keeping first-use order.
fn merge_tools(tools: Vec<ToolUse<'_>>, show_slots: bool) -> Vec<ToolUse<'_>> {
    let mut merged: Vec<ToolUse<'_>> = Vec::new();
    for used in tools {
        if let Some(other) = merged.iter_mut().find(|other| {
            other.tool.id == used.tool.id
                && (!show_slots
                    || (other.tool.number, other.tool.offset())
                        == (used.tool.number, used.tool.offset()))
        }) {
            other.ops.extend(used.ops);
            other.ops.sort_unstable();
            other.ops.dedup();
        } else {
            merged.push(used);
        }
    }
    merged
}

/// The picture of the stock: its outline, the shapes in the colour of their operation, and the work zero.
fn diagram(data: &ProjectData) -> String {
    let st = &data.stock;
    let (w, h) = (st.w.max(1.0), st.h.max(1.0));
    let pad = w.max(h) * 0.06;
    let mut s = format!(
        "<svg class=\"pic\" viewBox=\"{} {} {} {}\" xmlns=\"http://www.w3.org/2000/svg\">",
        -pad,
        -pad,
        w + 2.0 * pad,
        h + 2.0 * pad
    );
    s += &format!("<rect x=\"0\" y=\"0\" width=\"{w}\" height=\"{h}\" fill=\"#f4ead8\" stroke=\"#8a6d3b\" stroke-width=\"{}\"/>", w.max(h) * 0.004);
    let sw = w.max(h) * 0.006;
    for l in &data.loops {
        let pts = shapes::points(l);
        if pts.len() < 2 {
            continue;
        }
        let color = data
            .ops
            .iter()
            .position(|o| l.uses_operation(o.id))
            .map_or("#888", |i| COLORS[i % COLORS.len()]);
        let path: Vec<String> = pts
            .iter()
            .map(|p| format!("{},{}", trim(p[0], 2), trim(h - p[1], 2)))
            .collect();
        let tag = if l.closed() { "polygon" } else { "polyline" };
        s += &format!("<{tag} points=\"{}\" fill=\"none\" stroke=\"{color}\" stroke-width=\"{sw}\" stroke-linejoin=\"round\"/>", path.join(" "));
    }
    // the work zero: a cross with a ring, labelled (placed on the clamped display box so sub-1mm stock still draws cleanly)
    let (zx, zy) = st.work_zero_xy_for(w, h);
    let (cx, cy) = (zx, h - zy);
    let r = w.max(h) * 0.025;
    s += &format!("<g stroke=\"#d1453b\" stroke-width=\"{sw}\" fill=\"none\"><circle cx=\"{cx}\" cy=\"{cy}\" r=\"{r}\"/><line x1=\"{}\" y1=\"{cy}\" x2=\"{}\" y2=\"{cy}\"/><line x1=\"{cx}\" y1=\"{}\" x2=\"{cx}\" y2=\"{}\"/></g>", cx - r * 1.6, cx + r * 1.6, cy - r * 1.6, cy + r * 1.6);
    let (tx, anchor) = if cx > w * 0.6 {
        (cx - r * 2.0, "end")
    } else {
        (cx + r * 2.0, "start")
    };
    let ty = if cy > h * 0.5 {
        cy - r * 1.4
    } else {
        cy + r * 2.6
    };
    s += &format!("<text x=\"{tx}\" y=\"{ty}\" text-anchor=\"{anchor}\" font-size=\"{}\" fill=\"#d1453b\" font-family=\"sans-serif\" font-weight=\"bold\">X0 Y0</text>", w.max(h) * 0.04);
    s + "</svg>"
}

/// Where Z0 is, in the words of the setup sheet. Decided like the G-code (`Stock::z_zero`, which `Stock::top_z` reads): `"top"` is
/// the top surface and any other value, unknown ones included, is `zh` above the bottom.
fn z_zero(st: &Stock, units: Units) -> String {
    match st.z_zero() {
        ZZero::Height if st.zh == 0.0 => tr("the bottom of the stock (the bed it lies on)").into(),
        ZZero::Height => tr_f(
            "{h} above the bottom of the stock",
            &[("h", &len(st.zh, units))],
        ),
        ZZero::Top => tr("the top surface of the stock").into(),
    }
}

/// The setup sheet of a job: `parts` are its programs, one per sheet that something is cut from, as `sheets::generate` makes them.
/// With one it is one page. With several the first page is about the whole job and each sheet has a page of its own after it, because
/// each is clamped, zeroed and run by itself.
pub fn html(
    project: &ProjectData,
    parts: &[SheetOutput],
    units: Units,
    info: &SheetInfo,
    project_name: &str,
) -> String {
    let name = if project_name.trim().is_empty() {
        tr("Untitled")
    } else {
        project_name.trim()
    };

    let mut h = String::new();
    h += &format!(
        "<!doctype html><html lang=\"{}\"><head>",
        crate::i18n::language()
    )
    .replace("pseudo", "en");
    h += "<meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">";
    h += &format!("<title>{} - {}</title>", esc(tr("Setup sheet")), esc(name));
    h += "<style>
:root{color-scheme:light}
*{box-sizing:border-box}
body{font:13px/1.45 -apple-system,'Segoe UI',Roboto,Helvetica,Arial,sans-serif;color:#1c1c1c;background:#fff;margin:0;padding:18mm 16mm}
h1{font-size:22px;margin:0 0 2px}h2{font-size:13px;text-transform:uppercase;letter-spacing:.06em;color:#555;border-bottom:1.5px solid #333;padding-bottom:3px;margin:20px 0 8px}
.sub{color:#666;font-size:12px}
.top{display:grid;grid-template-columns:1fr 1fr;gap:18px;align-items:start}
dl{display:grid;grid-template-columns:auto 1fr;gap:3px 14px;margin:0}dt{color:#666}dd{margin:0;font-weight:600}
.pic{width:100%;height:auto;max-height:210px;border:1px solid #ddd;border-radius:6px;background:#fff}
table{width:100%;border-collapse:collapse}th{text-align:left;font-size:11px;text-transform:uppercase;letter-spacing:.05em;color:#666;border-bottom:1px solid #999;padding:4px 6px}
td{padding:5px 6px;border-bottom:1px solid #e3e3e3;vertical-align:top}td:first-child{white-space:nowrap}td.n,th.n{text-align:right;white-space:nowrap}
.dot{display:inline-block;width:10px;height:10px;border-radius:50%;margin-right:6px;vertical-align:-1px}
ul.check{list-style:none;margin:0;padding:0}ul.check li{padding:3px 0 3px 26px;position:relative}ul.check li:before{content:'';position:absolute;left:0;top:5px;width:13px;height:13px;border:1.5px solid #333;border-radius:3px}
.warn{color:#a4161a;font-weight:600}.notes{white-space:pre-wrap;background:#fafafa;border:1px solid #e3e3e3;border-radius:6px;padding:8px 10px}
.foot{margin-top:22px;color:#888;font-size:11px;border-top:1px solid #ddd;padding-top:6px}
.piece{page-break-inside:avoid}
@media print{body{padding:0}@page{margin:14mm}h2{page-break-after:avoid}tr,li{page-break-inside:avoid}}
</style></head><body>";
    h += &format!("<h1>{}</h1><div class=\"sub\">{} &middot; <span id=\"d\"></span> &middot; PatioCNC {}</div><script>try{{document.getElementById('d').textContent=new Date().toLocaleDateString(undefined,{{dateStyle:'long'}})}}catch(e){{}}</script>", esc(name), esc(tr("Setup sheet")), esc(&info.version));

    let found: Vec<Finding> = (job::warnings(project, parts).into_iter())
        .map(|(_, f)| f)
        .collect();
    if !sheets::several(project) {
        h += &(parts.iter())
            .map(|p| setup(project, p, &found, false, units))
            .collect::<String>();
    } else if let [only] = parts {
        // no overview: it would say what this page says
        h += &format!("<h1>{}</h1>", esc(&sheets::numbered(project, only.index)));
        h += &setup(project, only, &found, false, units);
    } else {
        h += &overview(project, parts, &found, units);
        for p in parts {
            h += &format!(
                "<div style=\"page-break-before:always;margin-top:40px\"><h1>{}</h1><div class=\"sub\">{}</div>",
                esc(&sheets::numbered(project, p.index)),
                esc(name)
            );
            h += &setup(project, p, &found, true, units);
            h += "</div>";
        }
    }

    if !project.notes.trim().is_empty() {
        h += &format!(
            "<h2>{}</h2><div class=\"notes\">{}</div>",
            esc(tr("Project notes")),
            esc(project.notes.trim())
        );
    }
    h += &format!("<div class=\"foot\">{}</div></body></html>", esc(tr("Made by PatioCNC. Check the toolpath on screen and run an air cut first on a new setup.")));
    h
}

/// The time spent cutting and how far, in words.
fn cutting(min: f64, len_mm: f64, units: Units) -> String {
    let len = match units {
        Units::Metric => format!("{} mm", trim(len_mm, 0)),
        Units::Imperial => format!("{} in", trim(len_mm / 25.4, 1)),
    };
    tr_f(
        "{time} of {len}",
        &[("time", &duration(min)), ("len", &len)],
    )
}

fn size(st: &Stock, units: Units) -> String {
    format!(
        "{} \u{d7} {} \u{d7} {}",
        len(st.w, units),
        len(st.h, units),
        len(st.t, units)
    )
}

fn material(st: &Stock) -> String {
    (crate::feeds::MATERIALS.iter().find(|m| m.id == st.cut))
        .map_or(st.cut.clone(), |m| crate::i18n::tr_dyn(m.label))
}

/// The first page of a job on several sheets: the sheets in the order they are listed, what all of them need together, and what no
/// sheet's page can say.
fn overview(
    project: &ProjectData,
    parts: &[SheetOutput],
    found: &[Finding],
    units: Units,
) -> String {
    let sum = |of: fn(&Output) -> f64| parts.iter().map(|p| of(&p.out)).sum::<f64>();
    let mut h = format!("<h2>{}</h2><dl>", esc(tr("The job")));
    let mut dl = |k: &str, v: String| {
        h += &format!("<dt>{}</dt><dd>{}</dd>", esc(k), esc(&v));
    };
    if let Some(m) = &project.machine {
        dl(tr("Machine"), m.name.clone());
    }
    dl(tr("Sheets"), parts.len().to_string());
    dl(tr("Estimated time"), duration(sum(|o| o.time_min)));
    dl(
        tr("Cutting"),
        cutting(sum(|o| o.cut_time_min), sum(|o| o.cut_len_mm), units),
    );
    h += "</dl>";

    h += &format!("<h2>{}</h2><table><tr><th>{}</th><th>{}</th><th>{}</th><th>X0 Y0</th><th>Z0</th><th class=\"n\">{}</th></tr>", esc(tr("Sheets")), esc(tr("Sheet")), esc(tr("Stock")), esc(tr("Material")), esc(tr("Time")));
    for p in parts {
        let st = &p.data.stock;
        h += &format!(
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td class=\"n\">{}</td></tr>",
            esc(&sheets::numbered(project, p.index)),
            size(st, units),
            esc(&material(st)),
            esc(zero_name(st.xy_zero())),
            esc(&z_zero(st, units)),
            duration(p.out.time_min)
        );
    }
    h += "</table>";
    h += &tools_table(project, parts, units).0;

    h += &format!("<h2>{}</h2><table><tr><th>#</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th><th class=\"n\">{}</th></tr>", esc(tr("Operations")), esc(tr("Operation")), esc(tr("Sheets")), esc(tr("Shapes")), esc(tr("Tool")), esc(tr("Time")));
    let times: Vec<Timing> = (parts.iter())
        .map(|p| p.out.timing(project.ops.len()))
        .collect();
    for (i, o) in project.ops.iter().enumerate() {
        let on: Vec<&SheetOutput> = (parts.iter())
            .filter(|p| sheets::cuts_with(&p.data, i))
            .collect();
        let shapes: usize = on.iter().map(|p| shapes_of(&p.data, o)).sum();
        let numbers: Vec<String> = on.iter().map(|p| (p.index + 1).to_string()).collect();
        let time = times.iter().filter_map(|t| t.ops.get(i));
        h += &format!("<tr><td>{}{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td class=\"n\">{}</td></tr>",
            dot(i), i + 1, esc(kind_name(o.p.kind)), if on.is_empty() { "-".into() } else { numbers.join(", ") }, shapes, esc(&tool_name(project, o)), duration(time.map(|t| t.total()).sum()));
    }
    h += "</table>";
    // what is wrong on a sheet that has no page stands here too
    let paged = |k: usize| parts.iter().any(|p| p.index == k);
    let here = |f: &&Finding| !f.sheet.is_some_and(paged);
    h += &warnings(project, found.iter().filter(here), units);
    h
}

fn dot(op: usize) -> String {
    format!(
        "<span class=\"dot\" style=\"background:{}\"></span>",
        COLORS[op % COLORS.len()]
    )
}

fn shapes_of(d: &ProjectData, o: &Operation) -> usize {
    d.loops.iter().filter(|l| l.uses_operation(o.id)).count()
}

fn tool_name(d: &ProjectData, o: &Operation) -> String {
    (d.tools.iter().find(|t| t.id == o.p.tool)).map_or("-".to_string(), |t| t.name.clone())
}

/// The same sentences as the window and the command line say.
fn warnings<'a>(
    project: &ProjectData,
    found: impl Iterator<Item = &'a Finding>,
    units: Units,
) -> String {
    let names = crate::unit_text::tool_names(&project.tools);
    let warns: Vec<String> = found
        .map(|f| job::sentence(project, f, units, &names))
        .collect();
    let mut h = String::new();
    if !warns.is_empty() {
        h += &format!("<h2>{}</h2><ul>", esc(tr("Warnings")));
        for w in &warns {
            h += &format!("<li class=\"warn\">{}</li>", esc(w));
        }
        h += "</ul>";
    }
    h
}

/// The tools of `parts`, in the order they are used; with a tool changer, or numbers from the rack or the tools, each tool's slot (T)
/// and length offset (H). Also the first tool's name and how many there are.
fn tools_table(
    data: &ProjectData,
    parts: &[SheetOutput],
    units: Units,
) -> (String, Option<String>, usize) {
    let mut h = String::new();
    let tools: Vec<_> = parts
        .iter()
        .flat_map(|part| part.out.program.tools_used())
        .collect();
    let atc = data.post_caps().tool_change == crate::post::ToolChangeMode::Atc;
    let show_slots = atc
        || tools
            .iter()
            .any(|used| used.tool.from != NumberFrom::FirstUse);
    let tools = merge_tools(tools, show_slots);
    if !tools.is_empty() {
        let slot_head = if show_slots {
            format!(
                "<th class=\"n\">{}</th><th class=\"n\">H</th>",
                esc(tr("Rack slot"))
            )
        } else {
            String::new()
        };
        h += &format!("<h2>{}</h2><table><tr><th>#</th><th>{}</th>{slot_head}<th>{}</th><th class=\"n\">{}</th><th class=\"n\">{}</th><th class=\"n\">{}</th><th class=\"n\">{}</th><th>{}</th></tr>", esc(tr("Tools, in the order they are used")), esc(tr("Tool")), esc(tr("Type")), esc(tr("Diameter")), esc(tr("Speed")), esc(tr("Feed")), esc(tr("Plunge")), esc(tr("Operations")));
        for (i, used) in tools.iter().enumerate() {
            let t = used.tool;
            let details = data.tools.iter().find(|tool| tool.id == t.id);
            let pen = t.shape == "pen";
            let slot = if show_slots {
                format!(
                    "<td class=\"n\">T{}</td><td class=\"n\">H{}</td>",
                    t.number,
                    t.offset()
                )
            } else {
                String::new()
            };
            let speed = details
                .filter(|_| !pen)
                .map_or_else(|| "-".into(), |tool| format!("{} rpm", trim(tool.rpm, 0)));
            let rate = |value: fn(&crate::model::Tool) -> f64| {
                details.map_or_else(|| "-".into(), |tool| feed(value(tool), units))
            };
            h += &format!("<tr><td>{}</td><td>{}</td>{slot}<td>{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td><td>{}</td></tr>",
                i + 1, esc(&t.name), esc(shape_name(&t.shape)), match units { Units::Metric => format!("{} mm", trim(t.dia, 3)), Units::Imperial => len(t.dia, units) },
                speed, rate(|tool| tool.feed), rate(|tool| tool.plunge),
                used.ops.iter().map(|k| (k + 1).to_string()).collect::<Vec<_>>().join(", "));
        }
        h += "</table>";
    }
    (h, tools.first().map(|t| t.tool.name.clone()), tools.len())
}

/// Everything for cutting one sheet: with several, its page lists only what is cut from it. `overview`: a page about the whole job goes
/// before it, which has the warnings about the whole job.
fn setup(
    project: &ProjectData,
    part: &SheetOutput,
    found: &[Finding],
    overview: bool,
    units: Units,
) -> String {
    let of_several = sheets::several(project);
    let data = part.data.as_ref();
    let main = &part.out;
    let st = &data.stock;
    let mut h = String::new();

    // the job in numbers, beside the picture of the stock
    let title = if of_several {
        tr("This sheet")
    } else {
        tr("The job")
    };
    h += &format!("<h2>{}</h2><div class=\"top\"><dl>", esc(title));
    let mut dl = |k: &str, v: String| {
        h += &format!("<dt>{}</dt><dd>{}</dd>", esc(k), esc(&v));
    };
    if let Some(m) = data.machine.as_ref() {
        dl(tr("Machine"), m.name.clone());
    }
    dl(tr("Stock"), size(st, units));
    if !st.cut.is_empty() {
        dl(tr("Material"), material(st));
    }
    dl("X0 Y0", zero_name(st.xy_zero()).to_string());
    dl("Z0", z_zero(st, units));
    dl(tr("Estimated time"), duration(main.time_min));
    dl(
        tr("Cutting"),
        cutting(main.cut_time_min, main.cut_len_mm, units),
    );
    dl(tr("Safe height"), len(data.job.safe, units));
    h += "</dl>";
    h += &diagram(data);
    h += "</div>";

    let (table, first_tool, tools) = tools_table(data, std::slice::from_ref(part), units);
    h += &table;
    if tools > 0 {
        let atc = data.post_caps().tool_change == crate::post::ToolChangeMode::Atc;
        if atc {
            h += &format!("<p class=\"sub\">{}</p>", esc(tr("The machine changes the tools itself: check that each tool is in its slot and its length offset (H) is measured before you start.")));
        } else if tools > 1 {
            h += &format!("<p class=\"sub\">{}</p>", esc(tr("The program stops for each tool change. Touch off Z0 again with the new tool before you resume.")));
        }
    }

    // the operations
    h += &format!("<h2>{}</h2><table><tr><th>#</th><th>{}</th><th>{}</th><th>{}</th><th class=\"n\">{}</th><th class=\"n\">{}</th><th>{}</th><th class=\"n\">{}</th></tr>", esc(tr("Operations")), esc(tr("Operation")), esc(tr("Shapes")), esc(tr("Tool")), esc(tr("Depth")), esc(tr("Pass")), esc(tr("Notes")), esc(tr("Time")));
    let timing = main.timing(data.ops.len());
    for (i, o) in project.ops.iter().enumerate() {
        if of_several && !sheets::cuts_with(data, i) {
            continue;
        }
        let shapes_n = shapes_of(data, o);
        let tool = tool_name(data, o);
        let pass =
            o.p.pass_depth
                .or_else(|| data.tools.iter().find(|t| t.id == o.p.tool).map(|t| t.pd))
                .map_or("-".to_string(), |v| len(v, units));
        let mut flags: Vec<String> = Vec::new();
        if o.p.tabs {
            flags.push(esc(tr("holding tabs")));
        }
        if o.p.air {
            flags.push(format!(
                "<span class=\"warn\">{}</span>",
                esc(tr("air cut: nothing is cut"))
            ));
        }
        if let Some(m) = &o.p.pause {
            flags.push(format!(
                "{}{}",
                esc(tr("pause")),
                if m.is_empty() {
                    String::new()
                } else {
                    format!(": {}", esc(m))
                }
            ));
        }
        if o.p.through && crate::opkind::supports_through(o.p.kind) {
            flags.push(esc(tr("cut through")));
        }
        let t = timing.ops.get(i).map_or(0.0, |t| t.total());
        h += &format!("<tr><td>{}{}</td><td>{}</td><td>{}</td><td>{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td><td>{}</td><td class=\"n\">{}</td></tr>",
            dot(i), i + 1, esc(kind_name(o.p.kind)), shapes_n, esc(&tool), len(o.p.effective_depth(st.t), units), pass, flags.join(", "), duration(t));
    }
    h += "</table>";

    // before you start
    h += &format!(
        "<h2>{}</h2><ul class=\"check\">",
        esc(tr("Before you start"))
    );
    let corner = zero_name(st.xy_zero());
    h += &format!(
        "<li>{}</li>",
        esc(tr(
            "The stock is held down and the clamps are clear of the toolpath."
        ))
    );
    h += &format!(
        "<li>{}</li>",
        esc(&tr_f(
            "X0 Y0 is set at the {corner} of the stock; Z0 is {z}.",
            &[("corner", &corner), ("z", &z_zero(st, units))]
        ))
    );
    if let Some(tool) = &first_tool {
        h += &format!(
            "<li>{}</li>",
            esc(&tr_f(
                "The first tool is in the holder: {tool}.",
                &[("tool", tool)]
            ))
        );
    }
    for r in &describe(data, main, units) {
        if [
            tr("Before you start"),
            tr("At a tool change"),
            tr("Pauses"),
            tr("Air cut"),
        ]
        .contains(&r.label)
        {
            h += &format!(
                "<li{}><b>{}.</b> {}</li>",
                if r.warn { " class=\"warn\"" } else { "" },
                esc(r.label),
                esc(&r.text)
            );
        }
    }
    h += &format!("<li>{}</li></ul>", esc(tr("Dust collection, eye and ear protection are on. A hand on the stop button for the first minute.")));

    let here = |f: &&Finding| !overview || f.sheet == Some(part.index);
    h += &warnings(project, found.iter().filter(here), units);
    h
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sheets::generate;

    #[test]
    fn z_zero_follows_the_gcode_for_every_mode() {
        let mut st = shapes::blank_project().data.stock;
        st.zh = 2.0;
        for (zm, top) in [("top", true), ("h", false), ("bottom", false), ("", false)] {
            st.zm = zm.into();
            assert_eq!(st.top_z() == 0.0, top, "{zm:?}");
            assert_eq!(
                z_zero(&st, Units::Metric).contains("top surface"),
                top,
                "{zm:?}: the sheet must say what the G-code does"
            );
        }
        // a new project: the bed itself, not "0 mm above" it
        let st = shapes::blank_project().data.stock;
        assert_eq!(
            z_zero(&st, Units::Metric),
            "the bottom of the stock (the bed it lies on)"
        );
    }

    fn sheet(units: Units, inch: bool) -> String {
        let mut f = shapes::blank_project();
        f.data.machine = Some(crate::model::Machine::default());
        f.data.tools = crate::setup::starter_tools(crate::setup::ToolChoice {
            inch_sizes: inch,
            ..Default::default()
        });
        crate::sample::fill_kind(&mut f.data, inch, crate::sample::Kind::NamePlate).unwrap();
        f.data.notes += "\nA <b>note</b> & more";
        let parts = generate(&f.data, units).unwrap();
        html(
            &f.data,
            &parts,
            units,
            &SheetInfo {
                version: "0.4.3".into(),
            },
            "My <job>",
        )
    }

    #[test]
    fn the_sheet_has_every_section_and_escapes_text() {
        let s = sheet(Units::Metric, false);
        for want in [
            "The job",
            "Tools, in the order they are used",
            "Operations",
            "Before you start",
            "Project notes",
            "<svg",
            "X0 Y0",
            "200 mm \u{d7} 150 mm \u{d7} 12 mm",
            "Profile outside",
            "My &lt;job&gt;",
            "&lt;b&gt;note&lt;/b&gt; &amp; more",
            "toLocaleDateString",
        ] {
            assert!(s.contains(want), "missing {want:?}");
        }
        assert!(
            !s.contains("<b>note</b>") && !s.contains("My <job>"),
            "text is not escaped"
        );
        assert!(s.contains("PatioCNC 0.4.3"));
    }

    #[test]
    fn inch_sheet_uses_inches() {
        let s = sheet(Units::Imperial, true);
        assert!(
            s.contains(" in\u{a0}") || s.contains(" in<") || s.contains(" in "),
            "no inches"
        );
        assert!(
            s.contains("in/min") && !s.contains("mm/min"),
            "feeds are not in inches"
        );
    }

    #[test]
    fn rack_slots_and_offsets_are_listed_for_a_tool_changer_or_numbered_tools() {
        let rack = || {
            crate::load_project(include_str!("../tests/data/rack_two_tools.project.json"))
                .unwrap()
                .data
        };
        let sheet = |d: &ProjectData| {
            html(
                d,
                &sheets::generate(d, Units::Metric).unwrap(),
                Units::Metric,
                &SheetInfo {
                    version: "0".into(),
                },
                "t",
            )
        };
        // Mach3 / LinuxCNC with a rack: slots 5 and 7, H the slot number
        let s = sheet(&rack());
        assert!(
            s.contains("<th class=\"n\">Rack slot</th><th class=\"n\">H</th>")
                && s.contains(">T5</td><td class=\"n\">H5<")
                && s.contains(">T7</td><td class=\"n\">H7<"),
            "{s}"
        );
        assert!(s.contains("in its slot") && !s.contains("The program stops for each tool change"));
        // a tool changer without a rack still lists the numbers it writes (order of first use)
        let mut d = rack();
        d.machine.as_mut().unwrap().tool_table.clear();
        let s = sheet(&d);
        assert!(s.contains(">T1</td>") && s.contains(">T2</td>"));
        // GRBL with a rack: the numbers came from the rack, so they are listed
        d = rack();
        d.machine.as_mut().unwrap().post = Some("builtin:grbl".into());
        let s = sheet(&d);
        assert!(s.contains(">T5</td>") && s.contains("The program stops for each tool change"));
        // GRBL without any number: as before
        d.machine.as_mut().unwrap().tool_table.clear();
        let s = sheet(&d);
        assert!(!s.contains("Rack slot") && !s.contains(">T1</td>"));
        // a number on one tool is enough to list them
        d.tools[1].number = Some(4);
        assert!(sheet(&d).contains(">T4</td>"));
    }

    #[test]
    fn air_cut_and_pauses_show_up() {
        let mut f = shapes::blank_project();
        f.data.machine = Some(crate::model::Machine::default());
        f.data.tools = crate::setup::starter_tools(Default::default());
        crate::sample::fill_kind(&mut f.data, false, crate::sample::Kind::NamePlate).unwrap();
        f.data.ops[0].p.air = true;
        f.data.ops[1].p.pause = Some("Vacuum the chips".into());
        let parts = sheets::generate(&f.data, Units::Metric).unwrap();
        let s = html(
            &f.data,
            &parts,
            Units::Metric,
            &SheetInfo {
                version: "0".into(),
            },
            "t",
        );
        assert!(s.contains("air cut: nothing is cut") && s.contains("Vacuum the chips"));
    }

    #[test]
    fn diagram_work_zero_handles_all_modes_and_small_stock_clamping() {
        let mut f = shapes::blank_project();
        // Normal stock (200 x 150): diagram origin matches physical coordinates (SVG Y is inverted: cy = h - zy).
        f.data.stock.w = 200.0;
        f.data.stock.h = 150.0;
        for (zr, want_cx, want_cy) in [
            ("ll", 0.0, 150.0),
            ("lr", 200.0, 150.0),
            ("ul", 0.0, 0.0),
            ("ur", 200.0, 0.0),
            ("c", 100.0, 75.0),
            ("", 0.0, 150.0),
            ("unknown", 0.0, 150.0),
        ] {
            f.data.stock.zr = zr.into();
            let svg = diagram(&f.data);
            let want = format!("<circle cx=\"{want_cx}\" cy=\"{want_cy}\"");
            assert!(
                svg.contains(&want),
                "normal stock mode {zr:?}: missing {want} in {svg}"
            );
        }

        // Small stock (< 1 mm): SVG display box clamps to (1.0, 1.0), and the origin marker tracks the clamped box
        // while Stock::work_zero_xy() keeps physical coordinates unclamped.
        for (sw, sh) in [(0.4, 0.2), (0.0, 0.0)] {
            f.data.stock.w = sw;
            f.data.stock.h = sh;
            for (zr, want_cx, want_cy, phys_x, phys_y) in [
                ("ll", 0.0, 1.0, 0.0, 0.0),
                ("lr", 1.0, 1.0, sw, 0.0),
                ("ul", 0.0, 0.0, 0.0, sh),
                ("ur", 1.0, 0.0, sw, sh),
                ("c", 0.5, 0.5, sw / 2.0, sh / 2.0),
                ("", 0.0, 1.0, 0.0, 0.0),
                ("unknown", 0.0, 1.0, 0.0, 0.0),
            ] {
                f.data.stock.zr = zr.into();
                assert_eq!(
                    f.data.stock.work_zero_xy(),
                    (phys_x, phys_y),
                    "physical work_zero_xy must stay unclamped for ({sw}, {sh}) mode {zr:?}"
                );
                let svg = diagram(&f.data);
                let want = format!("<circle cx=\"{want_cx}\" cy=\"{want_cy}\"");
                assert!(
                    svg.contains(&want),
                    "small stock ({sw}x{sh}) mode {zr:?}: missing clamped marker {want} in {svg}"
                );
            }
        }
    }
}
