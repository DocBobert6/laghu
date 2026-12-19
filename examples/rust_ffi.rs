//! Rust-via-C-ABI example for Laghu Lab (0.11.0, spec §10.2).
//! Declared in lab.laghu as:
//!   extern "C" fun laghuRustAdler(text: String) -> Int source "rust_ffi.rs"
//! build.sh compiles this file to an ARM64 staticlib
//! (rustc --target aarch64-linux-android --crate-type staticlib) and
//! links it into liblaghuapp.so; dead-stripping keeps only the used
//! symbols. Known vector: Adler-32("Wikipedia") = 0x11E60398.

use std::os::raw::{c_char, c_longlong};

#[no_mangle]
pub extern "C" fn laghuRustAdler(text: *const c_char) -> c_longlong {
    if text.is_null() {
        return -1;
    }
    let mut a: i64 = 1;
    let mut b: i64 = 0;
    let mut p = text;
    unsafe {
        while *p != 0 {
            a = (a + *p as u8 as i64) % 65521;
            b = (b + a) % 65521;
            p = p.add(1);
        }
    }
    (b << 16) | a
}
