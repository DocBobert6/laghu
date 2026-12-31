// types — part of the laghu compiler (module map in main.rs).
use crate::*;
use std::collections::{BTreeMap, BTreeSet};

// ---------- expression type checker (Phase 1.3) ----------
// Full expression typing over the existing surface: literals, locals,
// params, state/record fields, enum variants, field access, indexing,
// calls (user funs, tasks, externs, record constructors, intrinsics
// with declared signatures, list methods), binary/unary operators,
// string templates, assignments, returns, if/while conditions, spawn
// delivery targets, when subjects, UI argument expressions, and
// state/record defaults. Ill-typed programs get numbered codes with
// fixes instead of C compile failures:
//   E3201 type mismatch        E3205 return type mismatch
//   E3202 unknown field/member E3206 optional (T?) misuse
//   E3203 wrong argument count E3207 capability misuse
//   E3204 condition not Bool   E3208 unknown type name
// Unknown names (not just unknown calls) are E1301.
// Ty::Unknown is the labelled escape hatch: intrinsics or shapes the
// checker cannot type precisely (e.g. `state` inside a task, already
// E1703) yield Unknown and never produce false positives downstream.

#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Ty {
    Unknown,
    Unit,
    Int,
    Float,
    Bool,
    Str,
    Dp,
    Named(String), // state, record, or enum type
    List(Box<Ty>),
    Map(Box<Ty>, Box<Ty>), // Map<K, V> state field (0.24.0)
    Set(Box<Ty>), // Set<T> state field (0.27.0)
    Opt(Box<Ty>),
    Cap(String), // capability value, e.g. Cap("Location")
    Param(String), // Phase 4.1 generic type parameter
    Result(Box<Ty>, Box<Ty>), // Phase 4.2 Result<T, E>
    Fn(String),  // function/screen name used as a value
}

pub(crate) fn ty_render(t: &Ty) -> String {
    match t {
        Ty::Unknown => "unknown".into(),
        Ty::Unit => "Unit".into(),
        Ty::Int => "Int".into(),
        Ty::Float => "F64".into(),
        Ty::Bool => "Bool".into(),
        Ty::Str => "String".into(),
        Ty::Dp => "Dp".into(),
        Ty::Named(n) => n.clone(),
        Ty::List(e) => format!("List<{}>", ty_render(e)),
        Ty::Map(k, v) => format!("Map<{}, {}>", ty_render(k), ty_render(v)),
        Ty::Set(e) => format!("Set<{}>", ty_render(e)),
        Ty::Opt(e) => format!("{}?", ty_render(e)),
        Ty::Cap(n) => format!("cap {}", n),
        Ty::Param(n) => n.clone(),
        Ty::Result(a, e) => format!("Result<{}, {}>", ty_render(a), ty_render(e)),
        Ty::Fn(n) => format!("function {}", n),
    }
}

pub(crate) struct TypeInfo {
    pub(crate) states: BTreeMap<String, Vec<Field>>,
    pub(crate) records: BTreeMap<String, Vec<Field>>,
    pub(crate) enums: BTreeMap<String, Vec<String>>,
    pub(crate) variant_of: BTreeMap<String, String>,
    pub(crate) funs: BTreeMap<String, (Vec<Param>, Option<TypeExpr>)>,
    pub(crate) tasks: BTreeMap<String, (Vec<Param>, Option<TypeExpr>)>,
    pub(crate) externs: BTreeMap<String, (Vec<Param>, Option<TypeExpr>)>,
    pub(crate) facades: BTreeMap<String, (Vec<Param>, Option<TypeExpr>)>,
    pub(crate) screens: BTreeSet<String>,
    pub(crate) app_state: Option<String>,
    pub(crate) generics: BTreeMap<String, (Vec<String>, bool)>, // name -> (type params, specialize-check 0.28.2)
    pub(crate) type_params: BTreeSet<String>, // in-scope generic params while checking a generic fun
}


// Specialize-first generics (0.28.2): a generic function is cloned
// per concrete instantiation by default when its call sites in this
// program determine the payload type. Dictionary passing is the
// labelled fallback for a generic with no concrete instantiation
// (never called, or called only with another generic's type
// parameter, where the payload is not known at the call site).
// A mixed generic (concrete sites plus an unknown site) emits both
// clones and the dictionary version, and its body is checked under
// dictionary rules. @specialize forces clones and refuses unknown
// call sites (E3403). Instantiations key on the first type
// parameter, as before.
#[derive(Clone, Default, Debug)]
pub(crate) struct GenericMode {
    pub(crate) insts: BTreeSet<String>, // clone suffixes from concrete call sites
    pub(crate) dictionary: bool,        // emit/check the dictionary fallback
    pub(crate) explicit: bool,          // @specialize on the declaration
    pub(crate) unknown_sites: usize,    // call sites with no concrete payload
}
impl GenericMode {
    /// Body may use arithmetic/fields/List<T>: clones only.
    pub(crate) fn specialize_check(&self) -> bool { self.explicit || !self.dictionary }
}

pub(crate) fn generic_modes(decls: &[Decl]) -> BTreeMap<String, GenericMode> {
    // Signature/state/record context for call-site inference.
    let mut modes: BTreeMap<String, GenericMode> = BTreeMap::new();
    let mut generics: BTreeMap<String, (Vec<String>, Vec<Param>, Option<TypeExpr>)> = BTreeMap::new();
    let mut fun_rets: BTreeMap<String, Option<TypeExpr>> = BTreeMap::new();
    let mut records: BTreeMap<String, Vec<Field>> = BTreeMap::new();
    let mut state_fields: BTreeMap<String, TypeExpr> = BTreeMap::new();
    for d in decls {
        match d {
            Decl::Fun { name, params, ret, type_params, specialize, .. } => {
                fun_rets.insert(name.clone(), ret.clone());
                if !type_params.is_empty() {
                    generics.insert(name.clone(), (type_params.clone(), params.clone(), ret.clone()));
                    modes.insert(name.clone(), GenericMode {
                        explicit: *specialize, ..Default::default() });
                }
            }
            Decl::Record { name, fields, .. } => { records.insert(name.clone(), fields.clone()); }
            Decl::State { fields, .. } => {
                for f in fields { state_fields.entry(f.name.clone()).or_insert_with(|| f.ty.clone()); }
            }
            _ => {}
        }
    }
    if generics.is_empty() { return modes; }

    struct Ctx<'a> {
        generics: &'a BTreeMap<String, (Vec<String>, Vec<Param>, Option<TypeExpr>)>,
        fun_rets: &'a BTreeMap<String, Option<TypeExpr>>,
        records: &'a BTreeMap<String, Vec<Field>>,
        state_fields: &'a BTreeMap<String, TypeExpr>,
    }
    // Local type names; a generic parameter maps to its type
    // parameter name, which callers treat as unknown payload.
    type EnvT = BTreeMap<String, String>;
    fn type_name(ty: &TypeExpr) -> String {
        if ty.args.is_empty() { ty.name.clone() }
        else { format!("{}<{}>", ty.name,
            ty.args.iter().map(type_name).collect::<Vec<_>>().join(",")) }
    }
    fn infer(ctx: &Ctx, e: &Expr, env: &EnvT) -> Option<String> {
        match e {
            Expr::Str(_) => Some("String".into()),
            Expr::Int(_) | Expr::Dp(_) => Some("Int".into()),
            Expr::Float(_) => Some("F64".into()),
            Expr::Bool(_) => Some("Bool".into()),
            Expr::Ident(n, _, _) => env.get(n).cloned(),
            Expr::Field(base, field) => {
                if let Expr::Ident(v, _, _) = &**base {
                    if v == "state" {
                        return ctx.state_fields.get(field).map(type_name);
                    }
                    if let Some(rec) = env.get(v) {
                        if let Some(fs) = ctx.records.get(rec) {
                            return fs.iter().find(|f| &f.name == field)
                                .map(|f| type_name(&f.ty));
                        }
                    }
                }
                None
            }
            Expr::Index(base, _) => {
                let bt = infer(ctx, base, env)?;
                bt.strip_prefix("List<").and_then(|r| r.strip_suffix('>'))
                    .map(|e| e.to_string())
            }
            Expr::Call(f, args, _, _) => {
                let Expr::Ident(name, _, _) = &**f else { return None };
                if ctx.records.contains_key(name) { return Some(name.clone()); }
                if let Some((tps, params, ret)) = ctx.generics.get(name) {
                    if let Some(r) = ret {
                        if tps.contains(&r.name) {
                            for (prm, a) in params.iter().zip(args.iter()) {
                                if prm.ty.name == r.name {
                                    return infer(ctx, &a.expr, env);
                                }
                                if prm.ty.name == "List"
                                    && prm.ty.args.first().map(|x| &x.name) == Some(&r.name) {
                                    return infer(ctx, &a.expr, env)
                                        .and_then(|t| t.strip_prefix("List<")
                                            .and_then(|x| x.strip_suffix('>'))
                                            .map(|e| e.to_string()));
                                }
                            }
                            return None;
                        }
                        return Some(type_name(r));
                    }
                    return None;
                }
                ctx.fun_rets.get(name).cloned().flatten().map(|r| type_name(&r))
            }
            Expr::Binary(a, op, b) => match op.as_str() {
                "==" | "!=" | "<" | ">" | "<=" | ">=" | "&&" | "||" => Some("Bool".into()),
                _ => infer(ctx, a, env).or_else(|| infer(ctx, b, env)),
            },
            Expr::Unary(op, inner) => {
                if op == "!" { Some("Bool".into()) } else { infer(ctx, inner, env) }
            }
            _ => None,
        }
    }
    fn scan_expr(ctx: &Ctx, e: &Expr, env: &EnvT, enclosing_tps: &[String],
                 modes: &mut BTreeMap<String, GenericMode>) {
        match e {
            Expr::Call(f, args, _, _) => {
                if let Expr::Ident(name, _, _) = &**f {
                    if let Some((tps, params, _)) = ctx.generics.get(name) {
                        let first = &tps[0];
                        let mut payload: Option<String> = None;
                        for (prm, a) in params.iter().zip(args.iter()) {
                            if &prm.ty.name == first {
                                if payload.is_none() { payload = infer(ctx, &a.expr, env); }
                            } else if prm.ty.name == "List"
                                && prm.ty.args.first().map(|x| &x.name) == Some(first)
                                && payload.is_none() {
                                    payload = infer(ctx, &a.expr, env)
                                        .and_then(|t| t.strip_prefix("List<")
                                            .and_then(|x| x.strip_suffix('>'))
                                            .map(|x| x.to_string()));
                                }
                        }
                        let concrete = payload.filter(|t|
                            !enclosing_tps.contains(t)
                            && !matches!(t.as_str(), "List" | "Map" | "Set")
                            && !t.contains('<'));
                        let mode = modes.get_mut(name).unwrap();
                        match concrete {
                            Some(t) => { mode.insts.insert(generic_suffix(&t)); }
                            None => { mode.unknown_sites += 1; }
                        }
                    }
                }
                scan_expr(ctx, f, env, enclosing_tps, modes);
                for a in args { scan_expr(ctx, &a.expr, env, enclosing_tps, modes); }
            }
            Expr::Field(b, _) | Expr::Unary(_, b) => scan_expr(ctx, b, env, enclosing_tps, modes),
            Expr::Index(b, i) => {
                scan_expr(ctx, b, env, enclosing_tps, modes);
                scan_expr(ctx, i, env, enclosing_tps, modes);
            }
            Expr::Binary(a, _, b) => {
                scan_expr(ctx, a, env, enclosing_tps, modes);
                scan_expr(ctx, b, env, enclosing_tps, modes);
            }
            Expr::List(items) => for i in items { scan_expr(ctx, i, env, enclosing_tps, modes); },
            Expr::When { subject, branches, .. } => {
                scan_expr(ctx, subject, env, enclosing_tps, modes);
                for (_, body, _, _) in branches {
                    scan_stmts(ctx, body, &mut env.clone(), enclosing_tps, modes);
                }
            }
            _ => {}
        }
    }
    fn scan_stmts(ctx: &Ctx, stmts: &[Stmt], env: &mut EnvT, enclosing_tps: &[String],
                  modes: &mut BTreeMap<String, GenericMode>) {
        for st in stmts {
            match st {
                Stmt::Val(name, ann, e) => {
                    scan_expr(ctx, e, env, enclosing_tps, modes);
                    let t = ann.as_ref().map(type_name)
                        .or_else(|| infer(ctx, e, env));
                    if let Some(t) = t { env.insert(name.clone(), t); }
                }
                Stmt::Assign(a, b) => {
                    scan_expr(ctx, a, env, enclosing_tps, modes);
                    scan_expr(ctx, b, env, enclosing_tps, modes);
                }
                Stmt::Expr(e) => scan_expr(ctx, e, env, enclosing_tps, modes),
                Stmt::Return(Some(e)) => scan_expr(ctx, e, env, enclosing_tps, modes),
                Stmt::Return(None) => {}
                Stmt::If { cond, then, els } => {
                    scan_expr(ctx, cond, env, enclosing_tps, modes);
                    scan_stmts(ctx, then, &mut env.clone(), enclosing_tps, modes);
                    scan_stmts(ctx, els, &mut env.clone(), enclosing_tps, modes);
                }
                Stmt::While { cond, body } => {
                    scan_expr(ctx, cond, env, enclosing_tps, modes);
                    scan_stmts(ctx, body, &mut env.clone(), enclosing_tps, modes);
                }
                Stmt::Spawn { call, target, .. } => {
                    scan_expr(ctx, call, env, enclosing_tps, modes);
                    if let Some(t) = target { scan_expr(ctx, t, env, enclosing_tps, modes); }
                }
                Stmt::Arena { body, .. } | Stmt::Parallel { body, .. }
                | Stmt::WithTimeout { body, .. } => {
                    scan_stmts(ctx, body, &mut env.clone(), enclosing_tps, modes);
                }
            }
        }
    }
    fn scan_ui(ctx: &Ctx, nodes: &[UiNode], env: &EnvT,
               modes: &mut BTreeMap<String, GenericMode>) {
        for n in nodes {
            for a in &n.args { scan_expr(ctx, &a.expr, env, &[], modes); }
            scan_stmts(ctx, &n.handler, &mut env.clone(), &[], modes);
            scan_ui(ctx, &n.children, env, modes);
        }
    }
    let ctx = Ctx { generics: &generics, fun_rets: &fun_rets,
                    records: &records, state_fields: &state_fields };
    for d in decls {
        match d {
            Decl::Fun { params, body, type_params, .. } => {
                let mut env = EnvT::new();
                for prm in params { env.insert(prm.name.clone(), type_name(&prm.ty)); }
                scan_stmts(&ctx, body, &mut env, type_params, &mut modes);
            }
            Decl::Task { params, body, .. } => {
                let mut env = EnvT::new();
                for prm in params { env.insert(prm.name.clone(), type_name(&prm.ty)); }
                scan_stmts(&ctx, body, &mut env, &[], &mut modes);
            }
            Decl::Background { body, .. } => {
                scan_stmts(&ctx, body, &mut EnvT::new(), &[], &mut modes);
            }
            Decl::Screen { params, body, .. } => {
                let mut env = EnvT::new();
                for prm in params { env.insert(prm.name.clone(), type_name(&prm.ty)); }
                scan_ui(&ctx, body, &env, &mut modes);
            }
            Decl::Widget { body, .. } => scan_ui(&ctx, body, &EnvT::new(), &mut modes),
            _ => {}
        }
    }
    for mode in modes.values_mut() {
        mode.dictionary = !mode.explicit
            && (mode.insts.is_empty() || mode.unknown_sites > 0);
    }
    modes
}

