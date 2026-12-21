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
        "containsText" | "fieldInt" | "fieldText" | "todayDay" | "nowEpochMs" | "localEpochMs" | "epochLocalDay" | "epochLocalMinute" | "ok" | "err" | "some" | "none" => &[],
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
}
pub(crate) fn coll_info(decls: &[Decl]) -> CollInfo {
    let mut info = CollInfo { field_elem: BTreeMap::new(), field_map: BTreeMap::new(), field_set: BTreeMap::new(), field_ty: BTreeMap::new(),
        funs: BTreeMap::new(), records: BTreeMap::new() };
    for d in decls {
        match d {
            Decl::State { fields, .. } => for f in fields {
                info.field_ty.insert(f.name.clone(), f.ty.name.clone());
                info.field_elem.insert(f.name.clone(),
                    if f.ty.name == "List" { f.ty.args.first().map(|a| a.name.clone()) } else { None });
                info.field_map.insert(f.name.clone(),
                    if f.ty.name == "Map" && f.ty.args.len() == 2 {
                        Some((f.ty.args[0].name.clone(), f.ty.args[1].name.clone()))
                    } else { None });
                info.field_set.insert(f.name.clone(),
                    if f.ty.name == "Set" { f.ty.args.first().map(|a| a.name.clone()) } else { None });
            },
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
                        "append" | "remove" | "insert" | "sort" | "sortBy" | "filter" | "map");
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
                                    format!("list method '{}' is not implemented — lists support append(element), remove(index), insert(index, element), sort(), sortBy(field), filter(fn), map(fn), items[i], items[i] = element, and items.count", m),
                                    *l, *c, "use append/remove/insert/sort/sortBy/filter/map"));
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
                        Some(other) => diags.push(Diag::new("E3302",
                            format!("list argument '{}' is not known — list(state.field, height = 420, grid = true, select = state.selectedIndex)", other),
                            n.line, n.col, "use height, grid, or select")),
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
                    if matches!(m.as_str(), "filter" | "map") && coll_state_field(base).is_some() {
                        if let Some(Expr::Ident(fname, _, _)) = args.first().map(|a| &a.expr) {
                            if let Some(eff) = effects.get(fname) {
                                if !eff.is_empty() {
                                    let effs: Vec<&str> = eff.iter().map(|s| s.as_str()).collect();
                                    diags.push(Diag::new("E3105",
                                        format!("{}({}) must be pure, but {} has effects [{}] — a value transform runs per element and cannot do io/block/gps work", m, fname, fname, effs.join(", ")),
                                        *l, *c, "move the effectful work into a handler; keep the filter/map function a plain value function"));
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
    diags
}
