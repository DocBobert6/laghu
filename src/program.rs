// program — part of the laghu compiler (module map in main.rs).
use crate::*;
use std::collections::{BTreeMap, BTreeSet};

// ---------- Phase 4 diagnostics: generics decls, cleartext, IME/a11y ----
pub(crate) fn phase4_diags(decls: &[Decl]) -> Vec<Diag> {
    let mut diags = Vec::new();
    let modes = generic_modes(decls);
    let allow_cleartext = decls.iter().any(|d| matches!(d, Decl::AllowCleartext { reason, .. } if !reason.trim().is_empty()));
    let mut theme_seen = false;
    let mut app_seen = false;
    let state_names: BTreeSet<&str> = decls.iter().filter_map(|d| match d {
        Decl::State { name, .. } => Some(name.as_str()), _ => None,
    }).collect();
    for d in decls {
        match d {
            Decl::Orientation { value, line, col }
                if !matches!(value.as_str(), "sensorLandscape" | "landscape" | "sensorPortrait" | "portrait") => {
                diags.push(Diag::new("E3907",
                    format!("orientation \"{value}\" is not a supported lock — use sensorLandscape, landscape, sensorPortrait, or portrait"),
                    *line, *col, "write orientation \"sensorLandscape\" for a landscape-only app"));
            }
            Decl::AllowCleartext { reason, line, col } if reason.trim().is_empty() => {
                diags.push(Diag::new("E3801",
                    "allowCleartext needs a reason — cleartext HTTP is refused by default, and the exception must say why in the source".to_string(),
                    *line, *col, "write allowCleartext \"local dev server only\" with the real reason"));
            }
            Decl::Fun { name, type_params, specialize, params, ret, line, col, .. } => {
                // onBack convention (slice 1.0): exactly
                // fun onBack(inout state: S), Unit. Anything else
                // named onBack would silently not be the Back
                // handler, so it is a compile error, not a no-op.
                if name == "onBack" || name == "onPause" {
                    let ok = ret.is_none() && params.len() == 1
                        && params[0].kind == ParamKind::Inout
                        && state_names.contains(params[0].ty.name.as_str());
                    if !ok {
                        diags.push(Diag::new("E3907",
                            format!("{name} must be fun {name}(inout state: S) with no return type: onBack is called when system Back reaches the navigation root (declaring it means Back is always consumed, never exits); onPause is called by Activity.onPause, facade queue drained between two calls, before the final persist"),
                            *line, *col, format!("write fun {name}(inout state: S) {{ ... }}, or rename the function")));
                    }
                }
                let mut seen = BTreeSet::new();
                for tp in type_params {
                    if !seen.insert(tp.clone()) {
                        diags.push(Diag::new("E3401",
                            format!("type parameter {} is declared twice on {}", tp, name),
                            *line, *col, "declare each type parameter once: fun name<T, U>(...)"));
                    }
                    let used = params.iter().any(|p| type_mentions(&p.ty, tp))
                        || ret.as_ref().map(|r| type_mentions(r, tp)).unwrap_or(false);
                    if !used {
                        diags.push(Diag::new("E3401",
                            format!("type parameter {} of {} appears in no parameter or return type — it can never be inferred at a call site", tp, name),
                            *line, *col, "use the type parameter in a parameter/return type, or drop it"));
                    }
                }
                // Generic collection parameters (0.28.2): List<T>
                // clones per element type under specialize-first, so
                // it is only E3402 in dictionary fallback. Set<T> /
                // Map<K, V> clone machinery is not built; those stay
                // E3402 in every mode, labelled.
                let dict_fallback = modes.get(name).map(|m| m.dictionary).unwrap_or(false);
                for prm in params {
                    let over_tp = prm.ty.args.iter().any(|a| type_params.contains(&a.name));
                    if !over_tp { continue; }
                    if matches!(prm.ty.name.as_str(), "Set" | "Map") {
                        diags.push(Diag::new("E3402",
                            format!("{} takes {} over a type parameter — generic Set/Map parameters are not built in this slice; specialize clones cover scalar/String/record payloads and List<T>", name, prm.ty.name),
                            *line, *col, "take the state value (inout) and operate on its Set/Map field, or use List<T>"));
                    } else if prm.ty.name == "List" && dict_fallback {
                        diags.push(Diag::new("E3402",
                            format!("{} takes List over a type parameter, but no concrete call site determines the element type — dictionary passing does not box a List; specialize-first clones need a known element type", name),
                            *line, *col, "call it with a concrete List<...> so it specializes by default, or mark it @specialize"));
                    }
                }
                if *specialize {
                    if let Some(mode) = modes.get(name) {
                        if mode.unknown_sites > 0 {
                            diags.push(Diag::new("E3403",
                                format!("@specialize {} is called with a type that is not known at the call site — clones need a concrete payload type per call", name),
                                *line, *col, "call it with concrete types, or drop @specialize so unknown sites use the dictionary fallback"));
                        }
                    }
                }
                if *specialize && type_params.is_empty() {
                    diags.push(Diag::new("E3401",
                        format!("@specialize on {} which has no type parameters — specialization clones a generic function per instantiation", name),
                        *line, *col, "add <T> type parameters, or drop @specialize"));
                }
            }
            Decl::State { name, fields, .. } => {
                for f in fields {
                    if matches!(f.ty.name.as_str(), "Result" | "Option") {
                        diags.push(Diag::new("E3503",
                            format!("state field '{}.{}' is {} — Result/Option are computation values in this slice, not yet serializable state", name, f.name, f.ty.name),
                            f.ty.line, f.ty.col,
                            "store the plain value plus a status/error String field; keep Result/Option in locals and returns"));
                    }
                }
            }
            Decl::App { package, version_name, version_code, line, col, .. } => {
                if app_seen {
                    diags.push(Diag::new("E3904",
                        "app is declared twice: one identity (label/package/version) per app".to_string(),
                        *line, *col, "keep one app declaration"));
                }
                app_seen = true;
                if let Some(pkg) = package {
                    let ok = pkg.contains('.') && pkg.split('.').all(|seg| {
                        !seg.is_empty()
                            && seg.chars().next().map(|c| c.is_ascii_lowercase()).unwrap_or(false)
                            && seg.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
                    });
                    if !ok {
                        diags.push(Diag::new("E3904",
                            format!("package \"{}\" is not a valid Android application id (dotted lowercase segments, each starting with a letter)", pkg),
                            *line, *col, "write package \"app.example.myapp\""));
                    }
                }
                if let Some(v) = version_name {
                    if v.trim().is_empty() {
                        diags.push(Diag::new("E3904", "app version must not be empty".to_string(),
                            *line, *col, "write version \"1.0.0\""));
                    }
                }
                if let Some(c) = version_code {
                    if *c < 1 || *c > 2100000000 {
                        diags.push(Diag::new("E3904",
                            format!("app version code {} is out of range (1..2100000000)", c),
                            *line, *col, "write code 1 and increment per release"));
                    }
                }
            }
            Decl::Theme { name, line, col } => {
                if theme_seen {
                    diags.push(Diag::new("E3903",
                        "theme is declared twice: one preset per app, so the generated host has one styling source".to_string(),
                        *line, *col, "keep one theme declaration"));
                }
                theme_seen = true;
                if name != "material" {
                    diags.push(Diag::new("E3903",
                        format!("theme = \"{}\" is not a preset the host can honour (presets: material)", name),
                        *line, *col, "write theme = \"material\", or drop the declaration for the default host styling"));
                }
            }
            Decl::Import { path, line, col } => {
                // Resolved by the file loader; reaching check_program with
                // an import means check_source (no base directory).
                let _ = (path, line, col);
            }
            _ => {}
        }
    }
    // Cleartext scan: http:// string literals anywhere (E3801).
    fn scan_expr(e: &Expr, allow: bool, diags: &mut Vec<Diag>) {
        match e {
            Expr::Str(t) => {
                if !allow && t.contains("http://") {
                    diags.push(Diag::new("E3801",
                        "cleartext http:// URL in source — Laghu refuses cleartext traffic by default (manifest usesCleartextTraffic=false)".to_string(),
                        1, 1, "use https://, or declare allowCleartext \"reason\" if this is a local/dev endpoint"));
                }
            }
            Expr::Field(b, _) | Expr::Index(b, _) | Expr::Unary(_, b) => scan_expr(b, allow, diags),
            Expr::Binary(a, _, b) => { scan_expr(a, allow, diags); scan_expr(b, allow, diags); }
            Expr::Call(f, args, _, _) => { scan_expr(f, allow, diags); for a in args { scan_expr(&a.expr, allow, diags); } }
            Expr::List(items) => for i in items { scan_expr(i, allow, diags); },
            Expr::When { subject, branches, .. } => {
                scan_expr(subject, allow, diags);
                for (_, body, _, _) in branches { scan_stmts(body, allow, diags); }
            }
            _ => {}
        }
    }
    fn scan_stmts(stmts: &[Stmt], allow: bool, diags: &mut Vec<Diag>) {
        for st in stmts {
            match st {
                Stmt::Val(_, _, e) | Stmt::Expr(e) => scan_expr(e, allow, diags),
                Stmt::Assign(a, b) => { scan_expr(a, allow, diags); scan_expr(b, allow, diags); }
                Stmt::Return(Some(e)) => scan_expr(e, allow, diags),
                Stmt::If { cond, then, els } => { scan_expr(cond, allow, diags); scan_stmts(then, allow, diags); scan_stmts(els, allow, diags); }
                Stmt::While { cond, body } => { scan_expr(cond, allow, diags); scan_stmts(body, allow, diags); }
                Stmt::Arena { body, .. } | Stmt::Parallel { body, .. } | Stmt::WithTimeout { body, .. } => scan_stmts(body, allow, diags),
                Stmt::Spawn { call, target, .. } => { scan_expr(call, allow, diags); if let Some(t) = target { scan_expr(t, allow, diags); } }
                Stmt::Return(None) => {}
            }
        }
    }
    fn scan_ui(nodes: &[UiNode], allow: bool, diags: &mut Vec<Diag>) {
        for n in nodes {
            for a in &n.args { scan_expr(&a.expr, allow, diags); }
            scan_stmts(&n.handler, allow, diags);
            scan_ui(&n.children, allow, diags);
        }
    }
    for d in decls {
        match d {
            Decl::Fun { body, .. } | Decl::Task { body, .. } | Decl::Background { body, .. } | Decl::Tick { body, .. } => scan_stmts(body, allow_cleartext, &mut diags),
            Decl::Screen { body, .. } | Decl::Widget { body, .. } => scan_ui(body, allow_cleartext, &mut diags),
            _ => {}
        }
    }
    // IME/text + accessibility depth (4.4): argument vocabularies.
    fn ui_diags(nodes: &[UiNode], focus_orders: &mut BTreeSet<i64>, diags: &mut Vec<Diag>) {
        for n in nodes {
            for a in &n.args {
                let (Some(arg), Expr::Str(v)) = (&a.name, &a.expr) else { continue };
                let vocab: Option<(&str, &[&str])> = match (n.kind.as_str(), arg.as_str()) {
                    ("textfield", "inputType") => Some(("E3901", &["text", "email", "password", "number", "phone", "url", "multiline"][..])),
                    ("textfield", "autofill") => Some(("E3901", &["email", "username", "password", "name", "phone", "address", "none"][..])),
                    ("textfield", "imeAction") => Some(("E3901", &["done", "search", "next", "send", "go"][..])),
                    (_, "liveRegion") => Some(("E3901", &["polite", "assertive", "none"][..])),
                    _ => None,
                };
                if let Some((code, words)) = vocab {
                    if !words.contains(&v.as_str()) {
                        diags.push(Diag::new(code,
                            format!("{} {}=\"{}\" is not a value the host can honour (values: {})", n.kind, arg, v, words.join(", ")),
                            n.line, n.col, format!("use one of: {}", words.join(", "))));
                    }
                }
                if arg == "customAction" && n.kind != "button" {
                    diags.push(Diag::new("E3902",
                        format!("customAction on {} — a custom accessibility action needs an activatable element; only button carries one in this slice", n.kind),
                        n.line, n.col, "put customAction = \"Label\" on a button"));
                }
            }
            for a in &n.args {
                if a.name.as_deref() == Some("focusOrder") {
                    match &a.expr {
                        Expr::Int(v) => {
                            if !focus_orders.insert(*v) {
                                diags.push(Diag::new("E3902",
                                    format!("focusOrder {} is used twice — TalkBack traversal order must be unambiguous", v),
                                    n.line, n.col, "give each focusOrder a distinct number"));
                            }
                        }
                        _ => diags.push(Diag::new("E3902",
                            "focusOrder takes an integer traversal rank".to_string(),
                            n.line, n.col, "write focusOrder = 1")),
                    }
                }
            }
            ui_diags(&n.children, focus_orders, diags);
        }
    }
    let mut focus_orders = BTreeSet::new();
    for d in decls {
        if let Decl::Screen { body, .. } = d { ui_diags(body, &mut focus_orders, &mut diags); }
    }
    diags
}

pub(crate) fn type_mentions(ty: &TypeExpr, name: &str) -> bool {
    ty.name == name || ty.args.iter().any(|a| type_mentions(a, name))
}

/// Phase 4.5 security audit surface: exported components, permissions,
/// cleartext posture — printed by check/build, embedded for Lab.
pub(crate) fn security_report(prog: &Program) -> String {
    let gen = match Gen::new(prog) { Ok(g) => g, Err(_) => return "security: no screen".into() };
    let manifest = gen_manifest(&gen);
    let mut exported: Vec<String> = Vec::new();
    for line in manifest.lines() {
        if line.contains("android:exported=\"true\"") {
            if let Some(start) = line.find("android:name=\"") {
                let rest = &line[start + 14..];
                if let Some(end) = rest.find('"') { exported.push(rest[..end].to_string()); }
            }
        }
    }
    let mut perms: Vec<String> = Vec::new();
    for line in manifest.lines() {
        if line.contains("<uses-permission") {
            if let Some(start) = line.find("android:name=\"") {
                let rest = &line[start + 14..];
                if let Some(end) = rest.find('"') { perms.push(rest[..end].to_string()); }
            }
        }
    }
    let cleartext = if prog.decls.iter().any(|d| matches!(d, Decl::AllowCleartext { .. })) {
        "allowed-declared"
    } else { "refused" };
    format!("security exported=[{}] exportedCount={} permissions=[{}] permissionCount={} cleartext={} usesCleartextTraffic={}",
        exported.join(","), exported.len(), perms.join(","), perms.len(), cleartext,
        if cleartext == "refused" { "false" } else { "true" })
}

/// Phase 4.3 module loader: resolve imports recursively relative to the
/// importing file, vendored deps under vendor/ counted transitively,
/// private decls of imported files are not visible to the importer
/// (E3702), cycles E3701, missing files E3703.
/// Declared vendored cap (budget vendoredCapKb) + line/col, if any.
pub(crate) fn vendored_cap(prog: &Program) -> Option<(i64, usize, usize)> {
    prog.decls.iter().find_map(|d| match d {
        Decl::Budget { vendored_cap_kb: Some(n), line, col, .. } => Some((*n, *line, *col)),
        _ => None,
    })
}
pub(crate) fn vendored_cap_diag(prog: &Program) -> Option<Diag> {
    let (cap_kb, line, col) = vendored_cap(prog)?;
    let cap_bytes = cap_kb.saturating_mul(1024);
    if (prog.vendored_bytes as i64) > cap_bytes {
        Some(Diag::new("E2404",
            format!("vendored source is {} bytes, over the declared budget vendoredCapKb = {} ({} bytes) — vendored deps are cold-build input, and the cap is how the energy/size budget bounds them", prog.vendored_bytes, cap_kb, cap_bytes),
            line, col,
            format!("raise vendoredCapKb to at least {} deliberately, or trim the vendor/ dependency", prog.vendored_bytes.div_ceil(1024))))
    } else { None }
}
/// One-line vendored verdict for check/build/build.sh (0.24.0).
pub(crate) fn vendored_verdict(prog: &Program) -> String {
    match vendored_cap(prog) {
        Some((cap_kb, _, _)) => format!("vendored: verdict={} vendoredBytes={} vendoredCapKb={} capBytes={}",
            if (prog.vendored_bytes as i64) <= cap_kb.saturating_mul(1024) { "PASS" } else { "FAIL" },
            prog.vendored_bytes, cap_kb, cap_kb.saturating_mul(1024)),
        None => format!("vendored: verdict=none-declared vendoredBytes={} vendoredCapKb=none", prog.vendored_bytes),
    }
}