pub(crate) fn type_info(decls: &[Decl]) -> TypeInfo {
    let mut info = TypeInfo {
        states: BTreeMap::new(), records: BTreeMap::new(), enums: BTreeMap::new(),
        variant_of: BTreeMap::new(), funs: BTreeMap::new(), tasks: BTreeMap::new(),
        externs: BTreeMap::new(), facades: BTreeMap::new(), screens: BTreeSet::new(), app_state: None, generics: BTreeMap::new(), type_params: BTreeSet::new(),
    };
    let modes = generic_modes(decls);
    for d in decls {
        match d {
            Decl::State { name, fields, .. } => { info.states.insert(name.clone(), fields.clone()); }
            Decl::Record { name, fields, .. } => { info.records.insert(name.clone(), fields.clone()); }
            Decl::Enum { name, variants } => {
                for v in variants { info.variant_of.entry(v.clone()).or_insert_with(|| name.clone()); }
                info.enums.insert(name.clone(), variants.clone());
            }
            Decl::Fun { name, params, ret, type_params, .. } => { info.funs.insert(name.clone(), (params.clone(), ret.clone())); if !type_params.is_empty() { let spec = modes.get(name).map(|m| m.specialize_check()).unwrap_or(false); info.generics.insert(name.clone(), (type_params.clone(), spec)); } }
            Decl::Task { name, params, ret, .. } => { info.tasks.insert(name.clone(), (params.clone(), ret.clone())); }
            Decl::Extern { name, params, ret, .. } => { info.externs.insert(name.clone(), (params.clone(), ret.clone())); }
            Decl::Facade { name, params, ret, .. } => { info.facades.insert(name.clone(), (params.clone(), ret.clone())); }
            Decl::Screen { name, .. } => { info.screens.insert(name.clone()); }
            _ => {}
        }
    }
    // The app state value handlers/background/widget see as `state`:
    // the first screen's state parameter type (codegen's choice), else
    // the first state declaration.
    for d in decls {
        if let Decl::Screen { params, .. } = d {
            if let Some(p) = params.iter().find(|p| info.states.contains_key(&p.ty.name)) {
                info.app_state = Some(p.ty.name.clone());
                break;
            }
        }
    }
    if info.app_state.is_none() {
        info.app_state = info.states.keys().next().cloned();
    }
    info
}

impl TypeInfo {
    pub(crate) fn is_known_type(&self, name: &str) -> bool {
        matches!(name, "Int" | "Int32" | "UInt32" | "Byte" | "Char" | "F32" | "F64"
            | "Bool" | "String" | "Unit" | "List" | "Map" | "Set" | "Handle" | "Function" | "Result" | "Option")
            || self.type_params.contains(name)
            || self.states.contains_key(name) || self.records.contains_key(name)
            || self.enums.contains_key(name)
    }
    /// TypeExpr -> Ty. With `validate`, unknown type names are E3208.
    pub(crate) fn ty_of(&self, ty: &TypeExpr, validate: bool, diags: &mut Vec<Diag>) -> Ty {
        if ty.is_fn { return Ty::Unknown; }
        let base = match ty.name.as_str() {
            "Int" | "Int32" | "UInt32" | "Byte" | "Char" => Ty::Int,
            "F32" | "F64" => Ty::Float,
            "Bool" => Ty::Bool,
            "String" => Ty::Str,
            "Unit" => Ty::Unit,
            "List" => Ty::List(Box::new(ty.args.first()
                .map(|a| self.ty_of(a, validate, diags)).unwrap_or(Ty::Unknown))),
            "Result" => Ty::Result(
                Box::new(ty.args.first().map(|a| self.ty_of(a, validate, diags)).unwrap_or(Ty::Unknown)),
                Box::new(ty.args.get(1).map(|a| self.ty_of(a, validate, diags)).unwrap_or(Ty::Unknown))),
            "Option" => Ty::Opt(Box::new(ty.args.first()
                .map(|a| self.ty_of(a, validate, diags)).unwrap_or(Ty::Unknown))),
            "Map" => Ty::Map(
                Box::new(ty.args.first().map(|a| self.ty_of(a, validate, diags)).unwrap_or(Ty::Unknown)),
                Box::new(ty.args.get(1).map(|a| self.ty_of(a, validate, diags)).unwrap_or(Ty::Unknown))),
            "Set" => Ty::Set(Box::new(ty.args.first()
                .map(|a| self.ty_of(a, validate, diags)).unwrap_or(Ty::Unknown))),
            "Handle" => Ty::Unknown,
            other => {
                if self.type_params.contains(other) {
                    Ty::Param(other.to_string())
                } else if self.states.contains_key(other) || self.records.contains_key(other)
                    || self.enums.contains_key(other) {
                    Ty::Named(other.to_string())
                } else {
                    if validate {
                        diags.push(Diag::new("E3208",
                            format!("'{}' is not a known type — the generated C would name a type that does not exist", other),
                            ty.line, ty.col,
                            "use Int, F64, Bool, String, List<...>, or a declared state/record/enum type"));
                    }
                    Ty::Unknown
                }
            }
        };
        if ty.optional && base != Ty::Unknown { Ty::Opt(Box::new(base)) } else { base }
    }
    pub(crate) fn param_ty(&self, p: &Param, validate: bool, diags: &mut Vec<Diag>) -> Ty {
        if p.kind == ParamKind::Cap { return Ty::Cap(p.ty.name.clone()); }
        self.ty_of(&p.ty, validate, diags)
    }
    pub(crate) fn ret_ty(&self, ret: &Option<TypeExpr>, validate: bool, diags: &mut Vec<Diag>) -> Ty {
        match ret {
            Some(t) => self.ty_of(t, validate, diags),
            None => Ty::Unit,
        }
    }
    pub(crate) fn fields_of(&self, named: &str) -> Option<&Vec<Field>> {
        self.states.get(named).or_else(|| self.records.get(named))
    }
}

/// Declared intrinsic signatures (params, return) as type names,
/// matching the generated C bridge. "Cap:Location" is a capability
/// parameter. navigate/len are special-cased in the call checker.
pub(crate) fn intrinsic_sig(name: &str) -> Option<(&'static [&'static str], &'static str)> {
    Some(match name {
        "fetchWeather" | "searchCity" | "httpGet" | "httpPost" | "readFile" | "writeFile"
        | "loadImage" | "log" | "shareText" | "pickFile" | "hostTest" | "copyText"
        | "arenaString" => (&["String"], "String"),
        "pickLibraryFolder" | "rescanLibraryFolder" => (&[], "String"),
        "launchAtomic" => (&["String", "String"], "String"),
        "containsText" => (&["String", "String"], "Bool"),
        // String intrinsics (0.30.1): codepoint-indexed, UTF-8.
        // foldCase is Unicode simple case folding for ASCII,
        // Latin-1, Latin Extended-A, Greek, and Cyrillic ranges;
        // full folding (multi-char, locale) stays a labelled ceiling.
        "codepointCount" => (&["String"], "Int"),
        "codepointAt" => (&["String", "Int"], "Int"),
        "substring" => (&["String", "Int", "Int"], "String"),
        "lowercase" | "uppercase" | "foldCase" | "recompose" => (&["String"], "String"),
        "startsWith" | "endsWith" => (&["String", "String"], "Bool"),
        "indexOfText" => (&["String", "String"], "Int"),
        "parseIntOr" => (&["String", "Int"], "Int"),
        "parseF64Or" => (&["String", "F64"], "F64"),
        "pow" => (&["F64", "F64"], "F64"),
        "fieldInt" => (&["String", "String"], "Int"),
        "fieldText" => (&["String", "String"], "String"),
        "currentLocation" => (&["Cap:Location"], "String"),
        "notify" => (&["String", "String"], "String"),
        "createFile" | "saveToDownloads" => (&["String", "String", "String"], "String"),
        "pingNetwork" | "holdWakeLock" | "sleep" | "blockingRead" | "startPolling"
        | "allocateList" | "now" | "labRoundTrip" | "labSimulateDeath" | "labSchema"
        | "labDeclarations" | "labStateGate" | "labStateSharing" | "labStateReplay"
        | "labStateSchemaReset" | "labCollections" | "labCollectionsSharing"
        | "labMigration" | "labMigrationType" | "labMigrationNav" | "labEffectTable"
        | "arenaStats" | "handleStats" | "labAllocStats" | "labAllocLeak" | "labLayout"
        | "labSoaScan" | "labMemoryMachinery" | "labSoaStored" | "labMapVerdict" | "labSetVerdict" => (&[], "String"),
        "labStateRoundTrip" => (&["Int"], "String"),
        "todayDay" | "nowEpochMs" | "labNavDepth" | "labCurrentScreen" | "arenaUsed" | "channelReceive" | "taskNowMs"
        | "channelBackpressure" => (&[], "Int"),
        "localEpochMs" => (&["Int", "Int", "Int"], "Int"),
        "epochLocalDay" | "epochLocalMinute" => (&["Int"], "Int"),
        "arenaBytes" | "handleAlloc" | "handleGet" => (&["Int"], "Int"),
        "labJniWork" => (&["Int", "Int"], "Int"),
        "handleFree" | "delay" | "channelSend" => (&["Int"], "Bool"),
        "cancelled" => (&[], "Bool"),
        "cancelTasks" | "channelReset" => (&[], "Unit"),
        "back" => (&[], "Int"),
        _ => return None,
    })
}

