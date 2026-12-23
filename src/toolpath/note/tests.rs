use super::*;
#[test]
fn a_note_keeps_its_text_and_knows_its_operation() {
    let n = Note::of_op(2, depth_note("Op 3: "));
    assert_eq!(
        (n.level, n.op, n.code),
        (NoteLevel::Warning, Some(2), NoteCode::DepthExceedsStock)
    );
    assert_eq!(n.text, "⚠ Op 3: depth exceeds stock thickness.");
    assert_eq!(n.plain(), "depth exceeds stock thickness.");
    let e = Note::of_op(0, no_shapes_note(0));
    assert_eq!((e.level, e.code), (NoteLevel::Info, NoteCode::NoShapes));
    assert_eq!(format!("{e}"), "Op 1 has no shapes.");
    assert!(e.contains("no shapes"), "a note reads as its text");
}

/// The identifiers are the public contract: unique, `category.kebab-name`, the category's own prefix, and the released ones
/// unchanged. A new code is appended to this list; an entry is never edited or removed.
#[test]
fn ids_are_unique_and_stable() {
    let mut seen = std::collections::BTreeSet::new();
    for c in NoteCode::ALL {
        let id = c.id();
        assert!(seen.insert(id), "duplicate id {id}");
        let (cat, name) = id.split_once('.').unwrap();
        assert_eq!(cat, c.category().id(), "{id} is filed under its category");
        assert!(
            !name.is_empty()
                && name
                    .chars()
                    .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-'),
            "{id} is kebab case"
        );
        assert_eq!(NoteCode::from_id(id), Some(*c));
    }
    // released identifiers (append only)
    for id in [
        "operation.no-shapes",
        "stock.depth-exceeds-thickness",
        "stock.shapes-outside",
        "machine.stock-exceeds-area",
        "general.shapes-without-operation",
        "machine.limits-held",
        "general.other",
    ] {
        assert!(NoteCode::from_id(id).is_some(), "{id} was removed");
    }
}

#[test]
fn context_and_remedy_and_serialized_form() {
    let n = Note::warning("⚠ Op 2: tabs too high.")
        .op(1)
        .setting(Setting::TabHeight)
        .value("height", 3.25, Unit::Mm);
    assert_eq!(
        n.remedy(),
        Remedy::Setting {
            op: Some(1),
            setting: Setting::TabHeight
        }
    );
    let j = serde_json::to_value(&n).unwrap();
    assert_eq!(j["code"], "general.other");
    assert_eq!(j["level"], "warning");
    assert_eq!(j["op"], 2);
    assert_eq!(j["setting"], "TabHeight");
    assert_eq!(j["values"][0]["unit"], "mm");
    assert_eq!(j["text"], "tabs too high.");
    // the documented shape: every field present, absent context `null` or `[]`
    assert_eq!(j.as_object().map(|o| o.len()), Some(16));
    assert!(j["operation"].is_null() && j["post_line"].is_null());
    assert_eq!(j["shapes"], serde_json::json!([]));

    let id = OperationId::from_wire(7).unwrap();
    let e = Note::error(NoteCode::NoTool, "x").for_op(0, id);
    assert_eq!((e.op, e.context().operation), (Some(0), Some(id)));
    // an operation already named stays
    let other = Note::error(NoteCode::Internal, "y").op(3).for_op(0, id);
    assert_eq!((other.op, other.context().operation), (Some(3), None));
    assert_eq!(other.remedy(), Remedy::Report);
    assert_eq!(
        Note::info("z").code(NoteCode::PostNote).remedy(),
        Remedy::Post
    );
    // the stock and the machine are fixed where they are edited, even when a tool met them
    let travel = Note::error(NoteCode::OutsideTravel, "x")
        .op(0)
        .tool(ToolRole::Second, Some("t"));
    assert_eq!(travel.remedy(), Remedy::Machine);
    let clamp = Note::error(NoteCode::ClampCollision, "x")
        .op(0)
        .tool(ToolRole::Main, None);
    assert_eq!(clamp.remedy(), Remedy::Stock);
    // relief and picture cards have no shapes row
    for c in [NoteCode::ReliefNoModel, NoteCode::PhotoNoPicture] {
        assert_eq!(Note::error(c, "x").op(0).remedy(), Remedy::None);
    }
    // a tool's own value without a role: the main tool
    assert_eq!(
        Note::error(NoteCode::HolderReach, "x").op(2).remedy(),
        Remedy::Tool {
            op: Some(2),
            role: ToolRole::Main
        }
    );
    assert!(Note::info("z").ctx.is_none(), "no context, no allocation");
}
