// toolchain — part of the laghu compiler (module map in main.rs).
use crate::*;
use std::collections::BTreeSet;
use std::fmt::Write as _;

// ---------- toolchain (0.12.0, spec §11.9): fix/context/preview/fmt,
// incremental check cache, hot-reload simulation, error gallery ----------
// Token efficiency is measured, not asserted: context dumps report
// their size against the source, diagnostics carry machine-applicable
// fixes where safe, and every error code has a fix suggestion below.

pub(crate) const ERROR_CODE_FIXES: &[(&str, &str)] = &[
    ("E0000", "check the path/permissions and retry"),
    ("E0001", "check the syntax here"),
    ("E0002", "close the string with a double quote"),
    ("E0003", "remove this character"),
    ("E1001", "add a descriptive label/hint (laghu fix inserts a placeholder)"),
    ("E1002", "make the touch target at least 48.dp (laghu fix applies this)"),
    ("E1101", "pass a cap Location parameter into this function"),
    ("E1201", "add the missing when branch or an else"),
    ("E1301", "declare it or fix the name"),
    ("E1302", "rename one of the duplicates"),
    ("E1303", "use a declared screen/state name here"),
    ("E1304", "use rect/circle/line/drawText inside canvas"),
    ("E1305", "check the UI node kind and its arguments"),
    ("E1401", "add the named state field (laghu fix inserts a stub)"),
    ("E1402", "add labResult: String to state (laghu fix inserts it)"),
    ("E1403", "declare the LabItem record + items: List<LabItem> field"),
    ("E1404", "add two String and two Int probe fields to state"),
    ("E1501", "navigate to a declared screen"),
    ("E1502", "move navigation into an event handler"),
    ("E1503", "rename one of the duplicate screens"),
    ("E1504", "use one shared state type across screens"),
    ("E1601", "name a String state field in shareTarget"),
    ("E1602", "use mime text/plain or text/*"),
    ("E1603", "write the deep link as scheme://host/path"),
    ("E1604", "move share/SAF calls into an event handler"),
    ("E1701", "spawn tasks from handlers, not draw/widget/background"),
    ("E1702", "move blocking work into a task and spawn it"),
    ("E1703", "pass plain values to tasks; deliver results to a field"),
    ("E1704", "bound the spawn count (no spawn in loops)"),
    ("E1705", "declare channel mailbox capacity N before use"),
    ("E1801", "copy a scalar summary out of the arena, not the arena value"),
    ("E1802", "use arenas/handles in handlers/tasks, one level deep"),
    ("E1803", "keep handles out of state; store plain ids instead"),
    ("E1804", "pin @layout(aos|soa|packed)"),
    ("E1901", "call externs from handlers/tasks, not draw/background"),
    ("E1902", "use plain Int/String/Bool/F64 FFI types"),
    ("E1903", "add the bundled source file beside the .laghu source"),
    ("E2001", "move io/block work into an event handler or task"),
    ("E2101", "use a background interval of at least 15m"),
    ("E2102", "keep gps/block/polling/draw out of background work"),
    ("E2103", "use text(...) lines in a widget"),
    ("E2104", "keep one background/widget declaration per app"),
    ("E2201", "raise the wakeup budget or lengthen the interval"),
    ("E2202", "add @polling(reason = \"...\") or stop polling"),
    ("E2203", "declare wakeLock with justification and timeout"),
    ("E2204", "declare a notification surface before notify()"),
    ("E2301", "declare the facade once with plain types, declarable effects, and an android.permission.* name"),
    ("E2302", "call facades from a foreground handler; draw from the into field"),
    ("E2303", "name an into state field matching the facade return type"),
    ("E2401", "declare memory caps 1..8192 MB with heap cap within PSS cap"),
    ("E2402", "declare allocation budgets 1..67108864 bytes with frame within handler"),
    ("E2403", "declare coldStartCapMs 1..30000 and size caps with native within APK"),
    ("E2404", "raise vendoredCapKb deliberately or trim the vendor/ dependency"),
    ("E3001", "store only serializable values in state"),
    ("E3101", "use List<String>, List<Int>, List<Record>, Map<String, Int>, Map<String, String>, Set<String>, or Set<Int>"),
    ("E3102", "collection methods only on List/Map fields, never in draw"),
    ("E3103", "record fields must be scalar or String"),
    ("E3104", "pass an Int index and an element of the list type"),
    ("E3105", "filter/map take a named pure (item: T) -> Bool/T function"),
    ("E3106", "sort() for Int/String, sortBy(field) for records"),
    ("E3107", "row template binds text(item.field) / imagePlaceholder(label)"),
    ("E3201", "change the value to the required type (templates join strings)"),
    ("E3202", "use a declared field/member name"),
    ("E3203", "pass exactly the declared arguments"),
    ("E3204", "make the condition a Bool"),
    ("E3205", "return a value of the declared return type"),
    ("E3206", "handle the absent case, or make the type plain (not T?)"),
    ("E3207", "pass the capability itself to a cap parameter; never store it"),
    ("E3208", "use a declared state/record/enum or Int/F64/Bool/String/List type"),
    ("E3301", "declare games: List<Game> with title/system/uri/coverUri/sizeKb/favourite/lastPlayedDay/playCount for library intrinsics"),
    ("E3302", "list select = state.<Int field>, grid = true/false, cover(item.<String field>, label = \"...\")"),
    ("E3401", "declare each type parameter once and use it in a parameter/return type; @specialize needs <T>"),
    ("E3402", "dictionary-fallback generics support return/equality/passing on; call with a concrete type to specialize by default, or mark @specialize for arithmetic/fields/List<T>"),
    ("E3403", "pass arguments that infer one type per type parameter"),
    ("E3501", "add the missing ok/err or some/none branch (or else) — handling failure is not optional"),
    ("E3502", "apply ? only to Result/Option inside a function returning Result/Option"),
    ("E3503", "ok(value)/err(value)/some(value)/none(); Result fields are value/error/isOk/isErr; keep Result out of state"),
    ("E3701", "break the import cycle via a shared third module"),
    ("E3702", "call the module pub surface, or make the declaration pub"),
    ("E3703", "fix the import path (relative to importer; vendored deps under vendor/)"),
    ("E3801", "use https://, or declare allowCleartext \"reason\" for a local/dev endpoint"),
    ("E3901", "use a declared inputType/autofill/imeAction/liveRegion value"),
    ("E3902", "customAction on a button; distinct integer focusOrder ranks"),
    ("E3903", "theme = \"material\" is the only preset; declare it once"),
    ("E3904", "app identity: one app declaration; package is dotted lowercase segments; version non-empty; code a positive integer"),
    ("E3905", "tick: one foreground tick per app; sub-second (min 100ms) only with when <boolField>"),
    ("E3906", "pin each android/deps.txt line as group:artifact:version aar|jar <bytes> sha256=<64 hex> (exact size+hash of the fetched artifact; no floating versions)"),
    ("E3907", "transient on state fields only; fun onBack(inout state: S) / fun onPause(inout state: S) exactly, or rename"),
    ("E3908", "catalogue: List<Entry> with Entry exactly { title/kind/uri: String, sizeKb: Int, favourite: Bool, playCount/resumeMs: Int } plus the safCmd facade, or rename the field"),
    ("E4001", "parallax only on a scene or a clipped canvas/background layer (factor -1..1); flow children cannot parallax"),
    ("E4002", "measured drawText: ellipsize end|middle|start|none and wrap need maxWidth > 0; maxLines a positive integer (wrap for >1); fontScale system|none; align start|center|end"),
    ("E4003", "font role: declare font <role> { family, weight 1..1000, axes \"tag=value,...\", features, tabular, opsz 6..144, italic }; reference font = \"<role>\""),
    ("E4004", "scene(label, height, parallax) { background { draw commands } foreground... }: one background first, clipped, foreground after"),
    ("E4005", "event <name>: <Scalar|Record> into <field>: state must carry the checked landing field(s) (record flattens to into<Field>)"),
    ("E4006", "typed facade: record params/results flatten (scalar fields, queue width <= 8); requires <field> must name a plain state field; result lands in into<Field>"),
    ("E4007", "sheet/dialog(label, open = state.<Bool>) { ... } (no nesting); switch needs label and bind = state.<Bool> or a handler"),
    ("E4008", "contrast: declared/inline colour pair must meet min (default 4.5) or carry a non-empty waiver/contrastWaiver reason"),
    ("E4010", "brain mode: declare brain once, with no screen/widget/background/tick; state plus exposed funs are the bridge surface"),
    ("E4011", "canvas hit region: hit(label, x, y, w, h) needs w and h at least 48 logical units and a label"),
    ("E4012", "primitive arguments: unknown/duplicate named arguments are refused; segmented/stepper bind Int (segmented options pipe-separated), chip selected Bool, progress value/max numeric; material/spacing tokens are numeric expressions, shadowDirection/align/statusBarIcons vocabularies are closed, scrollbar = true is refused, statusBarIcons sits beside windowBackground"),
    ("E4009", "mutation lint (warning): collection rebuild/record-field mutation inside a loop path-copies or clones every iteration (append and indexed assignment are in-place on unshared nodes since 0.30.3); batch into a scratch list and assign once, or sortWith a named comparator"),
];