pub(crate) fn sig_ty(name: &str) -> Ty {
    match name {
        "Int" => Ty::Int,
        "F64" => Ty::Float,
        "Bool" => Ty::Bool,
        "String" => Ty::Str,
        "Unit" => Ty::Unit,
        other => match other.strip_prefix("Cap:") {
            Some(cap) => Ty::Cap(cap.to_string()),
            None => Ty::Unknown,
        },
    }
}

pub(crate) type Env = BTreeMap<String, (Ty, usize)>; // name -> (type, scope depth)

pub(crate) struct TyCtx<'a> {
    pub(crate) info: &'a TypeInfo,
    pub(crate) ret: Ty,
    pub(crate) specialize: bool,
    pub(crate) ret_what: String, // e.g. "fun label" for return diagnostics
}

pub(crate) fn expr_span(e: &Expr, hint: (usize, usize)) -> (usize, usize) {
    match e {
        Expr::Ident(_, l, c) => (*l, *c),
        Expr::Call(_, _, l, c) => (*l, *c),
        Expr::Field(b, _) | Expr::Index(b, _) | Expr::Unary(_, b) => expr_span(b, hint),
        Expr::Binary(a, _, b) => {
            let s = expr_span(a, hint);
            if s != hint { s } else { expr_span(b, hint) }
        }
        Expr::List(items) => items.first().map(|i| expr_span(i, hint)).unwrap_or(hint),
        Expr::When { subject, .. } => expr_span(subject, hint),
        _ => hint,
    }
}

/// Can a value of type `got` be used where `want` is required?
/// Returns the diagnostic code when not. Unknown is compatible with
/// everything (labelled escape hatch); Int widens to F64 and Dp is an
/// Int-sized length; T widens to T? but T? never narrows silently.
pub(crate) fn assignable(got: &Ty, want: &Ty) -> Result<(), &'static str> {
    match (got, want) {
        (Ty::Unknown, _) | (_, Ty::Unknown) => Ok(()),
        (Ty::Cap(_), Ty::Cap(_)) => if got == want { Ok(()) } else { Err("E3207") },
        (Ty::Cap(_), _) | (_, Ty::Cap(_)) => Err("E3207"),
        (Ty::Opt(g), Ty::Opt(w)) => assignable(g, w),
        (Ty::Opt(_), _) => Err("E3206"),
        (g, Ty::Opt(w)) => assignable(g, w),
        (Ty::List(g), Ty::List(w)) => assignable(g, w),
        (Ty::List(g), Ty::Map(_, _)) if **g == Ty::Unknown => Ok(()), // [] empty map literal
        (Ty::List(g), Ty::Set(_)) if **g == Ty::Unknown => Ok(()), // [] empty set literal
        (Ty::Set(g), Ty::Set(w)) => assignable(g, w),
        (Ty::Map(gk, gv), Ty::Map(wk, wv)) => { assignable(gk, wk)?; assignable(gv, wv) }
        (Ty::Result(ga, ge), Ty::Result(wa, we)) => { assignable(ga, wa)?; assignable(ge, we) }
        (Ty::Param(a), Ty::Param(b)) => if a == b { Ok(()) } else { Err("E3403") },
        (Ty::Int, Ty::Float) | (Ty::Dp, Ty::Int) | (Ty::Dp, Ty::Float) | (Ty::Int, Ty::Dp) => Ok(()),
        _ => if got == want { Ok(()) } else { Err("E3201") },
    }
}

impl<'a> TyCtx<'a> {
    /// Require `got` where `want` is needed; `code` is the mismatch
    /// code for this position (E3201/E3204/E3205), overridden by
    /// E3206/E3207 for optional/capability misuse.
    pub(crate) fn expect(&self, got: &Ty, want: &Ty, code: &'static str, what: &str,
              span: (usize, usize), diags: &mut Vec<Diag>) {
        match assignable(got, want) {
            Ok(()) => {}
            Err("E3206") => diags.push(Diag::new("E3206",
                format!("{} has type {}, which may be absent, but {} is required here — using an optional value without handling the absent case is a crash waiting for the right data",
                    what, ty_render(got), ty_render(want)),
                span.0, span.1,
                format!("give the field/parameter the plain {} type, or keep the value in a {} binding until the absent case is handled",
                    ty_render(want), ty_render(got)))),
            Err("E3207") => diags.push(Diag::new("E3207",
                format!("{} has type {}, but {} is required here — a capability is a permission proof, not a plain value: it cannot be stored, computed with, or substituted",
                    what, ty_render(got), ty_render(want)),
                span.0, span.1,
                "pass the capability parameter itself to a cap parameter of the same type; store plain results in state, never the capability")),
            Err(_) => diags.push(Diag::new(code,
                format!("{} has type {}, but {} is required here", what, ty_render(got), ty_render(want)),
                span.0, span.1,
                format!("change {} to a {} value", what, ty_render(want)))),
        }
    }

