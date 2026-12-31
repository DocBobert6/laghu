// checker — part of the laghu compiler (module map in main.rs).
use crate::*;
use std::collections::{BTreeMap, BTreeSet};

// ---------- checker: the three pillars as diagnostics ----------

pub(crate) fn builtin_effects(name: &str) -> Option<&'static [&'static str]> {
    Some(match name {
        "fetchWeather" | "searchCity" | "httpGet" | "httpPost" | "pingNetwork" => &["io", "wakesRadio"],
        "readFile" | "writeFile" => &["io"],
        "sleep" | "blockingRead" => &["block"],
        // Structured concurrency intrinsics (0.10.0): delay/channel ops
        // block a worker only and observe cancellation; cancelTasks and
        // taskNowMs are handler/task bookkeeping.
        "delay" | "channelSend" | "channelReceive" => &["block"],
        "cancelled" | "taskNowMs" | "channelBackpressure" | "channelReset" => &[],
        "cancelTasks" => &["async"],
        "currentLocation" => &["gps"],
        "startPolling" => &["polling", "wakesRadio"],
        // Notification slice (0.8.0): posting is its own effect so draw
        // code, widgets, and budgets can reason about it (spec §7.6).
        "notify" => &["notifies"],
        // Android correctness slice (0.9.0, spec §7.6): share sheet and
        // SAF document pickers are foreground io performed by the host.
        "shareText" | "pickFile" | "createFile" | "saveToDownloads"
        | "pickLibraryFolder" | "rescanLibraryFolder" | "launchAtomic" => &["io"],
        "containsText" | "codepointCount" | "codepointAt" | "substring" | "recompose" | "lowercase" | "uppercase" | "foldCase" | "startsWith" | "endsWith" | "indexOfText" | "parseIntOr" | "parseF64Or" | "pow" | "fieldInt" | "fieldText" | "todayDay" | "nowEpochMs" | "localEpochMs" | "epochLocalDay" | "epochLocalMinute" | "ok" | "err" | "some" | "none" => &[],
        "holdWakeLock" => &["wakeLock"],
        "allocateList" | "loadImage" => &["allocate"],
        "log" | "now" => &[],
        // Navigation + Lab/diagnostics intrinsics (0.5.0): no effects;
        // navigation legality is checked separately (E1501/E1502).
        "navigate" | "back" | "hostTest" | "copyText" | "labRoundTrip"
        | "labSimulateDeath" | "labSchema" | "labDeclarations"
        | "labNavDepth" | "labCurrentScreen"
        | "labStateRoundTrip" | "labStateGate" | "labStateSharing"
        | "labStateReplay" | "labStateSchemaReset" | "labEffectTable" | "len"
        | "labMigration" | "labMigrationType" | "labMigrationNav"
        | "labCollections" | "labCollectionsSharing" => &[],
        // Memory/layout + interop intrinsics (0.11.0, spec §4/§10):
        // arena/handle allocation is the allocate effect; stats/layout/
        // leak/SoA-scan verdicts are pure reads of native counters.
        "arenaString" | "arenaBytes" | "handleAlloc" | "handleFree" => &["allocate"],
        "arenaUsed" | "arenaStats" | "handleGet" | "handleStats"
        | "labAllocStats" | "labAllocLeak" | "labLayout" | "labSoaScan"
        | "labMemoryMachinery" | "labSoaStored" | "labMapVerdict" | "labSetVerdict" | "labJniWork" => &[],
        _ => return None,
    })
}

/// Parse `scheme://host/path` for a declared deep link. Returns
/// (scheme, host, path) with path possibly empty; None when malformed
/// (E1603): scheme must be lowercase alpha-led, host non-empty, no
/// whitespace anywhere. The generated host re-validates the incoming
/// intent against these parts before native code sees a value.
pub(crate) fn parse_deep_link(uri: &str) -> Option<(String, String, String)> {
    if uri.chars().any(|c| c.is_whitespace()) { return None; }
    let (scheme, rest) = uri.split_once("://")?;
    if scheme.is_empty() || !scheme.chars().next().map(|c| c.is_ascii_lowercase()).unwrap_or(false)
        || !scheme.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '+' | '-' | '.')) {
        return None;
    }
    let (host, path) = match rest.split_once('/') {
        Some((h, p)) => (h, format!("/{}", p)),
        None => (rest, String::new()),
    };
    if host.is_empty() || host.contains('@') || host.contains(':') && !host.rsplit(':').next().map(|p| p.chars().all(|c| c.is_ascii_digit())).unwrap_or(false) {
        return None;
    }
    if !host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | ':')) { return None; }
    Some((scheme.to_string(), host.to_string(), path))
}

pub(crate) fn collect_calls_expr(e: &Expr, out: &mut Vec<(String, usize, usize)>) {
    match e {
        Expr::Call(f, args, l, c) => {
            if let Expr::Ident(name, _, _) = &**f { out.push((name.clone(), *l, *c)); }
            collect_calls_expr(f, out);
            for a in args { collect_calls_expr(&a.expr, out); }
        }
        Expr::Field(b, _) => collect_calls_expr(b, out),
        Expr::Index(b, i) => { collect_calls_expr(b, out); collect_calls_expr(i, out); }
        Expr::Binary(a, _, b) => { collect_calls_expr(a, out); collect_calls_expr(b, out); }
        Expr::Unary(_, b) => collect_calls_expr(b, out),
        Expr::List(items) => for i in items { collect_calls_expr(i, out); },
        Expr::When { subject, branches, .. } => {
            collect_calls_expr(subject, out);
            for (_, body, _, _) in branches { collect_calls_stmts(body, out); }
        }
        _ => {}
    }
}
pub(crate) fn collect_calls_stmts(stmts: &[Stmt], out: &mut Vec<(String, usize, usize)>) {
    for s in stmts {
        match s {
            Stmt::Val(_, _, e) | Stmt::Expr(e) => collect_calls_expr(e, out),
            Stmt::Assign(a, b) => { collect_calls_expr(a, out); collect_calls_expr(b, out); }
            Stmt::Return(Some(e)) => collect_calls_expr(e, out),
            Stmt::Return(None) => {}
            Stmt::If { cond, then, els } => { collect_calls_expr(cond, out); collect_calls_stmts(then, out); collect_calls_stmts(els, out); }
            Stmt::While { cond, body } => { collect_calls_expr(cond, out); collect_calls_stmts(body, out); }
            Stmt::Spawn { call, target, .. } => {
                collect_calls_expr(call, out);
                if let Some(t) = target { collect_calls_expr(t, out); }
            }
            Stmt::Parallel { body, .. } | Stmt::Arena { body, .. } => collect_calls_stmts(body, out),
            Stmt::WithTimeout { ms, body, .. } => { collect_calls_expr(ms, out); collect_calls_stmts(body, out); }
        }
    }
}

/// Does this statement list contain a spawn (directly or nested)?
pub(crate) fn stmts_have_spawn(stmts: &[Stmt]) -> bool {
    stmts.iter().any(|s| match s {
        Stmt::Spawn { .. } => true,
        Stmt::If { then, els, .. } => stmts_have_spawn(then) || stmts_have_spawn(els),
        Stmt::While { body, .. } | Stmt::Parallel { body, .. } | Stmt::WithTimeout { body, .. } | Stmt::Arena { body, .. } => stmts_have_spawn(body),
        Stmt::Val(_, _, e) | Stmt::Expr(e) => expr_has_spawn(e),
        Stmt::Assign(a, b) => expr_has_spawn(a) || expr_has_spawn(b),
        Stmt::Return(Some(e)) => expr_has_spawn(e),
        Stmt::Return(None) => false,
    })
}
pub(crate) fn expr_has_spawn(e: &Expr) -> bool {
    match e {
        Expr::When { branches, .. } => branches.iter().any(|(_, b, _, _)| stmts_have_spawn(b)),
        _ => false,
    }
}

pub(crate) struct Program {
    pub(crate) decls: Vec<Decl>,
    pub(crate) effects: BTreeMap<String, BTreeSet<String>>, // inferred, per function
    pub(crate) source_bytes: usize, // for context-size ratio (0.12.0 toolchain)
    pub(crate) vendored_bytes: usize, // transitive vendor/ source bytes (0.24.0 cap)
    pub(crate) modules: Vec<String>, // Phase 4.3 module report lines
    pub(crate) warnings: Vec<Diag>, // lints (0.30.1): non-failing
}

pub(crate) fn check_source(src: &str) -> Result<Program, Vec<Diag>> {
    let toks = lex(src).map_err(|d| vec![d])?;
    let mut parser = Parser { toks, pos: 0 };
    let decls = parser.parse_program().map_err(|d| vec![d])?;
    let mut prog = check_program(decls)?;
    prog.source_bytes = src.len();
    Ok(prog)
}