pub(crate) fn expr_summary(e: &Expr) -> String {
    match e {
        Expr::Int(n) => n.to_string(),
        Expr::Float(f) => float_lit(*f),
        Expr::Str(s) => format!("\"{}\"", s),
        Expr::Bool(b) => b.to_string(),
        Expr::Dp(v) => format!("{}.dp", *v as i64),
        Expr::Ident(n, _, _) => n.clone(),
        Expr::Field(b, f) => format!("{}.{}", expr_summary(b), f),
        Expr::Index(b, i) => format!("{}[{}]", expr_summary(b), expr_summary(i)),
        Expr::Call(f, args, _, _) => format!("{}({})", expr_summary(f),
            args.iter().map(|a| match &a.name {
                Some(n) => format!("{}={}", n, expr_summary(&a.expr)),
                None => expr_summary(&a.expr),
            }).collect::<Vec<_>>().join(",")),
        Expr::Binary(a, op, b) => format!("{}{}{}", expr_summary(a), op, expr_summary(b)),
        Expr::Unary(op, a) => format!("{}{}", op, expr_summary(a)),
        Expr::List(items) => format!("[{} items]", items.len()),
        Expr::When { subject, branches, .. } =>
            format!("when({}){{{} branches}}", expr_summary(subject), branches.len()),
    }
}

pub(crate) fn param_summary(p: &Param) -> String {
    let kind = match p.kind { ParamKind::Inout => "inout ", ParamKind::Cap => "cap ", ParamKind::Normal => "" };
    format!("{}{}:{}", kind, p.name, type_render(&p.ty))
}