    pub(crate) fn expr(&self, e: &Expr, env: &Env, hint: (usize, usize), diags: &mut Vec<Diag>) -> Ty {
        let span = expr_span(e, hint);
        match e {
            Expr::Int(_) => Ty::Int,
            Expr::Float(_) => Ty::Float,
            Expr::Dp(_) => Ty::Dp,
            Expr::Bool(_) => Ty::Bool,
            Expr::Str(s) => { self.template(s, env, span, diags); Ty::Str }
            Expr::Ident(name, l, c) => {
                if let Some((t, _)) = env.get(name) { return t.clone(); }
                if let Some(enum_name) = self.info.variant_of.get(name) {
                    return Ty::Named(enum_name.clone());
                }
                if self.info.funs.contains_key(name) || self.info.tasks.contains_key(name)
                    || self.info.externs.contains_key(name) || self.info.facades.contains_key(name)
                    || self.info.screens.contains(name)
                    || builtin_effects(name).is_some() {
                    return Ty::Fn(name.clone());
                }
                if self.info.is_known_type(name) {
                    diags.push(Diag::new("E3201",
                        format!("'{}' is a type, not a value", name), *l, *c,
                        "write a value of that type here"));
                    return Ty::Unknown;
                }
                diags.push(Diag::new("E1301",
                    format!("'{}' is not a known name", name), *l, *c,
                    "check the spelling, or declare it with val/var or as a parameter"));
                Ty::Unknown
            }
            Expr::Field(base, field) => {
                // Enum variant qualified by its type: Units.Fahrenheit.
                if let Expr::Ident(type_name, _, _) = &**base {
                    if let Some(variants) = self.info.enums.get(type_name) {
                        if variants.iter().any(|v| v == field) {
                            return Ty::Named(type_name.clone());
                        }
                        diags.push(Diag::new("E3202",
                            format!("enum {} has no variant '{}' (variants: {})",
                                type_name, field, variants.join(", ")),
                            span.0, span.1, "use one of the declared variants"));
                        return Ty::Unknown;
                    }
                }
                let base_ty = self.expr(base, env, hint, diags);
                match &base_ty {
                    Ty::Unknown => Ty::Unknown,
                    Ty::Opt(inner) if field == "value" => (**inner).clone(),
                    Ty::Opt(_) if field == "isSome" || field == "isNone" => Ty::Bool,
                    Ty::Opt(inner) => {
                        diags.push(Diag::new("E3206",
                            format!("this value has type {}, which may be absent, so .{} cannot be read without handling the absent case",
                                ty_render(&base_ty), field),
                            span.0, span.1,
                            format!("keep it as {} until the absent case is handled, or make the field/parameter plain {}",
                                ty_render(&base_ty), ty_render(inner))));
                        Ty::Unknown
                    }
                    Ty::Cap(cap) => {
                        diags.push(Diag::new("E3207",
                            format!("cap {} has no field '{}' — a capability is a permission proof to pass on, not a value to inspect", cap, field),
                            span.0, span.1, "pass the capability to a function that declares it"));
                        Ty::Unknown
                    }
                    Ty::List(_) | Ty::Map(_, _) | Ty::Set(_) if field == "count" => Ty::Int,
                    Ty::Result(ok, err) => match field.as_str() {
                        "value" => (**ok).clone(),
                        "error" => (**err).clone(),
                        "isOk" | "isErr" => Ty::Bool,
                        _ => { diags.push(Diag::new("E3503",
                            format!("Result has no field '{}' (fields: value, error, isOk, isErr) — match exhaustively with when instead of probing", field),
                            span.0, span.1, "use when (r) { ok -> ... err -> ... } or r.value/r.error after checking r.isOk"));
                            Ty::Unknown }
                    },
                    Ty::Param(_) => { diags.push(Diag::new("E3402",
                        format!("a generic value has no field '{}' the dictionary knows about — this generic falls back to dictionary passing (no concrete call site determines its type), which supports return, equality, and passing on", field),
                        span.0, span.1, "call it with a concrete type so it specializes by default, or mark it @specialize, where fields and arithmetic are available"));
                        Ty::Unknown }
                    Ty::Named(named) => {
                        if let Some(fields) = self.info.fields_of(named) {
                            match fields.iter().find(|f| &f.name == field) {
                                Some(f) => self.info.ty_of(&f.ty, false, diags),
                                None => {
                                    let have: Vec<&str> = fields.iter().map(|f| f.name.as_str()).collect();
                                    diags.push(Diag::new("E3202",
                                        format!("{} has no field '{}' (fields: {})", named, field, have.join(", ")),
                                        span.0, span.1,
                                        format!("use one of the declared {} fields, or add '{}' to {}", named, field, named)));
                                    Ty::Unknown
                                }
                            }
                        } else if self.info.enums.contains_key(named) {
                            diags.push(Diag::new("E3202",
                                format!("enum {} values have no field '{}' — match on the value with when instead", named, field),
                                span.0, span.1, "use when (value) { Variant -> ... }"));
                            Ty::Unknown
                        } else { Ty::Unknown }
                    }
                    other => {
                        // state.<non-list>.count is E3102 (collections
                        // checker owns it); do not double-report.
                        let state_field_count = field == "count" && matches!(&**base,
                            Expr::Field(b2, _) if matches!(&**b2, Expr::Ident(v, _, _) if v == "state"
                                || env.get(v).map(|(t, _)| matches!(t, Ty::Named(n) if self.info.states.contains_key(n))).unwrap_or(false)));
                        if state_field_count { return Ty::Int; }
                        diags.push(Diag::new("E3202",
                            format!("{} has no field '{}'", ty_render(other), field),
                            span.0, span.1,
                            "fields exist on state/record values; lists have .count"));
                        Ty::Unknown
                    }
                }
            }
            Expr::Index(base, idx) => {
                let base_ty = self.expr(base, env, hint, diags);
                let idx_ty = self.expr(idx, env, hint, diags);
                self.expect(&idx_ty, &Ty::Int, "E3201", "this index", expr_span(idx, hint), diags);
                match &base_ty {
                    Ty::List(elem) => (**elem).clone(),
                    Ty::Unknown => Ty::Unknown,
                    Ty::Opt(_) => {
                        diags.push(Diag::new("E3206",
                            format!("this value has type {}, which may be absent, so it cannot be indexed without handling the absent case", ty_render(&base_ty)),
                            span.0, span.1, "make the field/parameter a plain List<...> or handle the absent case first"));
                        Ty::Unknown
                    }
                    Ty::Cap(cap) => {
                        diags.push(Diag::new("E3207",
                            format!("cap {} cannot be indexed — a capability is a permission proof, not a collection", cap),
                            span.0, span.1, "pass the capability to a function that declares it"));
                        Ty::Unknown
                    }
                    other => {
                        // Indexing a non-list state field is E3102.
                        let state_field = matches!(&**base, Expr::Field(b2, _)
                            if matches!(&**b2, Expr::Ident(v, _, _) if v == "state"
                                || env.get(v).map(|(t, _)| matches!(t, Ty::Named(n) if self.info.states.contains_key(n))).unwrap_or(false)));
                        if !state_field {
                            diags.push(Diag::new("E3201",
                                format!("{} cannot be indexed — only List<...> values have elements", ty_render(other)),
                                span.0, span.1, "index a List<...> state field, e.g. state.items[0]"));
                        }
                        Ty::Unknown
                    }
                }
            }
            Expr::List(items) => {
                let mut elem = Ty::Unknown;
                for item in items {
                    let t = self.expr(item, env, hint, diags);
                    if elem == Ty::Unknown { elem = t; }
                    else {
                        self.expect(&t, &elem, "E3201", "this list element",
                            expr_span(item, hint), diags);
                    }
                }
                Ty::List(Box::new(elem))
            }
            Expr::Unary(op, inner) => {
                let t = self.expr(inner, env, hint, diags);
                if op == "?" {
                    // Phase 4.2 propagation: unwrap Result/Option or
                    // return the err/none from the enclosing function.
                    match &t {
                        Ty::Result(ok, _) => {
                            if !matches!(self.ret, Ty::Result(_, _)) {
                                diags.push(Diag::new("E3502",
                                    format!("? propagates an error out of {}, but its return type is {} — there is nowhere for the error to go", self.ret_what, ty_render(&self.ret)),
                                    span.0, span.1, "declare the function -> Result<T, E>, or handle both branches with when"));
                            }
                            return (**ok).clone();
                        }
                        Ty::Opt(inner) => {
                            if !matches!(self.ret, Ty::Opt(_)) {
                                diags.push(Diag::new("E3502",
                                    format!("? propagates absence out of {}, but its return type is {}", self.ret_what, ty_render(&self.ret)),
                                    span.0, span.1, "declare the function -> Option<T>, or handle both branches with when"));
                            }
                            return (**inner).clone();
                        }
                        Ty::Unknown => return Ty::Unknown,
                        other => {
                            diags.push(Diag::new("E3502",
                                format!("? needs a Result or Option value, but this has type {}", ty_render(other)),
                                span.0, span.1, "apply ? to a Result<T, E> / Option<T> call, e.g. val n = parse(text)?"));
                            return Ty::Unknown;
                        }
                    }
                }
                if op == "!" {
                    self.expect(&t, &Ty::Bool, "E3204", "the operand of !", span, diags);
                    Ty::Bool
                } else {
                    match &t {
                        Ty::Int | Ty::Float | Ty::Dp | Ty::Unknown => t,
                        Ty::Opt(_) => { self.expect(&t, &Ty::Int, "E3201", "the operand of -", span, diags); Ty::Unknown }
                        Ty::Cap(_) => { self.expect(&t, &Ty::Int, "E3201", "the operand of -", span, diags); Ty::Unknown }
                        other => {
                            diags.push(Diag::new("E3201",
                                format!("- needs a number, but this operand has type {}", ty_render(other)),
                                span.0, span.1, "negate an Int or F64 value"));
                            Ty::Unknown
                        }
                    }
                }
            }
            Expr::Binary(a, op, b) => {
                let lt = self.expr(a, env, hint, diags);
                let rt = self.expr(b, env, hint, diags);
                self.binary(&lt, op, &rt, span, diags)
            }
            Expr::Call(f, args, l, c) => self.call(f, args, (*l, *c), env, hint, diags),
            Expr::When { subject, branches, .. } => {
                let subject_ty = self.expr(subject, env, hint, diags);
                match &subject_ty {
                    Ty::Named(named) if self.info.enums.contains_key(named) => {
                        let variants = self.info.enums[named].clone();
                        for (variant, _, bl, bc) in branches {
                            if variant != "else" && !variants.iter().any(|v| v == variant) {
                                let owner = self.info.variant_of.get(variant)
                                    .map(|o| format!(" (it belongs to enum {})", o)).unwrap_or_default();
                                diags.push(Diag::new("E3202",
                                    format!("'{}' is not a variant of enum {}{} — this branch can never match (variants: {})",
                                        variant, named, owner, variants.join(", ")),
                                    *bl, *bc, "branch on a declared variant of the subject enum, or use else"));
                            }
                        }
                    }
                    Ty::Unknown => {}
                    Ty::Result(_, _) | Ty::Opt(_) => {
                        // Phase 4.2: exhaustive handling is the point —
                        // both branches or an else, else E3501.
                        let want: [&str; 2] = if matches!(subject_ty, Ty::Result(_, _)) { ["ok", "err"] } else { ["some", "none"] };
                        let have: BTreeSet<&str> = branches.iter().map(|(v, _, _, _)| v.as_str()).collect();
                        for (variant, _, bl, bc) in branches {
                            if variant != "else" && !want.contains(&variant.as_str()) {
                                diags.push(Diag::new("E3501",
                                    format!("'{}' is not a branch of {} (branches: {}, {})", variant, ty_render(&subject_ty), want[0], want[1]),
                                    *bl, *bc, format!("branch on {} and {}", want[0], want[1])));
                            }
                        }
                        if !have.contains("else") && !(have.contains(want[0]) && have.contains(want[1])) {
                            diags.push(Diag::new("E3501",
                                format!("when over {} is not exhaustive — the {} case is unhandled, so that outcome would fall through silently", ty_render(&subject_ty),
                                    if have.contains(want[0]) { want[1] } else { want[0] }),
                                span.0, span.1, format!("add the missing {} branch (or else) — handling failure is not optional", if have.contains(want[0]) { want[1] } else { want[0] })));
                        }
                    }
                    other => {
                        diags.push(Diag::new("E3201",
                            format!("when matches on an enum value, but this subject has type {}", ty_render(other)),
                            span.0, span.1, "use if/else for Bool/number conditions, when for enums"));
                    }
                }
                for (_, body, bl, bc) in branches {
                    let mut inner = env.clone();
                    self.stmts(body, &mut inner, 1, (*bl, *bc), diags);
                }
                Ty::Unit
            }
        }
    }

    pub(crate) fn binary(&self, lt: &Ty, op: &str, rt: &Ty, span: (usize, usize), diags: &mut Vec<Diag>) -> Ty {
        let numeric = |t: &Ty| matches!(t, Ty::Int | Ty::Float | Ty::Dp);
        match op {
            "&&" | "||" => {
                self.expect(lt, &Ty::Bool, "E3204", &format!("the left operand of {}", op), span, diags);
                self.expect(rt, &Ty::Bool, "E3204", &format!("the right operand of {}", op), span, diags);
                Ty::Bool
            }
            "+" | "-" | "*" | "/" | "%" => {
                if (matches!(lt, Ty::Param(_)) || matches!(rt, Ty::Param(_))) && !self.specialize {
                    diags.push(Diag::new("E3402",
                        format!("{} on a generic value needs an operation the dictionary does not carry — this generic falls back to dictionary passing (no concrete call site determines its type), which supports return, equality, and passing on", op),
                        span.0, span.1, "call it with a concrete type so it specializes by default, or mark it @specialize, where arithmetic is available"));
                    return Ty::Unknown;
                }
                if matches!(lt, Ty::Param(_)) { return lt.clone(); }
                if matches!(rt, Ty::Param(_)) { return rt.clone(); }
                if *lt == Ty::Str || *rt == Ty::Str {
                    diags.push(Diag::new("E3201",
                        format!("{} {} {} is not string concatenation in Laghu — strings combine with templates",
                            ty_render(lt), op, ty_render(rt)),
                        span.0, span.1, "write \"${a}${b}\" to join strings"));
                    return Ty::Unknown;
                }
                for (t, side) in [(lt, "left"), (rt, "right")] {
                    if !numeric(t) && *t != Ty::Unknown {
                        // Optional/capability operands get their own codes.
                        self.expect(t, &Ty::Int, "E3201",
                            &format!("the {} operand of {}", side, op), span, diags);
                        return Ty::Unknown;
                    }
                }
                if *lt == Ty::Float || *rt == Ty::Float { Ty::Float }
                else if *lt == Ty::Unknown && *rt == Ty::Unknown { Ty::Unknown }
                else { Ty::Int }
            }
            "<" | ">" | "<=" | ">=" => {
                for (t, side) in [(lt, "left"), (rt, "right")] {
                    if !numeric(t) && *t != Ty::Unknown {
                        self.expect(t, &Ty::Int, "E3201",
                            &format!("the {} operand of {} (ordering is numeric in this slice)", side, op),
                            span, diags);
                        return Ty::Bool;
                    }
                }
                Ty::Bool
            }
            "==" | "!=" => {
                let comparable = *lt == Ty::Unknown || *rt == Ty::Unknown
                    || (numeric(lt) && numeric(rt))
                    || assignable(lt, rt).is_ok() || assignable(rt, lt).is_ok();
                if !comparable {
                    let code = if matches!(lt, Ty::Cap(_)) || matches!(rt, Ty::Cap(_)) { "E3207" } else { "E3201" };
                    diags.push(Diag::new(code,
                        format!("{} {} {} compares values that can never be equal — the two sides have different types",
                            ty_render(lt), op, ty_render(rt)),
                        span.0, span.1, "compare values of the same type"));
                } else if matches!(lt, Ty::List(_) | Ty::Fn(_)) || matches!(rt, Ty::List(_) | Ty::Fn(_))
                    || matches!(lt, Ty::Named(n) if self.info.records.contains_key(n) || self.info.states.contains_key(n))
                    || matches!(rt, Ty::Named(n) if self.info.records.contains_key(n) || self.info.states.contains_key(n)) {
                    diags.push(Diag::new("E3201",
                        format!("{} values have no == in this slice — compare their fields instead", ty_render(lt)),
                        span.0, span.1, "compare a field, e.g. item.id == other.id"));
                }
                Ty::Bool
            }
            _ => Ty::Unknown,
        }
    }

    /// String template interpolations are expressions too: type each
    /// ${...} so an unknown name/field inside a template is a designed
    /// error, not a C/Kotlin compile failure. Any scalar may render.
    pub(crate) fn template(&self, s: &str, env: &Env, span: (usize, usize), diags: &mut Vec<Diag>) {
        let mut rest = s;
        while let Some(start) = rest.find("${") {
            let after = &rest[start + 2..];
            let Some(end) = after.find('}') else { break };
            let inner = &after[..end];
            if let Ok(toks) = lex(inner) {
                let mut p = Parser { toks, pos: 0 };
                if let Ok(e) = p.parse_expr() {
                    // Row template ${item} shape is E3107 (row checker).
                    if matches!(&e, Expr::Ident(n, _, _) if n == "item") {
                        rest = &after[end + 1..];
                        continue;
                    }
                    let t = self.expr(&e, env, span, diags);
                    match &t {
                        Ty::Int | Ty::Float | Ty::Bool | Ty::Str | Ty::Dp | Ty::Unknown => {}
                        Ty::Named(n) if self.info.enums.contains_key(n) => {}
                        Ty::Opt(_) => diags.push(Diag::new("E3206",
                            format!("this template value has type {}, which may be absent — rendering it would print a placeholder for missing data", ty_render(&t)),
                            span.0, span.1, "handle the absent case, or make the field/parameter a plain value")),
                        Ty::Cap(cap) => diags.push(Diag::new("E3207",
                            format!("cap {} cannot be rendered — a capability is a permission proof, not a value", cap),
                            span.0, span.1, "render a plain result field instead")),
                        other => diags.push(Diag::new("E3201",
                            format!("{} cannot be rendered in a template — interpolate a field or scalar instead", ty_render(other)),
                            span.0, span.1, "interpolate item.field / state.field scalars")),
                    }
                }
            }
            rest = &after[end + 1..];
        }
    }

