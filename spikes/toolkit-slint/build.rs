// SPDX-License-Identifier: GPL-3.0-or-later

fn main() {
    // The UI font (Inter) is embedded via the .slint import; no system fonts are required.
    // Element queries in the tests (ElementHandle) need debug info in the generated code;
    // release builds go without it (set SLINT_EMIT_DEBUG_INFO=1 to force it).
    let debug = std::env::var("PROFILE").is_ok_and(|p| p != "release");
    let config = slint_build::CompilerConfiguration::new().with_debug_info(debug);
    slint_build::compile_with_config("ui/main.slint", config).expect("slint compilation failed");
}
