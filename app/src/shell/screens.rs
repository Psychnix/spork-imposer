// SPDX-License-Identifier: GPL-3.0-or-later

//! Where a further window of a document opens when the screens changed since it was saved
//! (spec `files.md` 15.1). egui knows no list of screens: Windows is asked for the one the
//! window is on; macOS and X11 move a window onto a screen themselves; under Wayland the
//! program places no window at all.
//!
//! The arithmetic is free of the window system, so it is tested everywhere. A rectangle is
//! `[x, y, width, height]`.

/// `rect` no larger than `work`.
fn shrunk(rect: [f32; 4], work: [f32; 4]) -> [f32; 4] {
    [rect[0], rect[1], rect[2].min(work[2]), rect[3].min(work[3])]
}

/// `rect` in the middle of `work`, shrunk if it is larger.
#[must_use]
pub fn centred(rect: [f32; 4], work: [f32; 4]) -> [f32; 4] {
    let [_, _, width, height] = shrunk(rect, work);
    [
        work[0] + (work[2] - width) / 2.0,
        work[1] + (work[3] - height) / 2.0,
        width,
        height,
    ]
}

/// `rect` moved inside `work`, shrunk if it is larger; a rectangle that lies inside stays.
#[must_use]
pub fn pushed_in(rect: [f32; 4], work: [f32; 4]) -> [f32; 4] {
    let [x, y, width, height] = shrunk(rect, work);
    [
        x.max(work[0]).min(work[0] + work[2] - width),
        y.max(work[1]).min(work[1] + work[3] - height),
        width,
        height,
    ]
}

/// Where a window of `rect` opens: `nearest` is the work area of the screen it is on or partly
/// on, `None` when it is on no screen (it is centred on the `primary` one then).
#[must_use]
pub fn fit(rect: [f32; 4], nearest: Option<[f32; 4]>, primary: [f32; 4]) -> [f32; 4] {
    match nearest {
        Some(work) => pushed_in(rect, work),
        None => centred(rect, primary),
    }
}

/// Whether the program runs under Wayland, where it cannot place a window. Only the presence of
/// the variable is looked at.
#[must_use]
pub fn wayland() -> bool {
    cfg!(all(unix, not(target_os = "macos")))
        && std::env::var_os("WAYLAND_DISPLAY").is_some_and(|value| !value.is_empty())
}

/// The outer rectangle (logical points, saved at `ppp` pixels per point) a window opens with on
/// the screens there are now.
#[cfg(windows)]
#[must_use]
pub fn on_screens(rect: [f32; 4], ppp: f32) -> [f32; 4] {
    let physical = rect.map(|v| v * ppp);
    let Some(screens) = win32::screens(physical) else {
        return rect;
    };
    let fitted = fit(physical, screens.nearest, screens.primary);
    // The window opens at the scale of the screen it lands on.
    let scale = if screens.nearest.is_some() {
        screens.nearest_scale
    } else {
        screens.primary_scale
    };
    in_points(rect, ppp, fitted, scale)
}

/// `fitted` (physical pixels) in logical points at the `scale` of the screen it lies on; the
/// saved `rect` (points at `ppp`) exactly when neither place nor scale changed.
#[must_use]
pub fn in_points(rect: [f32; 4], ppp: f32, fitted: [f32; 4], scale: f32) -> [f32; 4] {
    let physical = rect.map(|v| v * ppp);
    let same_place = fitted
        .iter()
        .zip(physical)
        .all(|(a, b)| (a - b).abs() < 0.01);
    if same_place && (scale - ppp).abs() < 1e-3 {
        rect
    } else if scale > 0.0 {
        fitted.map(|v| v / scale)
    } else {
        fitted.map(|v| v / ppp)
    }
}

/// Elsewhere the window system sees to it.
#[cfg(not(windows))]
#[must_use]
pub fn on_screens(rect: [f32; 4], _ppp: f32) -> [f32; 4] {
    rect
}