// ---------- collections checker (Phase 1.2) ----------
// List<T> state fields support append(elem), remove(index),
// insert(index, elem), sort() (Int/String), sortBy(field) (Record,
// bare field name), filter(fnName) and map(fnName) where fnName is a
// declared pure function (item: T) -> Bool / (item: T) -> T. There are
// no closures in this slice: the named function is the honest shape,
// and its signature is checked here (E3105) instead of failing in C.
// Out-of-range remove/insert at runtime are labelled no-ops (counted
// in g_pv_oob_noops, surfaced by the Lab collections verdict), never
// a crash and never a silent clamp to a different index.
pub(crate) struct CollInfo {
    pub(crate) field_elem: BTreeMap<String, Option<String>>, // state field -> List elem
    pub(crate) field_map: BTreeMap<String, Option<(String, String)>>, // state field -> Map (K, V)
    pub(crate) field_set: BTreeMap<String, Option<String>>, // state field -> Set elem (0.27.0)
    pub(crate) field_ty: BTreeMap<String, String>,
    pub(crate) funs: BTreeMap<String, (Vec<Param>, Option<TypeExpr>)>,
    pub(crate) records: BTreeMap<String, Vec<Field>>,
    pub(crate) state_types: BTreeSet<String>,
}
pub(crate) fn coll_info(decls: &[Decl]) -> CollInfo {
    let mut info = CollInfo { field_elem: BTreeMap::new(), field_map: BTreeMap::new(), field_set: BTreeMap::new(), field_ty: BTreeMap::new(),
        funs: BTreeMap::new(), records: BTreeMap::new(), state_types: BTreeSet::new() };
    for d in decls {
        match d {
            Decl::State { name, fields, .. } => { info.state_types.insert(name.clone()); for f in fields {
                info.field_ty.insert(f.name.clone(), f.ty.name.clone());
                info.field_elem.insert(f.name.clone(),
                    if f.ty.name == "List" { f.ty.args.first().map(|a| a.name.clone()) } else { None });
                info.field_map.insert(f.name.clone(),
                    if f.ty.name == "Map" && f.ty.args.len() == 2 {
                        Some((f.ty.args[0].name.clone(), f.ty.args[1].name.clone()))
                    } else { None });
                info.field_set.insert(f.name.clone(),
                    if f.ty.name == "Set" { f.ty.args.first().map(|a| a.name.clone()) } else { None });
            } },
            Decl::Record { name, fields, .. } => { info.records.insert(name.clone(), fields.clone()); }
            Decl::Fun { name, params, ret, .. } => { info.funs.insert(name.clone(), (params.clone(), ret.clone())); }
            _ => {}
        }
    }
    info
}
/// Best-effort static type name for collection argument checks.
/// Unknown (locals/params) returns None and is not rejected: only a
/// provably wrong type is E3104.
pub(crate) fn coll_expr_type(e: &Expr, info: &CollInfo) -> Option<String> {
    match e {
        Expr::Int(_) | Expr::Dp(_) => Some("Int".into()),
        Expr::Float(_) => Some("F64".into()),
        Expr::Str(_) => Some("String".into()),
        Expr::Bool(_) => Some("Bool".into()),
        Expr::Unary(op, b) => if op == "!" { Some("Bool".into()) } else { coll_expr_type(b, info) },
        Expr::Binary(a, op, _) => match op.as_str() {
            "==" | "!=" | "<" | ">" | "<=" | ">=" | "&&" | "||" => Some("Bool".into()),
            _ => coll_expr_type(a, info).or_else(|| Some("Int".into())),
        },
        Expr::Field(base, f) => {
            if let Expr::Ident(v, _, _) = &**base {
                if v == "state" { return info.field_ty.get(f).cloned(); }
            }
            if f == "count" {
                if let Expr::Field(bb, field) = &**base {
                    if let Expr::Ident(v, _, _) = &**bb {
                        if v == "state" && (info.field_elem.get(field).map(|e| e.is_some()).unwrap_or(false)
                            || info.field_map.get(field).map(|e| e.is_some()).unwrap_or(false)
                            || info.field_set.get(field).map(|e| e.is_some()).unwrap_or(false)) {
                            return Some("Int".into());
                        }
                    }
                }
            }
            None
        }
        Expr::Index(base, _) => {
            if let Expr::Field(bb, field) = &**base {
                if let Expr::Ident(v, _, _) = &**bb {
                    if v == "state" { return info.field_elem.get(field).cloned().flatten(); }
                }
            }
            None
        }
        Expr::Call(f, _, _, _) => {
            if let Expr::Ident(name, _, _) = &**f {
                if info.records.contains_key(name) { return Some(name.clone()); }
                if let Some((_, ret)) = info.funs.get(name) {
                    return ret.as_ref().map(|r| r.name.clone());
                }
            }
            None
        }
        _ => None,
    }
}
pub(crate) fn coll_state_field(e: &Expr) -> Option<String> {
    if let Expr::Field(base, field) = e {
        if let Expr::Ident(v, _, _) = &**base {
            if v == "state" { return Some(field.clone()); }
        }
    }
    None
}
pub(crate) fn coll_check_elem(arg: &Expr, elem: &str, method: &str, l: usize, c: usize, info: &CollInfo, diags: &mut Vec<Diag>) {
    if let Some(t) = coll_expr_type(arg, info) {
        if t != elem {
            diags.push(Diag::new("E3104",
                format!("{} element has type {} but this collection holds {} — the persistent vector stores one element type so snapshots can share structure", method, t, elem),
                l, c, format!("pass a {} element, e.g. state.items.{}(...)", elem, method)));
        }
    }
}
pub(crate) fn coll_check_index(arg: &Expr, method: &str, l: usize, c: usize, info: &CollInfo, diags: &mut Vec<Diag>) {
    if let Some(t) = coll_expr_type(arg, info) {
        if t != "Int" {
            diags.push(Diag::new("E3104",
                format!("{} index has type {} — list indices are Int positions (out-of-range at runtime is a counted no-op, not a clamp)", method, t),
                l, c, format!("write state.items.{}(index) with an Int index", method)));
        }
    }
}
pub(crate) fn coll_expr(e: &Expr, info: &CollInfo, in_draw: bool, diags: &mut Vec<Diag>) {
    match e {
        Expr::Index(base, idx) => {
            if let Some(field) = coll_state_field(base) {
                if info.field_elem.get(&field) == Some(&None) {
                    let (l, c) = if let Expr::Field(bb, _) = &**base {
                        if let Expr::Ident(_, l, c) = &**bb { (*l, *c) } else { (1, 1) }
                    } else { (1, 1) };
                    diags.push(Diag::new("E3102", format!("state.{} is not a list, so it cannot be indexed", field), l, c,
                        "index a List<...> state field, e.g. state.items[0]"));
                }
            }
            coll_expr(base, info, in_draw, diags); coll_expr(idx, info, in_draw, diags);
        }
        Expr::Call(f, args, l, c) => {
            if let Expr::Field(base, m) = &**f {
                if let Some(field) = coll_state_field(base) {
                    let elem = info.field_elem.get(&field).cloned().flatten();
                    let map_kv = info.field_map.get(&field).cloned().flatten();
                    let set_elem = info.field_set.get(&field).cloned().flatten();
                    let known = matches!(m.as_str(),
                        "append" | "remove" | "insert" | "sort" | "sortBy" | "sortWith" | "filter" | "map");
                    if let Some(set_ty) = &set_elem {
                        // Set<T> methods (0.27.0): add/remove/contains.
                        if in_draw && matches!(m.as_str(), "add" | "remove") {
                            diags.push(Diag::new("E3102",
                                format!("{}() mutates state.{} during draw — rendering must be a pure function of state", m, field),
                                *l, *c, "move the set operation into an event handler"));
                        }
                        match m.as_str() {
                            "add" | "remove" | "contains" => {
                                if args.len() != 1 {
                                    diags.push(Diag::new("E3104", format!("{} takes exactly one element", m), *l, *c,
                                        format!("write state.tags.{}(element)", m)));
                                } else {
                                    coll_check_elem(&args[0].expr, set_ty, m, *l, *c, info, diags);
                                }
                            }
                            _ => {
                                diags.push(Diag::new("E3102",
                                    format!("set method '{}' is not implemented — sets support add(element), remove(element), contains(element), and .count", m),
                                    *l, *c, "use add/remove/contains"));
                            }
                        }
                    } else if let Some((key_ty, val_ty)) = &map_kv {
                        // Map<K, V> methods (0.24.0).
                        if in_draw && matches!(m.as_str(), "set" | "remove") {
                            diags.push(Diag::new("E3102",
                                format!("{}() mutates state.{} during draw — rendering must be a pure function of state", m, field),
                                *l, *c, "move the map operation into an event handler"));
                        }
                        match m.as_str() {
                            "set" => {
                                if args.len() != 2 {
                                    diags.push(Diag::new("E3104", "set takes a key and a value".to_string(), *l, *c,
                                        "write state.counts.set(key, value)"));
                                } else {
                                    coll_check_elem(&args[0].expr, key_ty, "set key", *l, *c, info, diags);
                                    coll_check_elem(&args[1].expr, val_ty, "set value", *l, *c, info, diags);
                                }
                            }
                            "get" | "remove" => {
                                if args.len() != 1 {
                                    diags.push(Diag::new("E3104", format!("{} takes exactly one key", m), *l, *c,
                                        format!("write state.counts.{}(key)", m)));
                                } else {
                                    coll_check_elem(&args[0].expr, key_ty, m, *l, *c, info, diags);
                                }
                            }
                            _ => {
                                diags.push(Diag::new("E3102",
                                    format!("map method '{}' is not implemented — maps support set(key, value), get(key), remove(key), and .count", m),
                                    *l, *c, "use set/get/remove"));
                            }
                        }
                    } else if elem.is_some() && matches!(m.as_str(), "set" | "get") {
                        diags.push(Diag::new("E3102",
                            format!("state.{} is a list, so {}() has nothing to operate on — set/get are Map methods", field, m), *l, *c,
                            "use append/remove/insert on lists, set/get/remove on Map fields"));
                    }
                    if elem.is_none() && map_kv.is_none() && set_elem.is_none() && (known || matches!(m.as_str(), "add" | "push" | "clear" | "contains")) {
                        diags.push(Diag::new("E3102",
                            format!("state.{} is not a list, so {}() has nothing to operate on", field, m), *l, *c,
                            "call collection methods on a List<...> state field"));
                    } else if let Some(elem) = elem {
                        if in_draw && known {
                            diags.push(Diag::new("E3102",
                                format!("{}() mutates state.{} during draw — rendering must be a pure function of state, and a mutation in draw would repeat every frame", m, field),
                                *l, *c, "move the collection operation into an event handler"));
                        }
                        match m.as_str() {
                            "append" => {
                                if args.len() != 1 {
                                    diags.push(Diag::new("E3104", "append takes exactly one element".to_string(), *l, *c,
                                        "write state.items.append(element)"));
                                } else { coll_check_elem(&args[0].expr, &elem, "append", *l, *c, info, diags); }
                            }
                            "remove" => {
                                if args.len() != 1 {
                                    diags.push(Diag::new("E3104", "remove takes exactly one Int index".to_string(), *l, *c,
                                        "write state.items.remove(index)"));
                                } else { coll_check_index(&args[0].expr, "remove", *l, *c, info, diags); }
                            }
                            "insert" => {
                                if args.len() != 2 {
                                    diags.push(Diag::new("E3104", "insert takes an Int index and one element".to_string(), *l, *c,
                                        "write state.items.insert(index, element)"));
                                } else {
                                    coll_check_index(&args[0].expr, "insert", *l, *c, info, diags);
                                    coll_check_elem(&args[1].expr, &elem, "insert", *l, *c, info, diags);
                                }
                            }
                            "sort" => {
                                if !args.is_empty() {
                                    diags.push(Diag::new("E3106", "sort takes no arguments; record lists sort by a named field".to_string(), *l, *c,
                                        "write state.scores.sort() or state.items.sortBy(value)"));
                                } else if info.records.contains_key(&elem) {
                                    diags.push(Diag::new("E3106",
                                        format!("sort() on List<{}> has no natural order — records sort by one declared field so the order is explicit and stable", elem),
                                        *l, *c, "write state.items.sortBy(value) with a record field name"));
                                }
                            }
                            "sortBy" => {
                                let field_name = match args.first().map(|a| &a.expr) {
                                    Some(Expr::Ident(n, _, _)) if args.len() == 1 => Some(n.clone()),
                                    _ => None,
                                };
                                match (info.records.get(&elem), field_name) {
                                    (None, _) => diags.push(Diag::new("E3106",
                                        format!("sortBy(field) is for List<Record>; List<{}> sorts by its own value", elem), *l, *c,
                                        "write state.scores.sort()")),
                                    (Some(_), None) => diags.push(Diag::new("E3106",
                                        "sortBy takes one bare record field name, not a string or expression".to_string(), *l, *c,
                                        "write state.items.sortBy(value)")),
                                    (Some(rfs), Some(fname)) => {
                                        if !rfs.iter().any(|rf| rf.name == fname) {
                                            let have: Vec<&str> = rfs.iter().map(|rf| rf.name.as_str()).collect();
                                            diags.push(Diag::new("E3106",
                                                format!("record {} has no field '{}' to sort by (fields: {})", elem, fname, have.join(", ")),
                                                *l, *c, "sortBy one of the declared record fields"));
                                        }
                                    }
                                }
                            }
                            "sortWith" => {
                                // Generic comparator sort (0.30.1):
                                // sortWith(cmp) with a named pure
                                // fun cmp(a: T, b: T) -> Int; merge
                                // sort underneath, stable.
                                let fname = match args.first().map(|a| &a.expr) {
                                    Some(Expr::Ident(n, _, _)) if args.len() == 1 => Some(n.clone()),
                                    _ => None,
                                };
                                match fname {
                                    None => diags.push(Diag::new("E3106",
                                        "sortWith takes the name of a declared comparator function — Laghu has no closures, so the order is a named pure function".to_string(), *l, *c,
                                        format!("declare fun before(a: {}, b: {}) -> Int {{ ... }} and write state.items.sortWith(before)", elem, elem))),
                                    Some(fname) => match info.funs.get(&fname) {
                                        None => diags.push(Diag::new("E3106",
                                            format!("sortWith({}) names no declared function", fname), *l, *c,
                                            format!("declare fun {}(a: {}, b: {}) -> Int first", fname, elem, elem))),
                                        Some((params, ret)) => {
                                            // 0.30.3 state-aware comparator:
                                            // fun cmp(state: S, a: T, b: T) -> Int
                                            // reads resident state (scores,
                                            // records) without precomputing
                                            // keys into elements. State param
                                            // is Normal (read-only): inout is
                                            // rejected, effects/mutation are
                                            // checked in collection_effect_diags.
                                            let plain_ok = params.len() == 2
                                                && params.iter().all(|p| p.kind == ParamKind::Normal && p.ty.name == elem);
                                            let state_ok = params.len() == 3
                                                && params[0].kind == ParamKind::Normal
                                                && info.state_types.contains(&params[0].ty.name)
                                                && params[1..].iter().all(|p| p.kind == ParamKind::Normal && p.ty.name == elem);
                                            let sig_ok = (plain_ok || state_ok)
                                                && ret.as_ref().map(|r| r.name.as_str()) == Some("Int");
                                            if !sig_ok {
                                                diags.push(Diag::new("E3106",
                                                    format!("sortWith({}) needs fun {}(a: {}, b: {}) -> Int, or the state-aware fun {}(state: S, a: {}, b: {}) -> Int with a plain (read-only, not inout) state parameter, so the order is a total value comparison over resident state", fname, fname, elem, elem, fname, elem, elem),
                                                    *l, *c, format!("change {} to take two {} values (optionally after a read-only state parameter) and return Int", fname, elem)));
                                            }
                                        }
                                    },
                                }
                            }
                            "filter" | "map" => {
                                let want_ret = if m == "filter" { "Bool" } else { elem.as_str() };
                                let fname = match args.first().map(|a| &a.expr) {
                                    Some(Expr::Ident(n, _, _)) if args.len() == 1 => Some(n.clone()),
                                    _ => None,
                                };
                                match fname {
                                    None => diags.push(Diag::new("E3105",
                                        format!("{} takes the name of a declared function — Laghu has no closures in this slice, so the predicate/transform is a named pure function", m),
                                        *l, *c, format!("declare fun keep(item: {}) -> {} {{ ... }} and write state.items.{}(keep)", elem, want_ret, m))),
                                    Some(fname) => match info.funs.get(&fname) {
                                        None => diags.push(Diag::new("E3105",
                                            format!("{}({}) names no declared function", m, fname), *l, *c,
                                            format!("declare fun {}(item: {}) -> {} first", fname, elem, want_ret))),
                                        Some((params, ret)) => {
                                            let sig_ok = params.len() == 1
                                                && params[0].kind == ParamKind::Normal
                                                && params[0].ty.name == elem
                                                && ret.as_ref().map(|r| r.name.as_str()) == Some(want_ret);
                                            if !sig_ok {
                                                diags.push(Diag::new("E3105",
                                                    format!("{}({}) needs fun {}(item: {}) -> {} (one plain element parameter, no state/capability), so every element transforms as a value", m, fname, fname, elem, want_ret),
                                                    *l, *c, format!("change {} to take one {} and return {}", fname, elem, want_ret)));
                                            }
                                        }
                                    },
                                }
                            }
                            "add" | "push" | "clear" | "reverse" => {
                                diags.push(Diag::new("E3102",
                                    format!("list method '{}' is not implemented — lists support append(element), remove(index), insert(index, element), sort(), sortBy(field), sortWith(cmp), filter(fn), map(fn), items[i], items[i] = element, and items.count", m),
                                    *l, *c, "use append/remove/insert/sort/sortBy/sortWith/filter/map"));
                            }
                            _ => {}
                        }
                    }
                }
            }
            coll_expr(f, info, in_draw, diags);
            for a in args { coll_expr(&a.expr, info, in_draw, diags); }
        }
        Expr::Field(base, fld) => {
            if fld == "count" {
                if let Some(field) = coll_state_field(base) {
                    if info.field_elem.get(&field) == Some(&None)
                        && info.field_map.get(&field) == Some(&None)
                        && info.field_set.get(&field) == Some(&None) {
                        let (l, c) = if let Expr::Field(bb, _) = &**base {
                            if let Expr::Ident(_, l, c) = &**bb { (*l, *c) } else { (1, 1) }
                        } else { (1, 1) };
                        diags.push(Diag::new("E3102", format!("state.{} is not a list, map, or set, so it has no count", field), l, c,
                            "count is for List<...>, Map<...>, and Set<...> state fields"));
                    }
                }
            }
            coll_expr(base, info, in_draw, diags);
        }
        Expr::Binary(a, _, b) => { coll_expr(a, info, in_draw, diags); coll_expr(b, info, in_draw, diags); }
        Expr::Unary(_, b) => coll_expr(b, info, in_draw, diags),
        Expr::List(items) => for i in items { coll_expr(i, info, in_draw, diags); },
        Expr::When { subject, branches, .. } => {
            coll_expr(subject, info, in_draw, diags);
            for (_, body, _, _) in branches { coll_stmts(body, info, in_draw, diags); }
        }
        _ => {}
    }
}
pub(crate) fn coll_stmts(stmts: &[Stmt], info: &CollInfo, in_draw: bool, diags: &mut Vec<Diag>) {
    for s in stmts {
        match s {
            Stmt::Val(_, _, e) | Stmt::Expr(e) => coll_expr(e, info, in_draw, diags),
            Stmt::Assign(a, b) => {
                // state.items[i] = element: element type is E3104.
                if let Expr::Index(base, _) = a {
                    if let Some(field) = coll_state_field(base) {
                        if let Some(elem) = info.field_elem.get(&field).cloned().flatten() {
                            coll_check_elem(b, &elem, "assign", 1, 1, info, diags);
                        }
                    }
                }
                coll_expr(a, info, in_draw, diags); coll_expr(b, info, in_draw, diags);
            }
            Stmt::Return(Some(e)) => coll_expr(e, info, in_draw, diags),
            Stmt::Return(None) => {}
            Stmt::If { cond, then, els } => { coll_expr(cond, info, in_draw, diags); coll_stmts(then, info, in_draw, diags); coll_stmts(els, info, in_draw, diags); }
            Stmt::While { cond, body } => { coll_expr(cond, info, in_draw, diags); coll_stmts(body, info, in_draw, diags); }
            Stmt::Spawn { call, target, .. } => { coll_expr(call, info, in_draw, diags); if let Some(t) = target { coll_expr(t, info, in_draw, diags); } }
            Stmt::Parallel { body, .. } | Stmt::Arena { body, .. } => coll_stmts(body, info, in_draw, diags),
            Stmt::WithTimeout { ms, body, .. } => { coll_expr(ms, info, in_draw, diags); coll_stmts(body, info, in_draw, diags); }
        }
    }
}
pub(crate) fn coll_ui(nodes: &[UiNode], info: &CollInfo, diags: &mut Vec<Diag>) {
    for n in nodes {
        // UI argument expressions are draw code: no list mutation there.
        for a in &n.args { coll_expr(&a.expr, info, true, diags); }
        coll_stmts(&n.handler, info, false, diags);
        coll_ui(&n.children, info, diags);
    }
}
/// Row template parts of a list node: direct text/imagePlaceholder
/// children, or one row{}/column{} wrapper holding them.
pub(crate) fn row_template_nodes(node: &UiNode) -> Vec<&UiNode> {
    if node.children.len() == 1 && matches!(node.children[0].kind.as_str(), "row" | "column") {
        node.children[0].children.iter().collect()
    } else {
        node.children.iter().collect()
    }
}
pub(crate) fn coll_row_diags(nodes: &[UiNode], info: &CollInfo, seen: &mut BTreeMap<String, String>, diags: &mut Vec<Diag>) {
    for n in nodes {
        if n.kind == "list" {
            let field = n.args.first().and_then(|a| coll_state_field(&a.expr));
            match field {
                None => diags.push(Diag::new("E3107",
                    "list(...) binds a List<...> state field, e.g. list(state.items) { text(item.title) }".to_string(),
                    n.line, n.col, "pass a state list field as the first argument")),
                Some(field) => {
                    let elem = info.field_elem.get(&field).cloned().flatten();
                    if let Some(elem) = elem {
                        let sig = format!("{:?}", n.children);
                        if let Some(prev) = seen.get(&field) {
                            if *prev != sig {
                                diags.push(Diag::new("E3107",
                                    format!("state.{} is bound with two different row templates — one field has one generated row binding in this slice", field),
                                    n.line, n.col, "use the same row template for every list(state." .to_string() + &field + ")"));
                            }
                        } else { seen.insert(field.clone(), sig); }
                        let parts = row_template_nodes(n);
                        if parts.is_empty() {
                            diags.push(Diag::new("E3107",
                                "this list has an empty row template — rows would bind nothing".to_string(),
                                n.line, n.col, "add text(item) or text(item.field) rows inside list(...) { }"));
                        }
                        for part in parts {
                            match part.kind.as_str() {
                                "imagePlaceholder" => {} // label: E1001 in check_ui
                                "cover" => {
                                    let arg = part.args.iter().find(|a| a.name.is_none());
                                    match arg.map(|a| &a.expr) {
                                        Some(Expr::Field(base, fname)) if matches!(&**base, Expr::Ident(nm, _, _) if nm == "item") => {
                                            let is_str = info.records.get(&elem)
                                                .and_then(|rfs| rfs.iter().find(|rf| &rf.name == fname))
                                                .map(|rf| rf.ty.name == "String").unwrap_or(false);
                                            if !is_str { diags.push(Diag::new("E3302",
                                                format!("cover(item.{}) needs a String field holding the cover image URI", fname),
                                                part.line, part.col, "bind cover to a String URI field, e.g. cover(item.coverUri, label = \"Cover art\")")); }
                                        }
                                        _ => diags.push(Diag::new("E3302",
                                            "cover(...) binds item.<StringField> holding the cover URI, e.g. cover(item.coverUri, label = \"Cover art\")".to_string(),
                                            part.line, part.col, "write cover(item.coverUri, label = \"Cover art\")")),
                                    }
                                }
                                "text" => {
                                    let arg = part.args.iter().find(|a| a.name.is_none());
                                    match arg.map(|a| &a.expr) {
                                        None => diags.push(Diag::new("E3107",
                                            "row text needs a value: text(item), text(item.field), or a template like text(\"${item.value}\")".to_string(),
                                            part.line, part.col, "bind row text to item or an item field")),
                                        Some(e) => coll_row_expr(e, &elem, info, part, diags),
                                    }
                                }
                                "switch" => {
                                    // Inline row switch (0.29.0):
                                    // switch(label = "...", bind = item.<Bool>) { handler(itemIndex) }
                                    let bind = part.args.iter().find(|a| a.name.as_deref() == Some("bind"));
                                    match bind.map(|a| &a.expr) {
                                        Some(Expr::Field(base, fname)) if matches!(&**base, Expr::Ident(nm, _, _) if nm == "item") => {
                                            let is_bool = info.records.get(&elem)
                                                .and_then(|rfs| rfs.iter().find(|rf| &rf.name == fname))
                                                .map(|rf| rf.ty.name == "Bool").unwrap_or(false);
                                            if !is_bool { diags.push(Diag::new("E3107",
                                                format!("switch bind = item.{} needs a Bool record field", fname),
                                                part.line, part.col, "bind the row switch to a Bool field, e.g. bind = item.enabled")); }
                                        }
                                        _ => diags.push(Diag::new("E3107",
                                            "row switch binds item.<BoolField>, e.g. switch(label = \"Enabled\", bind = item.enabled) { toggle(state, itemIndex) }".to_string(),
                                            part.line, part.col, "write bind = item.<BoolField>")),
                                    }
                                }
                                "button" => {
                                    // Inline row button (0.29.0): label
                                    // checked E1001; handler sees itemIndex.
                                }
                                other => diags.push(Diag::new("E3107",
                                    format!("'{}' cannot be a list row part — rows are text(item.field) lines, an optional imagePlaceholder/cover slot, a switch(label, bind = item.<Bool>), or a button(label) with an itemIndex handler", other),
                                    part.line, part.col, "use text(...), imagePlaceholder(...), cover(...), switch(...), or button(...) inside list(...) { }")),
                            }
                        }
                    } else {
                        diags.push(Diag::new("E3107",
                            format!("list(state.{}) cannot bind rows: {} is not a List<...> state field", field, field),
                            n.line, n.col, "bind list(...) to a List<String>, List<Int>, or List<Record> field"));
                    }
                }
            }
        }
        coll_row_diags(&n.children, info, seen, diags);
    }
}
pub(crate) fn coll_row_expr(e: &Expr, elem: &str, info: &CollInfo, part: &UiNode, diags: &mut Vec<Diag>) {
    let check_field = |fname: &str, diags: &mut Vec<Diag>| {
        match info.records.get(elem) {
            None => diags.push(Diag::new("E3107",
                format!("item.{} on List<{}>: scalar items have no fields", fname, elem),
                part.line, part.col, "write text(item) for scalar lists")),
            Some(rfs) => if !rfs.iter().any(|rf| rf.name == fname) {
                let have: Vec<&str> = rfs.iter().map(|rf| rf.name.as_str()).collect();
                diags.push(Diag::new("E3107",
                    format!("record {} has no field '{}' for this row (fields: {})", elem, fname, have.join(", ")),
                    part.line, part.col, "bind row text to a declared record field"));
            },
        }
    };
    match e {
        Expr::Ident(name, _, _) if name == "item" => {}
        Expr::Field(base, fname) => {
            if matches!(&**base, Expr::Ident(n, _, _) if n == "item") {
                check_field(fname, diags);
            } else {
                diags.push(Diag::new("E3107",
                    "row text binds item or item.field only — state expressions in a row would repeat identically on every row".to_string(),
                    part.line, part.col, "write text(item.field) or text(\"${item.field}\")"));
            }
        }
        Expr::Str(s) => {
            let mut rest = s.as_str();
            while let Some(start) = rest.find("${") {
                let after = &rest[start + 2..];
                match after.find('}') {
                    Some(end) => {
                        let inner = after[..end].trim();
                        if inner == "item" {
                            if info.records.contains_key(elem) {
                                diags.push(Diag::new("E3107",
                                    format!("${{item}} on List<{}> names no field — a record row binds fields explicitly", elem),
                                    part.line, part.col, "write ${item.title} or another declared field"));
                            }
                        } else if let Some(fname) = inner.strip_prefix("item.") {
                            check_field(fname.trim(), diags);
                        } else {
                            diags.push(Diag::new("E3107",
                                format!("row template ${{{}}} does not bind the row item", inner),
                                part.line, part.col, "use ${item} or ${item.field} in row templates"));
                        }
                        rest = &after[end + 1..];
                    }
                    None => break,
                }
            }
        }
        _ => diags.push(Diag::new("E3107",
            "row text binds item, item.field, or a template over them".to_string(),
            part.line, part.col, "write text(item.field)")),
    }
}