pub(crate) fn load_program_file(file: &str) -> Result<(String, Program), Vec<Diag>> {
    fn load(path: &std::path::Path, stack: &mut Vec<std::path::PathBuf>,
            seen: &mut BTreeSet<std::path::PathBuf>, out: &mut Vec<Decl>,
            report: &mut Vec<String>, private_names: &mut BTreeSet<String>,
            is_root: bool, total_bytes: &mut usize, vendored_bytes: &mut usize) -> Result<(), Vec<Diag>> {
        let canon = path.canonicalize().map_err(|e| vec![Diag::new("E3703",
            format!("import \"{}\" cannot be read: {}", path.display(), e), 1, 1,
            "check the import path — imports are relative to the importing file; vendored deps live under vendor/")])?;
        if stack.contains(&canon) {
            return Err(vec![Diag::new("E3701",
                format!("import cycle through {} — modules form a DAG so cold builds stay bounded and order-independent", canon.display()),
                1, 1, "break the cycle: move the shared declarations into a third module both import")]);
        }
        if !seen.insert(canon.clone()) { return Ok(()); }
        let src = std::fs::read_to_string(&canon).map_err(|e| vec![Diag::new("E3703",
            format!("cannot read {}: {}", canon.display(), e), 1, 1, "check the file exists")])?;
        *total_bytes += src.len();
        let toks = lex(&src).map_err(|d| vec![d])?;
        let mut parser = Parser { toks, pos: 0 };
        let decls = parser.parse_program().map_err(|d| vec![d])?;
        let vendored = canon.components().any(|c| c.as_os_str() == "vendor");
        if vendored { *vendored_bytes += src.len(); }
        report.push(format!("module {} bytes={} vendored={} root={}",
            canon.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
            src.len(), vendored, is_root));
        stack.push(canon.clone());
        let dir = canon.parent().map(|d| d.to_path_buf()).unwrap_or_default();
        for d in &decls {
            if let Decl::Import { path: imp, .. } = d {
                load(&dir.join(imp), stack, seen, out, report, private_names, false, total_bytes, vendored_bytes)?;
            }
        }
        stack.pop();
        for d in decls {
            match &d {
                Decl::Import { .. } => {}
                Decl::Fun { name, private: true, .. } | Decl::Record { name, private: true, .. } if !is_root => {
                    private_names.insert(name.clone());
                    out.push(d);
                }
                _ => out.push(d),
            }
        }
        Ok(())
    }
    let mut decls: Vec<Decl> = Vec::new();
    let mut report: Vec<String> = Vec::new();
    let mut private_names: BTreeSet<String> = BTreeSet::new();
    let mut total_bytes = 0usize;
    let mut vendored_bytes = 0usize;
    // Root decls first for private-access checking: load imports into a
    // separate list by loading root last is complex; instead record how
    // many decls the root contributes by loading with is_root and
    // checking references from root decls below via source scan.
    let root_src = std::fs::read_to_string(file).map_err(|e| vec![Diag::new("E0000",
        format!("cannot read {}: {}", file, e), 1, 1, "check the file exists")])?;
    load(std::path::Path::new(file), &mut Vec::new(), &mut BTreeSet::new(),
         &mut decls, &mut report, &mut private_names, true, &mut total_bytes, &mut vendored_bytes)?;
    // Private access: root source referencing an imported private name.
    if !private_names.is_empty() {
        let mut diags = Vec::new();
        for name in &private_names {
            let referenced = root_src.split(|c: char| !c.is_alphanumeric() && c != '_')
                .any(|w| w == name);
            // The private decl itself is not in root source; a reference
            // there is an access from outside its module.
            if referenced {
                diags.push(Diag::new("E3702",
                    format!("'{}' is private to its module — visibility is how a module keeps its internals changeable", name),
                    1, 1, "call the module's pub declarations, or make the declaration pub if it is part of the module surface"));
            }
        }
        if !diags.is_empty() { return Err(diags); }
    }
    let vendored_count = report.iter().filter(|r| r.contains("vendored=true")).count();
    report.push(format!("modules files={} vendored={} totalBytes={} (vendored-source deps; transitive count, cold-build input)",
        report.len(), vendored_count, total_bytes));
    let mut prog = check_program(decls)?;
    prog.source_bytes = total_bytes;
    prog.vendored_bytes = vendored_bytes;
    // Vendored budget cap (0.24.0): transitive vendor/ bytes over the
    // declared cap are a checker error (E2404), not a build warning —
    // vendored source is cold-build input the budget must bound.
    if let Some(d) = vendored_cap_diag(&prog) { return Err(vec![d]); }
    prog.modules = report;
    Ok((root_src, prog))
}