    pub(crate) fn call(&self, f: &Expr, args: &[Arg], span: (usize, usize), env: &Env,
            hint: (usize, usize), diags: &mut Vec<Diag>) -> Ty {
        // Method call: state.items.append(...) and friends.
        if let Expr::Field(base, method) = f {
            return self.method_call(base, method, args, span, env, hint, diags);
        }
        let Expr::Ident(name, _, _) = f else {
            let t = self.expr(f, env, hint, diags);
            for a in args { self.expr(&a.expr, env, hint, diags); }
            if t != Ty::Unknown {
                diags.push(Diag::new("E3201",
                    format!("{} is not callable — Laghu has no function values in this slice", ty_render(&t)),
                    span.0, span.1, "call a declared function by name"));
            }
            return Ty::Unknown;
        };
        // A local/param shadowing a function name is a value, not a call.
        if let Some((t, _)) = env.get(name) {
            for a in args { self.expr(&a.expr, env, hint, diags); }
            diags.push(Diag::new("E3201",
                format!("'{}' is a {} value here, not a function", name, ty_render(t)),
                span.0, span.1, "rename the local, or call a declared function"));
            return Ty::Unknown;
        }
        match name.as_str() {
            "navigate" => {
                if args.len() != 1 {
                    diags.push(Diag::new("E3203",
                        format!("navigate takes exactly one screen name, got {} argument(s)", args.len()),
                        span.0, span.1, "write navigate(ScreenName)"));
                } else if !matches!(&args[0].expr, Expr::Ident(_, _, _)) {
                    self.expr(&args[0].expr, env, hint, diags);
                    diags.push(Diag::new("E3201",
                        "navigate takes a screen name, not a value".to_string(),
                        span.0, span.1, "write navigate(ScreenName) with a declared screen"));
                }
                // Unknown screen name is E1501 (navigation checker).
                return Ty::Int;
            }
            "len" => {
                if args.len() != 1 {
                    diags.push(Diag::new("E3203",
                        format!("len takes exactly one list, got {} argument(s)", args.len()),
                        span.0, span.1, "write len(state.items) or state.items.count"));
                    for a in args { self.expr(&a.expr, env, hint, diags); }
                } else {
                    let t = self.expr(&args[0].expr, env, hint, diags);
                    if !matches!(t, Ty::List(_) | Ty::Unknown) {
                        self.expect(&t, &Ty::List(Box::new(Ty::Unknown)), "E3201",
                            "the argument of len", span, diags);
                    }
                }
                return Ty::Int;
            }
            _ => {}
        }
        // Phase 4.2 constructors: ok/err/some/none.
        match name.as_str() {
            "ok" | "err" | "some" => {
                if args.len() != 1 {
                    diags.push(Diag::new("E3503",
                        format!("{} takes exactly one value, got {}", name, args.len()),
                        span.0, span.1, format!("write {}(value)", name)));
                    for a in args { self.expr(&a.expr, env, hint, diags); }
                    return Ty::Unknown;
                }
                let t = self.expr(&args[0].expr, env, hint, diags);
                return match name.as_str() {
                    "ok" => Ty::Result(Box::new(t), Box::new(Ty::Unknown)),
                    "err" => Ty::Result(Box::new(Ty::Unknown), Box::new(t)),
                    _ => Ty::Opt(Box::new(t)),
                };
            }
            "none" => {
                if !args.is_empty() {
                    diags.push(Diag::new("E3503", "none takes no value — absence is the value".to_string(),
                        span.0, span.1, "write none()"));
                    for a in args { self.expr(&a.expr, env, hint, diags); }
                }
                return Ty::Opt(Box::new(Ty::Unknown));
            }
            _ => {}
        }
        if let Some(fields) = self.info.records.get(name).cloned() {
            return self.record_ctor(name, &fields, args, span, env, hint, diags);
        }
        let declared = self.info.funs.get(name).or_else(|| self.info.tasks.get(name))
            .or_else(|| self.info.externs.get(name)).or_else(|| self.info.facades.get(name)).cloned();
        if let Some((params, ret)) = declared {
            if let Some((type_params, _spec)) = self.info.generics.get(name).cloned() {
                // Phase 4.1 inference: substitute type params from args.
                let mut subst: BTreeMap<String, Ty> = BTreeMap::new();
                for (p, a) in params.iter().zip(args.iter()) {
                    let got = self.expr(&a.expr, env, hint, diags);
                    let want = {
                        // Build from the TypeExpr so List<T>/Map<K,V>
                        // keep their Param leaves (ty_of outside the
                        // declaring body maps T to Unknown).
                        fn want_ty(info: &TypeInfo, ty: &TypeExpr, tps: &[String]) -> Ty {
                            if tps.contains(&ty.name) && ty.args.is_empty() {
                                return Ty::Param(ty.name.clone());
                            }
                            let mut sink: Vec<Diag> = Vec::new();
                            match ty.name.as_str() {
                                "List" => Ty::List(Box::new(ty.args.first()
                                    .map(|a| want_ty(info, a, tps)).unwrap_or(Ty::Unknown))),
                                "Map" => Ty::Map(
                                    Box::new(ty.args.first().map(|a| want_ty(info, a, tps)).unwrap_or(Ty::Unknown)),
                                    Box::new(ty.args.get(1).map(|a| want_ty(info, a, tps)).unwrap_or(Ty::Unknown))),
                                "Set" => Ty::Set(Box::new(ty.args.first()
                                    .map(|a| want_ty(info, a, tps)).unwrap_or(Ty::Unknown))),
                                "Option" => Ty::Opt(Box::new(ty.args.first()
                                    .map(|a| want_ty(info, a, tps)).unwrap_or(Ty::Unknown))),
                                "Result" => Ty::Result(
                                    Box::new(ty.args.first().map(|a| want_ty(info, a, tps)).unwrap_or(Ty::Unknown)),
                                    Box::new(ty.args.get(1).map(|a| want_ty(info, a, tps)).unwrap_or(Ty::Unknown))),
                                _ => info.ty_of(ty, false, &mut sink),
                            }
                        }
                        want_ty(self.info, &p.ty, &type_params)
                    };
                    fn unify(want: &Ty, got: &Ty, subst: &mut BTreeMap<String, Ty>, name: &str,
                             span: (usize, usize), diags: &mut Vec<Diag>) {
                        match (want, got) {
                            (Ty::Param(tp), g) => {
                                if let Some(prev) = subst.get(tp) {
                                    if prev != g && *g != Ty::Unknown {
                                        diags.push(Diag::new("E3403",
                                            format!("{} is inferred as both {} and {} in this call to {} — one generic value, one type", tp, ty_render(prev), ty_render(g), name),
                                            span.0, span.1, "pass arguments of one type for each type parameter"));
                                    }
                                } else if *g != Ty::Unknown { subst.insert(tp.clone(), g.clone()); }
                            }
                            (Ty::List(w), Ty::List(g)) => unify(w, g, subst, name, span, diags),
                            (Ty::Set(w), Ty::Set(g)) => unify(w, g, subst, name, span, diags),
                            (Ty::Map(wk, wv), Ty::Map(gk, gv)) => { unify(wk, gk, subst, name, span, diags); unify(wv, gv, subst, name, span, diags); }
                            (Ty::Opt(w), Ty::Opt(g)) => unify(w, g, subst, name, span, diags),
                            (Ty::Result(wa, we), Ty::Result(ga, ge)) => {
                                unify(wa, ga, subst, name, span, diags);
                                unify(we, ge, subst, name, span, diags);
                            }
                            _ => {}
                        }
                    }
                    unify(&want, &got, &mut subst, name, span, diags);
                }
                for tp in &type_params {
                    if !subst.contains_key(tp) {
                        diags.push(Diag::new("E3403",
                            format!("type parameter {} of {} cannot be inferred from the arguments — Laghu infers generics at the call site, it does not guess", tp, name),
                            span.0, span.1, "pass an argument whose type determines the type parameter"));
                    }
                }
                let mut sink = Vec::new();
                let ret_ty = match &ret {
                    Some(r) if type_params.contains(&r.name) => Ty::Param(r.name.clone()),
                    _ => self.info.ret_ty(&ret, false, &mut sink),
                };
                fn subst_ty(t: &Ty, subst: &BTreeMap<String, Ty>) -> Ty {
                    match t {
                        Ty::Param(tp) => subst.get(tp).cloned().unwrap_or(Ty::Unknown),
                        Ty::List(e) => Ty::List(Box::new(subst_ty(e, subst))),
                        Ty::Set(e) => Ty::Set(Box::new(subst_ty(e, subst))),
                        Ty::Map(k, v) => Ty::Map(Box::new(subst_ty(k, subst)), Box::new(subst_ty(v, subst))),
                        Ty::Opt(e) => Ty::Opt(Box::new(subst_ty(e, subst))),
                        Ty::Result(a, e) => Ty::Result(Box::new(subst_ty(a, subst)), Box::new(subst_ty(e, subst))),
                        other => other.clone(),
                    }
                }
                return subst_ty(&ret_ty, &subst);
            }
            self.check_args(name, &params, args, span, env, hint, diags);
            let mut sink = Vec::new();
            return self.info.ret_ty(&ret, false, &mut sink);
        }
        if let Some((params, ret)) = intrinsic_sig(name) {
            if args.len() != params.len() {
                diags.push(Diag::new("E3203",
                    format!("{} takes {} argument(s) ({}), got {}",
                        name, params.len(),
                        params.iter().map(|p| ty_render(&sig_ty(p))).collect::<Vec<_>>().join(", "),
                        args.len()),
                    span.0, span.1,
                    format!("write {}({})", name,
                        params.iter().map(|p| ty_render(&sig_ty(p))).collect::<Vec<_>>().join(", "))));
                for a in args { self.expr(&a.expr, env, hint, diags); }
            } else {
                for (a, p) in args.iter().zip(params.iter()) {
                    let t = self.expr(&a.expr, env, hint, diags);
                    self.expect(&t, &sig_ty(p), "E3201",
                        &format!("this argument of {}", name), expr_span(&a.expr, hint), diags);
                }
            }
            return sig_ty(ret);
        }
        // Unknown callee: E1301 (same wording/span as the call checker;
        // identical diagnostics are de-duplicated in check_program).
        for a in args { self.expr(&a.expr, env, hint, diags); }
        diags.push(Diag::new("E1301", format!("'{}' is not a known function", name), span.0, span.1,
            "check the spelling, or declare the function"));
        Ty::Unknown
    }