#[cfg(windows)]
mod win32 {
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL,
        MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint, MonitorFromRect,
    };
    use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};

    /// The screens a window is placed on: work areas in physical pixels and scales in pixels
    /// per point.
    pub(super) struct Screens {
        /// The work area of the screen the window is on, if it is on one.
        pub nearest: Option<[f32; 4]>,
        /// The scale of that screen.
        pub nearest_scale: f32,
        /// The work area of the primary screen.
        pub primary: [f32; 4],
        /// The scale of the primary screen.
        pub primary_scale: f32,
    }

    /// The screen `rect` (physical pixels) is on, if it is on one, and the primary screen.
    #[allow(unsafe_code, reason = "the Win32 calls that ask about the screens")]
    pub(super) fn screens(rect: [f32; 4]) -> Option<Screens> {
        let [x, y, width, height] = rect;
        // A cast from a float saturates.
        let bounds = RECT {
            left: x as i32,
            top: y as i32,
            right: (x + width) as i32,
            bottom: (y + height) as i32,
        };
        // SAFETY: the calls only read the rectangle and the point they are given.
        let (on, nearest, primary) = unsafe {
            (
                MonitorFromRect(&raw const bounds, MONITOR_DEFAULTTONULL),
                MonitorFromRect(&raw const bounds, MONITOR_DEFAULTTONEAREST),
                MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY),
            )
        };
        let primary_area = work_area(primary)?;
        let nearest_area = if on.is_null() {
            None
        } else {
            work_area(nearest)
        };
        Some(Screens {
            nearest: nearest_area,
            nearest_scale: scale(nearest),
            primary: primary_area,
            primary_scale: scale(primary),
        })
    }

    /// The scale of `monitor` in pixels per point; 0 when it cannot be read.
    #[allow(
        unsafe_code,
        reason = "the Win32 call that reads the scale of a screen"
    )]
    fn scale(monitor: HMONITOR) -> f32 {
        let (mut x, mut y) = (0u32, 0u32);
        // SAFETY: the call writes the two numbers it is given.
        let result =
            unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &raw mut x, &raw mut y) };
        if result == 0 && x > 0 {
            x as f32 / 96.0
        } else {
            0.0
        }
    }

    #[allow(unsafe_code, reason = "the Win32 call that reads a screen")]
    fn work_area(monitor: HMONITOR) -> Option<[f32; 4]> {
        let mut info = MONITORINFO {
            cbSize: u32::try_from(size_of::<MONITORINFO>()).ok()?,
            ..MONITORINFO::default()
        };
        // SAFETY: `info` is a valid structure whose size is set.
        let ok = unsafe { GetMonitorInfoW(monitor, &raw mut info) };
        let work = info.rcWork;
        (ok != 0).then(|| {
            [
                work.left as f32,
                work.top as f32,
                (work.right - work.left) as f32,
                (work.bottom - work.top) as f32,
            ]
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PRIMARY: [f32; 4] = [0.0, 0.0, 1920.0, 1040.0];
    const LEFT: [f32; 4] = [-1280.0, 0.0, 1280.0, 1000.0];

    #[test]
    fn a_window_on_no_screen_is_centred_on_the_primary_one() {
        let fitted = fit([5000.0, 3000.0, 1000.0, 700.0], None, PRIMARY);
        assert_eq!(fitted, [460.0, 170.0, 1000.0, 700.0]);
    }

    #[test]
    fn a_window_partly_outside_is_pushed_into_its_screen() {
        let right = fit([1500.0, -40.0, 1000.0, 700.0], Some(PRIMARY), PRIMARY);
        assert_eq!(right, [920.0, 0.0, 1000.0, 700.0]);
        let left = fit([-1500.0, 600.0, 800.0, 700.0], Some(LEFT), PRIMARY);
        assert_eq!(left, [-1280.0, 300.0, 800.0, 700.0]);
    }

    #[test]
    fn a_window_inside_stays_where_it_is() {
        let rect = [100.0, 100.0, 800.0, 600.0];
        assert_eq!(fit(rect, Some(PRIMARY), PRIMARY), rect);
    }

    #[test]
    fn a_window_opens_at_the_scale_of_the_screen_it_lands_on() {
        let saved = [100.0, 100.0, 800.0, 600.0];
        // Same place, same scale: the saved points exactly.
        assert_eq!(in_points(saved, 1.5, saved.map(|v| v * 1.5), 1.5), saved);
        // Saved at 1x, fitted on a 2x screen: points at 2x, so it stays inside that screen.
        let fitted = [1420.0, 730.0, 1000.0, 700.0];
        assert_eq!(
            in_points([5000.0, 3000.0, 1000.0, 700.0], 1.0, fitted, 2.0),
            [710.0, 365.0, 500.0, 350.0]
        );
        // Same place on a screen whose scale changed since: the same pixels.
        assert_eq!(
            in_points(saved, 1.0, saved, 2.0),
            [50.0, 50.0, 400.0, 300.0]
        );
        // A scale that cannot be read falls back to the saved one.
        assert_eq!(in_points(saved, 1.0, fitted, 0.0), fitted);
    }

    #[test]
    fn a_window_larger_than_the_work_area_is_shrunk() {
        let large = [100.0, 100.0, 3000.0, 2000.0];
        assert_eq!(fit(large, Some(PRIMARY), PRIMARY), PRIMARY);
        assert_eq!(fit(large, None, LEFT), LEFT);
    }
}