/// Phase 3 library surface (0.18.0): pickLibraryFolder/
/// rescanLibraryFolder/launchAtomic import into a declared
/// `games: List<Game>` catalogue value (E3301 shape), and
/// list(..., grid = true, select = state.<Int>) + cover(item.field)
/// row parts are E3302 when malformed. ROM bytes never enter Laghu:
/// the host scan delivers names/URIs/metadata only.
pub(crate) fn library_diags(decls: &[Decl]) -> Vec<Diag> {
    let info = coll_info(decls);
    let mut diags = Vec::new();
    let mut uses_library = false;
    fn scan_calls(stmts: &[Stmt], uses: &mut bool) {
        let mut calls = Vec::new(); collect_calls_stmts(stmts, &mut calls);
        if calls.iter().any(|(c, _, _)| matches!(c.as_str(), "pickLibraryFolder" | "rescanLibraryFolder" | "launchAtomic")) { *uses = true; }
    }
    fn scan_ui(nodes: &[UiNode], uses: &mut bool) {
        for n in nodes { scan_calls(&n.handler, uses); scan_ui(&n.children, uses); }
    }
    for d in decls {
        match d {
            Decl::Fun { body, .. } | Decl::Task { body, .. } | Decl::Background { body, .. } => scan_calls(body, &mut uses_library),
            Decl::Screen { body, .. } | Decl::Widget { body, .. } => scan_ui(body, &mut uses_library),
            _ => {}
        }
    }
    if uses_library {
        let want: [(&str, &str); 8] = [("title","String"),("system","String"),("uri","String"),("coverUri","String"),("sizeKb","Int"),("favourite","Bool"),("lastPlayedDay","Int"),("playCount","Int")];
        let elem = info.field_elem.get("games").cloned().flatten();
        let shape_ok = match &elem {
            Some(e) => match info.records.get(e) {
                Some(rfs) => rfs.len() == want.len() && want.iter().zip(rfs.iter()).all(|((n, t), rf)| rf.name == *n && rf.ty.name == *t),
                None => false,
            },
            None => false,
        };
        if !shape_ok {
            diags.push(Diag::new("E3301",
                "library intrinsics import into state.games: List<Game> where Game is exactly { title: String, system: String, uri: String, coverUri: String, sizeKb: Int, favourite: Bool, lastPlayedDay: Int, playCount: Int } in that order — the host scan delivers names/URIs/metadata into that value and preserves favourite/lastPlayedDay/playCount by URI across rescans".to_string(),
                1, 1, "declare record Game with those fields and games: List<Game> = [] in state"));
        }
        for f in ["rLibrary", "rLaunch", "folderUri"] {
            if info.field_ty.get(f).map(|t| t.as_str()) != Some("String") {
                diags.push(Diag::new("E3301",
                    format!("library intrinsics deliver labelled verdicts into state.{}: String, which is missing or not a String", f),
                    1, 1, format!("add {}: String = \"\" to state", f)));
            }
        }
    }
    // SAF catalogue import (Channel 3L bundle 1.1): a state field
    // named `catalogue` opts into scan import and must carry the
    // exact Entry shape; anything else is E3908, never a silent
    // host-side-only catalogue. Renaming the field opts out.
    if info.field_ty.contains_key("catalogue") {
        let want: [(&str, &str); 7] = [("title","String"),("kind","String"),("uri","String"),("sizeKb","Int"),("favourite","Bool"),("playCount","Int"),("resumeMs","Int")];
        let elem = info.field_elem.get("catalogue").cloned().flatten();
        let shape_ok = match &elem {
            Some(e) => match info.records.get(e) {
                Some(rfs) => rfs.len() == want.len() && want.iter().zip(rfs.iter()).all(|((n, t), rf)| rf.name == *n && rf.ty.name == *t),
                None => false,
            },
            None => false,
        };
        if !shape_ok {
            diags.push(Diag::new("E3908",
                "state.catalogue opts into SAF scan import and must be List<Entry> where Entry is exactly { title: String, kind: String, uri: String, sizeKb: Int, favourite: Bool, playCount: Int, resumeMs: Int } in that order — scan imports classified metadata into that value and preserves favourite/playCount/resumeMs by URI across rescans".to_string(),
                1, 1, "declare record Entry with those fields and catalogue: List<Entry> = [], or rename the field to opt out"));
        }
    }
    fn walk_ui(nodes: &[UiNode], info: &CollInfo, diags: &mut Vec<Diag>) {
        for n in nodes {
            if n.kind == "list" {
                for a in &n.args {
                    match a.name.as_deref() {
                        Some("select") => {
                            let ok = match &a.expr {
                                Expr::Field(base, f) => matches!(&**base, Expr::Ident(v, _, _) if v == "state")
                                    && info.field_ty.get(f).map(|t| t.as_str()) == Some("Int"),
                                _ => false,
                            };
                            if !ok { diags.push(Diag::new("E3302",
                                "list select = ... must name a state Int field, e.g. select = state.selectedIndex — a row tap writes the tapped index into that value".to_string(),
                                n.line, n.col, "write select = state.selectedIndex with selectedIndex: Int in state")); }
                        }
                        Some("grid") => {
                            if !matches!(a.expr, Expr::Bool(_)) { diags.push(Diag::new("E3302",
                                "list grid = ... takes true or false — grid on expanded width, single-column list on compact".to_string(),
                                n.line, n.col, "write grid = true or grid = false")); }
                        }
                        Some("height") | None => {}
                        // Styled/sticky list (0.31.0).
                        Some("sticky") => {
                            if !matches!(a.expr, Expr::Bool(_)) { diags.push(Diag::new("E3302",
                                "list sticky = ... takes true or false — header rows flagged header = item.<Bool> pin at the top while scrolling".to_string(),
                                n.line, n.col, "write sticky = true")); }
                        }
                        Some("label") | Some("background") | Some("bg")
                        | Some("stickyBackground") | Some("stickyColor")
                        | Some("radius") | Some("elevation") | Some("shadowColor")
                        | Some("shadowAlpha") | Some("shadowDx") | Some("shadowDy")
                        | Some("shadowSoftness") | Some("shadowDirection")
                        | Some("topEdgeColor") | Some("topEdgeWidth")
                        | Some("borderColor") | Some("borderWidth")
                        | Some("padding") | Some("paddingX") | Some("paddingY")
                        | Some("paddingStart") | Some("paddingEnd")
                        | Some("paddingTop") | Some("paddingBottom")
                        | Some("gap") | Some("rowGap") | Some("columnGap")
                        | Some("dividerHeight") | Some("scrollbar")
                        | Some("stickyRadius") | Some("stickyElevation")
                        | Some("stickyShadowColor") | Some("stickyTopEdgeColor")
                        | Some("stickyInset") | Some("stickyTopInset")
                        | Some("visible") | Some("weight") | Some("align")
                        | Some("liveRegion") | Some("focusOrder") => {}
                        Some(other) => diags.push(Diag::new("E3302",
                            format!("list argument '{}' is not known — list(state.field, height = 420, grid = true, select = state.selectedIndex, sticky = true)", other),
                            n.line, n.col, "use height, grid, select, sticky, label, background, material, or spacing arguments")),
                    }
                }
            }
            walk_ui(&n.children, info, diags);
        }
    }
    for d in decls {
        if let Decl::Screen { body, .. } | Decl::Widget { body, .. } = d { walk_ui(body, &info, &mut diags); }
    }
    diags
}