pub(crate) fn check_program(decls: Vec<Decl>) -> Result<Program, Vec<Diag>> {
    let mut diags: Vec<Diag> = Vec::new();
    let mut states: BTreeMap<String, &Vec<Field>> = BTreeMap::new();
    let mut enums: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut records: BTreeMap<String, &Vec<Field>> = BTreeMap::new();
    let mut funs: BTreeMap<String, (Vec<Param>, bool, usize, usize)> = BTreeMap::new();
    let mut tasks: BTreeMap<String, (Vec<Param>, Option<TypeExpr>, usize, usize)> = BTreeMap::new();
    let mut externs: BTreeMap<String, (Vec<Param>, Option<TypeExpr>, Vec<String>, Option<String>, usize, usize)> = BTreeMap::new();
    let mut facades: BTreeMap<String, (Vec<Param>, Option<TypeExpr>, Option<String>, Vec<String>, Option<String>, usize, usize)> = BTreeMap::new();
    for d in &decls {
        match d {
            Decl::State { name, fields, .. } => { states.insert(name.clone(), fields); }
            Decl::Record { name, fields, .. } => { records.insert(name.clone(), fields); }
            Decl::Enum { name, variants } => { enums.insert(name.clone(), variants.clone()); }
            Decl::Fun { name, params, draw, line, col, .. } => {
                if funs.insert(name.clone(), (params.clone(), *draw, *line, *col)).is_some() {
                    diags.push(Diag::new("E1302", format!("'{}' is declared twice", name), *line, *col, "rename one of them"));
                }
            }
            Decl::Task { name, params, ret, line, col, .. } => {
                if tasks.insert(name.clone(), (params.clone(), ret.clone(), *line, *col)).is_some() {
                    diags.push(Diag::new("E1302", format!("task '{}' is declared twice", name), *line, *col, "rename one of them"));
                }
            }
            Decl::Extern { name, params, ret, declared_effects, source, line, col } => {
                if externs.insert(name.clone(), (params.clone(), ret.clone(), declared_effects.clone(), source.clone(), *line, *col)).is_some() {
                    diags.push(Diag::new("E1302", format!("extern '{}' is declared twice", name), *line, *col, "rename one of them"));
                }
            }
            Decl::Facade { name, params, ret, into, declared_effects, permission, requires: _, line, col } => {
                if facades.insert(name.clone(), (params.clone(), ret.clone(), into.clone(), declared_effects.clone(), permission.clone(), *line, *col)).is_some() {
                    diags.push(Diag::new("E2301", format!("facade '{}' is declared twice — the generated dispatch table would have two host slots for one name", name), *line, *col, "rename one of them; one facade declaration per host intrinsic"));
                }
            }
            Decl::Screen { .. } | Decl::Background { .. } | Decl::Tick { .. } | Decl::Widget { .. } | Decl::App { .. }
            | Decl::Budget { .. } | Decl::Notification { .. } | Decl::WakeLock { .. }
            | Decl::ShareTarget { .. } | Decl::DeepLink { .. } | Decl::Channel { .. }
            | Decl::Pool { .. } | Decl::Import { .. } | Decl::Module { .. } | Decl::AllowCleartext { .. }
            | Decl::Theme { .. } | Decl::Orientation { .. } | Decl::Fullscreen { .. } | Decl::Font { .. } | Decl::Contrast { .. } | Decl::Event { .. } | Decl::Brain { .. } => {}
        }
    }

    // Pillar 3: state must be a serializable value — no hidden references.
    fn serializable(ty: &TypeExpr, states: &BTreeMap<String, &Vec<Field>>, enums: &BTreeMap<String, Vec<String>>, _records: &BTreeMap<String, &Vec<Field>>) -> bool {
        if ty.is_fn { return false; }
        match ty.name.as_str() {
            "Int" | "Int32" | "UInt32" | "Byte" | "F32" | "F64" | "Bool" | "Char" | "String" => true,
            // Collections (0.6.0): List<String>, List<Int>, List<Record>
            // are the persistent-vector element types. Anything else is
            // rejected below with E3101 naming the supported shapes.
            "List" | "Map" | "Set" => true, // element shape checked as E3101 below
            other => enums.contains_key(other) || states.contains_key(other),
        }
    }
    for d in &decls {
        if let Decl::State { name, fields, .. } = d {
            for f in fields {
                if f.ty.name == "Handle" {
                    diags.push(Diag::new("E1803",
                        format!("state field '{}.{}' is a Handle — a generational handle is a runtime pool reference with a generation counter; persisting it would resurrect a stale slot after process death", name, f.name),
                        f.ty.line, f.ty.col,
                        "keep handles in locals; if the identity must survive, store a plain serializable id (Int/String) in state and re-alloc the handle on restore"));
                } else if !serializable(&f.ty, &states, &enums, &records) {
                    diags.push(Diag::new("E3001",
                        format!("state field '{}.{}' has type '{}', which cannot be saved and restored — state must be a plain serializable value, or rotation and process death will lose it", name, f.name, f.ty.name),
                        f.ty.line, f.ty.col,
                        "store plain data (numbers, strings, lists, enums) in state; keep framework objects and callbacks outside state"));
                }
            }
        }
    }

    // Collection shapes (0.6.0): designed errors, not C compile failures.
    for d in &decls {
        match d {
            Decl::Record { name, fields, .. } => {
                for f in fields {
                    if !matches!(f.ty.name.as_str(), "Int" | "Int32" | "UInt32" | "Byte" | "F32" | "F64" | "Bool" | "String") {
                        diags.push(Diag::new("E3103",
                            format!("record field '{}.{}' has type '{}' — record elements of a list may hold only plain scalar/string fields in this slice, or they cannot be shared copy-on-write and serialized as values", name, f.name, f.ty.name),
                            f.ty.line, f.ty.col,
                            "use Int, F64, Bool, or String record fields; nest collections in state, not in records"));
                    }
                }
            }
            Decl::State { name, fields, .. } => {
                for f in fields {
                    if f.ty.name == "Set" && !(f.ty.args.len() == 1
                        && matches!(f.ty.args[0].name.as_str(), "String" | "Int")) {
                        diags.push(Diag::new("E3101",
                            format!("state field '{}.{}' is Set<{}> — implemented sets are Set<String> and Set<Int> (persistent-vector elements, structural sharing, serializable); other element shapes are not implemented in this slice", name, f.name,
                                f.ty.args.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ")),
                            f.ty.line, f.ty.col, "use Set<String> or Set<Int>"));
                    } else if f.ty.name == "Map" && !(f.ty.args.len() == 2
                        && f.ty.args[0].name == "String"
                        && matches!(f.ty.args[1].name.as_str(), "Int" | "String")) {
                        diags.push(Diag::new("E3101",
                            format!("state field '{}.{}' is Map<{}> — implemented maps are Map<String, Int> and Map<String, String> (persistent-vector entries, structural sharing, serializable); other key/value shapes are not implemented in this slice", name, f.name,
                                f.ty.args.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ")),
                            f.ty.line, f.ty.col, "use Map<String, Int> or Map<String, String>"));
                    } else if f.ty.name == "List" && !(f.ty.args.len() == 1 && (matches!(f.ty.args[0].name.as_str(), "String" | "Int") || records.contains_key(&f.ty.args[0].name))) {
                        diags.push(Diag::new("E3101",
                            format!("state field '{}.{}' has an unsupported list element type — lists hold String, Int, or a declared record, so snapshots can share structure instead of deep-copying", name, f.name),
                            f.ty.line, f.ty.col, "declare a record type for structured elements, e.g. record Item { id: Int, title: String, value: Int }"));
                    }
                }
            }
            _ => {}
        }
    }
    // Collection misuse + Phase 1.2 ops/row templates: designed
    // errors E3102/E3104/E3105/E3106/E3107, not C compile failures.
    diags.extend(collection_diags(&decls));
    diags.extend(library_diags(&decls));
    // Expression typing (Phase 1.3): E3201-E3208 + unknown names.
    diags.extend(type_diags(&decls));
    diags.extend(phase4_diags(&decls));
    // 0.30.0 UI slice: parallax/scene, measured text, font roles,
    // event-into-state, sheet/dialog/switch, contrast (E4001-E4008).
    diags.extend(ui030_diags(&decls));
    // Brain/library mode (0.30.2): one brain, no UI surfaces.
    {
        let brains: Vec<(usize,usize)> = decls.iter().filter_map(|d| match d { Decl::Brain{line,col} => Some((*line,*col)), _=>None }).collect();
        if brains.len() > 1 { diags.push(Diag::new("E4010","brain is declared twice — one bridge surface per library".to_string(),brains[1].0,brains[1].1,"keep one brain declaration".to_string())); }
        if !brains.is_empty() {
            if states.is_empty() { diags.push(Diag::new("E4010","brain mode needs a state declaration — the bridge setters/getters are generated from it".to_string(),brains[0].0,brains[0].1,"declare state S { ... } beside brain".to_string())); }
            for d in &decls { match d {
                Decl::Screen{name,line,col,..} => diags.push(Diag::new("E4010",format!("screen '{}' in brain mode — brain is a library with no dummy screen; the host owns UI",name),*line,*col,"remove the screen, or drop brain for an app".to_string())),
                Decl::Widget{name,line,col,..} => diags.push(Diag::new("E4010",format!("widget '{}' in brain mode — widgets need an app host",name),*line,*col,"remove the widget, or drop brain".to_string())),
                Decl::Background{line,col,..}|Decl::Tick{line,col,..} => diags.push(Diag::new("E4010","background/tick in brain mode — scheduling belongs to the host app".to_string(),*line,*col,"let the host schedule exposed funs".to_string())),
                _=>{}
            } }
        }
    }

    // Facade extension points (Phase 1.5): a host intrinsic declared in
    // .laghu — name/signature/effects/permission — with a generated
    // pending-queue bridge, host dispatch table, and LaghuFacade stub
    // slot. Declaration validity is E2301 (duplicate/colliding name,
    // unknown or un-declarable effect, malformed permission, non-plain
    // signature); the result-delivery field is E2303 (missing, or its
    // type does not match the return type). Call contexts are E2302
    // below (draw/widget/background/task). The compiler adds the
    // `facade` marker effect to every facade and its callers, so the
    // effect table and context checks see the crossing transitively.
    {
        // App-state fields the `into` clause delivers into: the first
        // screen's state type (codegen's choice), else first state.
        let app_fields: Option<&Vec<Field>> = decls.iter().find_map(|d| match d {
            Decl::Screen { params, .. } => params.iter()
                .find(|p| states.contains_key(&p.ty.name))
                .map(|p| states[p.ty.name.as_str()]),
            _ => None,
        }).or_else(|| states.values().next().copied());
        for d in &decls {
            let Decl::Facade { name, params, ret, into, declared_effects, permission, requires, line, col } = d else { continue };
            if funs.contains_key(name) || tasks.contains_key(name) || externs.contains_key(name)
                || records.contains_key(name) || states.contains_key(name) || enums.contains_key(name)
                || builtin_effects(name).is_some()
                || decls.iter().any(|x| matches!(x, Decl::Screen { name: n, .. } if n == name)) {
                diags.push(Diag::new("E2301",
                    format!("facade '{}' collides with an existing declaration or compiler intrinsic of the same name — calls to it would be ambiguous between the Laghu value and the host slot", name),
                    *line, *col, "rename the facade so its name names only the host intrinsic"));
            }
            for eff in declared_effects {
                if !matches!(eff.as_str(), "io" | "wakesRadio" | "gps" | "notifies" | "wakeLock" | "allocate") {
                    diags.push(Diag::new("E2301",
                        format!("facade '{}' declares effect '{}', which a facade may not declare in this slice — declarable effects are io, wakesRadio, gps, notifies, wakeLock, allocate (the compiler adds the facade marker itself; block/polling would run on the UI thread that dispatches the host slot, and async/ffi/background are structural, not platform effects)", name, eff),
                        *line, *col, "declare only the platform effects the host slot performs, e.g. effects [io]"));
                }
            }
            {
                let mut seen = BTreeSet::new();
                for eff in declared_effects {
                    if !seen.insert(eff.clone()) {
                        diags.push(Diag::new("E2301",
                            format!("facade '{}' declares effect '{}' twice — the effect contract is a set, and a repeat hides which line a reviewer should check", name, eff),
                            *line, *col, "list each effect once"));
                    }
                }
            }
            if let Some(perm) = permission {
                let suffix = perm.strip_prefix("android.permission.");
                let well_formed = suffix.map(|x| !x.is_empty()
                    && x.chars().next().map(|c| c.is_ascii_uppercase()).unwrap_or(false)
                    && x.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_'))
                    .unwrap_or(false);
                if !well_formed {
                    diags.push(Diag::new("E2301",
                        format!("facade '{}' permission \"{}\" is not an Android permission name — it is generated into the manifest verbatim, so a malformed name would request nothing and fail silently on device", name, perm),
                        *line, *col, "write permission \"android.permission.VIBRATE\" (android.permission. plus an UPPER_SNAKE name)"));
                }
            }
            if params.len() > 4 {
                diags.push(Diag::new("E2301",
                    format!("facade '{}' takes {} parameters — the pending-queue bridge carries at most 4 plain arguments in this slice", name, params.len()),
                    *line, *col, "pass at most 4 plain values; bundle the rest into a state field the handler sets first"));
            }
            {
                let mut seen = BTreeSet::new();
                for prm in params {
                    if !seen.insert(prm.name.clone()) {
                        diags.push(Diag::new("E2301",
                            format!("facade '{}' parameter '{}' is declared twice — the generated host slot signature would not compile", name, prm.name),
                            prm.ty.line, prm.ty.col, "rename one parameter"));
                    }
                    let is_record = records.contains_key(&prm.ty.name);
                    if prm.kind != ParamKind::Normal || prm.ty.optional || !prm.ty.args.is_empty()
                        || !(matches!(prm.ty.name.as_str(), "Int" | "String" | "Bool" | "F64") || is_record) {
                        diags.push(Diag::new("E2301",
                            format!("facade '{}' parameter '{}' has type '{}' — the pending-queue bridge carries plain Int/String/Bool/F64 values or a typed record of them (0.30.0, flattened in declared order); state, capabilities, lists, and optionals have no queue representation", name, prm.name, prm.ty.name),
                            prm.ty.line, prm.ty.col, "pass plain values or a declared record; keep state/capabilities on the Laghu side of the crossing"));
                    }
                    if is_record {
                        for rf in records[prm.ty.name.as_str()] {
                            if rf.ty.optional || !rf.ty.args.is_empty()
                                || !matches!(rf.ty.name.as_str(), "Int" | "String" | "Bool" | "F64") {
                                diags.push(Diag::new("E4006",
                                    format!("facade '{}' typed record parameter '{}.{}' is {} — typed seam records flatten to plain Int/String/Bool/F64 queue fields, so a required field can never be silently omitted or mistyped (the PLAY-without-resumeMs defect)", name, prm.ty.name, rf.name, rf.ty.name),
                                    rf.ty.line, rf.ty.col, "use plain scalar/String record fields"));
                            }
                        }
                    }
                }
            }
            {
                // Typed seams (0.30.0): flattened queue width is the
                // real bound; required state is checked by name+type.
                let flat: usize = params.iter().map(|prm| records.get(&prm.ty.name)
                    .map(|rfs| rfs.len()).unwrap_or(1)).sum();
                if flat > 8 {
                    diags.push(Diag::new("E4006",
                        format!("facade '{}' flattens to {} queue fields — the pending-queue bridge carries at most 8 typed fields in this slice", name, flat),
                        *line, *col, "split the command record, or carry the rest in a requires state field"));
                }
                let mut seen_req = BTreeSet::new();
                for req in requires {
                    if !seen_req.insert(req.clone()) {
                        diags.push(Diag::new("E4006",
                            format!("facade '{}' requires state.{} twice", name, req), *line, *col,
                            "list each required state field once"));
                    }
                    match app_fields.and_then(|fs| fs.iter().find(|f| &f.name == req)) {
                        None => diags.push(Diag::new("E4006",
                            format!("facade '{}' requires state.{}, but the app state has no such field — a command's required state is checked at compile time, not discovered missing on device", name, req),
                            *line, *col, format!("add {} to the state declaration (plain Int/String/Bool/F64), or drop the requires clause", req))),
                        Some(f) if f.ty.optional || !f.ty.args.is_empty()
                            || !matches!(f.ty.name.as_str(), "Int" | "String" | "Bool" | "F64") => {
                            diags.push(Diag::new("E4006",
                                format!("facade '{}' requires state.{} of type {} — required state crosses as a plain Int/String/Bool/F64 value beside the typed command", name, req, type_render(&f.ty)),
                                *line, *col, "require a plain scalar/String state field"));
                        }
                        _ => {}
                    }
                }
            }
            let ret_name = ret.as_ref().map(|r| r.name.as_str());
            if let Some(r) = ret {
                if r.optional || !r.args.is_empty()
                    || !(matches!(r.name.as_str(), "Int" | "String" | "Bool" | "F64" | "Unit")
                         || records.contains_key(&r.name)) {
                    diags.push(Diag::new("E2301",
                        format!("facade '{}' returns '{}' — a facade result is delivered into state by the generated host: a String/Int/Bool/F64 into its field, or a typed record (0.30.0) flattened into into<Field> fields (Unit means no result)", name, r.name),
                        r.line, r.col, "return String, Int, Bool, F64, a declared record, or declare no return type for a fire-and-forget facade"));
                }
                if let Some(rfs) = records.get(&r.name) {
                    for rf in *rfs {
                        if rf.ty.optional || !rf.ty.args.is_empty()
                            || !matches!(rf.ty.name.as_str(), "Int" | "String" | "Bool" | "F64") {
                            diags.push(Diag::new("E4006",
                                format!("facade '{}' typed result record field '{}.{}' is {} — result records flatten to plain state fields", name, r.name, rf.name, rf.ty.name),
                                rf.ty.line, rf.ty.col, "use plain scalar/String record fields"));
                        }
                    }
                }
            }
            // Result delivery field (E2303): a value-returning facade
            // must name where the host delivers; a Unit facade must not.
            match (ret_name, into) {
                (Some("Unit") | None, Some(field)) => {
                    diags.push(Diag::new("E2303",
                        format!("facade '{}' returns no value but declares into {} — there is nothing for the host to deliver into that field", name, field),
                        *line, *col, "drop the into clause, or give the facade a String/Int/Bool/F64 return type"));
                }
                (Some(_), None) => {
                    diags.push(Diag::new("E2303",
                        format!("facade '{}' returns a value but names no delivery field — the call queues the host request and returns a placeholder, so without into <field> the real result would have nowhere to land", name),
                        *line, *col, "add into <field> naming a state field of the return type, e.g. into rFacade"));
                }
                (Some(want), Some(field)) if records.contains_key(want) => {
                    for rf in records[want] {
                        let target = format!("{}{}", field, cap_first(&rf.name));
                        match app_fields.and_then(|fs| fs.iter().find(|f| f.name == target)) {
                            None => diags.push(Diag::new("E4006",
                                format!("facade '{}' typed result {} into {} needs state field '{}: {}' — every result field lands in a checked field, none is dropped", name, want, field, target, rf.ty.name),
                                *line, *col, format!("add {}: {} to the state declaration", target, rf.ty.name))),
                            Some(f) if f.ty.name != rf.ty.name || f.ty.optional || !f.ty.args.is_empty() => {
                                diags.push(Diag::new("E4006",
                                    format!("facade '{}' result field {}.{} is {} but state.{} is {}", name, want, rf.name, rf.ty.name, target, type_render(&f.ty)),
                                    *line, *col, format!("make {} a plain {} field", target, rf.ty.name)));
                            }
                            _ => {}
                        }
                    }
                }
                (Some(want), Some(field)) => {
                    match app_fields.and_then(|fs| fs.iter().find(|f| &f.name == field)) {
                        None => diags.push(Diag::new("E2303",
                            format!("facade '{}' delivers into '{}', but the app state has no such field — the host result would have nowhere to land", name, field),
                            *line, *col, format!("add {}: {} to the state declaration, or point into at an existing {} field", field, want, want))),
                        Some(f) if f.ty.name != want || f.ty.optional || !f.ty.args.is_empty() => {
                            diags.push(Diag::new("E2303",
                                format!("facade '{}' returns {} but state.{} is {} — the delivered value must fit the field it lands in", name, want, field, type_render(&f.ty)),
                                *line, *col, format!("make {} a plain {} field, or deliver into a {} field", field, want, want)));
                        }
                        _ => {}
                    }
                }
                (None, None) => {}
            }
        }
    }

    // Effect inference: fixpoint over the call graph (inference by default).
    let mut effects: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for d in &decls {
        match d {
            Decl::Fun { name, declared_effects, .. } => {
                effects.insert(name.clone(), declared_effects.iter().cloned().collect());
            }
            Decl::Task { name, .. } => { effects.entry(name.clone()).or_default(); }
            Decl::Extern { name, declared_effects, .. } => {
                let mut eff: BTreeSet<String> = declared_effects.iter().cloned().collect();
                eff.insert("ffi".to_string());
                effects.insert(name.clone(), eff);
            }
            Decl::Facade { name, declared_effects, .. } => {
                // Declared platform effects plus the facade marker: the
                // marker propagates to callers so draw/background/task
                // contexts (E2302) and the effect table see the host
                // crossing even when the declared effects are [].
                let mut eff: BTreeSet<String> = declared_effects.iter().cloned().collect();
                eff.insert("facade".to_string());
                effects.insert(name.clone(), eff);
            }
            _ => {}
        }
    }
    loop {
        let mut changed = false;
        for d in &decls {
            let (name, body, is_task) = match d {
                Decl::Fun { name, body, .. } => (name, body, false),
                Decl::Task { name, body, .. } => (name, body, true),
                _ => continue,
            };
            let mut calls = Vec::new();
            collect_calls_stmts(body, &mut calls);
            let mut mine = effects.get(name).cloned().unwrap_or_default();
            // Spawning is the async effect on the container; the child's
            // own effects stay on the task row (they run on a worker).
            if stmts_have_spawn(body) && mine.insert("async".to_string()) { changed = true; }
            let _ = is_task;
            for (callee, _, _) in &calls {
                if tasks.contains_key(callee) { continue; }
                if let Some(eff) = builtin_effects(callee) {
                    for e in eff { if mine.insert(e.to_string()) { changed = true; } }
                } else if let Some(eff) = effects.get(callee).cloned() {
                    for e in eff { if mine.insert(e) { changed = true; } }
                }
            }
            effects.insert(name.clone(), mine);
        }
        if !changed { break; }
    }

    // filter/map purity (Phase 1.2, E3105): needs inferred effects.
    diags.extend(collection_effect_diags(&decls, &effects));

    // Foreground-only intrinsics (0.9.0): share sheet + SAF pickers need
    // a foreground activity with a user present. Calling them (directly
    // or through a function) from draw/widget/background code is E1604,
    // naming the Android problem instead of a generic io-in-draw error.
    let mut foreground_only: BTreeSet<String> = ["shareText", "pickFile", "createFile", "saveToDownloads", "pickLibraryFolder", "rescanLibraryFolder", "launchAtomic"]
        .iter().map(|s| s.to_string()).collect();
    loop {
        let mut changed = false;
        for d in &decls {
            let (name, body) = match d {
                Decl::Fun { name, body, .. } => (name, body),
                Decl::Task { name, body, .. } => (name, body),
                _ => continue,
            };
            {
                if foreground_only.contains(name) { continue; }
                let mut calls = Vec::new();
                collect_calls_stmts(body, &mut calls);
                if calls.iter().any(|(c, _, _)| foreground_only.contains(c)) {
                    foreground_only.insert(name.clone());
                    changed = true;
                }
            }
        }
        if !changed { break; }
    }

    // Per-call checks: unknown functions, capabilities (pillar 1),
    // draw-path jank (pillar 2), exhaustive when.
    let check_calls = |calls: &[(String, usize, usize)], caps: &BTreeSet<String>, in_draw: bool, diags: &mut Vec<Diag>| {
        for (callee, l, c) in calls {
            if tasks.contains_key(callee) { continue; } // spawn/direct-call legality: concurrency checker
            let eff: BTreeSet<String> = if let Some(e) = builtin_effects(callee) {
                e.iter().map(|s| s.to_string()).collect()
            } else if let Some(e) = effects.get(callee) {
                e.clone()
            } else if records.contains_key(callee) {
                BTreeSet::new() // record constructor: plain value, no effects
            } else {
                diags.push(Diag::new("E1301", format!("'{}' is not a known function", callee), *l, *c,
                    "check the spelling, or declare the function"));
                continue;
            };
            if in_draw && eff.contains("facade") {
                diags.push(Diag::new("E2302",
                    format!("draw code calls '{}', which crosses to a declared host facade (effects [{}]) — the call queues a pending request for the host, so rendering would re-queue it every frame and the delivery refresh would loop; draw must stay a pure function of state", callee, eff.iter().cloned().collect::<Vec<_>>().join(", ")),
                    *l, *c,
                    "call the facade from an event handler; the host delivers the result into its declared into field, and draw reads that field"));
            } else if in_draw && eff.contains("ffi") {
                diags.push(Diag::new("E1901",
                    format!("draw code calls extern '{}' — FFI crosses into C whose cost and effects the frame budget cannot see; rendering must stay a pure function of state", callee),
                    *l, *c,
                    "call the extern from an event handler or task, store the plain result in state, and draw from that field"));
            } else if in_draw && foreground_only.contains(callee) {
                diags.push(Diag::new("E1604",
                    format!("draw code calls '{}' — the share sheet and SAF document pickers need a foreground activity and a user choosing; opening one during rendering would repeat every frame and there is no user gesture to answer it", callee),
                    *l, *c,
                    "call shareText/pickFile/createFile/saveToDownloads/pickLibraryFolder/launchAtomic from a button handler, and draw from the state field the result lands in"));
            } else if in_draw && eff.contains("async") {
                diags.push(Diag::new("E1701",
                    format!("draw code calls '{}', which spawns or cancels tasks — rendering must be a pure function of state; spawning during draw would create a task every frame", callee),
                    *l, *c,
                    "spawn from an event handler into a state field, and draw from that field"));
            } else if in_draw && (eff.contains("io") || eff.contains("block") || eff.contains("notifies")
                || eff.contains("wakeLock") || eff.contains("polling") || eff.contains("gps")) {
                let what = if eff.contains("io") { "does IO" }
                    else if eff.contains("notifies") { "posts a notification" }
                    else if eff.contains("wakeLock") { "holds a wake lock" }
                    else if eff.contains("polling") { "polls" }
                    else if eff.contains("gps") { "needs GPS" }
                    else { "can block" };
                diags.push(Diag::new("E2001",
                    format!("draw code calls '{}', which {} — this will jank or freeze the frame, and side effects in draw repeat every frame", callee, what),
                    *l, *c,
                    "move this call into an event handler or a background task, and draw from state instead"));
            }
            // Capability requirement: gps needs Location in scope; any
            // declared cap parameter of the callee must be held by caller.
            let mut needed: BTreeSet<String> = BTreeSet::new();
            if eff.contains("gps") { needed.insert("Location".into()); }
            if let Some((params, _, _, _)) = funs.get(callee) {
                for p in params { if p.kind == ParamKind::Cap { needed.insert(p.ty.name.clone()); } }
            }
            for cap in needed {
                if !caps.contains(&cap) {
                    diags.push(Diag::new("E1101",
                        format!("'{}' needs the {} permission, but no {} capability is in scope here — the permission may not be granted", callee, cap, cap),
                        *l, *c,
                        format!("add 'cap {}' to the screen/function parameters and pass it in, so the compiler can generate the permission request", cap.to_lowercase())));
                }
            }
        }
    };

    fn check_when_expr(e: &Expr, enums: &BTreeMap<String, Vec<String>>, diags: &mut Vec<Diag>) {
        match e {
            Expr::When { subject, branches, has_else } => {
                check_when_expr(subject, enums, diags);
                if !has_else {
                    let names: BTreeSet<&str> = branches.iter().map(|(n, _, _, _)| n.as_str()).collect();
                    for (ename, variants) in enums {
                        if names.iter().all(|n| variants.iter().any(|v| v == n)) && !names.is_empty() {
                            let missing: Vec<&str> = variants.iter().map(|v| v.as_str()).filter(|v| !names.contains(v)).collect();
                            if !missing.is_empty() {
                                let (_, _, l, c) = &branches[0];
                                diags.push(Diag::new("E1201",
                                    format!("this when does not handle {} of enum {} — an unhandled case is a crash waiting for the right data", missing.join(", "), ename),
                                    *l, *c, format!("add a branch for {} or an else branch", missing.join(", "))));
                            }
                        }
                    }
                }
                for (_, body, _, _) in branches { check_when_stmts(body, enums, diags); }
            }
            Expr::Call(f, args, _, _) => { check_when_expr(f, enums, diags); for a in args { check_when_expr(&a.expr, enums, diags); } }
            Expr::Field(b, _) => check_when_expr(b, enums, diags),
            Expr::Index(b, i) => { check_when_expr(b, enums, diags); check_when_expr(i, enums, diags); }
            Expr::Binary(a, _, b) => { check_when_expr(a, enums, diags); check_when_expr(b, enums, diags); }
            Expr::Unary(_, b) => check_when_expr(b, enums, diags),
            Expr::List(items) => for i in items { check_when_expr(i, enums, diags); },
            _ => {}
        }
    }
    fn check_when_stmts(stmts: &[Stmt], enums: &BTreeMap<String, Vec<String>>, diags: &mut Vec<Diag>) {
        for s in stmts {
            match s {
                Stmt::Val(_, _, e) | Stmt::Expr(e) => check_when_expr(e, enums, diags),
                Stmt::Assign(a, b) => { check_when_expr(a, enums, diags); check_when_expr(b, enums, diags); }
                Stmt::Return(Some(e)) => check_when_expr(e, enums, diags),
                Stmt::Return(None) => {}
                Stmt::If { cond, then, els } => { check_when_expr(cond, enums, diags); check_when_stmts(then, enums, diags); check_when_stmts(els, enums, diags); }
                Stmt::While { cond, body } => { check_when_expr(cond, enums, diags); check_when_stmts(body, enums, diags); }
                Stmt::Spawn { call, target, .. } => { check_when_expr(call, enums, diags); if let Some(t) = target { check_when_expr(t, enums, diags); } }
                Stmt::Parallel { body, .. } | Stmt::Arena { body, .. } => check_when_stmts(body, enums, diags),
                Stmt::WithTimeout { ms, body, .. } => { check_when_expr(ms, enums, diags); check_when_stmts(body, enums, diags); }
            }
        }
    }

    for d in &decls {
        match d {
            Decl::Fun { params, draw, body, .. } => {
                let caps: BTreeSet<String> = params.iter().filter(|p| p.kind == ParamKind::Cap).map(|p| p.ty.name.clone()).collect();
                let mut calls = Vec::new();
                collect_calls_stmts(body, &mut calls);
                check_calls(&calls, &caps, *draw, &mut diags);
                check_when_stmts(body, &enums, &mut diags);
            }
            Decl::Task { body, .. } => {
                let mut calls = Vec::new();
                collect_calls_stmts(body, &mut calls);
                check_calls(&calls, &BTreeSet::new(), false, &mut diags);
                check_when_stmts(body, &enums, &mut diags);
            }
            Decl::Screen { name, params, body, line, col } => {
                let caps: BTreeSet<String> = params.iter().filter(|p| p.kind == ParamKind::Cap).map(|p| p.ty.name.clone()).collect();
                let has_state = params.iter().any(|p| states.contains_key(&p.ty.name));
                if !has_state {
                    diags.push(Diag::new("E1303", format!("screen '{}' has no state parameter — a screen is a function of a state value", name),
                        *line, *col, "add a parameter like 'state: MyState'"));
                }
                check_ui(body, &caps, &check_calls, &enums, &mut diags);
            }
            Decl::Background { interval_minutes, body, line, col } => {
                // Pillar 2 energy contract: background wakeups are budgeted.
                // Android's JobScheduler floor is 15 minutes; anything faster
                // is polling that drains battery and the radio tail.
                if *interval_minutes < 15 {
                    diags.push(Diag::new("E2101",
                        format!("background refresh every {}m wakes the device and radio too often — that is polling, and it will drain battery; the minimum interval is 15m", interval_minutes),
                        *line, *col,
                        "use an interval of at least 15m (3h is a good weather default); Android batches inexact periodic work so the radio wakes once"));
                }
                if *interval_minutes > 7 * 24 * 60 {
                    diags.push(Diag::new("E2101",
                        "background refresh interval is over 7 days — data that stale is not a refresh".to_string(),
                        *line, *col, "use an interval between 15m and 7 days"));
                }
                // Background work may do io/wakesRadio only: no gps (no
                // capability can be held in background), no blocking, no
                // polling, no draw/UI functions (spec §5.2/§7.5).
                let mut calls = Vec::new();
                collect_calls_stmts(body, &mut calls);
                for (callee, l, c) in &calls {
                    let eff: BTreeSet<String> = if let Some(e) = builtin_effects(callee) {
                        e.iter().map(|s| s.to_string()).collect()
                    } else if let Some(e) = effects.get(callee) {
                        e.clone()
                    } else {
                        diags.push(Diag::new("E1301", format!("'{}' is not a known function", callee), *l, *c,
                            "check the spelling, or declare the function"));
                        continue;
                    };
                    let is_draw = funs.get(callee).map(|(_, d, _, _)| *d).unwrap_or(false);
                    if eff.contains("facade") {
                        diags.push(Diag::new("E2302",
                            format!("background refresh calls '{}', which crosses to a declared host facade (effects [{}]) — facade dispatch is foreground host work drained after an event, and background refresh has no activity, no user gesture, and no delivery refresh; a queued request there would be dropped or fire hours late", callee, eff.iter().cloned().collect::<Vec<_>>().join(", ")),
                            *l, *c, "call facades from a foreground handler; background work stays brief batched io over declared intrinsics"));
                    } else if eff.contains("ffi") {
                        diags.push(Diag::new("E1901",
                            format!("background refresh calls extern '{}' — background work is brief batched io only; an FFI call's cost is invisible to the wakeup budget", callee),
                            *l, *c, "call externs from a foreground handler or task; background work updates state with io only"));
                    } else if foreground_only.contains(callee) {
                        diags.push(Diag::new("E1604",
                            format!("background refresh calls '{}' — the share sheet and SAF document pickers need a foreground activity and a user choosing; background work has neither, and Android will not show the picker", callee),
                            *l, *c, "share/pick/create only from a foreground handler; background work updates state and lets the screen offer the action"));
                    } else if is_draw {
                        diags.push(Diag::new("E2102",
                            format!("background refresh calls draw function '{}' — there is no screen in the background; update state and let the widget/screen render from it", callee),
                            *l, *c, "move rendering into the screen/widget; background work only updates the state value"));
                    } else if eff.contains("gps") {
                        diags.push(Diag::new("E2102",
                            format!("background refresh calls '{}', which needs GPS — no Location capability can be held in the background, and background location drains battery", callee),
                            *l, *c, "refresh using the last known place stored in state; locate only from a foreground handler holding cap Location"));
                    } else if eff.contains("block") || eff.contains("polling") || eff.contains("wakeLock") {
                        diags.push(Diag::new("E2102",
                            format!("background refresh calls '{}', which {} — background work must be brief, batched io only; the job service already holds the device awake for the run", callee,
                                if eff.contains("block") { "can block" } else if eff.contains("wakeLock") { "holds a wake lock" } else { "polls" }),
                            *l, *c, "keep background work to io/wakesRadio/notifies calls like fetchWeather"));
                    }
                }
                check_when_stmts(body, &enums, &mut diags);
            }
            Decl::Widget { name, body, line, col, .. } => {
                // Widget lines are draw code rendered from the state value:
                // text only (RemoteViews), no io/block (pillar 2), and at
                // least one line so TalkBack has something to announce.
                if body.is_empty() {
                    diags.push(Diag::new("E1001",
                        format!("widget '{}' shows nothing — TalkBack users will hear only its name", name),
                        *line, *col, "add text(...) lines showing state fields"));
                }
                for node in body {
                    if node.kind != "text" {
                        diags.push(Diag::new("E2103",
                            format!("widget '{}' contains '{}' — home-screen widgets render text lines from state (RemoteViews); interactive UI belongs in the screen", name, node.kind),
                            node.line, node.col, "use text(...) lines in a widget; tapping the widget opens the app"));
                    }
                    let mut calls = Vec::new();
                    for a in &node.args { collect_calls_expr(&a.expr, &mut calls); }
                    check_calls(&calls, &BTreeSet::new(), true, &mut diags);
                }
            }
            _ => {}
        }
    }
    // At most one background declaration per app; multiple widgets are
    // allowed (0.29.0), each with its own provider and picker label.
    {
        let bgs: Vec<&Decl> = decls.iter().filter(|d| matches!(d, Decl::Background { .. })).collect();
        if bgs.len() > 1 {
            if let Decl::Background { line, col, .. } = bgs[1] {
                diags.push(Diag::new("E2104", "only one background refresh declaration per app — merge them so the wakeup budget is one number",
                    *line, *col, "keep a single background refresh declaration"));
            }
        }
        let ticks: Vec<&Decl> = decls.iter().filter(|d| matches!(d, Decl::Tick { .. })).collect();
        if ticks.len() > 1 {
            if let Decl::Tick { line, col, .. } = ticks[1] {
                diags.push(Diag::new("E3905", "only one tick declaration per app — one foreground heartbeat, merged",
                    *line, *col, "keep a single tick declaration"));
            }
        }
        for d in &decls {
            if let Decl::Tick { millis, when_field, line, col, .. } = d {
                if *millis < 100 {
                    diags.push(Diag::new("E3905",
                        format!("tick every {}ms is below the 100ms floor — sub-100ms animation belongs in canvas", millis),
                        *line, *col, "write tick every 100ms when <boolField> { ... }"));
                }
                if *millis < 1000 && when_field.is_none() {
                    diags.push(Diag::new("E3905",
                        "a sub-second tick must name the Bool state field that needs it, so it slows to the 1s heartbeat when idle".to_string(),
                        *line, *col, "write tick every 100ms when <boolField> { ... }"));
                }
                if let Some(field) = when_field {
                    let is_bool_field = decls.iter().any(|d2| match d2 {
                        Decl::State { fields, .. } => fields.iter().any(|f| &f.name == field && f.ty.name == "Bool"),
                        _ => false,
                    });
                    if !is_bool_field {
                        diags.push(Diag::new("E3905",
                            format!("tick when {} does not name a Bool state field", field),
                            *line, *col, "name a Bool field of the state record"));
                    }
                }
            }
        }
        let mut widget_names: BTreeSet<&str> = BTreeSet::new();
        for d in &decls {
            if let Decl::Widget { name, line, col, .. } = d {
                if !widget_names.insert(name.as_str()) {
                    diags.push(Diag::new("E2104",
                        format!("widget '{}' is declared twice — each widget provider needs its own name", name),
                        *line, *col, "rename one of the widget declarations"));
                }
            }
        }
    }

    // Effects & energy contracts (0.8.0, spec §5.2/§5.4): declared budget
    // arithmetic (E2201), polling only with explicit opt-in (E2202),
    // wake locks only declared+justified+time-bounded (E2203), notify
    // only with a notification declaration (E2204).
    {
        let budgets: Vec<&Decl> = decls.iter().filter(|d| matches!(d, Decl::Budget { .. })).collect();
        let notifications: Vec<&Decl> = decls.iter().filter(|d| matches!(d, Decl::Notification { .. })).collect();
        let wake_locks: Vec<&Decl> = decls.iter().filter(|d| matches!(d, Decl::WakeLock { .. })).collect();
        for (kind, list) in [("budget", &budgets), ("notification", &notifications), ("wakeLock", &wake_locks)] {
            if list.len() > 1 {
                let (line, col) = match list[1] {
                    Decl::Budget { line, col, .. } | Decl::Notification { line, col, .. }
                    | Decl::WakeLock { line, col, .. } => (*line, *col),
                    _ => (1, 1),
                };
                diags.push(Diag::new("E2104", format!("only one {} declaration per app — the energy contract is one number, not several", kind),
                    line, col, format!("keep a single {} declaration", kind)));
            }
        }
        // Budget arithmetic: estimated wakeups/day from the background
        // interval must fit wakeupsPerDay, and the interval must respect
        // backgroundIntervalMin. backgroundIntervalMin is a floor the
        // chosen interval must clear, not itself a chosen interval.
        if let Some(Decl::Budget { wakeups_per_day, background_interval_min_minutes, pss_cap_mb, heap_cap_mb, handler_alloc_bytes, frame_alloc_bytes, cold_start_cap_ms, apk_cap_kb, native_cap_kb, vendored_cap_kb, line, col }) = budgets.first() {
            if let Some(w) = wakeups_per_day {
                if *w <= 0 || *w > 96 {
                    diags.push(Diag::new("E2201",
                        format!("budget wakeupsPerDay = {} is not a usable energy budget — background work may wake the device at most 96 times a day (the 15m floor) and at least once to be a budget at all", w),
                        *line, *col, "declare wakeupsPerDay between 1 and 96, e.g. wakeupsPerDay = 8 for a 3h refresh"));
                }
            }
            // Phase 1.6/1.7 memory + startup/size budgets.
            for (name, v) in [("memoryPssCapMb", pss_cap_mb), ("memoryHeapCapMb", heap_cap_mb)] {
                if let Some(n) = v { if *n <= 0 || *n > 8192 {
                    diags.push(Diag::new("E2401", format!("budget {} = {} is not a usable memory cap — declare 1..8192 MB so the cap can actually be checked on device", name, n), *line, *col, "declare a realistic MB cap".to_string()));
                } }
            }
            if let (Some(p), Some(h)) = (pss_cap_mb, heap_cap_mb) { if h > p {
                diags.push(Diag::new("E2401", format!("budget memoryHeapCapMb = {} exceeds memoryPssCapMb = {} — heap lives inside PSS, so the caps contradict each other", h, p), *line, *col, "raise the PSS cap or lower the heap cap".to_string()));
            } }
            for (name, v) in [("handlerAllocBudgetBytes", handler_alloc_bytes), ("frameAllocBudgetBytes", frame_alloc_bytes)] {
                if let Some(n) = v { if *n <= 0 || *n > 67108864 {
                    diags.push(Diag::new("E2402", format!("budget {} = {} is not a usable allocation budget — declare 1..67108864 bytes", name, n), *line, *col, "declare a realistic byte budget".to_string()));
                } }
            }
            if let (Some(h), Some(f)) = (handler_alloc_bytes, frame_alloc_bytes) { if f > h {
                diags.push(Diag::new("E2402", format!("budget frameAllocBudgetBytes = {} exceeds handlerAllocBudgetBytes = {} — a frame is part of a handler's work, so the budgets contradict each other", f, h), *line, *col, "raise the handler budget or lower the frame budget".to_string()));
            } }
            if let Some(n) = cold_start_cap_ms { if *n <= 0 || *n > 30000 {
                diags.push(Diag::new("E2403", format!("budget coldStartCapMs = {} is not a usable startup cap — declare 1..30000 ms", n), *line, *col, "declare a realistic cold-start cap".to_string()));
            } }
            for (name, v) in [("apkCapKb", apk_cap_kb), ("nativeLibCapKb", native_cap_kb)] {
                if let Some(n) = v { if *n <= 0 || *n > 1048576 {
                    diags.push(Diag::new("E2403", format!("budget {} = {} is not a usable size cap — declare 1..1048576 KB", name, n), *line, *col, "declare a realistic KB cap".to_string()));
                } }
            }
            if let Some(n) = vendored_cap_kb { if *n <= 0 || *n > 1048576 {
                diags.push(Diag::new("E2404", format!("budget vendoredCapKb = {} is not a usable vendored cap — declare 1..1048576 KB so transitive vendor/ bytes can be checked against it", n), *line, *col, "declare a realistic vendoredCapKb, e.g. vendoredCapKb = 64".to_string()));
            } }
            if let (Some(a), Some(n)) = (apk_cap_kb, native_cap_kb) { if n > a {
                diags.push(Diag::new("E2403", format!("budget nativeLibCapKb = {} exceeds apkCapKb = {} — the native library ships inside the APK, so the caps contradict each other", n, a), *line, *col, "raise the APK cap or lower the native cap".to_string()));
            } }
            if let Some(m) = background_interval_min_minutes {
                if *m < 15 {
                    diags.push(Diag::new("E2201",
                        format!("budget backgroundIntervalMin = {}m is below the 15m floor — a budget cannot authorise polling the platform itself forbids", m),
                        *line, *col, "declare backgroundIntervalMin of at least 15m"));
                }
            }
            for d in &decls {
                if let Decl::Background { interval_minutes, line: bl, col: bc, .. } = d {
                    if let Some(m) = background_interval_min_minutes {
                        if interval_minutes < m {
                            diags.push(Diag::new("E2201",
                                format!("background refresh every {}m breaks the declared budget backgroundIntervalMin = {}m — the declaration and the budget disagree about the energy contract", interval_minutes, m),
                                *bl, *bc, format!("slow the background refresh to at least {}m, or raise the budget floor deliberately", m)));
                        }
                    }
                    if let Some(w) = wakeups_per_day {
                        let estimated = (1440 + interval_minutes - 1) / interval_minutes.max(&1);
                        if estimated > *w {
                            diags.push(Diag::new("E2201",
                                format!("background refresh every {}m wakes the device about {} times a day, over the declared budget wakeupsPerDay = {} — each wakeup also pays the radio tail", interval_minutes, estimated, w),
                                *bl, *bc, format!("use an interval of at least {}m to fit {} wakeups/day, or raise the budget deliberately",
                                    (1440 + w - 1) / w.max(&1), w)));
                        }
                    }
                }
            }
        }
        // Polling: explicit opt-in at the declaration site, never accidental.
        for d in &decls {
            if let Decl::Fun { name, polling_reason, line, col, .. } = d {
                let has_polling = effects.get(name).map(|e| e.contains("polling")).unwrap_or(false);
                let opted_in = polling_reason.as_ref().map(|r| !r.trim().is_empty()).unwrap_or(false);
                if has_polling && !opted_in {
                    diags.push(Diag::new("E2202",
                        format!("'{}' polls — polling wakes the device and radio on a timer and drains battery; it is sometimes correct, but never accidental", name),
                        *line, *col,
                        "prefer declared background refresh (batched, inexact) or add @polling(reason = \"...\") above the function stating why polling is correct here"));
                }
            }
        }
        // Direct startPolling in a screen handler has no declaration site
        // to carry the opt-in, so it is E2202 there too. (Background is
        // E2102, draw/widget E2001 — already reported in those contexts.)
        fn polling_in_ui(nodes: &[UiNode], diags: &mut Vec<Diag>) {
            for n in nodes {
                let mut calls = Vec::new();
                collect_calls_stmts(&n.handler, &mut calls);
                for (callee, l, c) in &calls {
                    if callee == "startPolling" {
                        diags.push(Diag::new("E2202",
                            "this handler starts polling directly — there is no declaration site carrying the @polling opt-in, and polling drains battery and the radio tail".to_string(),
                            *l, *c,
                            "move polling into a function annotated @polling(reason = \"...\"), or use declared background refresh"));
                    }
                }
                polling_in_ui(&n.children, diags);
            }
        }
        for d in &decls {
            if let Decl::Screen { body, .. } = d { polling_in_ui(body, &mut diags); }
        }
        // Used-effect scan across functions and call contexts, for the
        // wakeLock/notification declaration requirements.
        let mut used_effects: BTreeSet<String> = BTreeSet::new();
        for eff in effects.values() { for e in eff { used_effects.insert(e.clone()); } }
        {
            fn scan_ui(nodes: &[UiNode], effects: &BTreeMap<String, BTreeSet<String>>, used: &mut BTreeSet<String>) {
                for n in nodes {
                    let mut calls = Vec::new();
                    for a in &n.args { collect_calls_expr(&a.expr, &mut calls); }
                    collect_calls_stmts(&n.handler, &mut calls);
                    for (callee, _, _) in &calls {
                        if let Some(e) = builtin_effects(callee) { for x in e { used.insert(x.to_string()); } }
                        if let Some(e) = effects.get(callee) { for x in e { used.insert(x.clone()); } }
                    }
                    scan_ui(&n.children, effects, used);
                }
            }
            for d in &decls {
                match d {
                    Decl::Screen { body, .. } | Decl::Widget { body, .. } => scan_ui(body, &effects, &mut used_effects),
                    Decl::Background { body, .. } => {
                        let mut calls = Vec::new();
                        collect_calls_stmts(body, &mut calls);
                        for (callee, _, _) in &calls {
                            if let Some(e) = builtin_effects(callee) { for x in e { used_effects.insert(x.to_string()); } }
                            if let Some(e) = effects.get(callee) { for x in e { used_effects.insert(x.clone()); } }
                        }
                    }
                    _ => {}
                }
            }
        }
        // Wake locks: declared, justified, time-bounded — or E2203.
        let wake_lock_decl_ok = match wake_locks.first() {
            Some(Decl::WakeLock { justification, timeout_minutes, line, col }) => {
                let mut ok = true;
                if justification.trim().is_empty() {
                    diags.push(Diag::new("E2203",
                        "this wakeLock declaration has no justification — holding the CPU awake is the most expensive thing an app can do, and the reason must be in the source".to_string(),
                        *line, *col, "add justification = \"...\" naming the user-visible work that must not sleep"));
                    ok = false;
                }
                match timeout_minutes {
                    None => {
                        diags.push(Diag::new("E2203",
                            "this wakeLock declaration has no timeout — an unbounded wake lock does not compile; if the release path is missed the battery dies with the screen off".to_string(),
                            *line, *col, "add a paired timeout, e.g. timeout = 10m"));
                        ok = false;
                    }
                    Some(t) if *t <= 0 || *t > 240 => {
                        diags.push(Diag::new("E2203",
                            format!("wakeLock timeout = {}m is not a bound anyone can defend — timeouts run 1m to 240m", t),
                            *line, *col, "declare a timeout between 1m and 240m"));
                        ok = false;
                    }
                    _ => {}
                }
                ok
            }
            _ => false,
        };
        if used_effects.contains("wakeLock") && wake_locks.is_empty() {
            diags.push(Diag::new("E2203",
                "this program holds a wake lock (wakeLock effect) with no wakeLock declaration — no justification, no timeout, nothing for a reviewer or the energy budget to check".to_string(),
                1, 1,
                "declare wakeLock { justification = \"...\", timeout = 10m }, or drop the wake lock and let declared background work batch the wakeup"));
        }
        let _ = wake_lock_decl_ok;
        // Notifications: notify() needs the declared channel surface.
        if let Some(Decl::Notification { channel, line, col, .. }) = notifications.first() {
            if channel.trim().is_empty() {
                diags.push(Diag::new("E2204",
                    "this notification declaration has no channel — Android requires a notification channel, and the user controls alerts per channel".to_string(),
                    *line, *col, "add channel = \"alerts\" (and name = \"Alerts\" for Settings)"));
            }
        }
        if used_effects.contains("notifies") && notifications.is_empty() {
            diags.push(Diag::new("E2204",
                "this program calls notify() with no notification declaration — there is no channel to post on and no POST_NOTIFICATIONS surface for the compiler to generate".to_string(),
                1, 1,
                "declare notification alerts { channel = \"alerts\", name = \"Alerts\" } so the host can create the channel and request permission at use"));
        }
    }

    // Android correctness declarations (0.9.0, spec §7.6): share target
    // needs a receiving String state field (E1601) and a text mime the
    // host can deliver as a value (E1602); deep link URI must parse as
    // scheme://host/path (E1603) and name a real screen (E1501).
    {
        let share_targets: Vec<&Decl> = decls.iter().filter(|d| matches!(d, Decl::ShareTarget { .. })).collect();
        let deep_links: Vec<&Decl> = decls.iter().filter(|d| matches!(d, Decl::DeepLink { .. })).collect();
        for (kind, list) in [("shareTarget", &share_targets), ("deepLink", &deep_links)] {
            if list.len() > 1 {
                let (line, col) = match list[1] {
                    Decl::ShareTarget { line, col, .. } | Decl::DeepLink { line, col, .. } => (*line, *col),
                    _ => (1, 1),
                };
                diags.push(Diag::new("E2104", format!("only one {} declaration per app in this prototype", kind),
                    line, col, format!("keep a single {} declaration", kind)));
            }
        }
        // The app-state type: the state type screens are written over.
        let app_state_fields: Option<&Vec<Field>> = decls.iter().find_map(|d| match d {
            Decl::Screen { params, .. } => params.iter()
                .find(|p| states.contains_key(&p.ty.name))
                .map(|p| states[p.ty.name.as_str()]),
            _ => None,
        });
        for d in &decls {
            match d {
                Decl::ShareTarget { mime, field, line, col } => {
                    if !matches!(mime.as_str(), "text/plain" | "text/*") {
                        diags.push(Diag::new("E1602",
                            format!("shareTarget mime \"{}\" is not supported — this slice receives shared text as a state value, so the mime must be text/plain (or text/*); other types would arrive as content URIs the state value cannot hold yet", mime),
                            *line, *col, "declare mime = \"text/plain\" with a receiving String field"));
                    }
                    match field {
                        None => diags.push(Diag::new("E1601",
                            "this shareTarget has no receiving field — shared text would arrive with nowhere to land, and process death before the user returns would lose it".to_string(),
                            *line, *col, "add field = \"sharedText\" naming a String field in the app state; the host persists the payload into state before processing")),
                        Some(f) => {
                            let ok = app_state_fields.map(|fs| fs.iter()
                                .any(|x| &x.name == f && x.ty.name == "String")).unwrap_or(false);
                            if !ok {
                                diags.push(Diag::new("E1601",
                                    format!("shareTarget field \"{}\" is not a String field of the app state — shared text is delivered as a value into state so it survives rotation and process death", f),
                                    *line, *col, format!("add '{}: String' to the app state, or point field at an existing String field", f)));
                            }
                        }
                    }
                }
                Decl::DeepLink { uri, screen, line, col } => {
                    if parse_deep_link(uri).is_none() {
                        diags.push(Diag::new("E1603",
                            format!("deepLink \"{}\" is malformed — a deep link is scheme://host/path with a lowercase scheme and a real host, or Android will never route it to this app", uri),
                            *line, *col, "write e.g. deepLink \"laghu://lab/android\" -> AndroidSection"));
                    }
                    if let Some(target) = screen {
                        let known = decls.iter().any(|x| matches!(x, Decl::Screen { name, .. } if name == target));
                        if !known {
                            diags.push(Diag::new("E1501",
                                format!("deepLink navigates to '{}', which is not a declared screen — tapping the link would go nowhere", target),
                                *line, *col, "name a declared screen after ->"));
                        }
                    }
                }
                _ => {}
            }
        }
    }

    // Multi-screen (0.5.0): one shared app-state value; navigation stack
    // is part of the persisted value. Duplicate screens, unknown navigate
    // targets, navigation from draw/background/widget, and screens over
    // different state types are compile errors naming the Android problem.
    {
        let mut screen_names: Vec<String> = Vec::new();
        let mut app_state: Option<String> = None;
        for d in &decls {
            if let Decl::Screen { name, params, line, col, .. } = d {
                if screen_names.contains(name) {
                    diags.push(Diag::new("E1503", format!("screen '{}' is declared twice — navigation to it would be ambiguous", name),
                        *line, *col, "rename one of the screens"));
                } else { screen_names.push(name.clone()); }
                if let Some(sp) = params.iter().find(|p| states.contains_key(&p.ty.name)) {
                    match &app_state {
                        None => app_state = Some(sp.ty.name.clone()),
                        Some(a) if *a != sp.ty.name => diags.push(Diag::new("E1504",
                            format!("screen '{}' uses state {} but the app state is {} — all screens share one serializable app-state value so the navigation stack and state restore together after process death", name, sp.ty.name, a),
                            *line, *col, format!("use state: {} on every screen", a))),
                        _ => {}
                    }
                }
            }
        }
        fn nav_in_expr(e: &Expr, screens: &[String], in_draw: bool, diags: &mut Vec<Diag>) {
            match e {
                Expr::Call(f, args, l, c) => {
                    if let Expr::Ident(name, _, _) = &**f {
                        if name == "navigate" || name == "back" {
                            if in_draw {
                                diags.push(Diag::new("E1502", format!("'{}' is called from draw code — navigation during rendering would rebuild the screen mid-frame; navigate from an event handler", name),
                                    *l, *c, "move navigation into a button handler"));
                            }
                            if name == "navigate" {
                                match args.first().map(|a| &a.expr) {
                                    Some(Expr::Ident(target, _, _)) if screens.contains(target) => {}
                                    Some(Expr::Ident(target, _, _)) => diags.push(Diag::new("E1501",
                                        format!("navigate({}) names a screen that does not exist — tapping it would crash or go nowhere", target),
                                        *l, *c, format!("navigate to a declared screen: {}", screens.join(", ")))),
                                    _ => diags.push(Diag::new("E1501", "navigate needs a screen name like navigate(Settings)".to_string(),
                                        *l, *c, "write navigate(ScreenName) with a declared screen")),
                                }
                            }
                        }
                    }
                    nav_in_expr(f, screens, in_draw, diags);
                    for a in args { nav_in_expr(&a.expr, screens, in_draw, diags); }
                }
                Expr::Field(b, _) => nav_in_expr(b, screens, in_draw, diags),
                Expr::Index(b, i) => { nav_in_expr(b, screens, in_draw, diags); nav_in_expr(i, screens, in_draw, diags); }
                Expr::Binary(a, _, b) => { nav_in_expr(a, screens, in_draw, diags); nav_in_expr(b, screens, in_draw, diags); }
                Expr::Unary(_, b) => nav_in_expr(b, screens, in_draw, diags),
                Expr::List(items) => for i in items { nav_in_expr(i, screens, in_draw, diags); },
                Expr::When { subject, branches, .. } => {
                    nav_in_expr(subject, screens, in_draw, diags);
                    for (_, body, _, _) in branches { nav_in_stmts(body, screens, in_draw, diags); }
                }
                _ => {}
            }
        }
        fn nav_in_stmts(stmts: &[Stmt], screens: &[String], in_draw: bool, diags: &mut Vec<Diag>) {
            for s in stmts {
                match s {
                    Stmt::Val(_, _, e) | Stmt::Expr(e) => nav_in_expr(e, screens, in_draw, diags),
                    Stmt::Assign(a, b) => { nav_in_expr(a, screens, in_draw, diags); nav_in_expr(b, screens, in_draw, diags); }
                    Stmt::Return(Some(e)) => nav_in_expr(e, screens, in_draw, diags),
                    Stmt::Return(None) => {}
                    Stmt::If { cond, then, els } => { nav_in_expr(cond, screens, in_draw, diags); nav_in_stmts(then, screens, in_draw, diags); nav_in_stmts(els, screens, in_draw, diags); }
                    Stmt::While { cond, body } => { nav_in_expr(cond, screens, in_draw, diags); nav_in_stmts(body, screens, in_draw, diags); }
                    Stmt::Spawn { call, target, .. } => { nav_in_expr(call, screens, in_draw, diags); if let Some(t) = target { nav_in_expr(t, screens, in_draw, diags); } }
                    Stmt::Parallel { body, .. } | Stmt::Arena { body, .. } => nav_in_stmts(body, screens, in_draw, diags),
                    Stmt::WithTimeout { ms, body, .. } => { nav_in_expr(ms, screens, in_draw, diags); nav_in_stmts(body, screens, in_draw, diags); }
                }
            }
        }
        fn nav_in_ui(nodes: &[UiNode], screens: &[String], diags: &mut Vec<Diag>) {
            for n in nodes {
                for a in &n.args { nav_in_expr(&a.expr, screens, true, diags); }
                nav_in_stmts(&n.handler, screens, false, diags);
                nav_in_ui(&n.children, screens, diags);
            }
        }
        for d in &decls {
            match d {
                Decl::Fun { draw, body, .. } => nav_in_stmts(body, &screen_names, *draw, &mut diags),
                Decl::Screen { body, .. } => nav_in_ui(body, &screen_names, &mut diags),
                // No screen exists in background/widget: navigation there
                // is draw-context (E1502).
                Decl::Background { body, .. } => nav_in_stmts(body, &screen_names, true, &mut diags),
                Decl::Widget { body, .. } => {
                    for n in body { for a in &n.args { nav_in_expr(&a.expr, &screen_names, true, &mut diags); } }
                }
                _ => {}
            }
        }
        // hostTest delivers into state.labResult (like the weather facade).
        let mut used_host_test = false;
        for d in &decls {
            let mut c = Vec::new();
            match d {
                Decl::Fun { body, .. } | Decl::Background { body, .. } => collect_calls_stmts(body, &mut c),
                Decl::Screen { body, .. } => {
                    fn walk(nodes: &[UiNode], c: &mut Vec<(String, usize, usize)>) {
                        for n in nodes { collect_calls_stmts(&n.handler, c); walk(&n.children, c); }
                    }
                    walk(body, &mut c);
                }
                _ => {}
            }
            if c.iter().any(|(n, _, _)| n == "hostTest") { used_host_test = true; }
        }
        if used_host_test {
            if let Some(a) = &app_state {
                let have: BTreeSet<&str> = states[a.as_str()].iter().map(|f| f.name.as_str()).collect();
                if !have.contains("labResult") && !have.contains("rCover") {
                    diags.push(Diag::new("E1402", "hostTest delivers its verdict into state field 'labResult', but the app state has no such field — the result would have nowhere to land".to_string(),
                        1, 1, format!("add 'labResult: String' to {}", a)));
                }
            }
        }
    }

    // Lab State intrinsics operate on a List<Record> field with the
    // Appendix A.1 item shape (id/title/value); without it they would
    // have nothing to measure (E1403).
    {
        let mut used_lab_state = false;
        for d in &decls {
            let mut c = Vec::new();
            match d {
                Decl::Fun { body, .. } | Decl::Background { body, .. } => collect_calls_stmts(body, &mut c),
                Decl::Screen { body, .. } => {
                    fn walk2(nodes: &[UiNode], c: &mut Vec<(String, usize, usize)>) {
                        for n in nodes { collect_calls_stmts(&n.handler, c); walk2(&n.children, c); }
                    }
                    walk2(body, &mut c);
                }
                _ => {}
            }
            if c.iter().any(|(n, _, _)| n.starts_with("labState") || n.starts_with("labCollections")) { used_lab_state = true; }
        }
        if used_lab_state {
            let ok = states.values().any(|fs| fs.iter().any(|f| {
                f.ty.name == "List" && f.ty.args.first().map(|a| {
                    records.get(&a.name).map(|rfs| {
                        let have: BTreeMap<&str, &str> = rfs.iter().map(|x| (x.name.as_str(), x.ty.name.as_str())).collect();
                        have.get("id") == Some(&"Int") && have.get("title") == Some(&"String") && have.get("value") == Some(&"Int")
                    }).unwrap_or(false)
                }).unwrap_or(false)
            }));
            if !ok {
                diags.push(Diag::new("E1403", "labState*/labCollections* tests measure a List<Record> state field whose record has id: Int, title: String, value: Int (the Appendix A.1 item shape), but no such field exists".to_string(),
                    1, 1, "declare record LabItem { id: Int, title: String, value: Int } and items: List<LabItem> in state"));
            }
        }
    }

    // Lab migration intrinsics (Phase 1.1) simulate old->new schema
    // saves against probe fields of the screen state: they need at
    // least two String fields (preserved + added-default probes) and
    // two Int fields (preserved + type-changed probes), or the
    // simulation would have nothing honest to measure (E1404).
    {
        let mut used_lab_migration = false;
        for d in &decls {
            let mut c = Vec::new();
            match d {
                Decl::Fun { body, .. } | Decl::Background { body, .. } | Decl::Task { body, .. } => collect_calls_stmts(body, &mut c),
                Decl::Screen { body, .. } => {
                    fn walk3(nodes: &[UiNode], c: &mut Vec<(String, usize, usize)>) {
                        for n in nodes { collect_calls_stmts(&n.handler, c); walk3(&n.children, c); }
                    }
                    walk3(body, &mut c);
                }
                _ => {}
            }
            if c.iter().any(|(n, _, _)| matches!(n.as_str(), "labMigration" | "labMigrationType" | "labMigrationNav")) {
                used_lab_migration = true;
            }
        }
        if used_lab_migration {
            let screen_fields: Option<&Vec<Field>> = decls.iter().find_map(|d| match d {
                Decl::Screen { params, .. } => params.iter()
                    .find(|p| states.contains_key(&p.ty.name))
                    .map(|p| states[p.ty.name.as_str()]),
                _ => None,
            });
            let ok = screen_fields.map(|fs| {
                fs.iter().filter(|f| f.ty.name == "String").count() >= 2
                    && fs.iter().filter(|f| f.ty.name == "Int").count() >= 2
            }).unwrap_or(false);
            if !ok {
                diags.push(Diag::new("E1404", "labMigration* tests simulate schema migration against probe fields and need at least two String and two Int fields in the screen state (preserved, added-default, and type-changed probes), but the state does not have them".to_string(),
                    1, 1, "add String and Int probe/verdict fields to the screen state, or drop the labMigration* calls"));
            }
        }
    }

    // Host-bridge weather facade: fetchWeather/searchCity/currentLocation
    // deliver results into named state fields, so using them without those
    // fields is a compile error naming the missing field (not a silent no-op).
    {
        let mut used: BTreeSet<String> = BTreeSet::new();
        for d in &decls {
            match d {
                Decl::Fun { body, .. } => { let mut c = Vec::new(); collect_calls_stmts(body, &mut c); for (n, _, _) in c { used.insert(n); } }
                Decl::Background { body, .. } => { let mut c = Vec::new(); collect_calls_stmts(body, &mut c); for (n, _, _) in c { used.insert(n); } }
                Decl::Screen { body, .. } => {
                    fn walk(nodes: &[UiNode], used: &mut BTreeSet<String>) {
                        for n in nodes { let mut c = Vec::new(); collect_calls_stmts(&n.handler, &mut c); for (name, _, _) in c { used.insert(name); } walk(&n.children, used); }
                    }
                    walk(body, &mut used);
                }
                _ => {}
            }
        }
        if used.contains("fetchWeather") || used.contains("searchCity") || used.contains("currentLocation") {
            let required = ["location", "latMicro", "lonMicro", "tempF", "condition", "hourly", "loading", "error", "status"];
            for d in &decls {
                if let Decl::Screen { params, line, col, .. } = d {
                    if let Some(sp) = params.iter().find(|p| states.contains_key(&p.ty.name)) {
                        let have: BTreeSet<&str> = states[&sp.ty.name].iter().map(|f| f.name.as_str()).collect();
                        for r in required {
                            if !have.contains(r) {
                                diags.push(Diag::new("E1401",
                                    format!("the weather host bridge delivers results into state field '{}', but {} has no such field — fetched weather would have nowhere to land", r, sp.ty.name),
                                    *line, *col, format!("add a '{}' field to {}", r, sp.ty.name)));
                            }
                        }
                    }
                }
            }
        }
    }

    // Structured concurrency (0.10.0, spec §9): lifecycle-scoped tasks,
    // plain-value results delivered on the UI thread, race freedom by
    // construction. E1701 spawn/cancel in the wrong context, E1702
    // blocking on the UI thread, E1703 state capture / bad delivery
    // target, E1704 unbounded spawn, E1705 channel declaration misuse.
    {
        #[derive(Clone, Copy, PartialEq)]
        enum Ctx { Handler, Task, Fun, Draw, Background }
        let channels: Vec<&Decl> = decls.iter().filter(|d| matches!(d, Decl::Channel { .. })).collect();
        if channels.len() > 1 {
            if let Decl::Channel { line, col, .. } = channels[1] {
                diags.push(Diag::new("E1705", "only one channel declaration per app in this slice — one bounded mailbox keeps backpressure accounting honest",
                    *line, *col, "keep a single channel declaration"));
            }
        }
        for d in &channels {
            if let Decl::Channel { name, capacity, line, col } = d {
                if *capacity < 1 || *capacity > 1024 {
                    diags.push(Diag::new("E1705",
                        format!("channel '{}' capacity {} is not a usable bound — a bounded mailbox holds 1 to 1024 messages; unbounded queues hide backpressure until memory runs out", name, capacity),
                        *line, *col, "declare capacity between 1 and 1024, e.g. channel mailbox capacity 16"));
                }
            }
        }
        let has_channel = !channels.is_empty();
        // App-state fields for spawn delivery-target checking.
        let app_fields: BTreeMap<String, String> = decls.iter().find_map(|d| match d {
            Decl::Screen { params, .. } => params.iter()
                .find(|p| states.contains_key(&p.ty.name))
                .map(|p| states[p.ty.name.as_str()].iter()
                    .map(|f| (f.name.clone(), f.ty.name.clone())).collect()),
            _ => None,
        }).unwrap_or_default();
        for d in &decls {
            if let Decl::Task { name, params, ret, line, col, .. } = d {
                if params.len() > 4 {
                    diags.push(Diag::new("E1703",
                        format!("task '{}' takes {} parameters — tasks receive at most 4 plain values in this slice, copied at spawn", name, params.len()),
                        *line, *col, "pass fewer plain values, or pack them into a record-shaped set of scalars"));
                }
                for p in params {
                    if p.kind != ParamKind::Normal || !matches!(p.ty.name.as_str(), "Int" | "String" | "Bool") {
                        diags.push(Diag::new("E1703",
                            format!("task '{}' parameter '{}' is not a plain Int/String/Bool value — capabilities, state, and inout references cannot cross to a worker, or the race freedom story collapses", name, p.name),
                            p.ty.line, p.ty.col, "pass plain values copied at spawn; results return as values into state"));
                    }
                }
                if let Some(r) = ret {
                    if !matches!(r.name.as_str(), "Int" | "String" | "Bool") {
                        diags.push(Diag::new("E1703",
                            format!("task '{}' returns '{}' — task results are plain Int/String/Bool values delivered into a state field on the UI thread", name, r.name),
                            r.line, r.col, "return Int, String, or Bool"));
                    }
                }
            }
        }
        fn expr_state_span(e: &Expr) -> (usize, usize) {
            match e {
                Expr::Ident(n, l, c) if n == "state" => (*l, *c),
                Expr::Field(b, _) => expr_state_span(b),
                Expr::Index(b, i) => { let s = expr_state_span(b); if s.0 > 1 { s } else { expr_state_span(i) } }
                Expr::Call(f, args, _, _) => {
                    let s = expr_state_span(f);
                    if s.0 > 1 { return s; }
                    for a in args { let s = expr_state_span(&a.expr); if s.0 > 1 { return s; } }
                    (1, 1)
                }
                Expr::Binary(a, _, b) => { let s = expr_state_span(a); if s.0 > 1 { s } else { expr_state_span(b) } }
                Expr::Unary(_, b) => expr_state_span(b),
                _ => (1, 1),
            }
        }
        fn expr_refs_state(e: &Expr) -> bool {
            match e {
                Expr::Ident(n, _, _) => n == "state",
                Expr::Field(b, _) => expr_refs_state(b),
                Expr::Index(b, i) => expr_refs_state(b) || expr_refs_state(i),
                Expr::Call(f, args, _, _) => expr_refs_state(f) || args.iter().any(|a| expr_refs_state(&a.expr)),
                Expr::Binary(a, _, b) => expr_refs_state(a) || expr_refs_state(b),
                Expr::Unary(_, b) => expr_refs_state(b),
                Expr::List(items) => items.iter().any(expr_refs_state),
                Expr::When { subject, .. } => expr_refs_state(subject),
                _ => false,
            }
        }
        #[allow(clippy::too_many_arguments)]
        fn conc_expr(e: &Expr, ctx: Ctx, tasks: &BTreeMap<String, (Vec<Param>, Option<TypeExpr>, usize, usize)>,
                     effects: &BTreeMap<String, BTreeSet<String>>, funs: &BTreeMap<String, (Vec<Param>, bool, usize, usize)>,
                     has_channel: bool, diags: &mut Vec<Diag>) {
            match e {
                Expr::Call(f, args, l, c) => {
                    if let Expr::Ident(name, _, _) = &**f {
                        if ctx == Ctx::Task
                            && effects.get(name).map(|e| e.contains("facade")).unwrap_or(false) {
                            diags.push(Diag::new("E2302",
                                format!("this task calls '{}', which crosses to a declared host facade — the pending queue and host dispatch are UI-thread foreground work, and a worker queueing into them would race the event drain", name),
                                *l, *c, "call the facade from the handler that spawns the task; pass plain values to the worker and deliver its result into state"));
                        }
                        if tasks.contains_key(name) {
                            diags.push(Diag::new("E1701",
                                format!("task '{}' is called directly — a task runs in its screen scope on a worker and delivers its result as a value; calling it inline would block the caller and bypass cancellation", name),
                                *l, *c, format!("spawn {}(...) -> state.field from a handler, or spawn it inside parallel {{ }} in a task", name)));
                        }
                        match name.as_str() {
                            "delay" | "channelSend" | "channelReceive" => {
                                if ctx == Ctx::Handler {
                                    diags.push(Diag::new("E1702",
                                        format!("'{}' blocks, and this is a UI handler — blocking the main thread freezes frames and input; Android will offer to kill the app", name),
                                        *l, *c, "move blocking work into a task and spawn it; the result lands in state on the UI thread"));
                                } else if ctx != Ctx::Task {
                                    diags.push(Diag::new("E1702",
                                        format!("'{}' is a cancellable worker operation — it only has meaning inside a task body, where cancellation can interrupt it", name),
                                        *l, *c, "call delay/channelSend/channelReceive directly in a task body"));
                                }
                                if name != "delay" && !has_channel {
                                    diags.push(Diag::new("E1705",
                                        format!("'{}' uses the mailbox, but no channel is declared — the bound and its backpressure accounting must be in the source", name),
                                        *l, *c, "declare channel mailbox capacity 16"));
                                }
                            }
                            "cancelled" => {
                                if ctx != Ctx::Task {
                                    diags.push(Diag::new("E1701", "cancelled() only has meaning inside a task body — handlers and draw code are not cancellable scopes".to_string(),
                                        *l, *c, "check cancelled() inside the task, between units of work"));
                                }
                            }
                            "cancelTasks" => {
                                if ctx != Ctx::Handler {
                                    diags.push(Diag::new("E1701", "cancelTasks() cancels the current screen scope and belongs in an event handler — draw/background/task code cancelling its own scope would race the frame or itself".to_string(),
                                        *l, *c, "call cancelTasks() from a button handler"));
                                }
                            }
                            "channelReset" => {
                                if ctx != Ctx::Handler {
                                    diags.push(Diag::new("E1705", "channelReset() clears the mailbox and belongs in a handler before spawning producer/consumer tasks".to_string(),
                                        *l, *c, "reset the channel from the handler that spawns the tasks"));
                                }
                                if !has_channel {
                                    diags.push(Diag::new("E1705", "channelReset() uses the mailbox, but no channel is declared".to_string(),
                                        *l, *c, "declare channel mailbox capacity 16"));
                                }
                            }
                            "channelBackpressure" => {
                                if !has_channel {
                                    diags.push(Diag::new("E1705", "channelBackpressure() reads the mailbox counter, but no channel is declared".to_string(),
                                        *l, *c, "declare channel mailbox capacity 16"));
                                }
                            }
                            "sleep" | "blockingRead" => {
                                if ctx == Ctx::Handler {
                                    diags.push(Diag::new("E1702",
                                        format!("'{}' blocks, and this is a UI handler — blocking the main thread freezes frames and input", name),
                                        *l, *c, "move blocking work into a task and spawn it"));
                                }
                            }
                            _ => {
                                // Transitive blocking into a handler is E1702;
                                // a task calling a state-mutating fun is E1703.
                                if ctx == Ctx::Handler {
                                    if let Some(eff) = effects.get(name) {
                                        if eff.contains("block") && !eff.contains("async") {
                                            diags.push(Diag::new("E1702",
                                                format!("this handler calls '{}', which can block — the UI thread would freeze for its duration", name),
                                                *l, *c, "call it from a task and spawn that task; deliver the result into state"));
                                        }
                                    }
                                }
                                if ctx == Ctx::Task {
                                    if let Some((params, _, _, _)) = funs.get(name) {
                                        if params.iter().any(|p| p.kind == ParamKind::Inout || p.kind == ParamKind::Cap) {
                                            diags.push(Diag::new("E1703",
                                                format!("this task calls '{}', which takes state/capability parameters — a worker mutating UI state is exactly the data race structured concurrency makes unrepresentable", name),
                                                *l, *c, "call plain-value functions from tasks; return a value and let the UI thread apply it to state"));
                                        }
                                    }
                                }
                            }
                        }
                    }
                    conc_expr(f, ctx, tasks, effects, funs, has_channel, diags);
                    for a in args { conc_expr(&a.expr, ctx, tasks, effects, funs, has_channel, diags); }
                }
                Expr::Field(b, _) => conc_expr(b, ctx, tasks, effects, funs, has_channel, diags),
                Expr::Index(b, i) => { conc_expr(b, ctx, tasks, effects, funs, has_channel, diags); conc_expr(i, ctx, tasks, effects, funs, has_channel, diags); }
                Expr::Binary(a, _, b) => { conc_expr(a, ctx, tasks, effects, funs, has_channel, diags); conc_expr(b, ctx, tasks, effects, funs, has_channel, diags); }
                Expr::Unary(_, b) => conc_expr(b, ctx, tasks, effects, funs, has_channel, diags),
                Expr::List(items) => for i in items { conc_expr(i, ctx, tasks, effects, funs, has_channel, diags); },
                Expr::When { subject, branches, .. } => {
                    conc_expr(subject, ctx, tasks, effects, funs, has_channel, diags);
                    for (_, body, _, _) in branches { conc_stmts(body, ctx, false, tasks, effects, funs, has_channel, &BTreeMap::new(), diags); }
                }
                _ => {}
            }
        }
        #[allow(clippy::too_many_arguments)]
        fn conc_stmts(stmts: &[Stmt], ctx: Ctx, in_loop: bool,
                      tasks: &BTreeMap<String, (Vec<Param>, Option<TypeExpr>, usize, usize)>,
                      effects: &BTreeMap<String, BTreeSet<String>>,
                      funs: &BTreeMap<String, (Vec<Param>, bool, usize, usize)>,
                      has_channel: bool, app_fields: &BTreeMap<String, String>, diags: &mut Vec<Diag>) {
            for s in stmts {
                match s {
                    Stmt::Val(_, _, e) | Stmt::Expr(e) => {
                        if ctx == Ctx::Task && expr_refs_state(e) {
                            let (sl, sc) = expr_state_span(e);
                            diags.push(Diag::new("E1703", "this task reads state directly — state is UI-thread-confined; pass the plain values it needs as spawn arguments (copied at spawn)".to_string(),
                                sl, sc, "pass state.field values as task arguments"));
                        }
                        conc_expr(e, ctx, tasks, effects, funs, has_channel, diags);
                    }
                    Stmt::Assign(a, b) => {
                        if ctx == Ctx::Task && (expr_refs_state(a) || expr_refs_state(b)) {
                            let (sl, sc) = { let x = expr_state_span(a); if x.0 > 1 { x } else { expr_state_span(b) } };
                            diags.push(Diag::new("E1703", "this task touches state directly — a worker mutating UI state is the data race structured concurrency makes unrepresentable; return a value instead".to_string(),
                                sl, sc, "return a plain value; it is delivered into a state field on the UI thread"));
                        }
                        conc_expr(a, ctx, tasks, effects, funs, has_channel, diags);
                        conc_expr(b, ctx, tasks, effects, funs, has_channel, diags);
                    }
                    Stmt::Return(Some(e)) => {
                        if ctx == Ctx::Task && expr_refs_state(e) {
                            let (sl, sc) = expr_state_span(e);
                            diags.push(Diag::new("E1703", "this task returns state — results are plain values, not references into UI state".to_string(),
                                sl, sc, "return an Int, String, or Bool value"));
                        }
                        conc_expr(e, ctx, tasks, effects, funs, has_channel, diags);
                    }
                    Stmt::Return(None) => {}
                    Stmt::If { cond, then, els } => {
                        conc_expr(cond, ctx, tasks, effects, funs, has_channel, diags);
                        conc_stmts(then, ctx, in_loop, tasks, effects, funs, has_channel, app_fields, diags);
                        conc_stmts(els, ctx, in_loop, tasks, effects, funs, has_channel, app_fields, diags);
                    }
                    Stmt::While { cond, body } => {
                        conc_expr(cond, ctx, tasks, effects, funs, has_channel, diags);
                        conc_stmts(body, ctx, true, tasks, effects, funs, has_channel, app_fields, diags);
                    }
                    Stmt::Spawn { call, target, line, col } => {
                        if ctx != Ctx::Handler && ctx != Ctx::Task {
                            diags.push(Diag::new("E1701",
                                "spawn is only legal in an event handler or a task body — draw/widget/background code has no screen scope to own the task, and spawning there would repeat every frame or outlive the screen".to_string(),
                                *line, *col, "spawn from a button handler: spawn myTask(...) -> state.field"));
                        }
                        if in_loop {
                            diags.push(Diag::new("E1704",
                                "spawn inside a loop is unbounded — the task count would depend on runtime data, with no scope bound for the energy or memory budget to check".to_string(),
                                *line, *col, "spawn a fixed set, e.g. parallel { spawn a() -> state.x; spawn b() -> state.y }, and let one task loop over the work"));
                        }
                        match call {
                            Expr::Call(f, args, _, _) => {
                                if let Expr::Ident(name, _, _) = &**f {
                                    match tasks.get(name) {
                                        None => diags.push(Diag::new("E1701",
                                            format!("spawn names '{}', which is not a declared task — only task declarations run in a lifecycle scope", name),
                                            *line, *col, format!("declare task {}(...) {{ ... }} and spawn it", name))),
                                        Some((params, ret, _, _)) => {
                                            if args.len() != params.len() {
                                                diags.push(Diag::new("E1703",
                                                    format!("spawn {} passes {} arguments but the task takes {} plain values", name, args.len(), params.len()),
                                                    *line, *col, "pass exactly the declared plain-value arguments"));
                                            }
                                            for a in args {
                                                if matches!(&a.expr, Expr::Ident(n, _, _) if n == "state") {
                                                    diags.push(Diag::new("E1703", "spawn passes the whole state value to a worker — pass the plain fields it needs, copied at spawn".to_string(),
                                                        *line, *col, "pass state.field values as arguments"));
                                                }
                                                conc_expr(&a.expr, ctx, tasks, effects, funs, has_channel, diags);
                                            }
                                            // Delivery target.
                                            match (ctx, target) {
                                                (_, None) => diags.push(Diag::new("E1703",
                                                    format!("spawn {} has no delivery target — a task result must land somewhere the UI thread owns, or it is fire-and-forget", name),
                                                    *line, *col, "write spawn task(...) -> state.field")),
                                                (Ctx::Handler, Some(Expr::Field(b, field))) => {
                                                    let base_ok = matches!(&**b, Expr::Ident(n, _, _) if n == "state");
                                                    let field_ty = app_fields.get(field);
                                                    let ret_ty = ret.as_ref().map(|r| r.name.as_str()).unwrap_or("Unit");
                                                    let type_ok = matches!((ret_ty, field_ty.map(|s| s.as_str())),
                                                        ("String", Some("String")) | ("Int", Some("Int")) | ("Bool", Some("Bool")));
                                                    if !base_ok || field_ty.is_none() {
                                                        diags.push(Diag::new("E1703",
                                                            format!("spawn {} delivers into '{}', which is not a state field — results are applied to state on the UI thread only", name, field),
                                                            *line, *col, "deliver into a declared state field: spawn task(...) -> state.field"));
                                                    } else if !type_ok {
                                                        diags.push(Diag::new("E1703",
                                                            format!("spawn {} returns {} but state.{} is {} — the delivered value must fit the field it lands in", name, ret_ty, field, field_ty.map(|s| s.as_str()).unwrap_or("?")),
                                                            *line, *col, "match the task return type to the state field type"));
                                                    }
                                                }
                                                (Ctx::Handler, Some(_)) => diags.push(Diag::new("E1703",
                                                    "spawn in a handler must deliver into a state field — locals die with the handler while the task is still running".to_string(),
                                                    *line, *col, "write spawn task(...) -> state.field")),
                                                (Ctx::Task, Some(Expr::Ident(local, _, _))) => {
                                                    if local == "state" {
                                                        diags.push(Diag::new("E1703", "spawn inside a task cannot deliver into state — the parent task joins its children and returns one value to the UI thread".to_string(),
                                                            *line, *col, "deliver into a local: parallel { spawn child() -> result }"));
                                                    }
                                                }
                                                (Ctx::Task, Some(_)) => diags.push(Diag::new("E1703",
                                                    "spawn inside a task must deliver into a local variable — state is UI-thread-confined and the parent joins before returning".to_string(),
                                                    *line, *col, "declare var result = 0, then parallel { spawn child() -> result }")),
                                                _ => {}
                                            }
                                        }
                                    }
                                } else {
                                    diags.push(Diag::new("E1701", "spawn needs a task name: spawn myTask(...) -> state.field".to_string(),
                                        *line, *col, "declare a task and spawn it by name"));
                                }
                            }
                            _ => diags.push(Diag::new("E1701", "spawn needs a task call: spawn myTask(...) -> state.field".to_string(),
                                *line, *col, "declare a task and spawn it by name")),
                        }
                    }
                    Stmt::Arena { body, .. } => {
                        conc_stmts(body, ctx, in_loop, tasks, effects, funs, has_channel, app_fields, diags);
                    }
                    Stmt::Parallel { body, line, col } => {
                        if ctx != Ctx::Handler && ctx != Ctx::Task {
                            diags.push(Diag::new("E1701", "parallel { } spawns tasks and is only legal in a handler or task body — it needs a screen scope to own its children".to_string(),
                                *line, *col, "use parallel { } in a button handler or inside a task"));
                        }
                        if in_loop {
                            diags.push(Diag::new("E1704", "parallel { } inside a loop spawns an unbounded number of tasks".to_string(),
                                *line, *col, "spawn a fixed parallel set outside the loop"));
                        }
                        let spawns = body.iter().filter(|x| matches!(x, Stmt::Spawn { .. })).count();
                        if spawns != body.len() || body.is_empty() {
                            diags.push(Diag::new("E1701", "parallel { } contains only spawn statements — children run concurrently and join in declaration order".to_string(),
                                *line, *col, "write parallel { spawn a() -> state.x; spawn b() -> state.y }"));
                        }
                        if body.len() > 16 {
                            diags.push(Diag::new("E1704",
                                format!("parallel {{ }} spawns {} tasks — the structured bound is 16 children per scope in this slice, so thread and memory budgets stay checkable", body.len()),
                                *line, *col, "split the work into fewer, larger tasks"));
                        }
                        conc_stmts(body, ctx, false, tasks, effects, funs, has_channel, app_fields, diags);
                    }
                    Stmt::WithTimeout { ms, body, line, col } => {
                        if ctx != Ctx::Handler && ctx != Ctx::Task {
                            diags.push(Diag::new("E1701", "withTimeout { } bounds spawned tasks and is only legal in a handler or task body".to_string(),
                                *line, *col, "wrap spawn/parallel in withTimeout(ms) { ... } in a handler or task"));
                        }
                        if !body.iter().all(|x| matches!(x, Stmt::Spawn { .. } | Stmt::Parallel { .. })) || body.is_empty() {
                            diags.push(Diag::new("E1701", "withTimeout { } contains only spawn/parallel statements — the deadline cancels its children and labels the delivery".to_string(),
                                *line, *col, "write withTimeout(200) { spawn slow() -> state.field }"));
                        }
                        conc_expr(ms, ctx, tasks, effects, funs, has_channel, diags);
                        conc_stmts(body, ctx, in_loop, tasks, effects, funs, has_channel, app_fields, diags);
                    }
                }
            }
        }
        fn conc_ui(nodes: &[UiNode], tasks: &BTreeMap<String, (Vec<Param>, Option<TypeExpr>, usize, usize)>,
                   effects: &BTreeMap<String, BTreeSet<String>>,
                   funs: &BTreeMap<String, (Vec<Param>, bool, usize, usize)>,
                   has_channel: bool, app_fields: &BTreeMap<String, String>, diags: &mut Vec<Diag>) {
            for n in nodes {
                for a in &n.args { conc_expr(&a.expr, Ctx::Draw, tasks, effects, funs, has_channel, diags); }
                conc_stmts(&n.handler, Ctx::Handler, false, tasks, effects, funs, has_channel, app_fields, diags);
                conc_ui(&n.children, tasks, effects, funs, has_channel, app_fields, diags);
            }
        }
        for d in &decls {
            match d {
                Decl::Fun { body, draw, .. } => conc_stmts(body, if *draw { Ctx::Draw } else { Ctx::Fun }, false, &tasks, &effects, &funs, has_channel, &app_fields, &mut diags),
                Decl::Task { body, .. } => conc_stmts(body, Ctx::Task, false, &tasks, &effects, &funs, has_channel, &app_fields, &mut diags),
                Decl::Screen { body, .. } => conc_ui(body, &tasks, &effects, &funs, has_channel, &app_fields, &mut diags),
                Decl::Background { body, .. } => conc_stmts(body, Ctx::Background, false, &tasks, &effects, &funs, has_channel, &app_fields, &mut diags),
                Decl::Widget { body, .. } => {
                    for n in body { for a in &n.args { conc_expr(&a.expr, Ctx::Draw, &tasks, &effects, &funs, has_channel, &mut diags); } }
                }
                _ => {}
            }
        }
    }

    // Memory/layout + interop (0.11.0, spec §4/§10): frame arenas with
    // escape checking (E1801/E1802), generational handle pools (E1803),
    // layout pins (E1804), and the C ABI boundary — plain types only
    // (E1902), bundled source required (E1903; existence is verified by
    // `laghu check/build` against the .laghu file's directory).
    {
        let pools: Vec<&Decl> = decls.iter().filter(|d| matches!(d, Decl::Pool { .. })).collect();
        if pools.len() > 1 {
            if let Decl::Pool { line, col, .. } = pools[1] {
                diags.push(Diag::new("E1803", "only one handle pool per app in this slice — one pool keeps generation accounting honest",
                    *line, *col, "keep a single pool declaration"));
            }
        }
        for d in &pools {
            if let Decl::Pool { name, capacity, line, col } = d {
                if *capacity < 1 || *capacity > 4096 {
                    diags.push(Diag::new("E1803",
                        format!("pool '{}' capacity {} is not a usable bound — a handle pool holds 1 to 4096 slots; the bound is what makes stale-handle detection and memory accounting checkable", name, capacity),
                        *line, *col, "declare capacity between 1 and 4096, e.g. pool scratch capacity 64"));
                }
            }
        }
        let has_pool = !pools.is_empty();
        for d in &decls {
            if let Decl::Record { name, layout, line, col, .. } = d {
                if let Some(l) = layout {
                    if !matches!(l.as_str(), "soa" | "aos" | "packed") {
                        diags.push(Diag::new("E1804",
                            format!("@layout({}) on record '{}' is not a layout the compiler can report — layouts are soa, aos, or packed", l, name),
                            *line, *col, "write @layout(aos), @layout(soa), or @layout(packed) above the record"));
                    }
                }
            }
            if let Decl::Extern { name, params, ret, source, line, col, .. } = d {
                for p in params {
                    if p.kind != ParamKind::Normal || !matches!(p.ty.name.as_str(), "Int" | "String" | "Bool" | "F64") || !p.ty.args.is_empty() {
                        diags.push(Diag::new("E1902",
                            format!("extern '{}' parameter '{}' has type '{}' — the C ABI boundary carries plain Int/String/Bool/F64 values only; state, capabilities, lists, and records have no C representation the ownership checker can verify", name, p.name, p.ty.name),
                            p.ty.line, p.ty.col, "pass plain values across the boundary; convert lists/records to scalars on the Laghu side"));
                    }
                }
                if let Some(r) = ret {
                    if !matches!(r.name.as_str(), "Int" | "String" | "Bool" | "F64" | "Unit") || !r.args.is_empty() {
                        diags.push(Diag::new("E1902",
                            format!("extern '{}' returns '{}' — FFI results are plain Int/String/Bool/F64 values copied into Laghu ownership", name, r.name),
                            r.line, r.col, "return a plain value; String results are copied out of the C buffer immediately"));
                    }
                }
                match source {
                    None => diags.push(Diag::new("E1903",
                        format!("extern '{}' has no bundled source — an FFI declaration without the C/Rust file it links is a link error waiting for the device", name),
                        *line, *col, format!("add source \"{}.c\" (or .rs) naming the bundled file beside the .laghu source", name))),
                    Some(src) if !(src.ends_with(".c") || src.ends_with(".rs")) || src.contains('/') || src.contains('\\') => {
                        diags.push(Diag::new("E1903",
                            format!("extern '{}' source \"{}\" is not a bundled .c/.rs file name — sources live beside the .laghu file and are copied into the build", name, src),
                            *line, *col, "write source \"lab_native.c\" or source \"rust_ffi.rs\""));
                    }
                    _ => {}
                }
            }
        }
        #[derive(Clone, Copy, PartialEq)]
        enum MCtx { Handler, Task, Fun, Draw, Background }
        fn expr_refs(e: &Expr, names: &BTreeSet<String>) -> bool {
            match e {
                Expr::Ident(n, _, _) => names.contains(n),
                Expr::Field(b, _) => expr_refs(b, names),
                Expr::Index(b, i) => expr_refs(b, names) || expr_refs(i, names),
                Expr::Call(f, args, _, _) => {
                    if let Expr::Ident(n, _, _) = &**f {
                        if n == "arenaString" { return true; }
                    }
                    expr_refs(f, names) || args.iter().any(|a| expr_refs(&a.expr, names))
                }
                Expr::Binary(a, _, b) => expr_refs(a, names) || expr_refs(b, names),
                Expr::Unary(_, b) => expr_refs(b, names),
                Expr::List(items) => items.iter().any(|i| expr_refs(i, names)),
                Expr::When { subject, .. } => expr_refs(subject, names),
                Expr::Str(t) => names.iter().any(|n| t.contains(&format!("${{{}}}", n)) || t.contains(&format!("${{{}.", n))),
                _ => false,
            }
        }
        fn is_state_field(e: &Expr) -> bool {
            matches!(e, Expr::Field(b, _) if matches!(&**b, Expr::Ident(n, _, _) if n == "state"))
        }
        #[allow(clippy::too_many_arguments)]
        fn mem_expr(e: &Expr, ctx: MCtx, arena_depth: usize, has_pool: bool,
                    funs: &BTreeMap<String, (Vec<Param>, bool, usize, usize)>,
                    arena_locals: &BTreeSet<String>, diags: &mut Vec<Diag>) {
            match e {
                Expr::Call(f, args, l, c) => {
                    if let Expr::Ident(name, _, _) = &**f {
                        match name.as_str() {
                            "arenaString" | "arenaBytes" => {
                                if ctx == MCtx::Draw || ctx == MCtx::Background {
                                    diags.push(Diag::new("E1802",
                                        format!("'{}' allocates arena temporaries in draw/background code — draw is pure and background work is brief batched io; arenas belong in handlers and tasks where the frame scope is explicit", name),
                                        *l, *c, "allocate arena temporaries in a handler/task and store only plain results in state"));
                                } else if arena_depth == 0 {
                                    diags.push(Diag::new("E1802",
                                        format!("'{}' is called outside an arena block — there is no frame scope to free the temporaries whole, so they would leak or dangle", name),
                                        *l, *c, "wrap the work in arena { ... } so temporaries die together at block end"));
                                }
                            }
                            "handleAlloc" | "handleGet" | "handleFree" | "handleStats" => {
                                if !has_pool {
                                    diags.push(Diag::new("E1803",
                                        format!("'{}' uses the handle pool, but no pool is declared — capacity and generation accounting must be in the source", name),
                                        *l, *c, "declare pool scratch capacity 64"));
                                }
                                if ctx == MCtx::Draw || ctx == MCtx::Background {
                                    diags.push(Diag::new("E1802",
                                        format!("'{}' mutates/reads the handle pool in draw/background code — draw is a pure function of state; pool work belongs in handlers and tasks", name),
                                        *l, *c, "do handle work in a handler/task and draw from state"));
                                }
                            }
                            _ => {
                                // Arena value passed to a state-mutating
                                // function could be stored past the block.
                                if arena_depth > 0 && args.iter().any(|a| expr_refs(&a.expr, arena_locals)) {
                                    if let Some((params, _, _, _)) = funs.get(name) {
                                        if params.iter().any(|p| p.kind == ParamKind::Inout) {
                                            diags.push(Diag::new("E1801",
                                                format!("an arena temporary is passed to '{}', which mutates state — the value could be stored past the arena block and dangle after the whole-arena free", name),
                                                *l, *c, "copy the plain result out of the arena first, or do the state write inside the block from scalar summaries"));
                                        }
                                    }
                                }
                            }
                        }
                    }
                    mem_expr(f, ctx, arena_depth, has_pool, funs, arena_locals, diags);
                    for a in args { mem_expr(&a.expr, ctx, arena_depth, has_pool, funs, arena_locals, diags); }
                }
                Expr::Field(b, _) => mem_expr(b, ctx, arena_depth, has_pool, funs, arena_locals, diags),
                Expr::Index(b, i) => { mem_expr(b, ctx, arena_depth, has_pool, funs, arena_locals, diags); mem_expr(i, ctx, arena_depth, has_pool, funs, arena_locals, diags); }
                Expr::Binary(a, _, b) => { mem_expr(a, ctx, arena_depth, has_pool, funs, arena_locals, diags); mem_expr(b, ctx, arena_depth, has_pool, funs, arena_locals, diags); }
                Expr::Unary(_, b) => mem_expr(b, ctx, arena_depth, has_pool, funs, arena_locals, diags),
                Expr::List(items) => for i in items { mem_expr(i, ctx, arena_depth, has_pool, funs, arena_locals, diags); },
                Expr::When { subject, branches, .. } => {
                    mem_expr(subject, ctx, arena_depth, has_pool, funs, arena_locals, diags);
                    for (_, body, _, _) in branches {
                        mem_stmts(body, ctx, arena_depth, has_pool, funs, arena_locals.clone(), BTreeSet::new(), diags);
                    }
                }
                _ => {}
            }
        }
        #[allow(clippy::too_many_arguments)]
        fn mem_stmts(stmts: &[Stmt], ctx: MCtx, arena_depth: usize, has_pool: bool,
                     funs: &BTreeMap<String, (Vec<Param>, bool, usize, usize)>,
                     mut arena_locals: BTreeSet<String>, mut handle_locals: BTreeSet<String>,
                     diags: &mut Vec<Diag>) {
            for s in stmts {
                match s {
                    Stmt::Val(name, ann, e) => {
                        mem_expr(e, ctx, arena_depth, has_pool, funs, &arena_locals, diags);
                        // Arena list locals (0.30.2): scratch lists
                        // live in an arena block and die with it.
                        if ann.as_ref().map(|a| a.name.as_str()) == Some("List") {
                            if arena_depth == 0 {
                                diags.push(Diag::new("E1801",
                                    format!("list local '{}' outside an arena block — scratch lists are arena values freed whole at block end", name),
                                    1, 1, "wrap it in arena scratch { var xs: List<Int> = [] ... }"));
                            } else { arena_locals.insert(name.clone()); }
                        }
                        // Only arena *string* temporaries are tracked:
                        // scalar summaries (arenaBytes/arenaUsed counts,
                        // checksums) are plain copies and may leave.
                        // A call consuming an arena string returns a
                        // plain copied value (checksum, reversed copy);
                        // only direct copies of the temporary track.
                        let is_arena_string = matches!(e, Expr::Call(f, _, _, _)
                            if matches!(&**f, Expr::Ident(n, _, _) if n == "arenaString"))
                            || matches!(e, Expr::Ident(n, _, _) if arena_locals.contains(n))
                            || matches!(e, Expr::Str(_)) && expr_refs(e, &arena_locals);
                        if is_arena_string {
                            if arena_depth == 0 {
                                diags.push(Diag::new("E1801",
                                    format!("'{}' holds an arena temporary outside its arena block — the arena was freed whole at block end, so this value dangles", name),
                                    1, 1, "use arena temporaries inside the block; copy a plain summary out before it ends"));
                            } else {
                                arena_locals.insert(name.clone());
                            }
                        }
                        if matches!(e, Expr::Call(f, _, _, _) if matches!(&**f, Expr::Ident(n, _, _) if n == "handleAlloc")) {
                            handle_locals.insert(name.clone());
                        }
                    }
                    Stmt::Assign(a, b) => {
                        mem_expr(a, ctx, arena_depth, has_pool, funs, &arena_locals, diags);
                        mem_expr(b, ctx, arena_depth, has_pool, funs, &arena_locals, diags);
                        // Scalar summaries out of an arena list
                        // (xs[i], xs.count, arithmetic on them) are
                        // plain copies, not escapes (0.30.2).
                        fn scalar_summary(e: &Expr, locals: &BTreeSet<String>) -> bool {
                            match e {
                                Expr::Index(base, _) => matches!(&**base, Expr::Ident(n,_,_) if locals.contains(n)),
                                Expr::Field(base, f) => f=="count" && matches!(&**base, Expr::Ident(n,_,_) if locals.contains(n)),
                                Expr::Binary(a,_,b) => scalar_summary(a,locals) && scalar_summary(b,locals)
                                    || (scalar_summary(a,locals) && !expr_refs(b,locals))
                                    || (scalar_summary(b,locals) && !expr_refs(a,locals)),
                                _ => false,
                            }
                        }
                        if expr_refs(b, &arena_locals) && !scalar_summary(b, &arena_locals) {
                            let target_arena_local = matches!(a, Expr::Ident(n, _, _) if arena_locals.contains(n));
                            if !target_arena_local {
                                diags.push(Diag::new("E1801",
                                    "an arena temporary escapes into state or an outer variable — the arena is freed whole at block end, so the stored value would dangle after rotation, process death, or the next frame".to_string(),
                                    1, 1, "store a plain copy/summary (length, checksum, stats) in state; keep arena bytes inside the block"));
                            }
                        }
                        if is_state_field(a) && expr_refs(b, &handle_locals) {
                            diags.push(Diag::new("E1803",
                                "a generational handle is stored in state — handles are runtime pool references; persisting one resurrects a stale slot after process death".to_string(),
                                1, 1, "keep the handle in a local; store a plain serializable id in state if the identity must survive"));
                        }
                    }
                    Stmt::Expr(e) => mem_expr(e, ctx, arena_depth, has_pool, funs, &arena_locals, diags),
                    Stmt::Return(Some(e)) => {
                        mem_expr(e, ctx, arena_depth, has_pool, funs, &arena_locals, diags);
                        if expr_refs(e, &arena_locals) {
                            diags.push(Diag::new("E1801",
                                "an arena temporary is returned — the caller would receive a value whose arena is freed whole at block end".to_string(),
                                1, 1, "return a plain copy/summary computed inside the block"));
                        }
                    }
                    Stmt::Return(None) => {}
                    Stmt::If { cond, then, els } => {
                        mem_expr(cond, ctx, arena_depth, has_pool, funs, &arena_locals, diags);
                        mem_stmts(then, ctx, arena_depth, has_pool, funs, arena_locals.clone(), handle_locals.clone(), diags);
                        mem_stmts(els, ctx, arena_depth, has_pool, funs, arena_locals.clone(), handle_locals.clone(), diags);
                    }
                    Stmt::While { cond, body } => {
                        mem_expr(cond, ctx, arena_depth, has_pool, funs, &arena_locals, diags);
                        mem_stmts(body, ctx, arena_depth, has_pool, funs, arena_locals.clone(), handle_locals.clone(), diags);
                    }
                    Stmt::Spawn { call, .. } => {
                        if let Expr::Call(_, args, l, c) = call {
                            if args.iter().any(|a| expr_refs(&a.expr, &arena_locals)) {
                                diags.push(Diag::new("E1801",
                                    "an arena temporary is passed to a spawned task — the task may run after the arena block frees whole on this thread".to_string(),
                                    *l, *c, "pass plain copied values to tasks; allocate a fresh arena inside the task"));
                            }
                        }
                        mem_expr(call, ctx, arena_depth, has_pool, funs, &arena_locals, diags);
                    }
                    Stmt::Parallel { body, .. } | Stmt::WithTimeout { body, .. } => {
                        mem_stmts(body, ctx, arena_depth, has_pool, funs, arena_locals.clone(), handle_locals.clone(), diags);
                    }
                    Stmt::Arena { body, line, col, .. } => {
                        if ctx == MCtx::Draw || ctx == MCtx::Background {
                            diags.push(Diag::new("E1802",
                                "an arena block in draw/background code — draw is pure (no allocation effects in the frame) and background work is brief batched io; arenas belong in handlers and tasks".to_string(),
                                *line, *col, "move arena work into an event handler or task"));
                        }
                        if arena_depth >= 1 {
                            diags.push(Diag::new("E1802",
                                "nested arena blocks — one frame arena per scope in this slice, so the high-water mark and whole-free point stay unambiguous".to_string(),
                                *line, *col, "flatten into the outer arena block, or finish it before opening another"));
                        }
                        mem_stmts(body, ctx, arena_depth + 1, has_pool, funs, arena_locals.clone(), handle_locals.clone(), diags);
                    }
                }
            }
        }
        fn mem_ui(nodes: &[UiNode], has_pool: bool,
                  funs: &BTreeMap<String, (Vec<Param>, bool, usize, usize)>, diags: &mut Vec<Diag>) {
            for n in nodes {
                for a in &n.args { mem_expr(&a.expr, MCtx::Draw, 0, has_pool, funs, &BTreeSet::new(), diags); }
                mem_stmts(&n.handler, MCtx::Handler, 0, has_pool, funs, BTreeSet::new(), BTreeSet::new(), diags);
                mem_ui(&n.children, has_pool, funs, diags);
            }
        }
        for d in &decls {
            match d {
                Decl::Fun { body, draw, .. } => mem_stmts(body, if *draw { MCtx::Draw } else { MCtx::Fun }, 0, has_pool, &funs, BTreeSet::new(), BTreeSet::new(), &mut diags),
                Decl::Task { body, .. } => mem_stmts(body, MCtx::Task, 0, has_pool, &funs, BTreeSet::new(), BTreeSet::new(), &mut diags),
                Decl::Screen { body, .. } => mem_ui(body, has_pool, &funs, &mut diags),
                Decl::Background { body, .. } => mem_stmts(body, MCtx::Background, 0, has_pool, &funs, BTreeSet::new(), BTreeSet::new(), &mut diags),
                Decl::Widget { body, .. } => {
                    for n in body {
                        for a in &n.args { mem_expr(&a.expr, MCtx::Draw, 0, has_pool, &funs, &BTreeSet::new(), &mut diags); }
                    }
                }
                _ => {}
            }
        }
    }

    diags.extend(mutation_lint_diags(&decls));

    // De-duplicate identical diagnostics (several checkers can name
    // the same defect, e.g. E1301 unknown function).
    {
        let mut seen: BTreeSet<(&'static str, usize, usize, String)> = BTreeSet::new();
        diags.retain(|d| seen.insert((d.code, d.line, d.col, d.message.clone())));
    }
    // Lints (0.30.1) never fail the check: split warnings out.
    let (warnings, errors): (Vec<Diag>, Vec<Diag>) = diags.into_iter().partition(|d| d.warning);
    if errors.is_empty() { Ok(Program { decls, effects, source_bytes: 0, vendored_bytes: 0, modules: Vec::new(), warnings }) } else { Err(errors) }
}