    pub(crate) fn check_args(&self, name: &str, params: &[Param], args: &[Arg], span: (usize, usize),
                  env: &Env, hint: (usize, usize), diags: &mut Vec<Diag>) {
        self.check_args_arity(name, params, args, span, env, hint, true, diags);
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn check_args_arity(&self, name: &str, params: &[Param], args: &[Arg], span: (usize, usize),
                  env: &Env, hint: (usize, usize), report_arity: bool, diags: &mut Vec<Diag>) {
        // Resolve named/positional arguments onto parameters.
        let mut bound: Vec<Option<&Arg>> = vec![None; params.len()];
        let mut positional: Vec<&Arg> = Vec::new();
        for a in args {
            match &a.name {
                Some(arg_name) => match params.iter().position(|p| &p.name == arg_name) {
                    Some(i) => {
                        if bound[i].is_some() {
                            diags.push(Diag::new("E3203",
                                format!("argument '{}' of {} is given twice", arg_name, name),
                                span.0, span.1, "pass each argument once"));
                        } else { bound[i] = Some(a); }
                    }
                    None => {
                        self.expr(&a.expr, env, hint, diags);
                        let have: Vec<&str> = params.iter().map(|p| p.name.as_str()).collect();
                        diags.push(Diag::new("E3202",
                            format!("{} has no parameter '{}' (parameters: {})", name, arg_name, have.join(", ")),
                            span.0, span.1, "use a declared parameter name"));
                    }
                },
                None => positional.push(a),
            }
        }
        let mut next = 0usize;
        for a in positional {
            while next < params.len() && bound[next].is_some() { next += 1; }
            if next >= params.len() {
                self.expr(&a.expr, env, hint, diags);
                if report_arity { diags.push(Diag::new("E3203",
                    format!("{} takes {} argument(s), but more were given", name, params.len()),
                    span.0, span.1,
                    format!("write {}({})", name,
                        params.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ")))); }
            } else {
                bound[next] = Some(a);
                next += 1;
            }
        }
        for (p, arg) in params.iter().zip(bound.iter()) {
            let mut sink = Vec::new();
            let want = self.info.param_ty(p, false, &mut sink);
            match arg {
                None => { if report_arity { diags.push(Diag::new("E3203",
                    format!("{} is missing its '{}' argument ({})", name, p.name, ty_render(&want)),
                    span.0, span.1,
                    format!("pass {}: {}", p.name, ty_render(&want)))); } }
                Some(a) => {
                    let got = self.expr(&a.expr, env, hint, diags);
                    if p.kind == ParamKind::Inout
                        && !matches!(&a.expr, Expr::Ident(_, _, _) | Expr::Field(_, _)) {
                        diags.push(Diag::new("E3201",
                            format!("inout parameter '{}' of {} needs a variable or state value to write back into, not a computed value", p.name, name),
                            expr_span(&a.expr, hint).0, expr_span(&a.expr, hint).1,
                            "pass state (or a state/record value) as the inout argument"));
                    }
                    self.expect(&got, &want, "E3201",
                        &format!("argument '{}' of {}", p.name, name),
                        expr_span(&a.expr, hint), diags);
                }
            }
        }
    }

    pub(crate) fn record_ctor(&self, name: &str, fields: &[Field], args: &[Arg], span: (usize, usize),
                   env: &Env, hint: (usize, usize), diags: &mut Vec<Diag>) -> Ty {
        let mut bound: Vec<Option<&Arg>> = vec![None; fields.len()];
        let mut positional: Vec<&Arg> = Vec::new();
        for a in args {
            match &a.name {
                Some(arg_name) => match fields.iter().position(|f| &f.name == arg_name) {
                    Some(i) => {
                        if bound[i].is_some() {
                            diags.push(Diag::new("E3203",
                                format!("field '{}' of {} is given twice", arg_name, name),
                                span.0, span.1, "pass each field once"));
                        } else { bound[i] = Some(a); }
                    }
                    None => {
                        self.expr(&a.expr, env, hint, diags);
                        let have: Vec<&str> = fields.iter().map(|f| f.name.as_str()).collect();
                        diags.push(Diag::new("E3202",
                            format!("record {} has no field '{}' (fields: {})", name, arg_name, have.join(", ")),
                            span.0, span.1, "use a declared record field name"));
                    }
                },
                None => positional.push(a),
            }
        }
        let mut next = 0usize;
        for a in positional {
            while next < fields.len() && bound[next].is_some() { next += 1; }
            if next >= fields.len() {
                self.expr(&a.expr, env, hint, diags);
                diags.push(Diag::new("E3203",
                    format!("record {} has {} field(s), but more values were given", name, fields.len()),
                    span.0, span.1, "pass one value per declared field"));
            } else { bound[next] = Some(a); next += 1; }
        }
        for (f, arg) in fields.iter().zip(bound.iter()) {
            match arg {
                Some(a) => {
                    let got = self.expr(&a.expr, env, hint, diags);
                    let mut sink = Vec::new();
                    let want = self.info.ty_of(&f.ty, false, &mut sink);
                    self.expect(&got, &want, "E3201",
                        &format!("field '{}' of {}", f.name, name),
                        expr_span(&a.expr, hint), diags);
                }
                None => {
                    if f.default.is_none() {
                        diags.push(Diag::new("E3203",
                            format!("record {} field '{}' has no default and no value was given", name, f.name),
                            span.0, span.1,
                            format!("pass {} = <value>, or give the field a default in the record declaration", f.name)));
                    }
                }
            }
        }
        Ty::Named(name.to_string())
    }

    pub(crate) fn method_call(&self, base: &Expr, method: &str, args: &[Arg], span: (usize, usize),
                   env: &Env, hint: (usize, usize), diags: &mut Vec<Diag>) -> Ty {
        let base_ty = self.expr(base, env, hint, diags);
        let known = matches!(method, "append" | "remove" | "insert" | "sort" | "sortBy" | "sortWith" | "filter" | "map" | "set" | "get" | "add" | "contains");
        // sortBy(field) / filter(fn) / map(fn) take bare names, not
        // value expressions (collections checker validates them).
        let bare_name_arg = matches!(method, "sortBy" | "sortWith" | "filter" | "map");
        for (i, a) in args.iter().enumerate() {
            if !(bare_name_arg && i == 0 && matches!(&a.expr, Expr::Ident(_, _, _))) {
                self.expr(&a.expr, env, hint, diags);
            }
        }
        match &base_ty {
            Ty::List(_) => {
                if matches!(method, "set" | "get") {
                    diags.push(Diag::new("E3202",
                        format!("{} has no method '{}' — set/get are Map methods; lists use append/remove/insert and items[i]",
                            ty_render(&base_ty), method),
                        span.0, span.1, "use append/remove/insert, or declare a Map<K, V> field for set/get"));
                    return Ty::Unknown;
                }
                if !known {
                    // add/push/clear/reverse on a state list are E3102.
                    if !matches!(method, "add" | "push" | "clear" | "reverse") {
                        diags.push(Diag::new("E3202",
                            format!("{} has no method '{}' (methods: append, remove, insert, sort, sortBy, sortWith, filter, map; .count reads the length)",
                                ty_render(&base_ty), method),
                            span.0, span.1, "use a declared list method"));
                    }
                    return Ty::Unknown;
                }
                // Collection ops mutate a state list field in place; on
                // any other list value there is nothing to mutate.
                let state_list = matches!(base, Expr::Field(b2, _)
                    if matches!(&**b2, Expr::Ident(v, _, _) if v == "state"
                        || env.get(v).map(|(t, _)| matches!(t, Ty::Named(n) if self.info.states.contains_key(n))).unwrap_or(false)))
                    || matches!(base, Expr::Ident(v, _, _) if env.get(v).map(|(t,_)| matches!(t, Ty::List(_))).unwrap_or(false));
                if !state_list {
                    diags.push(Diag::new("E3201",
                        format!("{}() operates on a List state field or arena list local — this list value has no field to update", method),
                        span.0, span.1, "write state.items.append(...), or bind an arena list local first"));
                }
                // Argument element/index types and arity for state
                // lists are E3104/E3105/E3106 (collections checker).
                if method == "append" { Ty::Unit } else { Ty::Int }
            }
            Ty::Map(key_ty, val_ty) => {
                // Map<K, V> state field methods (0.24.0): set/get/
                // remove; .count reads the entry count. Argument
                // shapes are also E3104 in the collections checker.
                let state_map = matches!(base, Expr::Field(b2, _)
                    if matches!(&**b2, Expr::Ident(v, _, _) if v == "state"
                        || env.get(v).map(|(t, _)| matches!(t, Ty::Named(n) if self.info.states.contains_key(n))).unwrap_or(false)));
                match method {
                    "set" => {
                        if !state_map {
                            diags.push(Diag::new("E3201",
                                "set() operates on a Map state field in this slice — this map value has no field to update".to_string(),
                                span.0, span.1, "write state.counts.set(key, value) on the declared map field"));
                        }
                        if args.len() == 2 {
                            let kt = self.expr(&args[0].expr, env, hint, diags);
                            self.expect(&kt, key_ty, "E3104", "this map key", expr_span(&args[0].expr, hint), diags);
                            let vt = self.expr(&args[1].expr, env, hint, diags);
                            self.expect(&vt, val_ty, "E3104", "this map value", expr_span(&args[1].expr, hint), diags);
                        }
                        Ty::Int
                    }
                    "get" => {
                        if args.len() == 1 {
                            let kt = self.expr(&args[0].expr, env, hint, diags);
                            self.expect(&kt, key_ty, "E3104", "this map key", expr_span(&args[0].expr, hint), diags);
                        }
                        (**val_ty).clone()
                    }
                    "remove" => {
                        if args.len() == 1 {
                            let kt = self.expr(&args[0].expr, env, hint, diags);
                            self.expect(&kt, key_ty, "E3104", "this map key", expr_span(&args[0].expr, hint), diags);
                        }
                        Ty::Int
                    }
                    _ => {
                        diags.push(Diag::new("E3202",
                            format!("{} has no method '{}' (methods: set, get, remove; .count reads the entry count)",
                                ty_render(&base_ty), method),
                            span.0, span.1, "use set(key, value), get(key), or remove(key)"));
                        Ty::Unknown
                    }
                }
            }
            Ty::Set(elem_ty) => {
                // Set<T> state field methods (0.27.0).
                let state_set = matches!(base, Expr::Field(b2, _)
                    if matches!(&**b2, Expr::Ident(v, _, _) if v == "state"
                        || env.get(v).map(|(t, _)| matches!(t, Ty::Named(n) if self.info.states.contains_key(n))).unwrap_or(false)));
                match method {
                    "add" | "remove" | "contains" => {
                        if method != "contains" && !state_set {
                            diags.push(Diag::new("E3201",
                                format!("{}() operates on a Set state field in this slice — this set value has no field to update", method),
                                span.0, span.1, "write state.tags.add(element) on the declared set field"));
                        }
                        if args.len() == 1 {
                            let et = self.expr(&args[0].expr, env, hint, diags);
                            self.expect(&et, elem_ty, "E3104", "this set element", expr_span(&args[0].expr, hint), diags);
                        }
                        if method == "contains" { Ty::Bool } else { Ty::Int }
                    }
                    _ => {
                        diags.push(Diag::new("E3202",
                            format!("{} has no method '{}' (methods: add, remove, contains; .count reads the element count)",
                                ty_render(&base_ty), method),
                            span.0, span.1, "use add(element), remove(element), or contains(element)"));
                        Ty::Unknown
                    }
                }
            }
            Ty::Unknown => Ty::Unknown,
            Ty::Opt(_) => {
                diags.push(Diag::new("E3206",
                    format!("this value has type {}, which may be absent, so {}() cannot be called without handling the absent case",
                        ty_render(&base_ty), method),
                    span.0, span.1, "make the field/parameter a plain List<...> or handle the absent case first"));
                Ty::Unknown
            }
            Ty::Cap(cap) => {
                diags.push(Diag::new("E3207",
                    format!("cap {} has no method '{}' — a capability is a permission proof to pass on", cap, method),
                    span.0, span.1, "pass the capability to a function that declares it"));
                Ty::Unknown
            }
            other => {
                // Collection methods on a non-list state field: E3102.
                let state_field = matches!(base, Expr::Field(b2, _)
                    if matches!(&**b2, Expr::Ident(v, _, _) if v == "state"
                        || env.get(v).map(|(t, _)| matches!(t, Ty::Named(n) if self.info.states.contains_key(n))).unwrap_or(false)));
                if !(state_field && (known || matches!(method, "add" | "push" | "clear"))) {
                    diags.push(Diag::new("E3202",
                        format!("{} has no method '{}'", ty_render(other), method),
                        span.0, span.1,
                        "methods exist on List<...> state fields (append/remove/insert/sort/sortBy/sortWith/filter/map)"));
                }
                Ty::Unknown
            }
        }
    }

    pub(crate) fn stmts(&self, stmts: &[Stmt], env: &mut Env, depth: usize,
             hint: (usize, usize), diags: &mut Vec<Diag>) {
        for s in stmts {
            match s {
                Stmt::Val(name, ann, e) => {
                    let got = self.expr(e, env, hint, diags);
                    let mut ty = got.clone();
                    if let Some(ann) = ann {
                        let want = self.info.ty_of(ann, true, diags);
                        self.expect(&got, &want, "E3201",
                            &format!("the value bound to '{}'", name),
                            expr_span(e, hint), diags);
                        ty = want;
                    }
                    match &ty {
                        Ty::Cap(cap) => diags.push(Diag::new("E3207",
                            format!("cap {} cannot be stored in local '{}' — capabilities are passed directly, never held in values", cap, name),
                            hint.0, hint.1, "pass the capability parameter straight to the call that needs it")),
                        Ty::Fn(fname) => diags.push(Diag::new("E3201",
                            format!("'{}' is a function, and Laghu has no function values in this slice — filter/map take a function name directly", fname),
                            hint.0, hint.1, "call the function, or pass its name to filter/map")),
                        Ty::Unit => diags.push(Diag::new("E3201",
                            format!("'{}' would bind Unit — this call returns no value to store", name),
                            hint.0, hint.1, "call it as a statement, or bind a value-returning call")),
                        // Arena list locals (0.30.2): allowed here;
                        // program memory checker requires the arena
                        // block (E1801 outside / on escape).
                        Ty::List(_) => {}
                        Ty::Named(n) if self.info.states.contains_key(n) => {
                            diags.push(Diag::new("E3201",
                                format!("{} local '{}' is not supported in this slice — the state value lives in state fields and parameters", n, name),
                                hint.0, hint.1, "pass state as a parameter"));
                        }
                        Ty::Set(_) | Ty::Map(_, _) => {
                            diags.push(Diag::new("E3201",
                                format!("collection local '{}' is not supported in this slice — sets and maps live in state fields so snapshots can share structure", name),
                                hint.0, hint.1, "operate on the Set<...>/Map<...> state field directly (add/remove/contains/count)"));
                        }
                        _ => {}
                    }
                    if let Some((_, d)) = env.get(name) {
                        if *d == depth {
                            diags.push(Diag::new("E1302",
                                format!("'{}' is declared twice in this scope", name),
                                hint.0, hint.1, "rename one of them, or assign to the existing binding"));
                        }
                    }
                    env.insert(name.clone(), (ty, depth));
                }
                Stmt::Assign(path, e) => {
                    let got = self.expr(e, env, hint, diags);
                    match path {
                        Expr::Ident(name, l, c) => {
                            match env.get(name).cloned() {
                                Some((want, _)) => {
                                    if matches!(want, Ty::Cap(_)) {
                                        diags.push(Diag::new("E3207",
                                            format!("capability '{}' cannot be assigned — it is a permission proof for this scope, not a variable", name),
                                            *l, *c, "pass the capability on; store plain results in state"));
                                    } else {
                                        self.expect(&got, &want, "E3201",
                                            &format!("the value assigned to '{}'", name),
                                            expr_span(e, hint), diags);
                                    }
                                }
                                None => {
                                    if self.info.variant_of.contains_key(name)
                                        || self.info.funs.contains_key(name)
                                        || self.info.tasks.contains_key(name) {
                                        diags.push(Diag::new("E3201",
                                            format!("'{}' is not a variable and cannot be assigned", name),
                                            *l, *c, "assign to a local, parameter, or state field"));
                                    } else {
                                        diags.push(Diag::new("E1301",
                                            format!("'{}' is not a known name", name), *l, *c,
                                            "declare it with val/var first, or check the spelling"));
                                    }
                                }
                            }
                        }
                        Expr::Field(_, _) | Expr::Index(_, _) => {
                            let want = self.expr(path, env, hint, diags);
                            // state.items[i] = element: element type is
                            // E3104 (collections checker owns it).
                            let coll_assign = matches!(path, Expr::Index(base, _)
                                if matches!(&**base, Expr::Field(b2, _)
                                    if matches!(&**b2, Expr::Ident(v, _, _) if v == "state"
                                        || env.get(v).map(|(t, _)| matches!(t, Ty::Named(n) if self.info.states.contains_key(n))).unwrap_or(false))));
                            if !coll_assign {
                                if matches!(got, Ty::List(_) | Ty::Set(_) | Ty::Map(_, _)) && matches!(e, Expr::List(items) if !items.is_empty()) {
                                    diags.push(Diag::new("E3201",
                                        "assigning a list literal to a state field is not implemented in this slice — it would silently do nothing".to_string(),
                                        expr_span(e, hint).0, expr_span(e, hint).1,
                                        "assign [] to clear, assign another list field, or append elements"));
                                } else {
                                    self.expect(&got, &want, "E3201",
                                        "the assigned value", expr_span(e, hint), diags);
                                }
                            }
                        }
                        other => {
                            self.expr(other, env, hint, diags);
                            diags.push(Diag::new("E3201",
                                "this is not assignable — assign to a local, a state field, or a list element".to_string(),
                                expr_span(other, hint).0, expr_span(other, hint).1,
                                "write state.field = value or local = value"));
                        }
                    }
                }
                Stmt::Expr(e) => {
                    let t = self.expr(e, env, hint, diags);
                    match &t {
                        Ty::Fn(fname) => diags.push(Diag::new("E3201",
                            format!("'{}' names a function but is never called", fname),
                            expr_span(e, hint).0, expr_span(e, hint).1,
                            format!("write {}(...) to call it", fname))),
                        Ty::Cap(cap) => diags.push(Diag::new("E3207",
                            format!("cap {} alone does nothing — a capability is passed to a function that declares it", cap),
                            expr_span(e, hint).0, expr_span(e, hint).1,
                            "pass the capability as an argument")),
                        _ => {}
                    }
                }
                Stmt::Return(value) => {
                    match value {
                        Some(e) => {
                            let got = self.expr(e, env, hint, diags);
                            if self.ret == Ty::Unit {
                                diags.push(Diag::new("E3205",
                                    format!("{} returns no value, but this return gives a {}", self.ret_what, ty_render(&got)),
                                    expr_span(e, hint).0, expr_span(e, hint).1,
                                    format!("drop the value, or declare {} -> {}", self.ret_what, ty_render(&got))));
                            } else {
                                self.expect(&got, &self.ret.clone(), "E3205",
                                    &format!("the value returned from {}", self.ret_what),
                                    expr_span(e, hint), diags);
                            }
                        }
                        None => {
                            if self.ret != Ty::Unit && self.ret != Ty::Unknown {
                                diags.push(Diag::new("E3205",
                                    format!("{} must return {}, but this return gives no value",
                                        self.ret_what, ty_render(&self.ret)),
                                    hint.0, hint.1,
                                    format!("return a value of type {}", ty_render(&self.ret))));
                            }
                        }
                    }
                }
                Stmt::If { cond, then, els } => {
                    let t = self.expr(cond, env, hint, diags);
                    self.expect(&t, &Ty::Bool, "E3204", "this if condition",
                        expr_span(cond, hint), diags);
                    let mut then_env = env.clone();
                    self.stmts(then, &mut then_env, depth + 1, hint, diags);
                    let mut else_env = env.clone();
                    self.stmts(els, &mut else_env, depth + 1, hint, diags);
                }
                Stmt::While { cond, body } => {
                    let t = self.expr(cond, env, hint, diags);
                    self.expect(&t, &Ty::Bool, "E3204", "this while condition",
                        expr_span(cond, hint), diags);
                    let mut body_env = env.clone();
                    self.stmts(body, &mut body_env, depth + 1, hint, diags);
                }
                Stmt::Spawn { call, target, line, col } => {
                    // Task-call shape/legality is E1701/E1703; here the
                    // argument and delivery-target types are checked.
                    let mut result = Ty::Unknown;
                    if let Expr::Call(f, args, l, c) = call {
                        if let Expr::Ident(task_name, _, _) = &**f {
                            if let Some((params, ret)) = self.info.tasks.get(task_name).cloned() {
                                self.check_args_arity(task_name, &params, args, (*l, *c), env, hint, false, diags);
                                let mut sink = Vec::new();
                                result = self.info.ret_ty(&ret, false, &mut sink);
                            } else {
                                self.expr(call, env, hint, diags);
                            }
                        } else {
                            self.expr(call, env, hint, diags);
                        }
                    } else {
                        self.expr(call, env, hint, diags);
                    }
                    match target {
                        Some(Expr::Ident(name, _, _)) => {
                            match env.get(name).cloned() {
                                Some((want, _)) => self.expect(&result, &want, "E3201",
                                    &format!("the task result delivered into '{}'", name),
                                    (*line, *col), diags),
                                None => { env.insert(name.clone(), (result, depth)); }
                            }
                        }
                        Some(t @ Expr::Field(_, _)) => {
                            let want = self.expr(t, env, hint, diags);
                            // String/Int/Bool delivery mismatch is
                            // E1703 (concurrency checker); other types
                            // (F64, enum, optional) are checked here.
                            let plain = |t: &Ty| matches!(t, Ty::Int | Ty::Str | Ty::Bool | Ty::Unit);
                            if !(plain(&result) && plain(&want)) {
                                self.expect(&result, &want, "E3201",
                                    "the task result delivered into this field",
                                    (*line, *col), diags);
                            }
                        }
                        Some(other) => { self.expr(other, env, hint, diags); }
                        None => {}
                    }
                }
                Stmt::Arena { body, .. } | Stmt::Parallel { body, .. } => {
                    self.stmts(body, env, depth, hint, diags);
                }
                Stmt::WithTimeout { ms, body, line, col } => {
                    let t = self.expr(ms, env, hint, diags);
                    self.expect(&t, &Ty::Int, "E3201", "the withTimeout budget (milliseconds)",
                        (*line, *col), diags);
                    self.stmts(body, env, depth, hint, diags);
                }
            }
        }
    }

    pub(crate) fn ui(&self, nodes: &[UiNode], env: &Env, diags: &mut Vec<Diag>) {
        for node in nodes {
            let hint = (node.line, node.col);
            let mut row_env: Option<Env> = None;
            for (i, a) in node.args.iter().enumerate() {
                let got = self.expr(&a.expr, env, hint, diags);
                let span = expr_span(&a.expr, hint);
                match (node.kind.as_str(), a.name.as_deref()) {
                    // Row text(item) shape is E3107 (row checker).
                    ("text", None) if i == 0 && !matches!(&a.expr, Expr::Ident(n, _, _) if n == "item") => match &got {
                        Ty::Int | Ty::Float | Ty::Bool | Ty::Str | Ty::Dp | Ty::Unknown => {}
                        Ty::Named(n) if self.info.enums.contains_key(n) => {}
                        Ty::Opt(_) => self.expect(&got, &Ty::Str, "E3201", "this text value", span, diags),
                        Ty::Cap(_) => self.expect(&got, &Ty::Str, "E3201", "this text value", span, diags),
                        other => diags.push(Diag::new("E3201",
                            format!("text(...) renders a scalar, but this value has type {}", ty_render(other)),
                            span.0, span.1, "render a String/Int/Bool field, or a template over fields")),
                    },
                    (_, Some("label")) | (_, Some("hint")) | (_, Some("color"))
                    | (_, Some("color2")) | ("drawText", Some("text")) => {
                        self.expect(&got, &Ty::Str, "E3201",
                            &format!("the {} argument", a.name.as_deref().unwrap_or("")), span, diags);
                    }
                    (_, Some("size")) | (_, Some("height")) | (_, Some("width"))
                    | (_, Some("x")) | (_, Some("y")) | (_, Some("w")) | (_, Some("h"))
                    | (_, Some("cx")) | (_, Some("cy")) | (_, Some("r"))
                    | (_, Some("x1")) | (_, Some("y1")) | (_, Some("x2")) | (_, Some("y2")) => {
                        if !matches!(got, Ty::Int | Ty::Float | Ty::Dp | Ty::Unknown) {
                            self.expect(&got, &Ty::Int, "E3201",
                                &format!("the {} argument (a number)", a.name.as_deref().unwrap_or("")),
                                span, diags);
                        }
                    }
                    (_, Some("gradient")) | (_, Some("stroke")) => {
                        self.expect(&got, &Ty::Bool, "E3204",
                            &format!("the {} argument", a.name.as_deref().unwrap_or("")), span, diags);
                    }
                    ("textfield", Some("bind")) => {
                        if !matches!(&a.expr, Expr::Field(_, _)) {
                            diags.push(Diag::new("E3201",
                                "bind takes a String state field the field edits, e.g. bind = state.query".to_string(),
                                span.0, span.1, "write bind = state.<String field>"));
                        } else {
                            self.expect(&got, &Ty::Str, "E3201",
                                "the field bound to this text field", span, diags);
                        }
                    }
                    ("switch", Some("bind")) => {
                        self.expect(&got, &Ty::Bool, "E3201",
                            "the Bool field this switch shows (bind = state.<Bool> or item.<Bool>)", span, diags);
                    }
                    ("pad", Some("bind")) | ("hostui", Some("bind")) => {
                        self.expect(&got, &Ty::Str, "E3201",
                            "the String field this pad writes its pointer batch into (bind = state.<String>)", span, diags);
                    }
                    ("slider", Some("bind")) => {
                        self.expect(&got, &Ty::Float, "E3201",
                            "the F64 field this slider adjusts (bind = state.<F64>)", span, diags);
                    }
                    ("segmented", Some("bind")) | ("stepper", Some("bind")) => {
                        self.expect(&got, &Ty::Int, "E3201",
                            "the Int field this control writes (bind = state.<Int>)", span, diags);
                    }
                    (_, Some("background")) | (_, Some("bg")) | (_, Some("selectedColor"))
                    | (_, Some("selectedBackground")) | (_, Some("errorColor"))
                    | (_, Some("hintColor")) | (_, Some("options")) | (_, Some("error"))
                    | (_, Some("stickyColor")) | (_, Some("stickyBackground")) | (_, Some("windowBackground")) => {
                        self.expect(&got, &Ty::Str, "E3201",
                            &format!("the {} argument (a colour or text String)", a.name.as_deref().unwrap_or("")), span, diags);
                    }
                    (_, Some("selected")) | (_, Some("visible")) | (_, Some("haptic"))
                    | (_, Some("bold")) | (_, Some("header")) | (_, Some("sticky")) | (_, Some("hideWhenEmpty")) => {
                        self.expect(&got, &Ty::Bool, "E3204",
                            &format!("the {} argument", a.name.as_deref().unwrap_or("")), span, diags);
                    }
                    ("progress", Some("value")) | ("progress", Some("max"))
                    | ("stepper", Some("min")) | ("stepper", Some("max")) | ("stepper", Some("step"))
                    | (_, Some("radius")) | (_, Some("padding")) | (_, Some("elevation")) => {
                        if !matches!(got, Ty::Int | Ty::Float | Ty::Dp | Ty::Unknown) {
                            self.expect(&got, &Ty::Int, "E3201",
                                &format!("the {} argument (a number)", a.name.as_deref().unwrap_or("")), span, diags);
                        }
                    }
                    ("slider", Some("min")) | ("slider", Some("max"))
                    | ("extFrame", Some("slot")) | ("extFrame", Some("producer"))
                    | ("extFrame", Some("frameW")) | ("extFrame", Some("frameH"))
                    | ("extFrame", Some("crop")) | ("extFrame", Some("scanlines"))
                    | ("extFrame", Some("curvature")) | ("extFrame", Some("vignette")) => {
                        if !matches!(got, Ty::Int | Ty::Float | Ty::Unknown) {
                            self.expect(&got, &Ty::Float, "E3201",
                                &format!("the {} argument (a number)", a.name.as_deref().unwrap_or("")),
                                span, diags);
                        }
                    }
                    ("extFrame", Some("continuous")) => {
                        self.expect(&got, &Ty::Bool, "E3204",
                            "the continuous argument", span, diags);
                    }
                    ("list", None) if i == 0 => {
                        if let Ty::List(elem) = &got {
                            let mut e = env.clone();
                            e.insert("item".to_string(), ((**elem).clone(), 0));
                            e.insert("itemIndex".to_string(), (Ty::Int, 0));
                            row_env = Some(e);
                        }
                        // Non-list binding is E3107 (row checker).
                    }
                    _ => {}
                }
            }
            if !node.handler.is_empty() {
                let mut handler_env = env.clone();
                self.stmts(&node.handler, &mut handler_env, 0, hint, diags);
            }
            let child_env = row_env.as_ref().unwrap_or(env);
            self.ui(&node.children, child_env, diags);
        }
    }
}

pub(crate) fn type_diags(decls: &[Decl]) -> Vec<Diag> {
    let mut info = type_info(decls);
    let mut diags = Vec::new();
    let state_env = |info: &TypeInfo| -> Env {
        let mut env = Env::new();
        let ty = info.app_state.as_ref().map(|n| Ty::Named(n.clone())).unwrap_or(Ty::Unknown);
        env.insert("state".to_string(), (ty, 0));
        env
    };
    // Declaration-level: duplicate fields/params/variants, unknown
    // type names, and default-value types.
    for d in decls {
        match d {
            Decl::State { name, fields, .. } | Decl::Record { name, fields, .. } => {
                let mut seen = BTreeSet::new();
                for f in fields {
                    if !seen.insert(f.name.clone()) {
                        diags.push(Diag::new("E1302",
                            format!("field '{}' is declared twice in {}", f.name, name),
                            f.ty.line, f.ty.col, "rename one of them"));
                    }
                    let want = info.ty_of(&f.ty, true, &mut diags);
                    if let Some(default) = &f.default {
                        let ctx = TyCtx { info: &info, specialize: false, ret: Ty::Unit, ret_what: name.clone() };
                        let got = ctx.expr(default, &Env::new(), (f.ty.line, f.ty.col), &mut diags);
                        ctx.expect(&got, &want, "E3201",
                            &format!("the default of {}.{}", name, f.name),
                            (f.ty.line, f.ty.col), &mut diags);
                    }
                }
            }
            Decl::Enum { name, variants } => {
                let mut seen = BTreeSet::new();
                for v in variants {
                    if !seen.insert(v.clone()) {
                        diags.push(Diag::new("E1302",
                            format!("variant '{}' is declared twice in enum {}", v, name),
                            1, 1, "rename one of them"));
                    } else if let Some(owner) = info.variant_of.get(v) {
                        if owner != name {
                            diags.push(Diag::new("E1302",
                                format!("variant '{}' is declared by both {} and {} — a bare {} would be ambiguous", v, owner, name, v),
                                1, 1, "rename one variant so each bare name names one enum"));
                        }
                    }
                }
            }
            Decl::Fun { name, params, ret, type_params, .. } => {
                info.type_params = type_params.iter().cloned().collect();
                let mut seen = BTreeSet::new();
                for p in params {
                    if !seen.insert(p.name.clone()) {
                        diags.push(Diag::new("E1302",
                            format!("parameter '{}' is declared twice in {}", p.name, name),
                            p.ty.line, p.ty.col, "rename one of them"));
                    }
                    info.param_ty(p, true, &mut diags);
                }
                if let Some(ret) = ret { info.ty_of(ret, true, &mut diags); }
                info.type_params.clear();
            }
            Decl::Task { name, params, ret, .. }
            | Decl::Extern { name, params, ret, .. } => {
                let mut seen = BTreeSet::new();
                for p in params {
                    if !seen.insert(p.name.clone()) {
                        diags.push(Diag::new("E1302",
                            format!("parameter '{}' is declared twice in {}", p.name, name),
                            p.ty.line, p.ty.col, "rename one of them"));
                    }
                    let ty = info.param_ty(p, true, &mut diags);
                    if matches!(ty, Ty::List(_)) {
                        diags.push(Diag::new("E3201",
                            format!("List parameter '{}' of {} is not supported in this slice — lists live in state fields", p.name, name),
                            p.ty.line, p.ty.col,
                            "pass the state value (inout) and operate on its list field"));
                    }
                }
                if let Some(ret) = ret {
                    let ty = info.ty_of(ret, true, &mut diags);
                    if matches!(ty, Ty::List(_))
                        || matches!(&ty, Ty::Named(n) if info.states.contains_key(n)) {
                        diags.push(Diag::new("E3201",
                            format!("{} cannot return {} in this slice — return a scalar, String, enum, or record value", name, ty_render(&ty)),
                            ret.line, ret.col, "return a plain value; keep lists/state in state fields"));
                    }
                }
            }
            Decl::Screen { params, .. } => {
                for p in params { info.param_ty(p, true, &mut diags); }
            }
            _ => {}
        }
    }
    // Bodies: fun/task/handler/draw/background/widget.
    for d in decls {
        match d {
            Decl::Fun { name, params, ret, body, line, col, type_params, .. } => {
                info.type_params = type_params.iter().cloned().collect();
                let mut sink = Vec::new();
                let spec_check = info.generics.get(name).map(|(_, s)| *s).unwrap_or(false);
                let ctx = TyCtx { info: &info, specialize: spec_check, ret: info.ret_ty(ret, false, &mut sink),
                    ret_what: format!("fun {}", name) };
                let mut env = Env::new();
                for p in params {
                    let mut sink = Vec::new();
                    env.insert(p.name.clone(), (info.param_ty(p, false, &mut sink), 0));
                }
                ctx.stmts(body, &mut env, 0, (*line, *col), &mut diags);
                info.type_params.clear();
            }
            Decl::Task { name, params, ret, body, line, col } => {
                let mut sink = Vec::new();
                let ctx = TyCtx { info: &info, specialize: false, ret: info.ret_ty(ret, false, &mut sink),
                    ret_what: format!("task {}", name) };
                let mut env = Env::new();
                for p in params {
                    let mut sink = Vec::new();
                    env.insert(p.name.clone(), (info.param_ty(p, false, &mut sink), 0));
                }
                // `state` in a task is E1703; type it Unknown so the
                // designed error stands alone (labelled escape hatch).
                env.entry("state".to_string()).or_insert((Ty::Unknown, 0));
                ctx.stmts(body, &mut env, 0, (*line, *col), &mut diags);
            }
            Decl::Tick { body, line, col, .. } => {
                let ctx = TyCtx { info: &info, specialize: false, ret: Ty::Unit, ret_what: "this tick".into() };
                let mut env = state_env(&info);
                ctx.stmts(body, &mut env, 0, (*line, *col), &mut diags);
            }
            Decl::Background { body, line, col, .. } => {
                let ctx = TyCtx { info: &info, specialize: false, ret: Ty::Unit, ret_what: "background refresh".into() };
                let mut env = state_env(&info);
                ctx.stmts(body, &mut env, 0, (*line, *col), &mut diags);
            }
            Decl::Screen { params, body, line, col, .. } => {
                let ctx = TyCtx { info: &info, specialize: false, ret: Ty::Unit, ret_what: "this handler".into() };
                let mut env = Env::new();
                for p in params {
                    let mut sink = Vec::new();
                    env.insert(p.name.clone(), (info.param_ty(p, false, &mut sink), 0));
                }
                if !env.contains_key("state") {
                    let ty = info.app_state.as_ref().map(|n| Ty::Named(n.clone())).unwrap_or(Ty::Unknown);
                    env.insert("state".to_string(), (ty, 0));
                }
                let _ = (line, col);
                ctx.ui(body, &env, &mut diags);
            }
            Decl::Widget { body, .. } => {
                let ctx = TyCtx { info: &info, specialize: false, ret: Ty::Unit, ret_what: "this widget".into() };
                ctx.ui(body, &state_env(&info), &mut diags);
            }
            _ => {}
        }
    }
    diags
}