/// Compact context dump (spec §11.9): declarations, state schema,
/// effects, screens — what an AI/human needs to change one screen
/// without reading the whole file. Target filters to one declaration
/// plus the state schema it depends on.
pub(crate) fn context_dump(prog: &Program, target: Option<&str>) -> String {
    let mut out = String::new();
    let want = |name: &str| target.is_none() || target == Some(name);
    for d in &prog.decls {
        match d {
            Decl::App { label, package, version_name, version_code, .. } => {
                let _ = write!(out, "app \"{}\"", label);
                if let Some(p) = package { let _ = write!(out, " package \"{}\"", p); }
                if let Some(v) = version_name { let _ = write!(out, " version \"{}\"", v); }
                if let Some(c) = version_code { let _ = write!(out, " code {}", c); }
                let _ = writeln!(out);
            }
            Decl::State { name, fields, .. } => {
                // State schema always included: every screen depends on it.
                let _ = writeln!(out, "state {} {{ {} }}", name, fields.iter()
                    .map(|f| format!("{}:{}", f.name, type_render(&f.ty)))
                    .collect::<Vec<_>>().join(", "));
            }
            Decl::Record { name, fields, layout, .. } if want(name) => {
                let _ = writeln!(out, "record {} layout={} {{ {} }}", name,
                    layout.as_deref().unwrap_or("compiler"), fields.iter()
                    .map(|f| format!("{}:{}", f.name, type_render(&f.ty)))
                    .collect::<Vec<_>>().join(", "));
            }
            Decl::Enum { name, variants } if want(name) => {
                let _ = writeln!(out, "enum {} {{ {} }}", name, variants.join(", "));
            }
            Decl::Fun { name, params, ret, .. } if want(name) => {
                let eff = prog.effects.get(name).map(|e| e.iter().cloned().collect::<Vec<_>>().join(","))
                    .unwrap_or_default();
                let _ = writeln!(out, "fun {}({}){} effects=[{}]", name,
                    params.iter().map(param_summary).collect::<Vec<_>>().join(", "),
                    ret.as_ref().map(|r| format!(" -> {}", type_render(r))).unwrap_or_default(), eff);
            }
            Decl::Task { name, params, ret, .. } if want(name) => {
                let _ = writeln!(out, "task {}({}){}", name,
                    params.iter().map(param_summary).collect::<Vec<_>>().join(", "),
                    ret.as_ref().map(|r| format!(" -> {}", type_render(r))).unwrap_or_default());
            }
            Decl::Extern { name, params, ret, source, .. } if want(name) => {
                let _ = writeln!(out, "extern {}({}){} source={}", name,
                    params.iter().map(param_summary).collect::<Vec<_>>().join(", "),
                    ret.as_ref().map(|r| format!(" -> {}", type_render(r))).unwrap_or_default(),
                    source.as_deref().unwrap_or(""));
            }
            Decl::Screen { name, params, body, .. } if want(name) => {
                fn nodes(ns: &[UiNode], out: &mut Vec<String>) {
                    for n in ns {
                        let label = n.args.iter().find(|a| matches!(a.name.as_deref(), Some("label") | Some("hint")))
                            .map(|a| expr_summary(&a.expr)).unwrap_or_default();
                        out.push(if label.is_empty() { n.kind.clone() } else { format!("{}({})", n.kind, label) });
                        nodes(&n.children, out);
                    }
                }
                let mut kinds = Vec::new(); nodes(body, &mut kinds);
                let _ = writeln!(out, "screen {}({}) ui=[{}]", name,
                    params.iter().map(param_summary).collect::<Vec<_>>().join(", "), kinds.join(", "));
            }
            Decl::Background { interval_minutes, .. } if target.is_none() => {
                let _ = writeln!(out, "background every {}m", interval_minutes);
            }
            Decl::Widget { name, label, .. } if want(name) => { let _ = writeln!(out, "widget {}{}", name, label.as_ref().map(|l| format!(" label \"{}\"", l)).unwrap_or_default()); }
            Decl::Budget { wakeups_per_day, background_interval_min_minutes, pss_cap_mb, heap_cap_mb, handler_alloc_bytes, frame_alloc_bytes, cold_start_cap_ms, apk_cap_kb, native_cap_kb, vendored_cap_kb, .. } if target.is_none() => {
                let _ = writeln!(out, "budget wakeupsPerDay={:?} intervalFloorMin={:?} pssCapMb={:?} heapCapMb={:?} handlerAllocBytes={:?} frameAllocBytes={:?} coldStartCapMs={:?} apkCapKb={:?} nativeLibCapKb={:?} vendoredCapKb={:?}",
                    wakeups_per_day, background_interval_min_minutes, pss_cap_mb, heap_cap_mb, handler_alloc_bytes, frame_alloc_bytes, cold_start_cap_ms, apk_cap_kb, native_cap_kb, vendored_cap_kb);
            }
            Decl::Notification { name, channel, .. } if want(name) => {
                let _ = writeln!(out, "notification {} channel={}", name, channel);
            }
            Decl::ShareTarget { mime, field, .. } if target.is_none() => {
                let _ = writeln!(out, "shareTarget mime={} field={}", mime, field.as_deref().unwrap_or(""));
            }
            Decl::DeepLink { uri, screen, .. } if target.is_none() => {
                let _ = writeln!(out, "deepLink {} -> {}", uri, screen.as_deref().unwrap_or("home"));
            }
            Decl::Channel { name, capacity, .. } if want(name) => {
                let _ = writeln!(out, "channel {} capacity={}", name, capacity);
            }
            Decl::Pool { name, capacity, .. } if want(name) => {
                let _ = writeln!(out, "pool {} capacity={}", name, capacity);
            }
            Decl::Facade { name, params, ret, into, permission, .. } if want(name) => {
                let eff = prog.effects.get(name).map(|e| e.iter().cloned().collect::<Vec<_>>().join(","))
                    .unwrap_or_default();
                let _ = writeln!(out, "facade {}({}){}{}{} effects=[{}]", name,
                    params.iter().map(param_summary).collect::<Vec<_>>().join(", "),
                    ret.as_ref().map(|r| format!(" -> {}", type_render(r))).unwrap_or_default(),
                    into.as_ref().map(|f| format!(" into {}", f)).unwrap_or_default(),
                    permission.as_ref().map(|p| format!(" permission={}", p)).unwrap_or_default(),
                    eff);
            }
            Decl::WakeLock { timeout_minutes, .. } if target.is_none() => {
                let _ = writeln!(out, "wakeLock timeoutMin={:?}", timeout_minutes);
            }
            _ => {}
        }
    }
    if target.is_none() {
        for row in effect_rows(prog) {
            let _ = writeln!(out, "effects {}.{} [{}]", row.kind, row.name,
                row.effects.iter().cloned().collect::<Vec<_>>().join(","));
        }
    }
    out
}

