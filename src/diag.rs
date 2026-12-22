// diag — part of the laghu compiler (module map in main.rs).
use std::fmt::Write as _;

// ---------- diagnostics ----------

#[derive(Clone, Debug)]
pub(crate) struct Diag {
    pub(crate) code: &'static str,
    pub(crate) message: String,
    pub(crate) line: usize,
    pub(crate) col: usize,
    pub(crate) fix: String,
    pub(crate) warning: bool, // lint (0.30.1): printed, never fails check/build
}

impl Diag {
    pub(crate) fn new(code: &'static str, message: impl Into<String>, line: usize, col: usize, fix: impl Into<String>) -> Self {
        Diag { code, message: message.into(), line, col, fix: fix.into(), warning: false }
    }
    pub(crate) fn warn(code: &'static str, message: impl Into<String>, line: usize, col: usize, fix: impl Into<String>) -> Self {
        Diag { warning: true, ..Diag::new(code, message, line, col, fix) }
    }
    pub(crate) fn human(&self, file: &str) -> String {
        format!("{}[{}] {}:{}:{}: {}\n  fix: {}", if self.warning { "warning" } else { "error" }, self.code, file, self.line, self.col, self.message, self.fix)
    }
    pub(crate) fn json(&self, file: &str) -> String {
        format!(
            "{{\"code\":\"{}\",\"severity\":\"{}\",\"file\":\"{}\",\"line\":{},\"col\":{},\"message\":\"{}\",\"fix\":\"{}\"}}",
            self.code, if self.warning { "warning" } else { "error" }, json_escape(file), self.line, self.col, json_escape(&self.message), json_escape(&self.fix)
        )
    }
}

pub(crate) fn json_escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c if (c as u32) < 0x20 => { let _ = write!(out, "\\u{:04x}", c as u32); }
            c => out.push(c),
        }
    }
    out
}
