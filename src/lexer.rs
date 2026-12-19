// lexer — part of the laghu compiler (module map in main.rs).
use crate::*;

// ---------- lexer ----------

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Tok {
    Ident(String),
    Int(i64),
    Float(f64),
    Str(String),
    Sym(String),
    Eof,
}

#[derive(Clone, Debug)]
pub(crate) struct Token { pub(crate) tok: Tok, pub(crate) line: usize, pub(crate) col: usize }

pub(crate) fn lex(src: &str) -> Result<Vec<Token>, Diag> {
    let chars: Vec<char> = src.chars().collect();
    let mut i = 0usize;
    let (mut line, mut col) = (1usize, 1usize);
    let mut out = Vec::new();
    let peek = |chars: &Vec<char>, i: usize| chars.get(i).copied().unwrap_or('\0');
    while i < chars.len() {
        let c = chars[i];
        if c == '\n' { line += 1; col = 1; i += 1; continue; }
        if c.is_whitespace() { col += 1; i += 1; continue; }
        if c == '/' && peek(&chars, i + 1) == '/' {
            while i < chars.len() && chars[i] != '\n' { i += 1; col += 1; }
            continue;
        }
        let (l, cc) = (line, col);
        if c.is_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') { i += 1; col += 1; }
            out.push(Token { tok: Tok::Ident(chars[start..i].iter().collect()), line: l, col: cc });
        } else if c.is_ascii_digit() {
            let start = i;
            while i < chars.len() && chars[i].is_ascii_digit() { i += 1; col += 1; }
            let mut is_float = false;
            if peek(&chars, i) == '.' && peek(&chars, i + 1).is_ascii_digit() {
                is_float = true; i += 1; col += 1;
                while i < chars.len() && chars[i].is_ascii_digit() { i += 1; col += 1; }
            }
            let text: String = chars[start..i].iter().collect();
            if is_float {
                out.push(Token { tok: Tok::Float(text.parse().unwrap_or(0.0)), line: l, col: cc });
            } else {
                out.push(Token { tok: Tok::Int(text.parse().unwrap_or(i64::MAX)), line: l, col: cc });
            }
        } else if c == '"' {
            i += 1; col += 1;
            let mut s = String::new();
            let mut closed = false;
            while i < chars.len() {
                let ch = chars[i];
                if ch == '"' { closed = true; i += 1; col += 1; break; }
                if ch == '\n' { break; }
                if ch == '\\' && i + 1 < chars.len() {
                    let n = chars[i + 1];
                    s.push(match n { 'n' => '\n', 't' => '\t', '"' => '"', '\\' => '\\', other => other });
                    i += 2; col += 2;
                } else { s.push(ch); i += 1; col += 1; }
            }
            if !closed {
                return Err(Diag::new("E0002", "unterminated string literal", l, cc, "close the string with a double quote"));
            }
            out.push(Token { tok: Tok::Str(s), line: l, col: cc });
        } else {
            let two: String = chars[i..usize::min(i + 2, chars.len())].iter().collect();
            if ["->", "==", "!=", "<=", ">=", "&&", "||", "?.", "?:", "+=", "-="].contains(&two.as_str()) {
                out.push(Token { tok: Tok::Sym(two), line: l, col: cc });
                i += 2; col += 2;
            } else if "{}()[],:;.=<>+-*/%!??@".contains(c) {
                out.push(Token { tok: Tok::Sym(c.to_string()), line: l, col: cc });
                i += 1; col += 1;
            } else {
                return Err(Diag::new("E0003", format!("unexpected character '{}'", c), l, cc, "remove this character"));
            }
        }
    }
    out.push(Token { tok: Tok::Eof, line, col });
    Ok(out)
}
