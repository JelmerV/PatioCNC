//! Desktop clipboard import for vector artwork and pictures.
use clipboard_rs::common::RustImage;
use clipboard_rs::{Clipboard, ClipboardContext};
use eframe::egui::{self, Event, Key, Modifiers};
use std::cell::RefCell;

thread_local! {
    // On X11 the clipboard context starts a listener thread that lives as long as the application.
    static CLIPBOARD: RefCell<Option<ClipboardContext>> = const { RefCell::new(None) };
}

/// egui-winit (0.27 to 0.38) consumes the paste key press to emit a text-only Paste event.
/// The release still arrives. A V release without a matching press covers releasing
/// Ctrl/Cmd first. Keep egui's original text event for focused text fields.
pub fn forward_shortcut(ctx: &egui::Context, raw: &mut egui::RawInput) {
    let (focused, mut v_pressed) = ctx.input(|i| (i.focused, i.key_down(Key::V)));
    if !focused || !raw.focused || ctx.egui_wants_keyboard_input() {
        return;
    }

    let mut paste = false;
    for event in &raw.events {
        match event {
            Event::WindowFocused(_) => return,
            Event::Key {
                key: Key::V,
                pressed,
                ..
            } => {
                paste |= !pressed && !v_pressed;
                v_pressed = *pressed;
            }
            Event::Key {
                key: Key::Paste,
                pressed: false,
                ..
            } => paste = true,
            _ => {}
        }
    }

    if paste {
        for pressed in [true, false] {
            raw.events.push(Event::Key {
                key: Key::V,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::COMMAND,
            });
        }
    }
}

pub(crate) enum Artwork {
    Svg(Vec<u8>),
    Picture(Vec<u8>),
}

fn is_svg_text(text: &str) -> bool {
    if !text
        .trim_start_matches('\u{feff}')
        .trim_start()
        .starts_with('<')
    {
        return false;
    }
    let options = roxmltree::ParsingOptions {
        allow_dtd: true,
        ..Default::default()
    };
    roxmltree::Document::parse_with_options(text, options)
        .is_ok_and(|doc| doc.root_element().has_tag_name("svg"))
}

pub(crate) fn read_artwork() -> clipboard_rs::Result<Option<Artwork>> {
    CLIPBOARD.with_borrow_mut(|clipboard| {
        let context = match clipboard {
            Some(context) => context,
            None => clipboard.insert(ClipboardContext::new()?),
        };
        read_formats(context)
    })
}

fn read_formats(clipboard: &ClipboardContext) -> clipboard_rs::Result<Option<Artwork>> {
    const SVG_FORMATS: &[&str] = &[
        "image/svg+xml",
        "public.svg-image",
        "image/x-inkscape-svg",
        "SVG",
    ];
    const PICTURE_FORMATS: &[&str] = &[
        "image/png",
        "PNG",
        "public.png",
        "image/jpeg",
        "public.jpeg",
        "image/bmp",
    ];

    let formats = clipboard.available_formats().unwrap_or_default();
    let buffer = |names: &[&str]| {
        names
            .iter()
            .filter_map(|name| {
                formats
                    .iter()
                    .find(|format| format.eq_ignore_ascii_case(name))
            })
            .find_map(|format| {
                clipboard
                    .get_buffer(format)
                    .ok()
                    .filter(|bytes| !bytes.is_empty())
            })
    };
    // Vector apps often advertise a PNG preview alongside their SVG.
    if let Some(bytes) = buffer(SVG_FORMATS) {
        return Ok(Some(Artwork::Svg(bytes)));
    }
    if let Ok(text) = clipboard.get_text() {
        if is_svg_text(&text) {
            return Ok(Some(Artwork::Svg(text.into_bytes())));
        }
    }
    if let Some(bytes) = buffer(PICTURE_FORMATS) {
        return Ok(Some(Artwork::Picture(bytes)));
    }
    let Ok(image) = clipboard.get_image() else {
        return Ok(None);
    };
    Ok(Some(Artwork::Picture(image.to_png()?.get_bytes().to_vec())))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(pressed: bool, modifiers: Modifiers) -> Event {
        Event::Key {
            key: Key::V,
            physical_key: Some(Key::V),
            pressed,
            repeat: false,
            modifiers,
        }
    }

    #[test]
    fn paste_release_reaches_the_editor_even_if_ctrl_was_released_first() {
        let ctx = egui::Context::default();
        let _ = crate::headless::run_pass(&ctx, egui::RawInput::default(), |_| {});
        for modifiers in [Modifiers::COMMAND, Modifiers::NONE] {
            let mut input = egui::RawInput {
                events: vec![v(false, modifiers)],
                ..Default::default()
            };
            forward_shortcut(&ctx, &mut input);
            let _ = crate::headless::run_pass(&ctx, input, |ctx| {
                assert!(ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::V)));
            });
        }
    }

    #[test]
    fn plain_v_and_text_edit_paste_keep_their_existing_events() {
        let ctx = egui::Context::default();
        let _ = crate::headless::run_pass(&ctx, egui::RawInput::default(), |_| {});
        let input = egui::RawInput {
            events: vec![v(true, Modifiers::NONE)],
            ..Default::default()
        };
        let _ = crate::headless::run_pass(&ctx, input, |_| {});
        let mut release = egui::RawInput {
            events: vec![v(false, Modifiers::NONE)],
            ..Default::default()
        };
        forward_shortcut(&ctx, &mut release);
        assert_eq!(release.events.len(), 1);
        let _ = crate::headless::run_pass(&ctx, release, |_| {});

        ctx.memory_mut(|m| m.request_focus(egui::Id::unique("text field")));
        let paste = Event::Paste("example".into());
        let mut input = egui::RawInput {
            events: vec![paste.clone(), v(false, Modifiers::COMMAND)],
            ..Default::default()
        };
        forward_shortcut(&ctx, &mut input);
        assert_eq!(input.events, [paste, v(false, Modifiers::COMMAND)]);
    }

    #[test]
    fn svg_text_requires_an_svg_root() {
        assert!(is_svg_text(
            r#"<?xml version="1.0"?><!-- artwork --><svg xmlns="http://www.w3.org/2000/svg"/>"#
        ));
        assert!(is_svg_text(
            r#"<s:svg xmlns:s="http://www.w3.org/2000/svg"/>"#
        ));
        assert!(!is_svg_text("<html><svg/></html>"));
        assert!(!is_svg_text("Writing about <svg/>"));
    }
}
