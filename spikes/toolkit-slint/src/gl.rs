// SPDX-License-Identifier: GPL-3.0-or-later

//! Reads the OpenGL renderer, version and vendor strings from the context Slint created, for
//! the measurement report. This is the only `unsafe` code of the spike (two foreign calls
//! on a function pointer the graphics driver handed to Slint).

#![allow(unsafe_code)]

use std::ffi::{CStr, c_char, c_void};

const GL_VENDOR: u32 = 0x1F00;
const GL_RENDERER: u32 = 0x1F01;
const GL_VERSION: u32 = 0x1F02;

type GlGetString = unsafe extern "system" fn(u32) -> *const u8;

/// `renderer / version / vendor` of the current OpenGL context.
pub fn describe(get_proc_address: &dyn Fn(&CStr) -> *const c_void) -> String {
    let ptr = get_proc_address(c"glGetString");
    if ptr.is_null() {
        return "OpenGL (glGetString nicht verfügbar)".to_owned();
    }
    // SAFETY: `glGetString` has this signature on every OpenGL implementation; the pointer
    // comes from the driver's proc-address lookup for exactly that name.
    let get: GlGetString = unsafe { std::mem::transmute::<*const c_void, GlGetString>(ptr) };
    let read = |name: u32| {
        // SAFETY: the context is current while Slint calls the rendering notifier; the
        // function returns null or a NUL-terminated static string.
        let text = unsafe { get(name) };
        if text.is_null() {
            "?".to_owned()
        } else {
            // SAFETY: non-null, NUL-terminated, valid until the next GL call (copied now).
            unsafe { CStr::from_ptr(text.cast::<c_char>()) }
                .to_string_lossy()
                .into_owned()
        }
    };
    format!(
        "{} / OpenGL {} / {}",
        read(GL_RENDERER),
        read(GL_VERSION),
        read(GL_VENDOR)
    )
}