/// Host preview (spec §11.9): view tree + accessibility tree as text.
/// No device, no rendering; state expressions shown unevaluated and
/// labelled as such — an AI can see the structure for a few hundred
/// tokens, not pixels.
pub(crate) fn preview_dump(prog: &Program) -> String {
    let mut out = String::from("host preview (no device; state expressions unevaluated)\n");
    fn walk(ns: &[UiNode], depth: usize, out: &mut String, a11y: &mut Vec<String>) {
        for n in ns {
            let args: Vec<String> = n.args.iter().map(|a| match &a.name {
                Some(name) => format!("{}={}", name, expr_summary(&a.expr)),
                None => expr_summary(&a.expr),
            }).collect();
            let _ = writeln!(out, "{}{}{}{}", "  ".repeat(depth), n.kind,
                if args.is_empty() { String::new() } else { format!("({})", args.join(", ")) },
                if n.handler.is_empty() { "" } else { " {handler}" });
            let label = n.args.iter().find(|a| matches!(a.name.as_deref(), Some("label") | Some("hint")))
                .map(|a| expr_summary(&a.expr));
            match n.kind.as_str() {
                "button" => a11y.push(format!("button {}", label.unwrap_or_else(|| "\"(missing label E1001)\"".into()))),
                "textfield" => a11y.push(format!("textfield {}", label.unwrap_or_else(|| "\"(missing hint E1001)\"".into()))),
                "canvas" => a11y.push(format!("canvas {}", label.unwrap_or_else(|| "\"(missing label E1001)\"".into()))),
                "text" => if let Some(a) = n.args.first() { a11y.push(format!("text {}", expr_summary(&a.expr))); },
                "list" => a11y.push("list (virtualized rows)".into()),
                "imagePlaceholder" => a11y.push(format!("image placeholder {}", label.unwrap_or_else(|| "\"(missing label E1001)\"".into()))),
                _ => {}
            }
            if n.kind != "canvas" { walk(&n.children, depth + 1, out, a11y); }
        }
    }
    for d in &prog.decls {
        if let Decl::Screen { name, body, .. } = d {
            let _ = writeln!(out, "screen {}", name);
            let mut a11y = Vec::new();
            walk(body, 1, &mut out, &mut a11y);
            out.push_str("  accessibility tree:\n");
            for a in a11y { let _ = writeln!(out, "    {}", a); }
        }
        if let Decl::Widget { name, body, .. } = d {
            let _ = writeln!(out, "widget {}", name);
            let mut a11y = Vec::new();
            walk(body, 1, &mut out, &mut a11y);
        }
    }
    out
}

/// Canonical formatting: 4-space indent by brace depth (strings and
/// comments ignored for depth), no trailing whitespace, at most one
/// blank line, final newline. Idempotent by construction and tested
/// on every example: fmt(fmt(x)) == fmt(x).
pub(crate) fn format_source(src: &str) -> String {
    fn brace_delta(line: &str) -> i32 {
        let chars: Vec<char> = line.chars().collect();
        let (mut i, mut delta) = (0usize, 0i32);
        while i < chars.len() {
            match chars[i] {
                '"' => { i += 1; while i < chars.len() && chars[i] != '"' {
                    if chars[i] == '\\' { i += 1; } i += 1; } }
                '/' if chars.get(i + 1) == Some(&'/') => break,
                '{' => delta += 1,
                '}' => delta -= 1,
                _ => {}
            }
            i += 1;
        }
        delta
    }
    let mut out: Vec<String> = Vec::new();
    let mut depth: i32 = 0;
    let mut blank_run = 0usize;
    for raw in src.lines() {
        let line = raw.trim();
        if line.is_empty() {
            blank_run += 1;
            if blank_run == 1 && !out.is_empty() { out.push(String::new()); }
            continue;
        }
        blank_run = 0;
        let lead_close = line.starts_with('}') as i32;
        // Phase 6 fuzz find: (depth - lead_close) can be -1 on a
        // leading close brace at depth 0; casting that to usize
        // before max() gave a huge repeat count (capacity
        // overflow panic in laghu fmt). Clamp in i32 first, and
        // cap indent depth so a brace-bomb cannot OOM the fmt.
        let indent = "    ".repeat((depth - lead_close).clamp(0, 64) as usize);
        out.push(format!("{}{}", indent, line));
        depth = (depth + brace_delta(line)).clamp(0, 1024);
    }
    while out.last().map(|l| l.is_empty()).unwrap_or(false) { out.pop(); }
    let mut s = out.join("\n");
    s.push('\n');
    s
}

