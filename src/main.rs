// Clippy style allowances: compiler-internal tuple/map types and
// wide codegen helper signatures are deliberate; factoring them into
// named types would churn every module for no behaviour change.
#![allow(clippy::type_complexity, clippy::too_many_arguments, clippy::collapsible_if, clippy::collapsible_match)] // collapsible_if: edition 2021 has no let chains
// laghu — prototype compiler for Laghu, the maintainer's Android language.
// Zero external crates (dependency discipline, spec Draft 0.2).
// Subset: state records, enums, functions with inferred effects,
// capability parameters, screens with a declarative UI tree.
// Codegen: C app logic (ARM64 .so via NDK clang) + generated thin
// Kotlin host Activity + generated manifest. See ../README.md.

// Module map (split from the former single-file compiler; behaviour
// unchanged, items are pub(crate) and re-exported at the crate root
// so cross-module references stay unqualified):
//   diag            diagnostics + JSON escaping
//   lexer           tokenizer
//   ast             syntax tree types
//   parser          recursive-descent parser
//   checker         pillar + collections diagnostics
//   types           expression type checker
//   program         phase-4 diagnostics, program loading, check_program
//   effects         inferred effect table + UI checking
//   codegen         Gen state, schema fingerprint, C expression/statement translation
//   runtime         generated collections/lab C runtime text
//   emit_c          layout report, memory/canvas C, whole-file C emission
//   host            Kotlin host + manifest generation
//   host_templates  generated Kotlin host template text
//   cli             command-line entry (run)
//   toolchain       fix/context/preview/fmt, cache, replay, PNG preview
//   docs            generated cookbook / error reference / versioning
//   tests           unit tests (cfg(test))

mod diag;
pub(crate) use diag::*;
mod lexer;
pub(crate) use lexer::*;
mod ast;
pub(crate) use ast::*;
mod parser;
pub(crate) use parser::*;
mod checker;
pub(crate) use checker::*;
mod types;
pub(crate) use types::*;
mod program;
pub(crate) use program::*;
mod effects;
pub(crate) use effects::*;
mod codegen;
pub(crate) use codegen::*;
mod runtime;
pub(crate) use runtime::*;
mod emit_c;
pub(crate) use emit_c::*;
mod host;
pub(crate) use host::*;
mod host_templates;
pub(crate) use host_templates::*;
mod cli;
pub(crate) use cli::*;
mod toolchain;
pub(crate) use toolchain::*;
mod docs;
pub(crate) use docs::*;

#[cfg(test)]
mod tests;

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    ExitCode::from(run(&args))
}
