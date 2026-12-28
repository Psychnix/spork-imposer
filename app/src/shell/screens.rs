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
    let Some((nearest, primary)) = win32::work_areas(physical) else {
        return rect;
    };
    let fitted = fit(physical, nearest, primary);
    // Unchanged (to within a hundredth of a pixel): keep the saved points exactly.
    if fitted
        .iter()
        .zip(physical)
        .all(|(a, b)| (a - b).abs() < 0.01)
    {
        rect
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

    /// The work area of the screen `rect` (physical pixels) is on, if it is on one, and that of
    /// the primary screen.
    #[allow(unsafe_code, reason = "the Win32 calls that ask about the screens")]
    pub(super) fn work_areas(rect: [f32; 4]) -> Option<(Option<[f32; 4]>, [f32; 4])> {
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
        let primary = work_area(primary)?;
        let nearest = if on.is_null() {
            None
        } else {
            work_area(nearest)
        };
        Some((nearest, primary))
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
    fn a_window_larger_than_the_work_area_is_shrunk() {
        let large = [100.0, 100.0, 3000.0, 2000.0];
        assert_eq!(fit(large, Some(PRIMARY), PRIMARY), PRIMARY);
        assert_eq!(fit(large, None, LEFT), LEFT);
    }
}