/// Machine-applicable fixes (spec §11.9 `laghu fix`): only safe,
/// semantics-preserving or placeholder edits. Anything needing a
/// human decision is reported skipped, never rewritten silently.
pub(crate) fn apply_fixes(src: &str, diags: &[Diag]) -> (String, Vec<String>, Vec<String>) {
    let mut lines: Vec<String> = src.lines().map(|l| l.to_string()).collect();
    let mut applied: Vec<String> = Vec::new();
    let mut skipped: Vec<String> = Vec::new();
    let mut inserted_fields: BTreeSet<String> = BTreeSet::new();
    let field_stub = |name: &str| -> String {
        let (ty, default) = match name {
            "labResult" | "location" | "condition" | "query" | "error" | "status" => ("String", "\"\""),
            "latMicro" | "lonMicro" | "tempF" => ("Int", "0"),
            "useFahrenheit" => ("Bool", "true"),
            "loading" => ("Bool", "false"),
            "hourly" => ("List<String>", "[]"),
            _ => ("String", "\"\""),
        };
        format!("{}: {} = {}", name, ty, default)
    };
    let insert_state_field = |lines: &mut Vec<String>, stub: &str| -> bool {
        for i in 0..lines.len() {
            let t = lines[i].trim_start();
            if t.starts_with("state ") && lines[i].contains('{') {
                if lines[i].contains('}') {
                    // Single-line state: insert after the opening brace.
                    if let Some(pos) = lines[i].find('{') {
                        lines[i].insert_str(pos + 1, &format!(" {},", stub));
                        return true;
                    }
                } else {
                    lines.insert(i + 1, format!("    {},", stub));
                    return true;
                }
            }
        }
        false
    };
    for d in diags {
        match d.code {
            "E1001" => {
                let idx = d.line.saturating_sub(1);
                let Some(line) = lines.get(idx).cloned() else {
                    skipped.push(format!("{} line {}: line gone", d.code, d.line)); continue;
                };
                let (kind, placeholder) = if line.contains("button") && !line.contains("label") {
                    ("button", "label = \"Button\"")
                } else if line.contains("textfield") && !line.contains("hint") && !line.contains("label") {
                    ("textfield", "hint = \"Input\"")
                } else if line.contains("canvas") && !line.contains("label") {
                    ("canvas", "label = \"Canvas\"")
                } else {
                    skipped.push(format!("E1001 line {}: needs a human-written label (empty label or widget text)", d.line));
                    continue;
                };
                let mut new_line = line.clone();
                if let Some(pos) = new_line.find(kind) {
                    let after = pos + kind.len();
                    let rest = &new_line[after..];
                    let skip_ws = rest.len() - rest.trim_start().len();
                    if rest.trim_start().starts_with('(') {
                        let insert_at = after + skip_ws + 1;
                        let needs_comma = !new_line[insert_at..].trim_start().starts_with(')');
                        new_line.insert_str(insert_at, &format!("{}{}", placeholder,
                            if needs_comma { ", " } else { "" }));
                    } else {
                        new_line.insert_str(after, &format!("({})", placeholder));
                    }
                }
                lines[idx] = new_line;
                applied.push(format!("E1001 line {}: inserted placeholder {} (rename it to describe the control)", d.line, placeholder));
            }
            "E1002" => {
                let idx = d.line.saturating_sub(1);
                let Some(line) = lines.get(idx).cloned() else {
                    skipped.push(format!("E1002 line {}: line gone", d.line)); continue;
                };
                // Replace the number in `size = N.dp` with 48.
                let mut done = false;
                if let Some(dp) = line.find(".dp") {
                    let start = line[..dp].rfind(|c: char| !c.is_ascii_digit() && c != '.')
                        .map(|i| i + 1).unwrap_or(0);
                    if start < dp {
                        let mut new_line = line.clone();
                        new_line.replace_range(start..dp, "48");
                        lines[idx] = new_line;
                        done = true;
                    }
                }
                if done { applied.push(format!("E1002 line {}: touch target raised to 48.dp", d.line)); }
                else { skipped.push(format!("E1002 line {}: no size literal found", d.line)); }
            }
            "E1401" | "E1402" => {
                let field = if d.code == "E1402" { "labResult".to_string() }
                    else { d.message.split('\'').nth(1).unwrap_or("").to_string() };
                if field.is_empty() || !inserted_fields.insert(field.clone()) {
                    if !field.is_empty() { continue; }
                    skipped.push(format!("{}: could not name the missing field", d.code));
                    continue;
                }
                if insert_state_field(&mut lines, &field_stub(&field)) {
                    applied.push(format!("{}: inserted state field stub {}", d.code, field_stub(&field)));
                } else {
                    skipped.push(format!("{}: no state declaration found to extend", d.code));
                }
            }
            other => skipped.push(format!("{} line {}: not machine-applicable — {}", other, d.line, d.fix)),
        }
    }
    let mut out = lines.join("\n");
    out.push('\n');
    (out, applied, skipped)
}