pub(crate) fn collection_diags(decls: &[Decl]) -> Vec<Diag> {
    let info = coll_info(decls);
    let mut diags = Vec::new();
    for d in decls {
        match d {
            Decl::Fun { body, draw, .. } => coll_stmts(body, &info, *draw, &mut diags),
            Decl::Background { body, .. } | Decl::Task { body, .. } => coll_stmts(body, &info, false, &mut diags),
            Decl::Screen { body, .. } | Decl::Widget { body, .. } => {
                coll_ui(body, &info, &mut diags);
                let mut seen = BTreeMap::new();
                coll_row_diags(body, &info, &mut seen, &mut diags);
            }
            _ => {}
        }
    }
    diags
}
/// filter/map functions must be pure: an effectful predicate would run
/// io/block/gps once per element inside a value transform (E3105).
/// Runs after effect inference, so transitive effects are seen.
pub(crate) fn collection_effect_diags(decls: &[Decl], effects: &BTreeMap<String, BTreeSet<String>>) -> Vec<Diag> {
    fn walk_expr(e: &Expr, effects: &BTreeMap<String, BTreeSet<String>>, diags: &mut Vec<Diag>) {
        match e {
            Expr::Call(f, args, l, c) => {
                if let Expr::Field(base, m) = &**f {
                    if matches!(m.as_str(), "filter" | "map" | "sortWith") && coll_state_field(base).is_some() {
                        if let Some(Expr::Ident(fname, _, _)) = args.first().map(|a| &a.expr) {
                            if let Some(eff) = effects.get(fname) {
                                if !eff.is_empty() {
                                    let effs: Vec<&str> = eff.iter().map(|s| s.as_str()).collect();
                                    diags.push(Diag::new("E3105",
                                        format!("{}({}) must be pure, but {} has effects [{}] — a value transform/comparator runs per element and cannot do io/block/gps work", m, fname, fname, effs.join(", ")),
                                        *l, *c, "move the effectful work into a handler; keep the filter/map/sortWith function a plain value function (a state-aware comparator may read state, never mutate it)"));
                                }
                            }
                        }
                    }
                }
                walk_expr(f, effects, diags);
                for a in args { walk_expr(&a.expr, effects, diags); }
            }
            Expr::Field(b, _) | Expr::Unary(_, b) => walk_expr(b, effects, diags),
            Expr::Index(b, i) | Expr::Binary(b, _, i) => { walk_expr(b, effects, diags); walk_expr(i, effects, diags); }
            Expr::List(items) => for i in items { walk_expr(i, effects, diags); },
            Expr::When { subject, branches, .. } => {
                walk_expr(subject, effects, diags);
                for (_, body, _, _) in branches { walk_stmts(body, effects, diags); }
            }
            _ => {}
        }
    }
    fn walk_stmts(stmts: &[Stmt], effects: &BTreeMap<String, BTreeSet<String>>, diags: &mut Vec<Diag>) {
        for s in stmts {
            match s {
                Stmt::Val(_, _, e) | Stmt::Expr(e) => walk_expr(e, effects, diags),
                Stmt::Assign(a, b) => { walk_expr(a, effects, diags); walk_expr(b, effects, diags); }
                Stmt::Return(Some(e)) => walk_expr(e, effects, diags),
                Stmt::Return(None) => {}
                Stmt::If { cond, then, els } => { walk_expr(cond, effects, diags); walk_stmts(then, effects, diags); walk_stmts(els, effects, diags); }
                Stmt::While { cond, body } => { walk_expr(cond, effects, diags); walk_stmts(body, effects, diags); }
                Stmt::Spawn { call, target, .. } => { walk_expr(call, effects, diags); if let Some(t) = target { walk_expr(t, effects, diags); } }
                Stmt::Parallel { body, .. } | Stmt::Arena { body, .. } => walk_stmts(body, effects, diags),
                Stmt::WithTimeout { ms, body, .. } => { walk_expr(ms, effects, diags); walk_stmts(body, effects, diags); }
            }
        }
    }
    fn walk_ui(nodes: &[UiNode], effects: &BTreeMap<String, BTreeSet<String>>, diags: &mut Vec<Diag>) {
        for n in nodes {
            for a in &n.args { walk_expr(&a.expr, effects, diags); }
            walk_stmts(&n.handler, effects, diags);
            walk_ui(&n.children, effects, diags);
        }
    }
    let mut diags = Vec::new();
    for d in decls {
        match d {
            Decl::Fun { body, .. } | Decl::Background { body, .. } | Decl::Task { body, .. } =>
                walk_stmts(body, effects, &mut diags),
            Decl::Screen { body, .. } | Decl::Widget { body, .. } => walk_ui(body, effects, &mut diags),
            _ => {}
        }
    }
    // State-aware sortWith comparator (0.30.3): reading resident
    // state is the point; mutating it mid-sort would make the order
    // depend on comparison sequence. Reject assignments and
    // collection mutations rooted at the comparator state parameter.
    fn mutates_state(stmts: &[Stmt], var: &str) -> bool {
        fn expr_mut(e: &Expr, var: &str) -> bool {
            match e {
                Expr::Call(f, args, _, _) => {
                    if let Expr::Field(base, m) = &**f {
                        if matches!(m.as_str(), "append"|"remove"|"insert"|"sort"|"sortBy"|"sortWith"|"filter"|"map"|"set"|"add") {
                            let mut b = &**base;
                            loop { match b { Expr::Field(bb, _) => b = bb, Expr::Index(bb, _) => b = bb, _ => break } }
                            if matches!(b, Expr::Ident(v, _, _) if v == var) { return true; }
                        }
                    }
                    expr_mut(f, var) || args.iter().any(|a| expr_mut(&a.expr, var))
                }
                Expr::Field(b, _) | Expr::Unary(_, b) => expr_mut(b, var),
                Expr::Index(b, i) | Expr::Binary(b, _, i) => expr_mut(b, var) || expr_mut(i, var),
                Expr::List(items) => items.iter().any(|i| expr_mut(i, var)),
                Expr::When { subject, branches, .. } => expr_mut(subject, var)
                    || branches.iter().any(|(_, body, _, _)| mutates_state(body, var)),
                _ => false,
            }
        }
        stmts.iter().any(|st| match st {
            Stmt::Assign(a, b) => {
                let mut root = a;
                loop { match root { Expr::Field(bb, _) => root = bb, Expr::Index(bb, _) => root = bb, _ => break } }
                matches!(root, Expr::Ident(v, _, _) if v == var) || expr_mut(b, var)
            }
            Stmt::Val(_, _, e) | Stmt::Expr(e) => expr_mut(e, var),
            Stmt::Return(Some(e)) => expr_mut(e, var),
            Stmt::Return(None) => false,
            Stmt::If { cond, then, els } => expr_mut(cond, var) || mutates_state(then, var) || mutates_state(els, var),
            Stmt::While { cond, body } => expr_mut(cond, var) || mutates_state(body, var),
            Stmt::Spawn { call, .. } => expr_mut(call, var),
            Stmt::Parallel { body, .. } | Stmt::Arena { body, .. } => mutates_state(body, var),
            Stmt::WithTimeout { ms, body, .. } => expr_mut(ms, var) || mutates_state(body, var),
        })
    }
    {
        let info = coll_info(decls);
        // comparator names used by sortWith anywhere
        fn collect_sortwith_expr(e: &Expr, out: &mut Vec<String>) {
            match e {
                Expr::Call(f, args, _, _) => {
                    if let Expr::Field(_, m) = &**f {
                        if m == "sortWith" {
                            if let Some(Expr::Ident(n, _, _)) = args.first().map(|a| &a.expr) { out.push(n.clone()); }
                        }
                    }
                    collect_sortwith_expr(f, out);
                    for a in args { collect_sortwith_expr(&a.expr, out); }
                }
                Expr::Field(b, _) | Expr::Unary(_, b) => collect_sortwith_expr(b, out),
                Expr::Index(b, i) | Expr::Binary(b, _, i) => { collect_sortwith_expr(b, out); collect_sortwith_expr(i, out); }
                Expr::List(items) => for i in items { collect_sortwith_expr(i, out); },
                Expr::When { subject, branches, .. } => { collect_sortwith_expr(subject, out);
                    for (_, body, _, _) in branches { collect_sortwith_stmts(body, out); } }
                _ => {}
            }
        }
        fn collect_sortwith_stmts(stmts: &[Stmt], out: &mut Vec<String>) {
            for st in stmts { match st {
                Stmt::Val(_, _, e) | Stmt::Expr(e) => collect_sortwith_expr(e, out),
                Stmt::Assign(a, b) => { collect_sortwith_expr(a, out); collect_sortwith_expr(b, out); }
                Stmt::Return(Some(e)) => collect_sortwith_expr(e, out),
                Stmt::Return(None) => {}
                Stmt::If { cond, then, els } => { collect_sortwith_expr(cond, out); collect_sortwith_stmts(then, out); collect_sortwith_stmts(els, out); }
                Stmt::While { cond, body } => { collect_sortwith_expr(cond, out); collect_sortwith_stmts(body, out); }
                Stmt::Spawn { call, .. } => collect_sortwith_expr(call, out),
                Stmt::Parallel { body, .. } | Stmt::Arena { body, .. } => collect_sortwith_stmts(body, out),
                Stmt::WithTimeout { ms, body, .. } => { collect_sortwith_expr(ms, out); collect_sortwith_stmts(body, out); }
            } }
        }
        let mut cmps: Vec<String> = Vec::new();
        for d in decls { match d {
            Decl::Fun { body, .. } | Decl::Background { body, .. } | Decl::Task { body, .. } => collect_sortwith_stmts(body, &mut cmps),
            Decl::Screen { body, .. } | Decl::Widget { body, .. } => {
                fn walk_ui2(nodes: &[UiNode], out: &mut Vec<String>) {
                    for n in nodes { for a in &n.args { collect_sortwith_expr(&a.expr, out); }
                        collect_sortwith_stmts(&n.handler, out); walk_ui2(&n.children, out); }
                }
                walk_ui2(body, &mut cmps);
            }
            _ => {}
        } }
        for d in decls {
            if let Decl::Fun { name, params, body, line, col, .. } = d {
                if cmps.contains(name) && params.len() == 3
                    && info.state_types.contains(&params[0].ty.name)
                    && mutates_state(body, &params[0].name) {
                    diags.push(Diag::new("E3106",
                        format!("sortWith comparator {} mutates its state parameter — a state-aware comparator reads resident state only, or the order would depend on comparison sequence", name),
                        *line, *col, "move the mutation into the handler before/after the sort; keep the comparator a read-only ranking"));
                }
            }
        }
    }
    diags
}

// ---------- 0.30.0 UI slice: parallax/scene, measured text, font
// roles, event-into-state, sheet/dialog/switch, contrast ----------
// Error codes: E4001 parallax/layer, E4002 measured-text args,
// E4003 font role, E4004 scene shape, E4005 event-into-state,
// E4006 typed seam (facade record/requires, checked in program.rs),
// E4007 sheet/dialog/switch shape, E4008 contrast, E4012
// discrete-control shape + primitive argument whitelist/material.

/// Named canvas palette (same values the GPU/HWUI hosts draw) plus
/// #RGB/#RRGGBB/#AARRGGBB. Returns (r,g,b) 0..255, alpha composited
/// over `over` when present. None: not a colour the checker knows.
pub(crate) fn parse_color(s: &str) -> Option<(f64, f64, f64, f64)> {
    let named = match s {
        "navy" => Some((10.0, 25.0, 47.0)),
        "teal" => Some((0.0, 128.0, 128.0)),
        "green" => Some((80.0, 220.0, 120.0)),
        "darkgreen" => Some((60.0, 160.0, 90.0)),
        "amber" => Some((240.0, 200.0, 60.0)),
        "red" => Some((220.0, 80.0, 80.0)),
        "blue" => Some((80.0, 140.0, 240.0)),
        "purple" => Some((150.0, 100.0, 220.0)),
        "white" => Some((255.0, 255.0, 255.0)),
        "black" => Some((0.0, 0.0, 0.0)),
        "gray" | "grey" => Some((140.0, 140.0, 140.0)),
        "orange" => Some((240.0, 140.0, 60.0)),
        "pink" => Some((240.0, 120.0, 180.0)),
        "cyan" => Some((80.0, 220.0, 220.0)),
        _ => None,
    };
    if let Some((r, g, b)) = named { return Some((r, g, b, 1.0)); }
    let hex = s.strip_prefix('#')?;
    if !hex.chars().all(|c| c.is_ascii_hexdigit()) { return None; }
    let v = |a: &str| u8::from_str_radix(a, 16).ok().map(|n| n as f64);
    match hex.len() {
        3 => {
            let d: Vec<char> = hex.chars().collect();
            Some((v(&format!("{}{}", d[0], d[0]))?, v(&format!("{}{}", d[1], d[1]))?,
                  v(&format!("{}{}", d[2], d[2]))?, 1.0))
        }
        6 => Some((v(&hex[0..2])?, v(&hex[2..4])?, v(&hex[4..6])?, 1.0)),
        8 => Some((v(&hex[2..4])?, v(&hex[4..6])?, v(&hex[6..8])?, v(&hex[0..2])? / 255.0)),
        _ => None,
    }
}

/// WCAG 2.x contrast ratio of fg over bg (fg alpha composited).
pub(crate) fn contrast_ratio(fg: &str, bg: &str) -> Option<f64> {
    let (fr, fg_, fb, fa) = parse_color(fg)?;
    let (br, bg_, bb, _) = parse_color(bg)?;
    let comp = |f: f64, b: f64| f * fa + b * (1.0 - fa);
    fn lum(r: f64, g: f64, b: f64) -> f64 {
        let lin = |c: f64| { let c = c / 255.0;
            if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) } };
        0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
    }
    let l1 = lum(comp(fr, br), comp(fg_, bg_), comp(fb, bb));
    let l2 = lum(br, bg_, bb);
    let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    Some((hi + 0.05) / (lo + 0.05))
}

pub(crate) fn ui_arg<'a>(node: &'a UiNode, name: &str) -> Option<&'a Arg> {
    node.args.iter().find(|a| a.name.as_deref() == Some(name))
}
pub(crate) fn ui_arg_str(node: &UiNode, name: &str) -> Option<String> {
    ui_arg(node, name).and_then(|a| match &a.expr { Expr::Str(s) => Some(s.clone()), _ => None })
}
pub(crate) fn ui_arg_num(node: &UiNode, name: &str) -> Option<f64> {
    ui_arg(node, name).and_then(|a| match &a.expr {
        Expr::Int(n) => Some(*n as f64), Expr::Float(f) => Some(*f),
        Expr::Dp(v) => Some(*v), _ => None,
    })
}
/// `state.<field>` argument -> field name.
pub(crate) fn ui_state_field(node: &UiNode, name: &str) -> Option<String> {
    ui_arg(node, name).and_then(|a| match &a.expr {
        Expr::Field(base, f) if matches!(&**base, Expr::Ident(n, _, _) if n == "state") => Some(f.clone()),
        _ => None,
    })
}

