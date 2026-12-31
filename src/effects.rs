// effects — part of the laghu compiler (module map in main.rs).
use crate::*;
use std::collections::{BTreeMap, BTreeSet};

// ---------- effect table (0.8.0): inferred sets per declaration ----------
// `laghu check --effects` prints this; the same table is generated into
// the app (native labEffectTable + Kotlin constant) so Lab can display
// and verify its own contract on device. Screen draw and handler effects
// are separate rows: draw must stay pure while handlers may do io.
pub(crate) struct EffectRow { pub(crate) kind: &'static str, pub(crate) name: String, pub(crate) effects: BTreeSet<String> }

pub(crate) fn call_effects_excluding(calls: &[(String, usize, usize)], effects: &BTreeMap<String, BTreeSet<String>>,
                          exclude: &BTreeSet<String>) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for (callee, _, _) in calls {
        if exclude.contains(callee) { continue; }
        if let Some(e) = builtin_effects(callee) { for x in e { out.insert(x.to_string()); } }
        if let Some(e) = effects.get(callee) { for x in e { out.insert(x.clone()); } }
    }
    out
}

pub(crate) fn effect_rows(prog: &Program) -> Vec<EffectRow> {
    fn ui_effects(nodes: &[UiNode], effects: &BTreeMap<String, BTreeSet<String>>,
                  task_names: &BTreeSet<String>,
                  draw: &mut BTreeSet<String>, handler: &mut BTreeSet<String>) {
        for n in nodes {
            let mut calls = Vec::new();
            for a in &n.args { collect_calls_expr(&a.expr, &mut calls); }
            for e in call_effects_excluding(&calls, effects, task_names) { draw.insert(e); }
            let mut h = Vec::new();
            collect_calls_stmts(&n.handler, &mut h);
            for e in call_effects_excluding(&h, effects, task_names) { handler.insert(e); }
            if stmts_have_spawn(&n.handler) { handler.insert("async".into()); }
            ui_effects(&n.children, effects, task_names, draw, handler);
        }
    }
    let task_names: BTreeSet<String> = prog.decls.iter().filter_map(|d| match d {
        Decl::Task { name, .. } => Some(name.clone()), _ => None,
    }).collect();
    let mut rows = Vec::new();
    for d in &prog.decls {
        match d {
            Decl::Fun { name, .. } => rows.push(EffectRow {
                kind: "fun", name: name.clone(),
                effects: prog.effects.get(name).cloned().unwrap_or_default(),
            }),
            Decl::Screen { name, body, .. } => {
                let (mut draw, mut handler) = (BTreeSet::new(), BTreeSet::new());
                ui_effects(body, &prog.effects, &task_names, &mut draw, &mut handler);
                rows.push(EffectRow { kind: "screen.draw", name: name.clone(), effects: draw });
                rows.push(EffectRow { kind: "screen.handler", name: name.clone(), effects: handler });
            }
            Decl::Background { interval_minutes, body, .. } => {
                let mut calls = Vec::new();
                collect_calls_stmts(body, &mut calls);
                let mut eff = call_effects_excluding(&calls, &prog.effects, &task_names);
                eff.insert("background".into());
                rows.push(EffectRow { kind: "background", name: format!("refresh every {}m", interval_minutes), effects: eff });
            }
            Decl::Widget { name, body, .. } => {
                let (mut draw, mut handler) = (BTreeSet::new(), BTreeSet::new());
                ui_effects(body, &prog.effects, &task_names, &mut draw, &mut handler);
                rows.push(EffectRow { kind: "widget", name: name.clone(), effects: draw });
            }
            Decl::ShareTarget { mime, field, .. } => {
                rows.push(EffectRow { kind: "shareTarget",
                    name: format!("mime={} field={}", mime, field.as_deref().unwrap_or("")),
                    effects: BTreeSet::new() });
            }
            Decl::DeepLink { uri, screen, .. } => {
                rows.push(EffectRow { kind: "deepLink",
                    name: format!("{} -> {}", uri, screen.as_deref().unwrap_or("home")),
                    effects: BTreeSet::new() });
            }
            Decl::Notification { name, channel, .. } => {
                let mut eff = BTreeSet::new();
                eff.insert("notifies".into());
                rows.push(EffectRow { kind: "notification", name: format!("{} channel={}", name, channel), effects: eff });
            }
            Decl::Task { name, .. } => {
                let mut eff = prog.effects.get(name).cloned().unwrap_or_default();
                eff.insert("async".into());
                rows.push(EffectRow { kind: "task", name: name.clone(), effects: eff });
            }
            Decl::Channel { name, capacity, .. } => {
                let mut eff = BTreeSet::new();
                eff.insert("block".into());
                rows.push(EffectRow { kind: "channel", name: format!("{} capacity={}", name, capacity), effects: eff });
            }
            Decl::Extern { name, source, .. } => {
                rows.push(EffectRow { kind: "extern",
                    name: format!("{} source={}", name, source.as_deref().unwrap_or("")),
                    effects: prog.effects.get(name).cloned().unwrap_or_default() });
            }
            Decl::Pool { name, capacity, .. } => {
                let mut eff = BTreeSet::new();
                eff.insert("allocate".into());
                rows.push(EffectRow { kind: "pool", name: format!("{} capacity={}", name, capacity), effects: eff });
            }
            Decl::Font { name, weight, tabular, opsz, .. } => {
                rows.push(EffectRow { kind: "font",
                    name: format!("{} weight={} tabular={} opsz={}", name,
                        weight.map(|w| w.to_string()).unwrap_or_else(|| "-".into()), tabular,
                        opsz.map(|o| o.to_string()).unwrap_or_else(|| "-".into())),
                    effects: BTreeSet::new() });
            }
            Decl::Contrast { name, foreground, background, min_ratio, waiver, .. } => {
                rows.push(EffectRow { kind: "contrast",
                    name: format!("{} {} on {} min={:.2} ratio={} waiver={}", name, foreground, background,
                        min_ratio,
                        contrast_ratio(foreground, background).map(|r| format!("{:.2}", r)).unwrap_or_else(|| "?".into()),
                        waiver.is_some()),
                    effects: BTreeSet::new() });
            }
            Decl::Event { name, ty, into, .. } => {
                // Push-only: no polling/timer/idle effect by construction.
                rows.push(EffectRow { kind: "event",
                    name: format!("{}: {} into {}", name, type_render(ty), into),
                    effects: BTreeSet::new() });
            }
            Decl::Facade { name, into, permission, requires, .. } => {
                let mut label = name.clone();
                if let Some(field) = into { label.push_str(&format!(" into={}", field)); }
                if let Some(perm) = permission { label.push_str(&format!(" permission={}", perm)); }
                if !requires.is_empty() { label.push_str(&format!(" requires={}", requires.join(","))); }
                rows.push(EffectRow { kind: "facade", name: label,
                    effects: prog.effects.get(name).cloned().unwrap_or_default() });
            }
            _ => {}
        }
    }
    rows
}