/// Incremental check cache (spec §11.3): keyed by content hash. A hit
/// means this exact source checked clean before; extern bundled-source
/// existence is re-verified on every hit (the filesystem can change
/// even when the source cannot). Failures are never cached, so the
/// fix loop always re-checks. Cache dir: $LAGHU_CACHE_DIR or temp.
pub(crate) fn content_hash(src: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in src.bytes() { hash ^= b as u64; hash = hash.wrapping_mul(0x100000001b3); }
    format!("{:016x}", hash)
}
pub(crate) fn cache_path(hash: &str) -> std::path::PathBuf {
    let dir = std::env::var("LAGHU_CACHE_DIR")
        .unwrap_or_else(|_| std::env::temp_dir().join("laghu-check-cache-v2").to_string_lossy().into_owned());
    std::path::Path::new(&dir).join(format!("{}.txt", hash))
}
pub(crate) fn cache_lookup(src: &str, file: &str) -> bool {
    let Ok(entry) = std::fs::read_to_string(cache_path(&content_hash(src))) else { return false };
    let dir = std::path::Path::new(file).parent().map(|d| d.to_path_buf()).unwrap_or_default();
    // Entry lines after the first name extern bundled sources.
    entry.lines().skip(1).all(|name| name.is_empty() || dir.join(name).exists())
}
pub(crate) fn cache_store(prog: &Program, src: &str) {
    let path = cache_path(&content_hash(src));
    if let Some(parent) = path.parent() { let _ = std::fs::create_dir_all(parent); }
    let mut entry = String::from("ok\n");
    for d in &prog.decls {
        if let Decl::Extern { source: Some(s), .. } = d { entry.push_str(s); entry.push('\n'); }
    }
    let _ = std::fs::write(path, entry);
}

/// Hot-reload simulation (spec §11.6, host-side): v1 state values are
/// carried into v2 by field name+type; added fields take defaults,
/// removed fields drop, type-changed fields reset. This is a labelled
/// simulation of the proposed migration — device hot reload is not
/// built; device restore now migrates by the same name+type rules
/// (Phase 1.1 descriptor), which this simulation mirrors.
pub(crate) fn hot_reload_sim(v1_src: &str, v2_src: &str) -> Result<String, Vec<Diag>> {
    let v1 = check_source(v1_src)?;
    let v2 = check_source(v2_src)?;
    let fields_of = |p: &Program| -> Vec<(String, String)> {
        p.decls.iter().find_map(|d| match d {
            Decl::State { fields, .. } => Some(fields.iter()
                .map(|f| (f.name.clone(), type_render(&f.ty))).collect()),
            _ => None,
        }).unwrap_or_default()
    };
    let screens_of = |p: &Program| -> Vec<String> {
        p.decls.iter().filter_map(|d| match d {
            Decl::Screen { name, .. } => Some(name.clone()), _ => None,
        }).collect()
    };
    let (f1, f2) = (fields_of(&v1), fields_of(&v2));
    let (mut preserved, mut added, mut removed, mut reset) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (name, ty) in &f2 {
        match f1.iter().find(|(n, _)| n == name) {
            Some((_, t1)) if t1 == ty => preserved.push(name.clone()),
            Some(_) => reset.push(name.clone()),
            None => added.push(name.clone()),
        }
    }
    for (name, _) in &f1 { if !f2.iter().any(|(n, _)| n == name) { removed.push(name.clone()); } }
    let fp = |p: &Program| Gen::new(p).map(|g| schema_fingerprint(&g)).unwrap_or_else(|_| "n/a".into());
    Ok(format!(
        "hotReload simulation (host-side, labelled): preserved=[{}] addedDefaults=[{}] removedDropped=[{}] typeChangedReset=[{}] screensV1=[{}] screensV2=[{}] fingerprintV1={} fingerprintV2={} deviceHotReload=not-built currentDeviceRule=descriptor-migration-by-name+type",
        preserved.join(","), added.join(","), removed.join(","), reset.join(","),
        screens_of(&v1).join(","), screens_of(&v2).join(","), fp(&v1), fp(&v2)))
}

/// Toolchain constants generated into the app so Lab can display and
/// verify its own toolchain contract on device (0.12.0).
pub(crate) fn toolchain_info_text(prog: &Program) -> String {
    let context = context_dump(prog, None);
    let ratio = (context.len() * 100).checked_div(prog.source_bytes).unwrap_or(0);
    format!("commands=check,build,fix,context,preview,fmt,reload-sim,replay,docs checkTargetMs=250 galleryCodes={} galleryFixes={} contextBytes={} sourceBytes={} contextRatioPct={} decls={} hostShrink=r8(no-obfuscation;keep=app.laghu.proto.**+native;sizeReport=build.sh) hotReload=dev-bundle-reload-process(state-descriptor-migration;dex-not-reloaded) vibeBenchmark=benchmarks/VIBE.md(surface-proxy,host)",
        ERROR_CODE_FIXES.len(), ERROR_CODE_FIXES.len(), context.len(), prog.source_bytes, ratio, prog.decls.len())
}