pub(crate) fn ui030_diags(decls: &[Decl]) -> Vec<Diag> {
    let mut diags = Vec::new();
    let states: BTreeMap<String, &Vec<Field>> = decls.iter().filter_map(|d| match d {
        Decl::State { name, fields, .. } => Some((name.clone(), fields)), _ => None,
    }).collect();
    let records: BTreeMap<String, &Vec<Field>> = decls.iter().filter_map(|d| match d {
        Decl::Record { name, fields, .. } => Some((name.clone(), fields)), _ => None,
    }).collect();
    let app_fields: Option<&Vec<Field>> = decls.iter().find_map(|d| match d {
        Decl::Screen { params, .. } => params.iter()
            .find(|p| states.contains_key(&p.ty.name))
            .map(|p| states[p.ty.name.as_str()]),
        _ => None,
    }).or_else(|| states.values().next().copied());
    let field_ty = |name: &str| app_fields.and_then(|fs| fs.iter().find(|f| f.name == name))
        .map(|f| f.ty.name.clone());
    let scalar = |t: &str| matches!(t, "Int" | "String" | "Bool" | "F64");

    // Font roles (F3).
    let mut fonts: BTreeSet<String> = BTreeSet::new();
    for d in decls {
        let Decl::Font { name, family, weight, axes, features, opsz, line, col, .. } = d else { continue };
        if !fonts.insert(name.clone()) {
            diags.push(Diag::new("E4003", format!("font role '{}' is declared twice — one declaration per role, so every text using it renders the same", name),
                *line, *col, "keep one font declaration per role"));
        }
        if let Some(f) = family { if f.trim().is_empty() {
            diags.push(Diag::new("E4003", format!("font '{}' family is empty", name), *line, *col,
                "name a family the host can resolve, e.g. family = \"sans-serif\""));
        } }
        if let Some(w) = weight { if !(1..=1000).contains(w) {
            diags.push(Diag::new("E4003", format!("font '{}' weight {} is outside 1..1000 (variable-font wght range)", name, w),
                *line, *col, "use a weight like 400, 600, or 700"));
        } }
        if let Some(o) = opsz { if !(6.0..=144.0).contains(o) {
            diags.push(Diag::new("E4003", format!("font '{}' opsz {} is outside 6..144 (optical-size axis range)", name, o),
                *line, *col, "set opsz near the role's text size, e.g. opsz = 14 for body, 32 for display"));
        } }
        let mut seen_axes = BTreeSet::new();
        for (tag, val) in axes {
            if tag.len() != 4 || !tag.chars().all(|c| c.is_ascii_alphanumeric()) {
                diags.push(Diag::new("E4003", format!("font '{}' axis tag '{}' is not a 4-character OpenType axis tag", name, tag),
                    *line, *col, "write axes = \"wght=700,opsz=32,WONK=0\""));
            }
            if !seen_axes.insert(tag.clone()) {
                diags.push(Diag::new("E4003", format!("font '{}' axis '{}' is set twice", name, tag),
                    *line, *col, "set each axis once"));
            }
            if !val.is_finite() || val.abs() > 1000.0 {
                diags.push(Diag::new("E4003", format!("font '{}' axis '{}' value {} is not a usable axis coordinate", name, tag, val),
                    *line, *col, "use the axis's real range, e.g. wght 100..900, opsz 6..144, WONK 0..1"));
            }
            if tag == "wght" {
                if let Some(w) = weight { if (*w as f64 - val).abs() > 0.5 {
                    diags.push(Diag::new("E4003", format!("font '{}' declares weight = {} and axes wght={} — two sources for one coordinate; the host would have to guess", name, w, val),
                        *line, *col, "keep weight = ... and drop wght from axes, or make them agree"));
                } }
            }
            if tag == "opsz" {
                if let Some(o) = opsz { if (o - val).abs() > 0.5 {
                    diags.push(Diag::new("E4003", format!("font '{}' declares opsz = {} and axes opsz={} — two sources for one coordinate", name, o, val),
                        *line, *col, "keep opsz = ... and drop opsz from axes, or make them agree"));
                } }
            }
        }
        for f in features {
            if f.len() != 4 || !f.chars().all(|c| c.is_ascii_alphanumeric()) {
                diags.push(Diag::new("E4003", format!("font '{}' feature '{}' is not a 4-character OpenType feature tag", name, f),
                    *line, *col, "write features = \"tnum,liga\" (tabular = true adds tnum)"));
            }
        }
    }

    // Declared contrast pairs.
    let mut contrast_names = BTreeSet::new();
    for d in decls {
        let Decl::Contrast { name, foreground, background, min_ratio, waiver, line, col } = d else { continue };
        if !contrast_names.insert(name.clone()) {
            diags.push(Diag::new("E4008", format!("contrast pair '{}' is declared twice", name), *line, *col,
                "keep one contrast declaration per pair"));
        }
        if !(1.0..=21.0).contains(min_ratio) {
            diags.push(Diag::new("E4008", format!("contrast '{}' min {} is outside 1..21 (WCAG ratio range; 4.5 normal text, 3.0 large text)", name, min_ratio),
                *line, *col, "write min = 4.5, or min = 3.0 for large text"));
        }
        if let Some(w) = waiver { if w.trim().is_empty() {
            diags.push(Diag::new("E4008", format!("contrast '{}' waiver is empty — a waiver must say why this pair may ship below the minimum", name),
                *line, *col, "write waiver = \"decorative sky label, value repeated in text\" with the real reason, or fix the colours"));
        } }
        match contrast_ratio(foreground, background) {
            None => diags.push(Diag::new("E4008",
                format!("contrast '{}' colours foreground=\"{}\" background=\"{}\" are not colours the checker can measure (named palette or #RRGGBB)", name, foreground, background),
                *line, *col, "write foreground = \"#FFFFFF\", background = \"#0A192F\"")),
            Some(ratio) if ratio < *min_ratio && waiver.as_deref().map(|w| w.trim().is_empty()).unwrap_or(true) => {
                diags.push(Diag::new("E4008",
                    format!("contrast '{}' is {:.2}:1 ({} on {}), below the declared minimum {:.2}:1 — this text will be hard to read, and the compiler can measure it before it ships", name, ratio, foreground, background, min_ratio),
                    *line, *col, "darken/lighten one colour until the pair measures at least the minimum, or declare waiver = \"reason\" if this pair is decorative"));
            }
            _ => {}
        }
    }

    // Generic event-into-state: typed payload, checked landing fields.
    let mut event_names = BTreeSet::new();
    for d in decls {
        let Decl::Event { name, ty, into, line, col } = d else { continue };
        let collides = decls.iter().any(|x| match x {
            Decl::Fun { name: n, .. } | Decl::Facade { name: n, .. } | Decl::Task { name: n, .. }
            | Decl::Record { name: n, .. } | Decl::State { name: n, .. } | Decl::Screen { name: n, .. } => n == name,
            _ => false,
        }) || builtin_effects(name).is_some();
        if !event_names.insert(name.clone()) || collides {
            diags.push(Diag::new("E4005", format!("event '{}' is declared twice or collides with another declaration — the generated LaghuEvents.emit slot would be ambiguous", name),
                *line, *col, "rename the event so its name names only this host event"));
        }
        if ty.optional || !ty.args.is_empty() {
            diags.push(Diag::new("E4005", format!("event '{}' payload type '{}' is not a plain scalar or record", name, type_render(ty)),
                *line, *col, "write event name: String into field, or event name: SomeRecord into prefix"));
        } else if scalar(&ty.name) {
            match field_ty(into) {
                None => diags.push(Diag::new("E4005",
                    format!("event '{}' delivers into '{}', but the app state has no such field — the pushed value would have nowhere to land", name, into),
                    *line, *col, format!("add {}: {} to the state declaration", into, ty.name))),
                Some(t) if t != ty.name => diags.push(Diag::new("E4005",
                    format!("event '{}' payload is {} but state.{} is {} — the delivered value must fit the field it lands in", name, ty.name, into, t),
                    *line, *col, format!("make {} a plain {} field", into, ty.name))),
                _ => {}
            }
        } else if let Some(rfs) = records.get(&ty.name) {
            for rf in *rfs {
                if !scalar(&rf.ty.name) || rf.ty.optional || !rf.ty.args.is_empty() {
                    diags.push(Diag::new("E4005",
                        format!("event '{}' record field '{}.{}' is {} — event payloads flatten to plain Int/String/Bool/F64 state fields", name, ty.name, rf.name, rf.ty.name),
                        *line, *col, "use plain scalar/String record fields"));
                    continue;
                }
                let target = format!("{}{}", into, cap_first(&rf.name));
                match field_ty(&target) {
                    None => diags.push(Diag::new("E4005",
                        format!("event '{}' ({} into {}) needs state field '{}: {}' — a record payload flattens to into<Field> fields, each checked so no part of the event is silently dropped", name, ty.name, into, target, rf.ty.name),
                        *line, *col, format!("add {}: {} to the state declaration", target, rf.ty.name))),
                    Some(t) if t != rf.ty.name => diags.push(Diag::new("E4005",
                        format!("event '{}' needs state.{} to be {} but it is {}", name, target, rf.ty.name, t),
                        *line, *col, format!("make {} a plain {} field", target, rf.ty.name))),
                    _ => {}
                }
            }
        } else {
            diags.push(Diag::new("E4005",
                format!("event '{}' payload type '{}' is not a plain scalar (Int/String/Bool/F64) or a declared record", name, ty.name),
                *line, *col, "declare a record for a structured payload, e.g. record PadEvent { button: Int, axisX: F64, pressed: Bool }"));
        }
    }


    // Primitive argument contract (0.31.0 generic update, E4012):
    // unknown named arguments are loud, never silently ignored.
    // Material/spacing token values are numeric expressions over
    // state (or item fields in a row); vocabularies are closed.
    let fun_ret: BTreeMap<String, Option<String>> = decls.iter().filter_map(|d| match d {
        Decl::Fun { name, ret, .. } | Decl::Task { name, ret, .. }
        | Decl::Extern { name, ret, .. } | Decl::Facade { name, ret, .. } =>
            Some((name.clone(), ret.as_ref().map(|t| t.name.clone()))),
        _ => None,
    }).collect();
    let app_field_types: BTreeMap<String, &TypeExpr> = app_fields
        .map(|fs| fs.iter().map(|f| (f.name.clone(), &f.ty)).collect())
        .unwrap_or_default();
    fn numeric_expr(e: &Expr, app: &BTreeMap<String, &TypeExpr>,
                    records: &BTreeMap<String, &Vec<Field>>,
                    fun_ret: &BTreeMap<String, Option<String>>,
                    row_elem: Option<&str>) -> bool {
        match e {
            Expr::Int(_) | Expr::Float(_) | Expr::Dp(_) => true,
            Expr::Unary(op, inner) => (op == "-" || op == "+")
                && numeric_expr(inner, app, records, fun_ret, row_elem),
            Expr::Binary(a, op, b) => matches!(op.as_str(), "+" | "-" | "*" | "/" | "%")
                && numeric_expr(a, app, records, fun_ret, row_elem)
                && numeric_expr(b, app, records, fun_ret, row_elem),
            Expr::Field(base, f) => match &**base {
                Expr::Ident(n, _, _) if n == "state" =>
                    app.get(f).map(|t| matches!(t.name.as_str(), "Int" | "F64") && !t.optional).unwrap_or(false),
                Expr::Ident(n, _, _) if n == "item" => row_elem
                    .and_then(|elem| records.get(elem))
                    .and_then(|fs| fs.iter().find(|x| &x.name == f))
                    .map(|x| matches!(x.ty.name.as_str(), "Int" | "F64") && !x.ty.optional)
                    .unwrap_or(false),
                _ => false,
            },
            Expr::Call(callee, _, _, _) => match &**callee {
                Expr::Ident(name, _, _) => matches!(fun_ret.get(name),
                    Some(Some(t)) if t == "Int" || t == "F64")
                    || matches!(name.as_str(), "len" | "parseIntOr" | "parseF64Or" | "pow"
                        | "codepointCount" | "indexOfText" | "fieldInt"),
                _ => false,
            },
            _ => false,
        }
    }
    fn literal_num(e: &Expr) -> Option<f64> {
        match e {
            Expr::Int(n) => Some(*n as f64),
            Expr::Float(v) | Expr::Dp(v) => Some(*v),
            Expr::Unary(op, inner) if op == "-" => literal_num(inner).map(|v| -v),
            Expr::Unary(op, inner) if op == "+" => literal_num(inner),
            _ => None,
        }
    }
    fn allowed_args(kind: &str, in_row: bool) -> Option<&'static [&'static str]> {
        // Shared groups are spelled out per primitive so an argument
        // the host would ignore on that primitive is still E4012.
        Some(match (kind, in_row) {
            ("column" | "row", true) => &["background", "bg", "radius", "elevation",
                "shadowColor", "shadowAlpha", "shadowDx", "shadowDy", "shadowSoftness",
                "shadowDirection", "topEdgeColor", "topEdgeWidth", "borderColor", "borderWidth",
                "padding", "paddingX", "paddingY", "paddingStart", "paddingEnd", "paddingTop",
                "paddingBottom", "gap", "rowGap", "columnGap", "actionGap"],
            ("column" | "row", false) => &["background", "bg", "windowBackground", "statusBarIcons",
                "radius", "elevation", "shadowColor", "shadowAlpha", "shadowDx", "shadowDy",
                "shadowSoftness", "shadowDirection", "topEdgeColor", "topEdgeWidth", "borderColor",
                "borderWidth", "padding", "paddingX", "paddingY", "paddingStart", "paddingEnd",
                "paddingTop", "paddingBottom", "gap", "rowGap", "columnGap", "visible",
                "hideWhenEmpty", "weight", "align", "liveRegion", "focusOrder"],
            ("flow", false) => &["label", "background", "bg", "windowBackground", "statusBarIcons",
                "radius", "elevation", "shadowColor", "shadowAlpha", "shadowDx", "shadowDy",
                "shadowSoftness", "shadowDirection", "topEdgeColor", "topEdgeWidth", "borderColor",
                "borderWidth", "padding", "paddingX", "paddingY", "paddingStart", "paddingEnd",
                "paddingTop", "paddingBottom", "gap", "rowGap", "columnGap", "visible",
                "hideWhenEmpty", "weight", "align", "liveRegion", "focusOrder"],
            ("text", _) => &["color", "background", "bg", "size", "bold", "header", "tag",
                "ellipsize", "maxLines", "maxWidth", "wrap", "font", "fontScale", "align",
                "contrastWaiver", "minContrast", "radius", "elevation", "shadowColor",
                "shadowAlpha", "shadowDx", "shadowDy", "shadowSoftness", "shadowDirection",
                "topEdgeColor", "topEdgeWidth", "borderColor", "borderWidth", "padding",
                "paddingX", "paddingY", "paddingStart", "paddingEnd", "paddingTop",
                "paddingBottom", "visible", "hideWhenEmpty", "weight", "liveRegion", "focusOrder"],
            ("button", _) => &["label", "color", "background", "bg", "size", "font", "haptic",
                "contrastWaiver", "minContrast", "radius", "elevation", "shadowColor",
                "shadowAlpha", "shadowDx", "shadowDy", "shadowSoftness", "shadowDirection",
                "topEdgeColor", "topEdgeWidth", "borderColor", "borderWidth", "padding",
                "paddingX", "paddingY", "paddingStart", "paddingEnd", "paddingTop",
                "paddingBottom", "visible", "hideWhenEmpty", "weight", "align", "liveRegion",
                "customAction", "focusOrder"],
            ("switch", _) => &["label", "bind", "color", "background", "bg", "selectedColor",
                "selectedBackground", "thumbColor", "checkedThumbColor", "trackColor",
                "checkedTrackColor", "size", "font", "haptic", "radius", "elevation",
                "shadowColor", "shadowAlpha", "shadowDx", "shadowDy", "shadowSoftness",
                "shadowDirection", "topEdgeColor", "topEdgeWidth", "borderColor", "borderWidth",
                "padding", "paddingX", "paddingY", "paddingStart", "paddingEnd", "paddingTop",
                "paddingBottom", "visible", "hideWhenEmpty", "weight", "align", "liveRegion",
                "focusOrder"],
            ("slider", false) => &["label", "bind", "min", "max", "color", "background", "bg",
                "font", "radius", "elevation", "shadowColor", "shadowAlpha", "shadowDx",
                "shadowDy", "shadowSoftness", "shadowDirection", "topEdgeColor", "topEdgeWidth",
                "borderColor", "borderWidth", "padding", "paddingX", "paddingY", "paddingStart",
                "paddingEnd", "paddingTop", "paddingBottom", "gap", "rowGap", "visible", "weight",
                "align", "liveRegion", "focusOrder"],
            ("segmented", false) => &["label", "bind", "options", "color", "background", "bg",
                "selectedColor", "selectedBackground", "size", "font", "haptic", "radius",
                "elevation", "selectedElevation", "shadowColor", "shadowAlpha", "shadowDx",
                "shadowDy", "shadowSoftness", "shadowDirection", "topEdgeColor", "topEdgeWidth",
                "borderColor", "borderWidth", "padding", "paddingX", "paddingY", "paddingStart",
                "paddingEnd", "paddingTop", "paddingBottom", "gap", "columnGap", "visible",
                "weight", "align", "liveRegion", "focusOrder"],
            ("chip", false) => &["label", "selected", "color", "background", "bg", "selectedColor",
                "selectedBackground", "size", "font", "haptic", "radius", "elevation",
                "selectedElevation", "shadowColor", "shadowAlpha", "shadowDx", "shadowDy",
                "shadowSoftness", "shadowDirection", "topEdgeColor", "topEdgeWidth", "borderColor",
                "borderWidth", "padding", "paddingX", "paddingY", "paddingStart", "paddingEnd",
                "paddingTop", "paddingBottom", "visible", "hideWhenEmpty", "weight", "align",
                "liveRegion", "focusOrder"],
            ("stepper", false) => &["label", "bind", "min", "max", "step", "color", "background",
                "bg", "selectedColor", "size", "font", "haptic", "radius", "elevation",
                "shadowColor", "shadowAlpha", "shadowDx", "shadowDy", "shadowSoftness",
                "shadowDirection", "topEdgeColor", "topEdgeWidth", "borderColor", "borderWidth",
                "padding", "paddingX", "paddingY", "paddingStart", "paddingEnd", "paddingTop",
                "paddingBottom", "gap", "columnGap", "visible", "weight", "align", "liveRegion",
                "focusOrder"],
            ("progress", false) => &["label", "value", "max", "style", "height", "color",
                "background", "bg", "font", "radius", "elevation", "shadowColor", "shadowAlpha",
                "shadowDx", "shadowDy", "shadowSoftness", "shadowDirection", "topEdgeColor",
                "topEdgeWidth", "borderColor", "borderWidth", "padding", "paddingX", "paddingY",
                "paddingStart", "paddingEnd", "paddingTop", "paddingBottom", "visible", "weight",
                "align", "liveRegion", "focusOrder"],
            ("textfield", false) => &["label", "hint", "bind", "error", "errorColor", "hintColor",
                "color", "background", "bg", "inputType", "autofill", "imeAction", "font", "radius",
                "elevation", "shadowColor", "shadowAlpha", "shadowDx", "shadowDy", "shadowSoftness",
                "shadowDirection", "topEdgeColor", "topEdgeWidth", "borderColor", "borderWidth",
                "padding", "paddingX", "paddingY", "paddingStart", "paddingEnd", "paddingTop",
                "paddingBottom", "gap", "rowGap", "visible", "hideWhenEmpty", "weight", "align",
                "liveRegion", "focusOrder"],
            ("imagePlaceholder" | "cover", _) => &["label", "color", "background", "bg", "height",
                "radius", "elevation", "shadowColor", "shadowAlpha", "shadowDx", "shadowDy",
                "shadowSoftness", "shadowDirection", "topEdgeColor", "topEdgeWidth", "borderColor",
                "borderWidth", "padding", "paddingX", "paddingY", "paddingStart", "paddingEnd",
                "paddingTop", "paddingBottom", "visible", "hideWhenEmpty", "weight", "align",
                "liveRegion", "focusOrder"],
            ("list", false) => &["label", "height", "grid", "select", "sticky", "stickyBackground",
                "stickyColor", "stickyRadius", "stickyElevation", "stickyShadowColor",
                "stickyTopEdgeColor", "stickyInset", "stickyTopInset", "background", "bg", "radius",
                "elevation", "shadowColor", "shadowAlpha", "shadowDx", "shadowDy", "shadowSoftness",
                "shadowDirection", "topEdgeColor", "topEdgeWidth", "borderColor", "borderWidth",
                "padding", "paddingX", "paddingY", "paddingStart", "paddingEnd", "paddingTop",
                "paddingBottom", "gap", "rowGap", "columnGap", "dividerHeight", "scrollbar",
                "visible", "weight", "align", "liveRegion", "focusOrder"],
            ("engineView", false) => &["label", "height", "color", "background", "bg", "radius",
                "elevation", "shadowColor", "shadowAlpha", "shadowDx", "shadowDy", "shadowSoftness",
                "shadowDirection", "topEdgeColor", "topEdgeWidth", "borderColor", "borderWidth",
                "padding", "paddingX", "paddingY", "paddingStart", "paddingEnd", "paddingTop",
                "paddingBottom", "visible", "weight", "align", "liveRegion", "focusOrder"],
            ("scene", false) => &["label", "height", "parallax", "renderer", "padding", "paddingX",
                "paddingY", "paddingStart", "paddingEnd", "paddingTop", "paddingBottom", "gap",
                "rowGap", "visible", "weight", "align", "liveRegion", "focusOrder"],
            ("sheet" | "dialog", false) => &["label", "open", "cancelable", "background", "bg",
                "radius", "elevation", "shadowColor", "shadowAlpha", "shadowDx", "shadowDy",
                "shadowSoftness", "shadowDirection", "topEdgeColor", "topEdgeWidth", "borderColor",
                "borderWidth", "padding", "paddingX", "paddingY", "paddingStart", "paddingEnd",
                "paddingTop", "paddingBottom", "gap", "rowGap", "liveRegion", "focusOrder"],
            ("canvas", false) => &["label", "height", "cover", "renderer", "color", "background",
                "bg", "radius", "elevation", "shadowColor", "shadowAlpha", "shadowDx", "shadowDy",
                "shadowSoftness", "shadowDirection", "topEdgeColor", "topEdgeWidth", "borderColor",
                "borderWidth", "padding", "paddingX", "paddingY", "paddingStart", "paddingEnd",
                "paddingTop", "paddingBottom", "visible", "weight", "align", "liveRegion",
                "focusOrder"],
            ("pad" | "hostui", false) => &["label", "bind", "height", "overlay", "color",
                "background", "bg", "radius", "elevation", "shadowColor", "shadowAlpha", "shadowDx",
                "shadowDy", "shadowSoftness", "shadowDirection", "topEdgeColor", "topEdgeWidth",
                "borderColor", "borderWidth", "padding", "paddingX", "paddingY", "paddingStart",
                "paddingEnd", "paddingTop", "paddingBottom", "visible", "hideWhenEmpty",
                "liveRegion", "focusOrder"],
            ("background", _) => &[],
            ("rect", _) => &["x", "y", "w", "h", "color", "color2", "gradient", "radius", "alpha"],
            ("circle", _) => &["cx", "cy", "r", "color", "color2", "gradient", "stroke", "alpha"],
            ("line", _) => &["x1", "y1", "x2", "y2", "color", "width", "alpha"],
            ("drawText", _) => &["text", "x", "y", "size", "color", "background", "bg", "maxWidth",
                "ellipsize", "wrap", "maxLines", "font", "fontScale", "align", "contrastWaiver",
                "minContrast", "alpha"],
            ("crt", _) => &["scanlines", "aperture", "vignette", "curvature"],
            ("extFrame", _) => &["slot", "producer", "x", "y", "w", "h", "frameW", "frameH", "crop",
                "scanlines", "curvature", "vignette", "continuous"],
            ("image", _) => &["asset", "x", "y", "w", "h", "alpha"],
            ("layer", _) => &["parallax", "scroll"],
            ("hit", _) => &["label", "x", "y", "w", "h"],
            _ => return None,
        })
    }

    // UI walk. Context flags: inside a canvas/scene background (draw
    // commands), inside a list row template (item bindings), inside
    // an overlay (sheet/dialog; nesting rejected).
    #[derive(Clone, PartialEq)]
    enum Ctx { Flow, Draw, Row(Option<String>), Overlay }
    fn walk(nodes: &[UiNode], ctx: &Ctx, fonts: &BTreeSet<String>,
            field_ty: &dyn Fn(&str) -> Option<String>,
            app: &BTreeMap<String, &TypeExpr>,
            records: &BTreeMap<String, &Vec<Field>>,
            fun_ret: &BTreeMap<String, Option<String>>,
            diags: &mut Vec<Diag>) {
        for node in nodes {
            let kind = node.kind.as_str();
            // E4012: primitive argument whitelist + material/spacing
            // token shapes. Unknown arguments used to be silently
            // ignored, which shipped skins that did nothing.
            {
                let in_row = matches!(ctx, Ctx::Row(_));
                let row_elem = match ctx { Ctx::Row(e) => e.as_deref(), _ => None };
                if let Some(allowed) = allowed_args(kind, in_row) {
                    let mut seen: BTreeSet<&str> = BTreeSet::new();
                    for a in &node.args {
                        let Some(name) = a.name.as_deref() else { continue };
                        if !seen.insert(name) {
                            diags.push(Diag::new("E4012",
                                format!("{} argument '{}' is given twice — the host would have to guess which token wins", kind, name),
                                node.line, node.col, format!("keep one {} = ...", name)));
                            continue;
                        }
                        // List unknown arguments keep their older
                        // E3302 diagnostic; do not double-report.
                        if kind != "list" && !allowed.contains(&name) {
                            diags.push(Diag::new("E4012",
                                format!("{} argument '{}' is not known — unknown primitive arguments are never silently ignored", kind, name),
                                node.line, node.col,
                                format!("use one of: {}", allowed.join(", "))));
                        }
                    }
                }
                const NUMERIC: &[&str] = &["size", "radius", "elevation", "selectedElevation",
                    "shadowAlpha", "shadowDx", "shadowDy", "shadowSoftness", "topEdgeWidth",
                    "borderWidth", "gap", "rowGap", "columnGap", "actionGap", "padding",
                    "paddingX", "paddingY", "paddingStart", "paddingEnd", "paddingTop",
                    "paddingBottom", "weight", "height", "dividerHeight", "stickyRadius",
                    "stickyElevation", "stickyInset", "stickyTopInset", "maxWidth"];
                const NONNEG: &[&str] = &["size", "radius", "elevation", "selectedElevation",
                    "topEdgeWidth", "borderWidth", "gap", "rowGap", "columnGap", "actionGap",
                    "padding", "paddingX", "paddingY", "paddingStart", "paddingEnd", "paddingTop",
                    "paddingBottom", "weight", "height", "dividerHeight", "stickyRadius",
                    "stickyElevation", "stickyInset", "stickyTopInset", "maxWidth"];
                for a in &node.args {
                    let Some(name) = a.name.as_deref() else { continue };
                    if NUMERIC.contains(&name) && *ctx != Ctx::Draw {
                        if in_row {
                            // Row specs encode literals or item fields
                            // only; anything else would be dropped by
                            // the row encoder, so it is loud here.
                            let ok = literal_num(&a.expr).is_some() || matches!(&a.expr,
                                Expr::Field(base, f) if matches!(&**base, Expr::Ident(n, _, _) if n == "item")
                                    && row_elem.and_then(|e| records.get(e))
                                        .and_then(|fs| fs.iter().find(|x| &x.name == f))
                                        .map(|x| matches!(x.ty.name.as_str(), "Int" | "F64"))
                                        .unwrap_or(false));
                            if !ok {
                                diags.push(Diag::new("E4012",
                                    format!("row {} {} = ... must be a number literal or item.<Int/F64 field> — row material/spacing tokens are computed per row into the row spec", kind, name),
                                    node.line, node.col, format!("write {} = 12, or add an Int/F64 field to the row record and write {} = item.<field>", name, name)));
                            }
                        } else if !numeric_expr(&a.expr, app, records, fun_ret, row_elem) {
                            diags.push(Diag::new("E4012",
                                format!("{} {} = ... is not a numeric token expression — material/spacing values are numbers, state Int/F64 fields, numeric functions of state, or arithmetic over those", kind, name),
                                node.line, node.col, format!("write {} = 12, {} = state.<Int/F64 field>, or {} = token(state)", name, name, name)));
                        }
                        if let Some(v) = literal_num(&a.expr) {
                            if NONNEG.contains(&name) && v < 0.0 {
                                diags.push(Diag::new("E4012",
                                    format!("{} {} = {} is negative — radii, elevations, gaps and padding reserve real space and cannot be negative", kind, name, v),
                                    node.line, node.col, format!("use {} = 0 or a positive spacing-scale value (4, 8, 12, 16, 24, 32)", name)));
                            }
                            if matches!(name, "shadowAlpha" | "shadowSoftness") && !(0.0..=1.0).contains(&v) {
                                diags.push(Diag::new("E4012",
                                    format!("{} {} = {} is outside 0..1", kind, name, v),
                                    node.line, node.col, format!("write {} = 0.5 (0 = hard/none, 1 = soft/full)", name)));
                            }
                        }
                    }
                    if name == "shadowDirection" {
                        let ok = matches!(&a.expr, Expr::Str(v) if matches!(v.as_str(),
                            "none" | "down" | "downRight" | "downLeft" | "right" | "left" | "up" | "upRight" | "upLeft"))
                            || (in_row && matches!(&a.expr, Expr::Field(base, f)
                                if matches!(&**base, Expr::Ident(n, _, _) if n == "item")
                                    && row_elem.and_then(|e| records.get(e))
                                        .and_then(|fs| fs.iter().find(|x| &x.name == f))
                                        .map(|x| x.ty.name == "String").unwrap_or(false)));
                        if !ok {
                            diags.push(Diag::new("E4012",
                                format!("{} shadowDirection must be \"none\", \"down\", \"downRight\", \"downLeft\", \"right\", \"left\", \"up\", \"upRight\", or \"upLeft\"", kind),
                                node.line, node.col, "write shadowDirection = \"downRight\" for a lower-right cast shadow"));
                        }
                    }
                    if name == "align" && kind != "text" && kind != "drawText" {
                        let ok = matches!(&a.expr, Expr::Str(v) if matches!(v.as_str(), "start" | "center" | "end" | "fill"))
                            || (in_row && matches!(&a.expr, Expr::Field(base, f)
                                if matches!(&**base, Expr::Ident(n, _, _) if n == "item")
                                    && row_elem.and_then(|e| records.get(e))
                                        .and_then(|fs| fs.iter().find(|x| &x.name == f))
                                        .map(|x| x.ty.name == "String").unwrap_or(false)));
                        if !ok {
                            diags.push(Diag::new("E4012",
                                format!("{} align must be \"start\", \"center\", \"end\", or \"fill\"", kind),
                                node.line, node.col, "write align = \"start\""));
                        }
                    }
                    if name == "tag" && !matches!(a.expr, Expr::Bool(_))
                        && !(in_row && matches!(&a.expr, Expr::Field(base, f)
                            if matches!(&**base, Expr::Ident(n, _, _) if n == "item")
                                && row_elem.and_then(|e| records.get(e))
                                    .and_then(|fs| fs.iter().find(|x| &x.name == f))
                                    .map(|x| x.ty.name == "Bool").unwrap_or(false))) {
                        diags.push(Diag::new("E4012",
                            "text tag = ... takes true or false — a tag wraps its content and never stretches over the row actions".to_string(),
                            node.line, node.col, "write tag = true"));
                    }
                    if name == "scrollbar" && !matches!(a.expr, Expr::Bool(false)) {
                        diags.push(Diag::new("E4012",
                            "lists never show a visible scrollbar — scrollbar = true is refused by construction".to_string(),
                            node.line, node.col, "remove scrollbar = ..., or write scrollbar = false to state the contract"));
                    }
                    if name == "statusBarIcons" {
                        let mode = match &a.expr { Expr::Str(v) => Some(v.as_str()), _ => None };
                        if !matches!(mode, Some("auto" | "dark" | "light")) {
                            diags.push(Diag::new("E4012",
                                "statusBarIcons must be \"auto\", \"dark\", or \"light\" — Android system-bar icons are dark-on-light or light-on-dark, never an arbitrary colour".to_string(),
                                node.line, node.col, "write statusBarIcons = \"auto\" beside windowBackground"));
                        } else if ui_arg(node, "windowBackground").is_none() {
                            diags.push(Diag::new("E4012",
                                "statusBarIcons without windowBackground — icon contrast is a contract with the window background token, so the two are declared together".to_string(),
                                node.line, node.col, "add windowBackground = ground(state) beside statusBarIcons = \"auto\""));
                        } else if matches!(mode, Some("dark" | "light")) {
                            if let Some(bg) = ui_arg_str(node, "windowBackground") {
                                let icon = if mode == Some("dark") { "#000000" } else { "#FFFFFF" };
                                if let Some(ratio) = contrast_ratio(icon, &bg) {
                                    if ratio < 3.0 {
                                        diags.push(Diag::new("E4012",
                                            format!("statusBarIcons = \"{}\" on windowBackground \"{}\" measures {:.2}:1, below 3.00:1 — the system icons would wash out", mode.unwrap(), bg, ratio),
                                            node.line, node.col, "use statusBarIcons = \"auto\", or pin the opposite icon tone"));
                                    }
                                }
                            }
                        }
                    }
                }
                if kind == "progress" {
                    if let Some(a) = ui_arg(node, "style") {
                        if !matches!(&a.expr, Expr::Str(v) if v == "bar" || v == "ring") {
                            diags.push(Diag::new("E4012",
                                "progress style must be \"bar\" or \"ring\"".to_string(),
                                node.line, node.col, "write style = \"bar\" or style = \"ring\""));
                        }
                    }
                    for req in ["value", "max"] {
                        match ui_arg(node, req) {
                            None => diags.push(Diag::new("E4012",
                                format!("progress has no {} = ... — a progress value is an Int expression over state with a declared maximum", req),
                                node.line, node.col, "write progress(label = \"Done\", value = state.done, max = state.total)")),
                            Some(a) if !numeric_expr(&a.expr, app, records, fun_ret, row_elem) =>
                                diags.push(Diag::new("E4012",
                                    format!("progress {} = ... is not a numeric expression over state", req),
                                    node.line, node.col, format!("write {} = state.<Int field>", req))),
                            _ => {}
                        }
                    }
                }
                if kind == "chip" && ui_arg(node, "selected").is_none() {
                    diags.push(Diag::new("E4012",
                        "chip has no selected = ... — chip selection is a Bool expression over state, so the app owns the truth".to_string(),
                        node.line, node.col, "write chip(label = \"Produce\", selected = state.filterCat == 0) { state.filterCat = 0 }"));
                }
            }

            // F1: parallax only on a clipped background layer.
            if ui_arg(node, "parallax").is_some() && !matches!(kind, "scene" | "layer") {
                diags.push(Diag::new("E4001",
                    format!("parallax on {} — a flow child translated over its siblings overlaps them on scroll with no clip or reserved space (the Dewfall hero defect); parallax belongs to a clipped background layer only", kind),
                    node.line, node.col,
                    "move the moving art into scene(label = \"...\", height = 320, parallax = 0.35) { background { ... } column { ... } }, or a canvas layer(parallax = 0.35, scroll = state.scrollY) { ... }"));
            }
            if matches!(kind, "scene" | "layer") {
                if let Some(p) = ui_arg_num(node, "parallax") {
                    if !(-1.0..=1.0).contains(&p) {
                        diags.push(Diag::new("E4001", format!("{} parallax {} is outside -1..1 (fraction of scroll the background layer lags)", kind, p),
                            node.line, node.col, "use a fraction like parallax = 0.35"));
                    }
                } else if ui_arg(node, "parallax").is_some() {
                    diags.push(Diag::new("E4001", format!("{} parallax must be a number literal in -1..1 so the clip overscan can be sized at compile time", kind),
                        node.line, node.col, "write parallax = 0.35"));
                }
            }
            // Font role on any label-bearing node (F3).
            if matches!(kind, "button" | "switch" | "slider" | "textfield" | "segmented" | "chip" | "stepper" | "progress") {
                if let Some(role) = ui_arg_str(node, "font") {
                    if !fonts.contains(&role) {
                        diags.push(Diag::new("E4003",
                            format!("{} font = \"{}\" names no declared font role", kind, role),
                            node.line, node.col, "declare the font role or use a declared one"));
                    }
                }
            }
            // Measured text + font role + inline contrast.
            if matches!(kind, "text" | "drawText") {
                if let Some(role) = ui_arg_str(node, "font") {
                    if !fonts.contains(&role) {
                        diags.push(Diag::new("E4003",
                            format!("{} font = \"{}\" names no declared font role — per-role axes/weight/tabular/opsz come from a font declaration, not a host pin", kind, role),
                            node.line, node.col,
                            format!("declare font {} {{ weight = 600, axes = \"opsz=16\", tabular = true }} or use a declared role", role)));
                    }
                } else if ui_arg(node, "font").is_some() {
                    diags.push(Diag::new("E4003", format!("{} font must be a quoted role name", kind),
                        node.line, node.col, "write font = \"display\""));
                }
                if let Some(e) = ui_arg_str(node, "ellipsize") {
                    if !matches!(e.as_str(), "end" | "middle" | "start" | "none") {
                        diags.push(Diag::new("E4002", format!("{} ellipsize = \"{}\" is not a truncation mode the host can measure (end, middle, start, none)", kind, e),
                            node.line, node.col, "use ellipsize = \"end\""));
                    }
                    if kind == "drawText" && e != "none" && ui_arg(node, "maxWidth").is_none() {
                        diags.push(Diag::new("E4002",
                            "drawText ellipsize without maxWidth — canvas text is measured against a declared bound, or it runs outside its card at some font scale".to_string(),
                            node.line, node.col, "add maxWidth = 320 (logical canvas units) beside ellipsize = \"end\""));
                    }
                }
                let wrap = matches!(ui_arg(node, "wrap").map(|a| &a.expr), Some(Expr::Bool(true)));
                if ui_arg(node, "wrap").is_some()
                    && !matches!(ui_arg(node, "wrap").map(|a| &a.expr), Some(Expr::Bool(_))) {
                    diags.push(Diag::new("E4002", format!("{} wrap must be true or false", kind),
                        node.line, node.col, "write wrap = true"));
                }
                if wrap && kind == "drawText" && ui_arg(node, "maxWidth").is_none() {
                    diags.push(Diag::new("E4002",
                        "drawText wrap = true without maxWidth — wrapping needs the measured line width".to_string(),
                        node.line, node.col, "add maxWidth = 320 beside wrap = true"));
                }
                if let Some(mw) = ui_arg_num(node, "maxWidth") {
                    if mw <= 0.0 {
                        diags.push(Diag::new("E4002", format!("{} maxWidth {} is not a positive measured bound", kind, mw),
                            node.line, node.col, "write maxWidth = 320"));
                    }
                }
                if let Some(ml) = ui_arg(node, "maxLines") {
                    match &ml.expr {
                        Expr::Int(n) if *n >= 1 => {
                            if *n > 1 && kind == "drawText" && !wrap {
                                diags.push(Diag::new("E4002",
                                    format!("drawText maxLines = {} without wrap = true — extra lines only exist when measured wrapping breaks the text", n),
                                    node.line, node.col, "add wrap = true and maxWidth = ..."));
                            }
                        }
                        _ => diags.push(Diag::new("E4002", format!("{} maxLines must be a positive integer", kind),
                            node.line, node.col, "write maxLines = 2")),
                    }
                }
                if let Some(fs) = ui_arg_str(node, "fontScale") {
                    if !matches!(fs.as_str(), "system" | "none") {
                        diags.push(Diag::new("E4002", format!("{} fontScale = \"{}\" is not honoured (system: follow the user's font scale, measured; none: fixed logical size, labelled)", kind, fs),
                            node.line, node.col, "use fontScale = \"system\" (the default for measured canvas text)"));
                    }
                }
                if let Some(al) = ui_arg_str(node, "align") {
                    if !matches!(al.as_str(), "start" | "center" | "end") {
                        diags.push(Diag::new("E4002", format!("{} align = \"{}\" is not start/center/end within the measured bound", kind, al),
                            node.line, node.col, "use align = \"start\""));
                    }
                }
                // Inline contrast: literal color + background pair.
                let fg = ui_arg_str(node, "color");
                let bg = ui_arg_str(node, "background").or_else(|| ui_arg_str(node, "bg"));
                if let (Some(fg), Some(bg)) = (fg, bg) {
                    let waiver = ui_arg_str(node, "contrastWaiver");
                    if let Some(w) = &waiver { if w.trim().is_empty() {
                        diags.push(Diag::new("E4008", "contrastWaiver is empty — a waiver must say why this pair may ship below the minimum".to_string(),
                            node.line, node.col, "write contrastWaiver = \"decorative label, value repeated in text\""));
                    } }
                    let size = ui_arg_num(node, "size").unwrap_or(16.0);
                    let min = ui_arg_num(node, "minContrast")
                        .unwrap_or(if size >= 24.0 { 3.0 } else { 4.5 });
                    match contrast_ratio(&fg, &bg) {
                        None => diags.push(Diag::new("E4008",
                            format!("{} color=\"{}\" on background=\"{}\" cannot be measured (named palette or #RRGGBB)", kind, fg, bg),
                            node.line, node.col, "use a named colour or #RRGGBB for both")),
                        Some(ratio) if ratio < min
                            && waiver.as_deref().map(|w| w.trim().is_empty()).unwrap_or(true) => {
                            diags.push(Diag::new("E4008",
                                format!("{} text is {:.2}:1 ({} on {}), below {:.2}:1 for its size — measured at compile time so it does not ship unreadable", kind, ratio, fg, bg, min),
                                node.line, node.col, "change one colour, or declare contrastWaiver = \"reason\" if decorative"));
                        }
                        _ => {}
                    }
                }
            }
            // Canvas hit regions (0.30.2 guard audit): canvas-drawn
            // pills bypassed the 48dp checker; hit(...) declares the
            // region so label + minimum size are compile-checked.
            if kind == "hit" {
                if *ctx != Ctx::Draw {
                    diags.push(Diag::new("E4011", "hit region outside a canvas — hit(label, x, y, w, h) declares a canvas tap region".to_string(),
                        node.line, node.col, "put hit(...) inside canvas(...) { ... }"));
                }
                let label = ui_arg_str(node, "label").or_else(|| match node.args.first().map(|a| &a.expr) { Some(Expr::Str(s)) => Some(s.clone()), _ => None });
                if label.as_deref().map(|s| s.trim().is_empty()).unwrap_or(true) {
                    diags.push(Diag::new("E4011", "canvas hit region has no label — TalkBack cannot name this tap target".to_string(),
                        node.line, node.col, "write hit(\"Play\", 16, 16, 64, 48)"));
                }
                let nums: Vec<Option<f64>> = ["x","y","w","h"].iter().enumerate().map(|(i,n)| {
                    ui_arg_num(node, n).or_else(|| match node.args.get(i+1).map(|a| &a.expr) {
                        Some(Expr::Int(v)) => Some(*v as f64), Some(Expr::Float(v)) => Some(*v), _ => None })
                }).collect();
                match (nums[2], nums[3]) {
                    (Some(w), Some(h)) if w >= 48.0 && h >= 48.0 => {}
                    (Some(w), Some(h)) => diags.push(Diag::new("E4011",
                        format!("canvas hit region is {}x{} logical units — below the 48 minimum touch target", w as i64, h as i64),
                        node.line, node.col, "make w and h at least 48, e.g. hit(\"Play\", 16, 16, 64, 48)")),
                    _ => diags.push(Diag::new("E4011", "canvas hit region needs literal x, y, w, h so the 48 minimum can be checked".to_string(),
                        node.line, node.col, "write hit(\"Play\", 16, 16, 64, 48)")),
                }
            }
            match kind {
                "scene" => {
                    if *ctx != Ctx::Flow {
                        diags.push(Diag::new("E4004", "scene inside a canvas, row, or overlay — a background scene layer is a flow-level container: clipped background behind foreground content".to_string(),
                            node.line, node.col, "put scene(...) at screen flow level"));
                    }
                    if let Some(h) = ui_arg_num(node, "height") { if h <= 0.0 {
                        diags.push(Diag::new("E4004", format!("scene height {} is not positive", h), node.line, node.col, "write height = 320"));
                    } }
                    let bg_count = node.children.iter().filter(|c| c.kind == "background").count();
                    if bg_count != 1 || node.children.first().map(|c| c.kind.as_str()) != Some("background") {
                        diags.push(Diag::new("E4004",
                            "scene needs exactly one background { ... } layer as its first child — that layer is clipped behind the foreground and is the only part parallax may move".to_string(),
                            node.line, node.col, "write scene(label = \"...\", height = 320, parallax = 0.35) { background { rect(...) } column { text(...) } }"));
                    }
                    if node.children.len() < 2 {
                        diags.push(Diag::new("E4004",
                            "scene has a background but no foreground content — use canvas(...) for a background alone".to_string(),
                            node.line, node.col, "add foreground UI after background { ... }"));
                    }
                    for (i, child) in node.children.iter().enumerate() {
                        if i == 0 && child.kind == "background" {
                            walk(&child.children, &Ctx::Draw, fonts, field_ty, app, records, fun_ret, diags);
                        } else {
                            walk(std::slice::from_ref(child), &Ctx::Flow, fonts, field_ty, app, records, fun_ret, diags);
                        }
                    }
                }
                "background" => {
                    diags.push(Diag::new("E4004",
                        "background layer outside scene — the clipped background layer only exists as scene's first child".to_string(),
                        node.line, node.col, "wrap it: scene(label = \"...\", height = 320) { background { ... } column { ... } }"));
                    walk(&node.children, &Ctx::Draw, fonts, field_ty, app, records, fun_ret, diags);
                }
                "layer" => {
                    if *ctx != Ctx::Draw {
                        diags.push(Diag::new("E4001",
                            "layer outside a canvas/scene background — a parallax layer is a clipped draw layer, not a flow container".to_string(),
                            node.line, node.col, "put layer(parallax = 0.35, scroll = state.scrollY) { rect(...) } inside canvas(...) or scene background { ... }"));
                    }
                    for child in &node.children {
                        if !matches!(child.kind.as_str(), "rect" | "circle" | "line" | "drawText" | "crt" | "extFrame") {
                            diags.push(Diag::new("E4001",
                                format!("'{}' inside a parallax layer — layers hold draw commands only, clipped to the canvas; interactive UI stays in flow where layout reserves its space", child.kind),
                                child.line, child.col, "draw shapes/text in the layer; put controls in the foreground column"));
                        }
                    }
                    walk(&node.children, &Ctx::Draw, fonts, field_ty, app, records, fun_ret, diags);
                }
                "canvas" => walk(&node.children, &Ctx::Draw, fonts, field_ty, app, records, fun_ret, diags),
                "sheet" | "dialog" => {
                    if *ctx == Ctx::Overlay {
                        diags.push(Diag::new("E4007", format!("{} inside a sheet/dialog — overlays do not nest in this slice; one state-driven overlay at a time keeps dismissal and focus unambiguous", kind),
                            node.line, node.col, "close this overlay and open the next from state"));
                    }
                    if *ctx == Ctx::Draw || matches!(ctx, Ctx::Row(_)) {
                        diags.push(Diag::new("E4007", format!("{} inside a canvas or list row — an overlay is screen-level UI driven by state", kind),
                            node.line, node.col, "put sheet/dialog at screen flow level"));
                    }
                    match ui_state_field(node, "open") {
                        None => diags.push(Diag::new("E4007",
                            format!("{} has no open = state.<BoolField> — overlay visibility is a state value, so process death and dismissal stay consistent", kind),
                            node.line, node.col, format!("write {}(label = \"...\", open = state.show{}) {{ ... }}", kind, cap_first(kind)))),
                        Some(f) => match field_ty(&f).as_deref() {
                            Some("Bool") => {}
                            Some(t) => diags.push(Diag::new("E4007",
                                format!("{} open = state.{} is {}, not Bool", kind, f, t),
                                node.line, node.col, format!("make {} a Bool state field", f))),
                            None => diags.push(Diag::new("E4007",
                                format!("{} open = state.{} names no state field", kind, f),
                                node.line, node.col, format!("add {}: Bool = false to the state declaration", f))),
                        },
                    }
                    if node.children.is_empty() {
                        diags.push(Diag::new("E4007", format!("{} is empty — an overlay with no content traps focus on nothing", kind),
                            node.line, node.col, "add text/button content, including a way to close it"));
                    }
                    walk(&node.children, &Ctx::Overlay, fonts, field_ty, app, records, fun_ret, diags);
                }
                "switch" if !matches!(ctx, Ctx::Row(_)) => {
                    match ui_state_field(node, "bind") {
                        Some(f) => match field_ty(&f).as_deref() {
                            Some("Bool") => {}
                            Some(t) => diags.push(Diag::new("E4007",
                                format!("switch bind = state.{} is {}, not Bool", f, t),
                                node.line, node.col, "bind the switch to a Bool state field")),
                            None => diags.push(Diag::new("E4007",
                                format!("switch bind = state.{} names no state field", f),
                                node.line, node.col, format!("add {}: Bool = false to the state declaration", f))),
                        },
                        None => {
                            if ui_arg(node, "bind").is_some() {
                                diags.push(Diag::new("E4007",
                                    "switch bind must be state.<BoolField> at screen level (item.<BoolField> inside a list row)".to_string(),
                                    node.line, node.col, "write switch(label = \"Enabled\", bind = state.enabled)"));
                            } else if node.handler.is_empty() {
                                diags.push(Diag::new("E4007",
                                    "switch with neither bind nor handler toggles nothing — its checked state would snap back on refresh".to_string(),
                                    node.line, node.col, "write switch(label = \"Enabled\", bind = state.enabled) (bind alone auto-toggles), or add a handler block"));
                            }
                        }
                    }
                    if let Some(a) = ui_arg(node, "size") {
                        if let Expr::Dp(v) = a.expr { if v < 48.0 {
                            diags.push(Diag::new("E1002", format!("this switch is {}dp — below the 48dp minimum touch target", v as i64),
                                node.line, node.col, "make the touch target at least 48.dp"));
                        } }
                    }
                }
                "segmented" | "stepper" if !matches!(ctx, Ctx::Row(_)) => {
                    // Discrete Int controls (0.31.0): bind is an Int
                    // state field the host writes before the handler
                    // runs; segmented needs pipe-separated options.
                    match ui_state_field(node, "bind") {
                        Some(f) => match field_ty(&f).as_deref() {
                            Some("Int") => {}
                            Some(t) => diags.push(Diag::new("E4012",
                                format!("{} bind = state.{} is {}, not Int", kind, f, t),
                                node.line, node.col, format!("bind the {} to an Int state field", kind))),
                            None => diags.push(Diag::new("E4012",
                                format!("{} bind = state.{} names no state field", kind, f),
                                node.line, node.col, format!("add {}: Int = 0 to the state declaration", f))),
                        },
                        None => diags.push(Diag::new("E4012",
                            format!("{} has no bind = state.<IntField> — its value is a state value, so process death and dismissal stay consistent", kind),
                            node.line, node.col, format!("write {}(label = \"...\", bind = state.value{})", kind,
                                if kind == "segmented" { ", options = \"One|Two\"" } else { ", min = 0, max = 99" }))),
                    }
                    if kind == "segmented" {
                        match ui_arg_str(node, "options") {
                            Some(o) if o.split('|').filter(|s| !s.trim().is_empty()).count() >= 2 => {}
                            _ => diags.push(Diag::new("E4012",
                                "segmented needs options = \"One|Two|Three\" with at least two pipe-separated options".to_string(),
                                node.line, node.col, "write options = \"Need|Have|All\"")),
                        }
                    }
                    if let Some(a) = ui_arg(node, "size") {
                        if let Expr::Dp(v) = a.expr { if v < 48.0 {
                            diags.push(Diag::new("E1002", format!("this {} is {}dp — below the 48dp minimum touch target", kind, v as i64),
                                node.line, node.col, "make the touch target at least 48.dp"));
                        } }
                    }
                }
                "list" => {
                    // Row template parts bind item.*; measured-text and
                    // parallax rules still apply inside.
                    let elem = node.args.first()
                        .and_then(|a| coll_state_field(&a.expr))
                        .and_then(|f| app.get(&f).copied())
                        .and_then(|t| t.args.first().map(|a| a.name.clone()));
                    for child in &node.children {
                        walk(std::slice::from_ref(child), &Ctx::Row(elem.clone()), fonts, field_ty, app, records, fun_ret, diags);
                    }
                }
                _ => walk(&node.children, ctx, fonts, field_ty, app, records, fun_ret, diags),
            }
        }
    }
    for d in decls {
        if let Decl::Screen { body, .. } = d {
            walk(body, &Ctx::Flow, &fonts, &field_ty, &app_field_types, &records, &fun_ret, &mut diags);
        }
        if let Decl::Widget { body, .. } = d {
            walk(body, &Ctx::Flow, &fonts, &field_ty, &app_field_types, &records, &fun_ret, &mut diags);
        }
    }
    diags
}

