//! Physical display DPI, separate from the OS/UI scaling factor. Query the monitor containing the window;
//! missing or implausible monitor metadata falls back to the OS scaling estimate in `zoomcard`.
use eframe::egui;
use raw_window_handle::HasWindowHandle;

const READING: &str = "physical_display_dpi";

pub fn detected(ctx: &egui::Context) -> Option<f64> {
    ctx.data(|d| d.get_temp::<Option<f64>>(egui::Id::unique(READING)))
        .flatten()
}

/// Native queries are limited to once a second, and refreshed immediately when the OS reports a monitor change.
pub fn update(ctx: &egui::Context, frame: &eframe::Frame) {
    let key = egui::Id::unique("display_dpi_probe");
    let signature = ctx.input(|i| {
        (
            i.viewport().monitor_size,
            i.viewport().native_pixels_per_point,
        )
    });
    let last =
        ctx.data(|d| d.get_temp::<(std::time::Instant, (Option<egui::Vec2>, Option<f32>))>(key));
    if last.is_some_and(|(at, sig)| sig == signature && at.elapsed().as_secs_f32() < 1.0) {
        return;
    }
    let dpi = frame
        .window_handle()
        .ok()
        .and_then(|h| platform::detect(h.as_raw(), ctx));
    ctx.data_mut(|d| {
        d.insert_temp(key, (std::time::Instant::now(), signature));
        d.insert_temp(egui::Id::unique(READING), dpi.filter(|v| valid(*v)));
    });
}

fn valid(dpi: f64) -> bool {
    dpi.is_finite() && (30.0..=1000.0).contains(&dpi)
}

/// Use both axes, checking for missing/bogus physical dimensions. Rotate the dimensions when needed.
#[cfg(any(target_os = "linux", target_os = "macos", test))]
fn from_dimensions(px: [f64; 2], mm: [f64; 2]) -> Option<f64> {
    if !px.into_iter().chain(mm).all(|v| v.is_finite() && v > 0.0) {
        return None;
    }
    let candidate = |mm: [f64; 2]| {
        let (x, y) = (px[0] * 25.4 / mm[0], px[1] * 25.4 / mm[1]);
        (valid(x) && valid(y) && (x / y - 1.0).abs() < 0.15).then_some((x + y) / 2.0)
    };
    candidate(mm).or_else(|| candidate([mm[1], mm[0]]))
}

#[cfg(target_os = "linux")]
mod platform {
    use super::*;
    use raw_window_handle::RawWindowHandle;
    use x11rb::{
        connection::Connection,
        protocol::{randr::ConnectionExt as _, xproto::ConnectionExt as _},
    };

    pub fn detect(handle: RawWindowHandle, ctx: &egui::Context) -> Option<f64> {
        let win = match handle {
            RawWindowHandle::Xlib(h) => h.window as u32,
            RawWindowHandle::Xcb(h) => h.window.get(),
            RawWindowHandle::Wayland(_) => return wayland::detect(ctx),
            _ => return None,
        };
        let (c, _) = x11rb::connect(None).ok()?;
        let geometry = c.get_geometry(win).ok()?.reply().ok()?;
        let origin = c
            .translate_coordinates(win, geometry.root, 0, 0)
            .ok()?
            .reply()
            .ok()?;
        let window = [
            origin.dst_x as f64,
            origin.dst_y as f64,
            geometry.width as f64,
            geometry.height as f64,
        ];
        let monitors = c
            .randr_get_monitors(geometry.root, true)
            .ok()?
            .reply()
            .ok()?
            .monitors;
        let monitor = monitors.iter().max_by(|a, b| {
            let overlap = |m: &x11rb::protocol::randr::MonitorInfo| {
                overlap(
                    window,
                    [m.x as f64, m.y as f64, m.width as f64, m.height as f64],
                )
            };
            overlap(a).total_cmp(&overlap(b))
        })?;
        if overlap(
            window,
            [
                monitor.x as f64,
                monitor.y as f64,
                monitor.width as f64,
                monitor.height as f64,
            ],
        ) == 0.0
        {
            return None;
        }
        // A RandR logical monitor can combine several outputs. Only trust a single physical panel.
        if monitor.outputs.len() != 1 {
            return None;
        }
        c.flush().ok()?;
        from_dimensions(
            [monitor.width as f64, monitor.height as f64],
            [
                monitor.width_in_millimeters as f64,
                monitor.height_in_millimeters as f64,
            ],
        )
    }

    fn overlap(a: [f64; 4], b: [f64; 4]) -> f64 {
        (f64::min(a[0] + a[2], b[0] + b[2]) - f64::max(a[0], b[0])).max(0.0)
            * (f64::min(a[1] + a[3], b[1] + b[3]) - f64::max(a[1], b[1])).max(0.0)
    }

