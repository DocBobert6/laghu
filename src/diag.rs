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
}

impl Diag {
    pub(crate) fn new(code: &'static str, message: impl Into<String>, line: usize, col: usize, fix: impl Into<String>) -> Self {
        Diag { code, message: message.into(), line, col, fix: fix.into() }
    }
    pub(crate) fn human(&self, file: &str) -> String {
        format!("error[{}] {}:{}:{}: {}\n  fix: {}", self.code, file, self.line, self.col, self.message, self.fix)
    }
    pub(crate) fn json(&self, file: &str) -> String {
        format!(
            "{{\"code\":\"{}\",\"file\":\"{}\",\"line\":{},\"col\":{},\"message\":\"{}\",\"fix\":\"{}\"}}",
            self.code, json_escape(file), self.line, self.col, json_escape(&self.message), json_escape(&self.fix)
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