// ---------- mutation lint E4009 (0.30.1, warning only) ----------
// Record/collection mutation inside a loop path-copies the
// persistent-vector leaf (SoA columns + row views, ~5KB for wide
// records) on every iteration — the openLauncher index-build cost
// (0.30.1 packet item 4). Correct, just expensive; batching into a
// scratch list and assigning once, or sortWith, avoids it. A warning,
// never an error: existing apps keep building.
pub(crate) fn mutation_lint_diags(decls: &[Decl]) -> Vec<Diag> {
    let mut coll_fields: BTreeSet<String> = BTreeSet::new();
    for d in decls {
        if let Decl::State { fields, .. } = d {
            for f in fields {
                if matches!(f.ty.name.as_str(), "List" | "Map" | "Set") {
                    coll_fields.insert(f.name.clone());
                }
            }
        }
    }
    fn coll_field_of(e: &Expr, coll: &BTreeSet<String>) -> Option<String> {
        if let Expr::Field(base, field) = e {
            if matches!(&**base, Expr::Ident(_, _, _)) && coll.contains(field) {
                return Some(field.clone());
            }
        }
        None
    }
    fn expr_lint(e: &Expr, coll: &BTreeSet<String>, depth: usize, diags: &mut Vec<Diag>) {
        match e {
            Expr::Call(f, args, l, c) => {
                if depth > 0 {
                    if let Expr::Field(base, m) = &**f {
                        if matches!(m.as_str(), "insert" | "remove" | "sort" | "sortBy" | "sortWith" | "filter" | "map" | "set" | "add") {
                            if let Some(field) = coll_field_of(base, coll) {
                                diags.push(Diag::warn("E4009",
                                    format!("state.{}.{}() inside a loop path-copies the collection leaf every iteration — correct, but the mutation cost model charges a leaf copy per call", field, m),
                                    *l, *c,
                                    "batch results in a scratch list and assign state field once after the loop, or hoist the operation out of the loop"));
                            }
                        }
                    }
                }
                expr_lint(f, coll, depth, diags);
                for a in args { expr_lint(&a.expr, coll, depth, diags); }
            }
            Expr::Field(b, _) | Expr::Index(b, _) | Expr::Unary(_, b) => expr_lint(b, coll, depth, diags),
            Expr::Binary(a, _, b) => { expr_lint(a, coll, depth, diags); expr_lint(b, coll, depth, diags); }
            Expr::List(items) => for i in items { expr_lint(i, coll, depth, diags); },
            Expr::When { subject, branches, .. } => {
                expr_lint(subject, coll, depth, diags);
                for (_, body, _, _) in branches { stmts_lint(body, coll, depth, diags); }
            }
            _ => {}
        }
    }
    fn stmts_lint(stmts: &[Stmt], coll: &BTreeSet<String>, depth: usize, diags: &mut Vec<Diag>) {
        for s in stmts {
            match s {
                Stmt::Val(_, _, e) | Stmt::Expr(e) => expr_lint(e, coll, depth, diags),
                Stmt::Return(Some(e)) => expr_lint(e, coll, depth, diags),
                Stmt::Assign(path, e) => {
                    if depth > 0 {
                        // state.items[i] = x and state.items[i].f = x
                        // Indexed assignment itself is in-place
                        // on unshared nodes since 0.30.3; only a
                        // record-field write still clones the record.
                        let target = match path {
                            Expr::Field(base, _) => match &**base {
                                Expr::Index(b2, _) => coll_field_of(b2, coll),
                                _ => None,
                            },
                            _ => None,
                        };
                        if let Some(field) = target {
                            let (l, c) = expr_span(path, (1, 1));
                            diags.push(Diag::warn("E4009",
                                format!("record-field assignment into state.{} inside a loop clones the record every iteration — correct, but expensive for wide records; assign a whole record or batch into a scratch list", field),
                                l, c,
                                "collect scores/results in a scratch list, or rebuild the list once after the loop (map/filter/sortWith)"));
                        }
                    }
                    expr_lint(path, coll, depth, diags);
                    expr_lint(e, coll, depth, diags);
                }
                Stmt::If { cond, then, els } => {
                    expr_lint(cond, coll, depth, diags);
                    stmts_lint(then, coll, depth, diags);
                    stmts_lint(els, coll, depth, diags);
                }
                Stmt::While { cond, body } => {
                    expr_lint(cond, coll, depth, diags);
                    stmts_lint(body, coll, depth + 1, diags);
                }
                Stmt::Arena { body, .. } | Stmt::Parallel { body, .. } => stmts_lint(body, coll, depth, diags),
                Stmt::WithTimeout { body, .. } => stmts_lint(body, coll, depth, diags),
                Stmt::Spawn { call, .. } => expr_lint(call, coll, depth, diags),
                Stmt::Return(None) => {}
            }
        }
    }
    fn ui_lint(nodes: &[UiNode], coll: &BTreeSet<String>, diags: &mut Vec<Diag>) {
        for n in nodes {
            stmts_lint(&n.handler, coll, 0, diags);
            ui_lint(&n.children, coll, diags);
        }
    }
    let mut diags = Vec::new();
    for d in decls {
        match d {
            Decl::Fun { body, .. } | Decl::Task { body, .. } | Decl::Background { body, .. } => {
                stmts_lint(body, &coll_fields, 0, &mut diags);
            }
            Decl::Screen { body, .. } | Decl::Widget { body, .. } => ui_lint(body, &coll_fields, &mut diags),
            _ => {}
        }
    }
    diags
}