/// Phase 2.2 host replay: verify hash chain of an exported history
/// ring, decode full states, print deterministic timeline. Running
/// twice on same file yields identical output (tested).
pub(crate) fn replay_history(text: &str) -> Result<String, String> {
    let mut out = String::new();
    let mut entries: Vec<Vec<String>> = Vec::new();
    for line in text.lines() {
        if line.starts_with("laghu-history") || line.is_empty() { continue; }
        let parts: Vec<String> = line.split('\t').map(|x| x.to_string()).collect();
        if parts.len() < 6 { return Err(format!("malformed entry: {}", &line[..line.len().min(80)])); }
        entries.push(parts);
    }
    if entries.is_empty() { return Err("no entries".into()); }
    let mut chain_ok = true;
    for i in 1..entries.len() {
        if entries[i][2] != entries[i - 1][3] { chain_ok = false; }
        // Phase 2.6: seq must advance by exactly 1 (duplicate/gap =
        // interleaved-writer corruption, the maintainer's chainValid=false).
        let seq: i64 = entries[i][0].parse().unwrap_or(-1);
        let prev_seq: i64 = entries[i - 1][0].parse().unwrap_or(-2);
        if seq != prev_seq + 1 { chain_ok = false; }
    }
    // Verify full-state hashes where stored (base64 decode).
    let mut verified = 0usize; let mut hash_only = 0usize;
    for e in &entries {
        if e[5] == "hash-only-labelled" { hash_only += 1; continue; }
        let decoded = base64_decode(&e[5]).ok_or("base64 decode failed")?;
        if sha256_hex_bytes(&decoded) != e[3] { return Err(format!("hash mismatch seq={}", e[0])); }
        verified += 1;
    }
    out.push_str(&format!("replay entries={} chainValid={} verifiedStates={} hashOnly={}\n",
        entries.len(), chain_ok, verified, hash_only));
    for e in &entries {
        out.push_str(&format!("seq={} epochMs={} stateBytes={} hash={} prev={}\n",
            e[0], e[1], e[4], &e[3][..16.min(e[3].len())],
            if e[2].is_empty() { "none".into() } else { e[2][..16.min(e[2].len())].to_string() }));
    }
    if !chain_ok { return Err("hash chain broken".into()); }
    Ok(out)
}

pub(crate) fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let val = |c: u8| -> Option<u32> { match c {
        b'A'..=b'Z' => Some((c - b'A') as u32),
        b'a'..=b'z' => Some((c - b'a' + 26) as u32),
        b'0'..=b'9' => Some((c - b'0' + 52) as u32),
        b'+' => Some(62), b'/' => Some(63), b'=' => Some(0), _ => None,
    }};
    let bytes: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let mut out = Vec::new();
    for chunk in bytes.chunks(4) {
        if chunk.len() < 2 { return None; }
        let mut acc: u32 = 0;
        for i in 0..4 { acc = (acc << 6) | val(*chunk.get(i).unwrap_or(&b'='))?; }
        out.push((acc >> 16) as u8);
        if chunk.get(2) != Some(&b'=') { out.push((acc >> 8) as u8); }
        if chunk.get(3) != Some(&b'=') { out.push(acc as u8); }
    }
    Some(out)
}