pub(crate) fn effect_table_text(prog: &Program) -> String {
    effect_rows(prog).iter().map(|r| format!("{} {} [{}]", r.kind, r.name,
        r.effects.iter().cloned().collect::<Vec<_>>().join(", "))).collect::<Vec<_>>().join("\n")
}

pub(crate) fn effect_table_json(prog: &Program) -> String {
    let items: Vec<String> = effect_rows(prog).iter().map(|r| format!(
        "{{\"kind\":\"{}\",\"name\":\"{}\",\"effects\":[{}]}}",
        r.kind, json_escape(&r.name),
        r.effects.iter().map(|e| format!("\"{}\"", json_escape(e))).collect::<Vec<_>>().join(","))).collect();
    format!("[{}]", items.join(","))
}

pub(crate) fn check_ui(
    nodes: &[UiNode],
    caps: &BTreeSet<String>,
    check_calls: &dyn Fn(&[(String, usize, usize)], &BTreeSet<String>, bool, &mut Vec<Diag>),
    _enums: &BTreeMap<String, Vec<String>>,
    diags: &mut Vec<Diag>,
) {
    for node in nodes {
        // Accessibility by construction.
        let arg = |n: &str| node.args.iter().find(|a| a.name.as_deref() == Some(n));
        match node.kind.as_str() {
            "button" => {
                match arg("label") {
                    None => diags.push(Diag::new("E1001",
                        "this button has no label — TalkBack users will hear only \"button\"",
                        node.line, node.col, "add label = \"...\" describing what the button does")),
                    Some(a) => if let Expr::Str(s) = &a.expr { if s.trim().is_empty() {
                        diags.push(Diag::new("E1001", "this button's label is empty — TalkBack users will hear only \"button\"",
                            node.line, node.col, "give the button a descriptive label"));
                    } },
                }
                if let Some(a) = arg("size") {
                    if let Expr::Dp(v) = a.expr { if v < 48.0 {
                        diags.push(Diag::new("E1002",
                            format!("this button is {}dp — below the 48dp minimum touch target, it will be hard to tap", v as i64),
                            node.line, node.col, "make the touch target at least 48.dp"));
                    } }
                }
            }
            "textfield" => {
                if arg("hint").is_none() && arg("label").is_none() {
                    diags.push(Diag::new("E1001", "this text field has no hint or label — TalkBack users will not know what to type",
                        node.line, node.col, "add hint = \"...\" describing the input"));
                }
            }
            "canvas" => {
                if let Some(a) = arg("renderer") {
                    let ok = matches!(&a.expr, Expr::Str(v) if v == "gpu" || v == "hwui");
                    if !ok {
                        diags.push(Diag::new("E1304", "canvas renderer must be \"gpu\" (own GLES pipeline, default) or \"hwui\" (Android Canvas fallback/A-B)".to_string(),
                            node.line, node.col, "use renderer = \"gpu\" or renderer = \"hwui\""));
                    }
                }
                if arg("label").is_none() {
                    diags.push(Diag::new("E1001", "this canvas has no label — TalkBack users will get nothing from it",
                        node.line, node.col, "add label = \"...\" describing what the canvas shows"));
                }
                // Canvas children are draw commands compiled to a native
                // display list; anything else has no drawing meaning.
                for child in &node.children {
                    if !["rect", "circle", "line", "drawText", "crt", "extFrame", "image", "layer", "hit"].contains(&child.kind.as_str()) {
                        diags.push(Diag::new("E1304",
                            format!("'{}' is not a canvas draw command — a canvas draws shapes and text, it does not host interactive UI", child.kind),
                            child.line, child.col, "use rect(...), circle(...), line(...), drawText(...), crt(...), extFrame(...), image(...), or layer(parallax = 0.35, scroll = state.scrollY) { ... } inside canvas"));
                    }
                    if child.kind == "image" {
                        let carg = |n: &str| child.args.iter().find(|a| a.name.as_deref() == Some(n));
                        for req in ["asset", "x", "y", "w", "h"] {
                            if carg(req).is_none() {
                                diags.push(Diag::new("E1304",
                                    format!("image is missing {} = ... — a canvas image needs asset, x, y, w and h in logical canvas coordinates", req),
                                    child.line, child.col,
                                    "write image(asset = \"plate.webp\", x = 0, y = 0, w = 360, h = 203)"));
                            }
                        }
                    }
                    if child.kind == "extFrame" {
                        // External-frame slot (0.29.0 seam 0.1): the
                        // aperture geometry is required; producer,
                        // frame size, crop and picture parameters
                        // default in the host (blank glass, 640x480,
                        // no crop/effects, render-on-change).
                        let carg = |n: &str| child.args.iter().find(|a| a.name.as_deref() == Some(n));
                        for req in ["slot", "x", "y", "w", "h"] {
                            if carg(req).is_none() {
                                diags.push(Diag::new("E1304",
                                    format!("extFrame is missing {} = ... — the external-frame aperture needs slot, x, y, w and h in logical canvas coordinates", req),
                                    child.line, child.col,
                                    "write extFrame(slot = 0, producer = state.producer, x = 0, y = 0, w = 360, h = 270, frameW = 640, frameH = 480)"));
                            }
                        }
                    }
                }
            }
            "imagePlaceholder" => {
                // Labelled text slot today; real image pipeline is
                // Phase 3 — the label is the accessibility contract
                // either way (E1001).
                match arg("label") {
                    None => diags.push(Diag::new("E1001",
                        "this image placeholder has no label — TalkBack users will hear nothing for the image slot",
                        node.line, node.col, "add label = \"...\" describing the image")),
                    Some(a) => if let Expr::Str(s) = &a.expr { if s.trim().is_empty() {
                        diags.push(Diag::new("E1001", "this image placeholder's label is empty",
                            node.line, node.col, "give the image slot a descriptive label"));
                    } },
                }
            }
            "engineView" => {
                if arg("label").is_none() {
                    diags.push(Diag::new("E1001", "this engine view has no label — TalkBack users will hear nothing for the web content slot",
                        node.line, node.col, "add label = \"...\" describing the hosted engine view"));
                }
            }
            "cover" => {
                if arg("label").is_none() {
                    diags.push(Diag::new("E1001", "this cover image has no label — TalkBack users will hear nothing for it",
                        node.line, node.col, "add label = \"...\" describing the cover art"));
                }
            }
            "switch" => {
                match arg("label") {
                    None => diags.push(Diag::new("E1001",
                        "this switch has no label — TalkBack users will hear only \"switch\"",
                        node.line, node.col, "add label = \"...\" describing what the switch toggles")),
                    Some(a) => if let Expr::Str(s) = &a.expr { if s.trim().is_empty() {
                        diags.push(Diag::new("E1001", "this switch's label is empty",
                            node.line, node.col, "give the switch a descriptive label"));
                    } },
                }
            }
            "slider" => {
                match arg("label") {
                    None => diags.push(Diag::new("E1001",
                        "this slider has no label — TalkBack users will hear only \"slider\"",
                        node.line, node.col, "add label = \"...\" describing what the slider adjusts")),
                    Some(a) => if let Expr::Str(s) = &a.expr { if s.trim().is_empty() {
                        diags.push(Diag::new("E1001", "this slider's label is empty",
                            node.line, node.col, "give the slider a descriptive label"));
                    } },
                }
            }
            // Discrete controls (0.31.0): segmented/chip/stepper are
            // touch targets, progress is a labelled value; all four
            // carry the same E1001 label contract as switch/slider.
            "segmented" | "chip" | "stepper" | "progress" => {
                match arg("label") {
                    None => diags.push(Diag::new("E1001",
                        format!("this {} has no label — TalkBack users will hear only \"{}\"", node.kind, node.kind),
                        node.line, node.col, "add label = \"...\" describing what it controls")),
                    Some(a) => if let Expr::Str(s) = &a.expr { if s.trim().is_empty() {
                        diags.push(Diag::new("E1001", format!("this {}'s label is empty", node.kind),
                            node.line, node.col, "give it a descriptive label"));
                    } },
                }
            }
            "pad" | "hostui" => {
                // Pointer pad (seam 0.4): the label is the
                // accessibility contract (E1001); every gesture-only
                // action also needs a non-gesture alternative in the
                // app (buttons), by construction.
                match arg("label") {
                    None => diags.push(Diag::new("E1001",
                        "this pad has no label — TalkBack users will hear only \"pad\"",
                        node.line, node.col, "add label = \"...\" describing what the pad controls")),
                    Some(a) => if let Expr::Str(s) = &a.expr { if s.trim().is_empty() {
                        diags.push(Diag::new("E1001", "this pad's label is empty",
                            node.line, node.col, "give the pad a descriptive label"));
                    } },
                }
            }
            "scene" | "sheet" | "dialog" => {
                if arg("label").is_none() {
                    diags.push(Diag::new("E1001",
                        format!("this {} has no label — TalkBack users will hear nothing for it", node.kind),
                        node.line, node.col, "add label = \"...\" describing it"));
                }
            }
            "column" | "row" | "flow" | "text" | "list" | "background" => {}
            // Draw commands are only meaningful inside canvas (checked
            // above); their argument expressions are draw code, so the
            // E2001 io/block check below applies to them too.
            "rect" | "circle" | "line" | "drawText" | "crt" | "extFrame" | "image" | "layer" | "hit" => {}
            other => {
                diags.push(Diag::new("E1304", format!("'{}' is not a known UI element", other),
                    node.line, node.col, "use column, row, flow, text, button, switch, slider, segmented, chip, stepper, progress, pad, hostui, textfield, list, imagePlaceholder, cover, canvas, scene, sheet, dialog, or engineView"));
            }
        }
        // UI argument expressions are draw code (pillar 2).
        let mut calls = Vec::new();
        for a in &node.args { collect_calls_expr(&a.expr, &mut calls); }
        check_calls(&calls, caps, true, diags);
        // Handlers are event code: io allowed, capabilities still checked.
        let mut h_calls = Vec::new();
        collect_calls_stmts(&node.handler, &mut h_calls);
        check_calls(&h_calls, caps, false, diags);
        check_ui(&node.children, caps, check_calls, _enums, diags);
    }
}