    mod wayland {
        use super::*;
        use wayland_client::{
            protocol::{wl_output, wl_registry},
            Connection, Dispatch, Proxy, QueueHandle, WEnum,
        };
        #[derive(Default)]
        struct Output {
            mm: [f64; 2],
            px: [f64; 2],
        }
        #[derive(Default)]
        struct State {
            outputs: std::collections::BTreeMap<u32, Output>,
        }
        impl Dispatch<wl_registry::WlRegistry, ()> for State {
            fn event(
                state: &mut Self,
                registry: &wl_registry::WlRegistry,
                event: wl_registry::Event,
                _: &(),
                _: &Connection,
                q: &QueueHandle<Self>,
            ) {
                if let wl_registry::Event::Global {
                    name,
                    interface,
                    version,
                } = event
                {
                    if interface == "wl_output" {
                        let output =
                            registry.bind::<wl_output::WlOutput, _, _>(name, version.min(4), q, ());
                        state
                            .outputs
                            .insert(output.id().protocol_id(), Output::default());
                    }
                }
            }
        }
        impl Dispatch<wl_output::WlOutput, ()> for State {
            fn event(
                state: &mut Self,
                output: &wl_output::WlOutput,
                event: wl_output::Event,
                _: &(),
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
                let Some(o) = state.outputs.get_mut(&output.id().protocol_id()) else {
                    return;
                };
                match event {
                    wl_output::Event::Geometry {
                        physical_width,
                        physical_height,
                        ..
                    } => o.mm = [physical_width as f64, physical_height as f64],
                    wl_output::Event::Mode {
                        flags: WEnum::Value(flags),
                        width,
                        height,
                        ..
                    } if flags.contains(wl_output::Mode::Current) => {
                        o.px = [width as f64, height as f64]
                    }
                    _ => {}
                }
            }
        }
        pub(super) fn detect(ctx: &egui::Context) -> Option<f64> {
            let connection = Connection::connect_to_env().ok()?;
            let mut queue = connection.new_event_queue();
            let mut state = State::default();
            let _registry = connection.display().get_registry(&queue.handle(), ());
            queue.roundtrip(&mut state).ok()?; // globals
            queue.roundtrip(&mut state).ok()?; // output geometry and current modes
            let size = ctx.input(|i| i.viewport().monitor_size)? * ctx.pixels_per_point();
            // Wayland does not expose global window positions. Match the current monitor's pixel dimensions.
            // Same-resolution panels are safe only when they also report the same physical density.
            select(state.outputs.values(), [size.x as f64, size.y as f64])
        }
        fn select<'a>(outputs: impl Iterator<Item = &'a Output>, size: [f64; 2]) -> Option<f64> {
            let mut candidates = outputs.filter(|o| matches_size(o.px, size));
            let first = candidates.next()?;
            let dpi = from_dimensions(first.px, first.mm)?;
            for output in candidates {
                if (from_dimensions(output.px, output.mm)? - dpi).abs() > 0.5 {
                    return None;
                }
            }
            Some(dpi)
        }
        fn matches_size(a: [f64; 2], b: [f64; 2]) -> bool {
            ((a[0] - b[0]).abs() < 2.0 && (a[1] - b[1]).abs() < 2.0)
                || ((a[0] - b[1]).abs() < 2.0 && (a[1] - b[0]).abs() < 2.0)
        }
        #[cfg(test)]
        mod tests {
            use super::*;
            #[test]
            fn wayland_matches_the_monitor_and_avoids_ambiguous_densities() {
                let a = Output {
                    px: [3840.0, 2160.0],
                    mm: [600.0, 337.5],
                };
                let b = Output {
                    px: [1920.0, 1080.0],
                    mm: [600.0, 337.5],
                };
                assert!(
                    (select([&a, &b].into_iter(), [3840.0, 2160.0]).unwrap() - 162.56).abs() < 1e-6
                );
                assert!(select([&a, &a].into_iter(), [2160.0, 3840.0]).is_some());
                let c = Output {
                    px: a.px,
                    mm: [700.0, 393.75],
                };
                assert!(select([&a, &c].into_iter(), a.px).is_none());
                assert!(select([&a].into_iter(), [2560.0, 1440.0]).is_none());
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn monitor_overlap_follows_the_window_including_negative_coordinates() {
            let monitors = [[-1920.0, 0.0, 1920.0, 1080.0], [0.0, 0.0, 3840.0, 2160.0]];
            assert!(
                overlap([-800.0, 100.0, 1000.0, 800.0], monitors[0])
                    > overlap([-800.0, 100.0, 1000.0, 800.0], monitors[1])
            );
            assert!(
                overlap([-100.0, 100.0, 1000.0, 800.0], monitors[0])
                    < overlap([-100.0, 100.0, 1000.0, 800.0], monitors[1])
            );
        }
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use super::*;
    use std::ffi::c_void;
    #[link(name = "user32")]
    extern "system" {
        fn MonitorFromWindow(window: *mut c_void, flags: u32) -> *mut c_void;
    }
    #[link(name = "shcore")]
    extern "system" {
        fn GetDpiForMonitor(monitor: *mut c_void, kind: i32, x: *mut u32, y: *mut u32) -> i32;
    }
    pub fn detect(handle: raw_window_handle::RawWindowHandle, _: &egui::Context) -> Option<f64> {
        let raw_window_handle::RawWindowHandle::Win32(h) = handle else {
            return None;
        };
        let (mut x, mut y) = (0, 0);
        // MDT_RAW_DPI (2) is physical density; effective DPI would just repeat the Windows scaling preference.
        unsafe {
            let monitor = MonitorFromWindow(h.hwnd.get() as *mut c_void, 2);
            if monitor.is_null() || GetDpiForMonitor(monitor, 2, &mut x, &mut y) < 0 {
                return None;
            }
        }
        let dpi = (x as f64 + y as f64) / 2.0;
        valid(dpi).then_some(dpi)
    }
}

#[cfg(target_os = "macos")]
#[allow(unexpected_cfgs)] // objc 0.2's msg_send macro checks its crate's optional cargo-clippy feature.
mod platform {
    use super::*;
    use objc::{msg_send, runtime::Object, sel, sel_impl};
    #[repr(C)]
    struct Size {
        width: f64,
        height: f64,
    }
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGDisplayScreenSize(display: u32) -> Size;
        fn CGDisplayCopyDisplayMode(display: u32) -> *mut std::ffi::c_void;
        fn CGDisplayModeGetPixelWidth(mode: *mut std::ffi::c_void) -> usize;
        fn CGDisplayModeGetPixelHeight(mode: *mut std::ffi::c_void) -> usize;
        fn CGDisplayModeRelease(mode: *mut std::ffi::c_void);
    }
    pub fn detect(handle: raw_window_handle::RawWindowHandle, _: &egui::Context) -> Option<f64> {
        let raw_window_handle::RawWindowHandle::AppKit(h) = handle else {
            return None;
        };
        // Run on the GUI thread. NSScreen identifies the display of this window, including external/Retina panels.
        unsafe {
            let view = h.ns_view.as_ptr() as *mut Object;
            let window: *mut Object = msg_send![view, window];
            if window.is_null() {
                return None;
            }
            let screen: *mut Object = msg_send![window, screen];
            if screen.is_null() {
                return None;
            }
            let dict: *mut Object = msg_send![screen, deviceDescription];
            let string = objc::runtime::Class::get("NSString")?;
            let key: *mut Object =
                msg_send![string, stringWithUTF8String: c"NSScreenNumber".as_ptr()];
            let number: *mut Object = msg_send![dict, objectForKey: key];
            if number.is_null() {
                return None;
            }
            let display: u32 = msg_send![number, unsignedIntValue];
            let mm = CGDisplayScreenSize(display);
            let mode = CGDisplayCopyDisplayMode(display);
            if mode.is_null() {
                return None;
            }
            let pixels = [
                CGDisplayModeGetPixelWidth(mode) as f64,
                CGDisplayModeGetPixelHeight(mode) as f64,
            ];
            CGDisplayModeRelease(mode);
            from_dimensions(pixels, [mm.width, mm.height])
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
mod platform {
    pub fn detect(_: raw_window_handle::RawWindowHandle, _: &eframe::egui::Context) -> Option<f64> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn physical_dimensions_detect_density_and_reject_bad_metadata() {
        assert!((from_dimensions([3840.0, 2160.0], [600.0, 337.5]).unwrap() - 162.56).abs() < 1e-6);
        assert!((from_dimensions([2160.0, 3840.0], [600.0, 337.5]).unwrap() - 162.56).abs() < 1e-6);
        for mm in [
            [0.0, 0.0],
            [600.0, 0.0],
            [1.0, 1.0],
            [600.0, 100.0],
            [f64::NAN, 337.5],
        ] {
            assert!(from_dimensions([3840.0, 2160.0], mm).is_none());
        }
    }
    #[test]
    fn detection_precedes_system_scaling_and_manual_calibration_can_override_it() {
        let ctx = egui::Context::default();
        assert_eq!(crate::zoomcard::display_dpi(&ctx, None), 96.0);
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique(READING), Some(163.0_f64)));
        assert_eq!(crate::zoomcard::display_dpi(&ctx, None), 163.0);
        assert_eq!(crate::zoomcard::display_dpi(&ctx, Some(165.0)), 165.0);
        assert_eq!(crate::zoomcard::display_dpi(&ctx, Some(f64::NAN)), 163.0);
    }
}