pub(crate) fn sha256_hex_bytes(data: &[u8]) -> String {
    // Compact SHA-256 (host tool only; no external crates by design).
    const K: [u32; 64] = [
        0x428a2f98,0x71374491,0xb5c0fbcf,0xe9b5dba5,0x3956c25b,0x59f111f1,0x923f82a4,0xab1c5ed5,
        0xd807aa98,0x12835b01,0x243185be,0x550c7dc3,0x72be5d74,0x80deb1fe,0x9bdc06a7,0xc19bf174,
        0xe49b69c1,0xefbe4786,0x0fc19dc6,0x240ca1cc,0x2de92c6f,0x4a7484aa,0x5cb0a9dc,0x76f988da,
        0x983e5152,0xa831c66d,0xb00327c8,0xbf597fc7,0xc6e00bf3,0xd5a79147,0x06ca6351,0x14292967,
        0x27b70a85,0x2e1b2138,0x4d2c6dfc,0x53380d13,0x650a7354,0x766a0abb,0x81c2c92e,0x92722c85,
        0xa2bfe8a1,0xa81a664b,0xc24b8b70,0xc76c51a3,0xd192e819,0xd6990624,0xf40e3585,0x106aa070,
        0x19a4c116,0x1e376c08,0x2748774c,0x34b0bcb5,0x391c0cb3,0x4ed8aa4a,0x5b9cca4f,0x682e6ff3,
        0x748f82ee,0x78a5636f,0x84c87814,0x8cc70208,0x90befffa,0xa4506ceb,0xbef9a3f7,0xc67178f2];
    let mut h: [u32; 8] = [0x6a09e667,0xbb67ae85,0x3c6ef372,0xa54ff53a,0x510e527f,0x9b05688c,0x1f83d9ab,0x5be0cd19];
    let mut msg = data.to_vec();
    let bitlen = (data.len() as u64) * 8;
    msg.push(0x80);
    while msg.len() % 64 != 56 { msg.push(0); }
    msg.extend_from_slice(&bitlen.to_be_bytes());
    for block in msg.chunks(64) {
        let mut w = [0u32; 64];
        for i in 0..16 { w[i] = u32::from_be_bytes([block[i*4],block[i*4+1],block[i*4+2],block[i*4+3]]); }
        for i in 16..64 {
            let s0 = w[i-15].rotate_right(7) ^ w[i-15].rotate_right(18) ^ (w[i-15] >> 3);
            let s1 = w[i-2].rotate_right(17) ^ w[i-2].rotate_right(19) ^ (w[i-2] >> 10);
            w[i] = w[i-16].wrapping_add(s0).wrapping_add(w[i-7]).wrapping_add(s1);
        }
        let (mut a,mut b,mut c,mut d,mut e,mut f,mut g,mut hh) =
            (h[0],h[1],h[2],h[3],h[4],h[5],h[6],h[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g; g = f; f = e; e = d.wrapping_add(t1);
            d = c; c = b; b = a; a = t1.wrapping_add(t2);
        }
        h = [h[0].wrapping_add(a),h[1].wrapping_add(b),h[2].wrapping_add(c),h[3].wrapping_add(d),
             h[4].wrapping_add(e),h[5].wrapping_add(f),h[6].wrapping_add(g),h[7].wrapping_add(hh)];
    }
    h.iter().map(|x| format!("{:08x}", x)).collect()
}

/// Phase 2.3 preview raster: 720x1280 PNG, UI nodes as labelled
/// boxes (kind-coded colours, text as bars), canvas nodes as panels.
/// Host raster of structure; state expressions unevaluated (labelled
/// in preview text). PNG via stored-deflate zlib, no crates.
pub(crate) fn preview_png(prog: &Program) -> Vec<u8> {
    let (w, h) = (720usize, 1280usize);
    let mut px = vec![245u8; w * h * 3];
    let mut rect = |px: &mut Vec<u8>, x: usize, y: usize, rw: usize, rh: usize, c: [u8; 3]| {
        for yy in y..(y + rh).min(h) { for xx in x..(x + rw).min(w) {
            let i = (yy * w + xx) * 3; px[i] = c[0]; px[i + 1] = c[1]; px[i + 2] = c[2];
        }}
    };
    fn walk(ns: &[UiNode], depth: usize, y: &mut usize,
            rect: &mut dyn FnMut(&mut Vec<u8>, usize, usize, usize, usize, [u8; 3]),
            px: &mut Vec<u8>) {
        for n in ns {
            if *y > 1240 { return; }
            let x = 24 + depth * 28;
            let (rh, c): (usize, [u8; 3]) = match n.kind.as_str() {
                "button" => (56, [70, 130, 200]),
                "textfield" => (56, [240, 240, 240]),
                "canvas" => (220, [20, 60, 80]),
                "text" => (34, [220, 228, 238]),
                "list" => (160, [200, 220, 200]),
                "row" | "column" => (26, [210, 210, 215]),
                _ => (34, [228, 228, 228]),
            };
            rect(px, x, *y, 720 - x - 24, rh, c);
            rect(px, x, *y, 720 - x - 24, 2, [120, 120, 130]);
            // label bar proportional to first arg summary length
            let label_len = n.args.first().map(|a| expr_summary(&a.expr).len()).unwrap_or(4);
            rect(px, x + 12, *y + rh / 2 - 4, (label_len * 7).min(600), 8, [40, 40, 50]);
            *y += rh + 10;
            if n.kind != "canvas" { walk(&n.children, depth + 1, y, rect, px); }
        }
    }
    let mut y = 24usize;
    for d in &prog.decls {
        if let Decl::Screen { body, .. } = d {
            rect(&mut px, 0, y, 720, 44, [30, 40, 60]); y += 56;
            walk(body, 0, &mut y, &mut rect, &mut px);
            break; // first screen only, labelled in text preview
        }
    }
    encode_png(w, h, &px)
}

pub(crate) fn encode_png(w: usize, h: usize, rgb: &[u8]) -> Vec<u8> {
    fn crc32(data: &[u8]) -> u32 {
        let mut crc = 0xffffffffu32;
        for &b in data {
            crc ^= b as u32;
            for _ in 0..8 { crc = if crc & 1 != 0 { (crc >> 1) ^ 0xedb88320 } else { crc >> 1 }; }
        }
        !crc
    }
    fn adler32(data: &[u8]) -> u32 {
        let (mut a, mut b) = (1u32, 0u32);
        for &x in data { a = (a + x as u32) % 65521; b = (b + a) % 65521; }
        (b << 16) | a
    }
    let mut raw = Vec::new();
    for row in 0..h { raw.push(0u8); raw.extend_from_slice(&rgb[row * w * 3..(row + 1) * w * 3]); }
    let mut zlib = vec![0x78u8, 0x01];
    let mut chunks = raw.chunks(65535).peekable();
    while let Some(chunk) = chunks.next() {
        zlib.push(if chunks.peek().is_none() { 1 } else { 0 });
        zlib.extend_from_slice(&(chunk.len() as u16).to_le_bytes());
        zlib.extend_from_slice(&(!(chunk.len() as u16)).to_le_bytes());
        zlib.extend_from_slice(chunk);
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());
    let mut png = vec![137u8, 80, 78, 71, 13, 10, 26, 10];
    let chunk = |png: &mut Vec<u8>, name: &[u8; 4], data: &[u8]| {
        png.extend_from_slice(&(data.len() as u32).to_be_bytes());
        png.extend_from_slice(name); png.extend_from_slice(data);
        let mut crc_data = name.to_vec(); crc_data.extend_from_slice(data);
        png.extend_from_slice(&crc32(&crc_data).to_be_bytes());
    };
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&(w as u32).to_be_bytes());
    ihdr.extend_from_slice(&(h as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    chunk(&mut png, b"IHDR", &ihdr);
    chunk(&mut png, b"IDAT", &zlib);
    chunk(&mut png, b"IEND", &[]);
    png
}
