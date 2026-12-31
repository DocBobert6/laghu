// codegen — part of the laghu compiler (module map in main.rs).
use crate::*;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;

// ---------- code generation: C logic + Kotlin host + manifest ----------

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Cat { Str, Int, Bool, Float, Unit, ListStr, ListInt, ListRec, Map, Set, Other, Box, Result }

pub(crate) fn cat_of_type(ty: &TypeExpr) -> Cat {
    match ty.name.as_str() {
        "String" => Cat::Str,
        "Int" | "Int32" | "UInt32" | "Byte" => Cat::Int,
        "Bool" => Cat::Bool,
        "F32" | "F64" => Cat::Float,
        "List" => match ty.args.first().map(|a| a.name.as_str()) {
            Some("String") => Cat::ListStr,
            Some("Int") => Cat::ListInt,
            Some(_) => Cat::ListRec,
            None => Cat::ListInt,
        },
        "Map" => Cat::Map,
        "Set" => Cat::Set,
        "Unit" => Cat::Unit,
        "Result" | "Option" => Cat::Result,
        _ => Cat::Other,
    }
}

// F64 literals must stay floating in generated C/Kotlin: Rust
// prints 7.0 as "7", and 7 / 2 is integer division (device
// core0302 calcOk=0, 0.30.5). Always emit a decimal point.
pub(crate) fn float_lit(f: f64) -> String {
    let s = format!("{}", f);
    if s.contains('.') || s.contains('e') || s.contains("inf") || s.contains("NaN") { s } else { format!("{}.0", s) }
}

pub(crate) struct Gen<'a> {
    pub(crate) prog: &'a Program,
    pub(crate) state_name: String,          // C struct / decl name of screen state
    pub(crate) fields: Vec<Field>,
    pub(crate) screen_name: String,
    #[allow(dead_code)] pub(crate) screen_params: Vec<Param>,
    #[allow(dead_code)] pub(crate) screen_body: Vec<UiNode>,
    pub(crate) screens: Vec<(String, Vec<Param>, Vec<UiNode>)>, // all screens, decl order; [0] is home
    pub(crate) app_label: Option<String>,
    pub(crate) package: String, // app package clause or app.laghu.proto default
    pub(crate) version_name: String,
    pub(crate) version_code: i64,
    pub(crate) theme: Option<String>, // theme = "material" preset
    pub(crate) fun_rets: BTreeMap<String, Cat>,
    pub(crate) state_types: BTreeSet<String>,
    pub(crate) records: Vec<(String, Vec<Field>, Option<String>)>, // record element types + @layout pin (0.6.0/0.11.0)
    pub(crate) background: Option<(i64, Vec<Stmt>)>, // interval minutes + handler
    pub(crate) widgets: Vec<(String, String, Vec<UiNode>)>, // (name, picker label, lines)
    pub(crate) tick: Option<(i64, Option<String>, Vec<Stmt>)>, // millis, when-field, body
    pub(crate) budget: Option<(Option<i64>, Option<i64>, Option<i64>, Option<i64>, Option<i64>, Option<i64>, Option<i64>, Option<i64>, Option<i64>, Option<i64>)>, // wakeups, floor, pssMb, heapMb, handlerAlloc, frameAlloc, coldStartMs, apkKb, nativeKb, vendoredKb
    pub(crate) notification: Option<(String, String, String)>, // decl name, channel, display name
    pub(crate) wake_lock: Option<(String, Option<i64>)>, // justification, timeout minutes
    pub(crate) share_target: Option<(String, String)>, // mime, receiving String field (0.9.0)
    pub(crate) deep_link: Option<(String, Option<String>)>, // uri, target screen (0.9.0)
    pub(crate) tasks: Vec<(String, Vec<Param>, Option<TypeExpr>, Vec<Stmt>)>, // structured concurrency (0.10.0)
    pub(crate) channel: Option<(String, i64)>, // bounded mailbox name + capacity (0.10.0)
    pub(crate) pool: Option<(String, i64)>,    // generational handle pool (0.11.0)
    pub(crate) externs: Vec<(String, Vec<Param>, Option<TypeExpr>, Option<String>)>, // C ABI FFI (0.11.0)
    // Declared host facades (Phase 1.5): name, params, ret, into field,
    // declared effects, permission. Empty for hello/weather: no facade
    // bridge, dispatch, slot, or permission is generated for them.
    pub(crate) facades: Vec<(String, Vec<Param>, Option<TypeExpr>, Option<String>, Vec<String>, Option<String>, Vec<String>)>, // + requires state fields (0.30.0 typed seams)
    pub(crate) font_roles: Vec<(String, Option<String>, Option<i64>, Vec<(String, f64)>, Vec<String>, bool, Option<f64>, bool)>, // name, family, weight, axes, features, tabular, opsz, italic (0.30.0 F3)
    pub(crate) events: Vec<(String, TypeExpr, String)>, // name, payload type, into field/prefix (0.30.0 event-into-state)
    pub(crate) generic_modes: BTreeMap<String, GenericMode>, // specialize-first (0.28.2)
    pub(crate) fullscreen: bool,
    pub(crate) brain: bool,
    pub(crate) enums: Vec<(String, Vec<String>)>,
    pub(crate) dev_reload: bool, // Phase 2.1 dev-flag hot reload surface
}

impl<'a> Gen<'a> {
    pub(crate) fn new(prog: &'a Program) -> Result<Gen<'a>, Diag> { Self::new_dev(prog, false) }
    pub(crate) fn new_dev(prog: &'a Program, dev_reload: bool) -> Result<Gen<'a>, Diag> {
        let mut state_types = BTreeSet::new();
        let mut fun_rets = BTreeMap::new();
        for d in &prog.decls {
            match d {
                Decl::State { name, .. } => { state_types.insert(name.clone()); }
                Decl::Fun { name, ret, .. } => {
                    fun_rets.insert(name.clone(), ret.as_ref().map(cat_of_type).unwrap_or(Cat::Unit));
                }
                Decl::Task { name, ret, .. } => {
                    fun_rets.insert(name.clone(), ret.as_ref().map(cat_of_type).unwrap_or(Cat::Unit));
                }
                Decl::Extern { name, ret, .. } => {
                    fun_rets.insert(name.clone(), ret.as_ref().map(cat_of_type).unwrap_or(Cat::Unit));
                }
                Decl::Facade { name, ret, .. } => {
                    fun_rets.insert(name.clone(), ret.as_ref().map(cat_of_type).unwrap_or(Cat::Unit));
                }
                _ => {}
            }
        }
        let screens: Vec<(String, Vec<Param>, Vec<UiNode>)> = prog.decls.iter().filter_map(|d| match d {
            Decl::Screen { name, params, body, .. } => Some((name.clone(), params.clone(), body.clone())),
            _ => None,
        }).collect();
        let records: Vec<(String, Vec<Field>, Option<String>)> = prog.decls.iter().filter_map(|d| match d {
            Decl::Record { name, fields, layout, .. } => Some((name.clone(), fields.clone(), layout.clone())),
            _ => None,
        }).collect();
        let app_label = prog.decls.iter().find_map(|d| match d {
            Decl::App { label, .. } => Some(label.clone()), _ => None,
        });
        let (package, version_name, version_code) = prog.decls.iter().find_map(|d| match d {
            Decl::App { package, version_name, version_code, .. } => Some((
                package.clone().unwrap_or_else(|| "app.laghu.proto".into()),
                version_name.clone().unwrap_or_else(|| "0.31.0".into()),
                version_code.unwrap_or(58),
            )), _ => None,
        }).unwrap_or_else(|| ("app.laghu.proto".into(), "0.31.0".into(), 58));
        let theme = prog.decls.iter().find_map(|d| match d {
            Decl::Theme { name, .. } => Some(name.clone()), _ => None,
        });
        let brain = prog.decls.iter().any(|d| matches!(d, Decl::Brain { .. }));
        let enums: Vec<(String, Vec<String>)> = prog.decls.iter().filter_map(|d| match d {
            Decl::Enum { name, variants } => Some((name.clone(), variants.clone())), _ => None }).collect();
        // Brain mode (0.30.2): no screen required. Synthesize the
        // internal screen slot from the first state decl; host
        // generation branches on gen.brain and emits LaghuBrain.
        let brain_screen;
        let decl_iter: Vec<&Decl> = if brain && screens.is_empty() {
            let st = prog.decls.iter().find_map(|d| match d {
                Decl::State { name, .. } => Some(name.clone()), _ => None })
                .unwrap_or_else(|| "S".into());
            brain_screen = Decl::Screen { name: "Brain".into(),
                params: vec![Param { kind: ParamKind::Normal, name: "state".into(),
                    ty: TypeExpr { name: st, args: vec![], optional: false, is_fn: false, line: 1, col: 1 } }],
                body: vec![], line: 1, col: 1 };
            vec![&brain_screen]
        } else { prog.decls.iter().collect() };
        for d in decl_iter {
            if let Decl::Screen { name, params, body, .. } = d {
                let state_param = params.iter().find(|p| state_types.contains(&p.ty.name))
                    .ok_or_else(|| Diag::new("E1303", "screen has no state parameter", 1, 1, "add a state parameter"))?;
                let fields = prog.decls.iter().find_map(|d| match d {
                    Decl::State { name: n, fields, .. } if *n == state_param.ty.name => Some(fields.clone()),
                    _ => None,
                }).unwrap_or_default();
                let background = prog.decls.iter().find_map(|d| match d {
                    Decl::Background { interval_minutes, body, .. } => Some((*interval_minutes, body.clone())),
                    _ => None,
                });
                let tick = prog.decls.iter().find_map(|d| match d {
                    Decl::Tick { millis, when_field, body, .. } => Some((*millis, when_field.clone(), body.clone())),
                    _ => None,
                });
                let widgets: Vec<(String, String, Vec<UiNode>)> = prog.decls.iter().filter_map(|d| match d {
                    Decl::Widget { name, label, body, .. } => Some((
                        name.clone(),
                        label.clone().unwrap_or_else(|| app_label.clone().unwrap_or_else(|| name.clone())),
                        body.clone())),
                    _ => None,
                }).collect();
                let budget = prog.decls.iter().find_map(|d| match d {
                    Decl::Budget { wakeups_per_day, background_interval_min_minutes, pss_cap_mb, heap_cap_mb, handler_alloc_bytes, frame_alloc_bytes, cold_start_cap_ms, apk_cap_kb, native_cap_kb, vendored_cap_kb, .. } =>
                        Some((*wakeups_per_day, *background_interval_min_minutes, *pss_cap_mb, *heap_cap_mb, *handler_alloc_bytes, *frame_alloc_bytes, *cold_start_cap_ms, *apk_cap_kb, *native_cap_kb, *vendored_cap_kb)),
                    _ => None,
                });
                let notification = prog.decls.iter().find_map(|d| match d {
                    Decl::Notification { name, channel, display_name, .. } =>
                        Some((name.clone(), channel.clone(), display_name.clone())),
                    _ => None,
                });
                let wake_lock = prog.decls.iter().find_map(|d| match d {
                    Decl::WakeLock { justification, timeout_minutes, .. } =>
                        Some((justification.clone(), *timeout_minutes)),
                    _ => None,
                });
                let share_target = prog.decls.iter().find_map(|d| match d {
                    Decl::ShareTarget { mime, field, .. } =>
                        Some((mime.clone(), field.clone().unwrap_or_default())),
                    _ => None,
                });
                let deep_link = prog.decls.iter().find_map(|d| match d {
                    Decl::DeepLink { uri, screen, .. } => Some((uri.clone(), screen.clone())),
                    _ => None,
                });
                let tasks: Vec<(String, Vec<Param>, Option<TypeExpr>, Vec<Stmt>)> = prog.decls.iter().filter_map(|d| match d {
                    Decl::Task { name, params, ret, body, .. } => Some((name.clone(), params.clone(), ret.clone(), body.clone())),
                    _ => None,
                }).collect();
                let channel = prog.decls.iter().find_map(|d| match d {
                    Decl::Channel { name, capacity, .. } => Some((name.clone(), *capacity)),
                    _ => None,
                });
                let pool = prog.decls.iter().find_map(|d| match d {
                    Decl::Pool { name, capacity, .. } => Some((name.clone(), *capacity)),
                    _ => None,
                });
                let externs: Vec<(String, Vec<Param>, Option<TypeExpr>, Option<String>)> =
                    prog.decls.iter().filter_map(|d| match d {
                        Decl::Extern { name, params, ret, source, .. } =>
                            Some((name.clone(), params.clone(), ret.clone(), source.clone())),
                        _ => None,
                    }).collect();
                let facades: Vec<(String, Vec<Param>, Option<TypeExpr>, Option<String>, Vec<String>, Option<String>, Vec<String>)> =
                    prog.decls.iter().filter_map(|d| match d {
                        Decl::Facade { name, params, ret, into, declared_effects, permission, requires, .. } =>
                            Some((name.clone(), params.clone(), ret.clone(), into.clone(),
                                  declared_effects.clone(), permission.clone(), requires.clone())),
                        _ => None,
                    }).collect();
                let font_roles = prog.decls.iter().filter_map(|d| match d {
                    Decl::Font { name, family, weight, axes, features, tabular, opsz, italic, .. } =>
                        Some((name.clone(), family.clone(), *weight, axes.clone(), features.clone(), *tabular, *opsz, *italic)),
                    _ => None,
                }).collect();
                let events = prog.decls.iter().filter_map(|d| match d {
                    Decl::Event { name, ty, into, .. } => Some((name.clone(), ty.clone(), into.clone())),
                    _ => None,
                }).collect();
                return Ok(Gen {
                    prog, records, state_name: state_param.ty.name.clone(), fields,
                    screen_name: name.clone(), screen_params: params.clone(),
                    screen_body: body.clone(), screens, app_label, package, version_name, version_code, theme, fun_rets, state_types, background, widgets, tick,
                    budget, notification, wake_lock, share_target, deep_link, tasks, channel, pool, externs, facades, font_roles, events,
                    generic_modes: generic_modes(&prog.decls), brain, enums, fullscreen: prog.decls.iter().any(|d| matches!(d, Decl::Fullscreen { .. })), dev_reload,
                });
            }
        }
        Err(Diag::new("E1305", "no screen declaration — nothing to build", 1, 1, "declare a screen"))
    }

    pub(crate) fn field_cat(&self, name: &str) -> Cat {
        self.fields.iter().find(|f| f.name == name).map(|f| cat_of_type(&f.ty)).unwrap_or(Cat::Other)
    }
    pub(crate) fn record_fields(&self, name: &str) -> Option<&Vec<Field>> {
        self.records.iter().find(|(n, _, _)| n == name).map(|(_, f, _)| f)
    }
    /// Element type name of a List<...> state field, if it is a list.
    pub(crate) fn field_elem(&self, name: &str) -> Option<String> {
        self.fields.iter().find(|f| f.name == name)
            .filter(|f| f.ty.name == "List")
            .and_then(|f| f.ty.args.first().map(|a| a.name.clone()))
    }
    /// First List<Record> field with the Lab item shape
    /// (id/title/value): the Lab State tests operate on it. Other
    /// record lists (Phase 3 library games) must not be mistaken
    /// for Lab items — the generated lab builtins assume the shape.
    pub(crate) fn lab_items_field(&self) -> Option<(String, String)> {
        self.fields.iter().find_map(|f| {
            if f.ty.name == "List" {
                if let Some(a) = f.ty.args.first() {
                    if let Some(rfs) = self.record_fields(&a.name) {
                        let shape = rfs.len() == 3
                            && rfs[0].name == "id" && rfs[1].name == "title" && rfs[2].name == "value";
                        if shape {
                            return Some((f.name.clone(), a.name.clone()));
                        }
                    }
                }
            }
            None
        })
    }
    /// JNI symbol prefix derived from the app package (0.29.0):
    /// app.laghu.clock -> Java_app_laghu_clock. Underscores in a
    /// segment escape as _1 per JNI name mangling.
    pub(crate) fn jni_prefix(&self) -> String {
        format!("Java_{}", self.package.replace('_', "_1").replace('.', "_"))
    }
    pub(crate) fn has_lists(&self) -> bool {
        self.fields.iter().any(|f| f.ty.name == "List") || !self.arena_list_elems().is_empty()
    }
    /// Element types of arena list locals (0.30.2), so the PV
    /// runtime instantiates even with no List state field.
    pub(crate) fn arena_list_elems(&self) -> Vec<String> {
        fn stmts(ss: &[Stmt], out: &mut Vec<String>) {
            for s in ss { match s {
                Stmt::Val(_, Some(ann), _) if ann.name == "List" => {
                    if let Some(e) = ann.args.first() { if !out.contains(&e.name) { out.push(e.name.clone()); } }
                }
                Stmt::If { then, els, .. } => { stmts(then, out); stmts(els, out); }
                Stmt::While { body, .. } | Stmt::Arena { body, .. }
                | Stmt::Parallel { body, .. } | Stmt::WithTimeout { body, .. } => stmts(body, out),
                _ => {}
            } }
        }
        fn ui(ns: &[UiNode], out: &mut Vec<String>) {
            for n in ns { stmts(&n.handler, out); ui(&n.children, out); }
        }
        let mut out = Vec::new();
        for d in &self.prog.decls { match d {
            Decl::Fun { body, .. } | Decl::Task { body, .. } | Decl::Background { body, .. } => stmts(body, &mut out),
            Decl::Screen { body, .. } | Decl::Widget { body, .. } => ui(body, &mut out),
            _ => {}
        } }
        out
    }
    /// (key, value) type names of a Map<K, V> state field (0.24.0).
    pub(crate) fn field_map(&self, name: &str) -> Option<(String, String)> {
        self.fields.iter().find(|f| f.name == name)
            .filter(|f| f.ty.name == "Map" && f.ty.args.len() == 2)
            .map(|f| (f.ty.args[0].name.clone(), f.ty.args[1].name.clone()))
    }
    pub(crate) fn has_maps(&self) -> bool {
        self.fields.iter().any(|f| f.ty.name == "Map")
    }
    pub(crate) fn first_map_field(&self) -> Option<(String, String, String)> {
        self.fields.iter().find_map(|f| self.field_map(&f.name).map(|(k, v)| (f.name.clone(), k, v)))
    }
    /// Element type name of a Set<T> state field (0.27.0).
    pub(crate) fn field_set(&self, name: &str) -> Option<String> {
        self.fields.iter().find(|f| f.name == name)
            .filter(|f| f.ty.name == "Set" && f.ty.args.len() == 1)
            .map(|f| f.ty.args[0].name.clone())
    }
    pub(crate) fn has_sets(&self) -> bool {
        self.fields.iter().any(|f| f.ty.name == "Set")
    }
    pub(crate) fn first_set_field(&self) -> Option<(String, String)> {
        self.fields.iter().find_map(|f| self.field_set(&f.name).map(|e| (f.name.clone(), e)))
    }
    /// Canvas nodes in screen/traversal order; index matches the
    /// generated nativeCanvasCommands(idx) display-list functions and
    /// the Kotlin host's canvas counter (0.7.0).
    pub(crate) fn canvases(&self) -> Vec<&UiNode> {
        fn walk<'b>(nodes: &'b [UiNode], out: &mut Vec<&'b UiNode>) {
            for n in nodes {
                if n.kind == "canvas" { out.push(n); }
                if n.kind == "scene" {
                    // Background layer is a canvas (0.30.0); its index
                    // is taken before any foreground canvas, matching
                    // the host UI walk. Foreground children follow.
                    if let Some(bg) = n.children.first().filter(|c| c.kind == "background") {
                        out.push(bg);
                    }
                    walk(&n.children[usize::min(1, n.children.len())..], out);
                    continue;
                }
                // Do not descend into canvas draw commands.
                if n.kind != "canvas" { walk(&n.children, out); }
            }
        }
        let mut out = Vec::new();
        for (_, _, body) in &self.screens { walk(body, &mut out); }
        out
    }
    pub(crate) fn has_canvas(&self) -> bool { !self.canvases().is_empty() }
    /// CRT shader canvas declared (0.25.2): a crt() draw command in
    /// any screen. With an animTick state field the host auto-animates
    /// the bench scene while resumed (the maintainer device verdict: scene
    /// was static, tick=0); apps without crt() keep zero idle frames.
    pub(crate) fn has_crt_canvas(&self) -> bool {
        fn ui_has_crt(nodes: &[UiNode]) -> bool {
            nodes.iter().any(|n| n.kind == "crt" || ui_has_crt(&n.children))
        }
        self.screens.iter().any(|(_, _, body)| ui_has_crt(body))
    }
    pub(crate) fn has_list_ui(&self) -> bool {
        fn walk(nodes: &[UiNode]) -> bool {
            nodes.iter().any(|n| n.kind == "list" || n.kind == "cover" || (n.kind != "canvas" && walk(&n.children)))
        }
        self.screens.iter().any(|(_, _, body)| walk(body))
    }
    /// Material/spacing/window helper (0.31.0 generic update):
    /// generated only when a screen actually uses a surface that
    /// needs it, so plain hello/weather hosts do not grow. Lists
    /// always carry it because the row adapter shares the same
    /// material, switch-colour and spacing code.
    pub(crate) fn has_material_ui(&self) -> bool {
        const MATERIAL_ARGS: &[&str] = &[
            "radius", "elevation", "shadowColor", "shadowAlpha", "shadowDx", "shadowDy",
            "shadowSoftness", "shadowDirection", "topEdgeColor", "topEdgeWidth",
            "borderColor", "borderWidth", "selectedElevation", "windowBackground",
            "statusBarIcons", "gap", "rowGap", "columnGap", "paddingX", "paddingY",
            "paddingStart", "paddingEnd", "paddingTop", "paddingBottom",
            "thumbColor", "checkedThumbColor", "trackColor", "checkedTrackColor",
            "stickyRadius", "stickyElevation", "stickyShadowColor", "stickyTopEdgeColor",
            "stickyInset", "stickyTopInset", "background", "bg", "padding", "actionGap", "dividerHeight",
        ];
        fn walk(nodes: &[UiNode]) -> bool {
            nodes.iter().any(|n| {
                matches!(n.kind.as_str(), "list" | "switch" | "flow" | "segmented" | "chip" | "stepper" | "progress" | "sheet" | "dialog" | "textfield" | "slider" | "scene")
                    || n.args.iter().any(|a| a.name.as_deref().map(|name| MATERIAL_ARGS.contains(&name)).unwrap_or(false))
                    || (n.kind != "canvas" && walk(&n.children))
            })
        }
        self.screens.iter().any(|(_, _, body)| walk(body))
    }
    /// The row/column template node itself for a list field, so
    /// row-level material and spacing arguments can be encoded
    /// beside the parts. None when rows are direct list children.
    pub(crate) fn list_row_template(&self, field: &str) -> Option<UiNode> {
        fn walk(nodes: &[UiNode], field: &str) -> Option<UiNode> {
            for n in nodes {
                if n.kind == "list" {
                    if let Some(f) = n.args.first().and_then(|a| coll_state_field(&a.expr)) {
                        if f == field {
                            if n.children.len() == 1
                                && matches!(n.children[0].kind.as_str(), "row" | "column") {
                                return Some(n.children[0].clone());
                            }
                            return None;
                        }
                    }
                }
                if let Some(p) = walk(&n.children, field) { return Some(p); }
            }
            None
        }
        for (_, _, body) in &self.screens {
            if let Some(p) = walk(body, field) { return Some(p); }
        }
        None
    }
    /// Row template parts bound to a list field (Phase 1.2): the
    /// text/imagePlaceholder children of list(state.field) { ... },
    /// or None when no list UI binds the field (legacy row join).
    pub(crate) fn list_row_parts(&self, field: &str) -> Option<Vec<UiNode>> {
        fn walk(nodes: &[UiNode], field: &str) -> Option<Vec<UiNode>> {
            for n in nodes {
                if n.kind == "list" {
                    if let Some(f) = n.args.first().and_then(|a| coll_state_field(&a.expr)) {
                        if f == field {
                            return Some(row_template_nodes(n).into_iter().cloned().collect());
                        }
                    }
                }
                if let Some(p) = walk(&n.children, field) { return Some(p); }
            }
            None
        }
        for (_, _, body) in &self.screens {
            if let Some(p) = walk(body, field) { return Some(p); }
        }
        None
    }
    pub(crate) fn buttons(&self) -> Vec<&UiNode> {
        fn walk<'b>(nodes: &'b [UiNode], out: &mut Vec<&'b UiNode>) {
            for n in nodes {
                if n.kind == "button" || n.kind == "switch" || n.kind == "pad" || n.kind == "hostui"
                    || n.kind == "segmented" || n.kind == "chip" || n.kind == "stepper"
                    || (n.kind == "textfield" && !n.handler.is_empty()) { out.push(n); }
                // Row-template switch/button are row actions, not
                // screen events; do not descend into list templates
                // or draw layers. Sheet/dialog/scene foreground
                // buttons are ordinary screen events (0.30.0).
                if !matches!(n.kind.as_str(), "list" | "canvas" | "background" | "layer") {
                    walk(&n.children, out);
                }
            }
        }
        let mut out = Vec::new();
        for (_, _, body) in &self.screens { walk(body, &mut out); }
        out
    }
    /// Inline row actions (0.29.0) in screen/traversal order: every
    /// switch/button part of every list row template. Index matches
    /// the generated nativeRowEvent<i>(position) JNI handlers and
    /// the host list callback mapping.
    pub(crate) fn row_actions(&self) -> Vec<&UiNode> {
        fn walk<'b>(nodes: &'b [UiNode], out: &mut Vec<&'b UiNode>) {
            for n in nodes {
                if n.kind == "list" {
                    for part in row_template_nodes(n) {
                        if part.kind == "switch" || part.kind == "button" { out.push(part); }
                    }
                } else {
                    walk(&n.children, out);
                }
            }
        }
        let mut out = Vec::new();
        for (_, _, body) in &self.screens { walk(body, &mut out); }
        out
    }
    pub(crate) fn uses_intrinsic(&self, name: &str) -> bool {
        fn walk(nodes: &[UiNode], name: &str) -> bool {
            nodes.iter().any(|n| {
                let mut c = Vec::new();
                collect_calls_stmts(&n.handler, &mut c);
                for a in &n.args { collect_calls_expr(&a.expr, &mut c); }
                c.iter().any(|(n2, _, _)| n2 == name) || walk(&n.children, name)
            })
        }
        self.prog.decls.iter().any(|d| match d {
            Decl::Fun { body, .. } => { let mut c = Vec::new(); collect_calls_stmts(body, &mut c); c.iter().any(|(n, _, _)| n == name) }
            Decl::Background { body, .. } => { let mut c = Vec::new(); collect_calls_stmts(body, &mut c); c.iter().any(|(n, _, _)| n == name) }
            Decl::Task { body, .. } => { let mut c = Vec::new(); collect_calls_stmts(body, &mut c); c.iter().any(|(n, _, _)| n == name) }
            Decl::Screen { body, .. } => walk(body, name),
            _ => false,
        })
    }
    pub(crate) fn uses_time_intrinsics(&self) -> bool {
        ["nowEpochMs", "localEpochMs", "epochLocalDay", "epochLocalMinute"]
            .iter().any(|n| self.uses_intrinsic(n))
    }
    pub(crate) fn has_tasks(&self) -> bool { !self.tasks.is_empty() }
    pub(crate) fn has_facades(&self) -> bool { !self.facades.is_empty() }
    pub(crate) fn has_events(&self) -> bool { !self.events.is_empty() }
    /// SAF byte-streaming facades (Channel 3L seam 0.3), exact
    /// shapes only: `safCmd(cmd: String) -> String` and
    /// `safProgress() -> Int` run the host template SAF surface;
    /// any other shape with those names is an ordinary app-glue
    /// facade and generates no SAF host/native code.
    pub(crate) fn has_saf_cmd_facade(&self) -> bool {
        self.facades.iter().any(|(name, params, ret, ..)| {
            name == "safCmd" && params.len() == 1
                && cat_of_type(&params[0].ty) == Cat::Str
                && ret.as_ref().map(cat_of_type) == Some(Cat::Str)
        })
    }
    pub(crate) fn has_saf_progress_facade(&self) -> bool {
        self.facades.iter().any(|(name, params, ret, ..)| {
            name == "safProgress" && params.is_empty()
                && ret.as_ref().map(cat_of_type) == Some(Cat::Int)
        })
    }
    /// Pointer pad element (Channel 3L seam 0.4): any pad node in
    /// any screen generates the host pad view + stats surface;
    /// plain apps carry none of it.
    pub(crate) fn has_pad(&self) -> bool {
        fn walk(nodes: &[UiNode]) -> bool {
            nodes.iter().any(|n| n.kind == "pad" || walk(&n.children))
        }
        self.screens.iter().any(|(_, _, body)| walk(body))
            || self.facades.iter().any(|(name, params, ret, ..)| {
                name == "pointerStats" && params.is_empty()
                    && ret.as_ref().map(cat_of_type) == Some(Cat::Str)
            })
    }
    pub(crate) fn has_saf_facade(&self) -> bool {
        self.has_saf_cmd_facade() || self.has_saf_progress_facade()
    }
    /// SAF catalogue import (Channel 3L bundle 1.1): declared by a
    /// `catalogue: List<Entry>` state field with the exact Entry
    /// shape (checker E3908) alongside safCmd. Scan then imports
    /// classified metadata into that value; apps without the field
    /// (the bench) carry no import surface.
    pub(crate) fn catalogue_elem(&self) -> Option<String> {
        if !self.has_saf_cmd_facade() { return None; }
        let elem = self.field_elem("catalogue")?;
        let want: [(&str, &str); 7] = [("title","String"),("kind","String"),("uri","String"),("sizeKb","Int"),("favourite","Bool"),("playCount","Int"),("resumeMs","Int")];
        let rfs = self.record_fields(&elem)?;
        if rfs.len() == want.len()
            && want.iter().zip(rfs.iter()).all(|((n, t), rf)| rf.name == *n && rf.ty.name == *t) {
            Some(elem)
        } else { None }
    }
    pub(crate) fn has_catalogue(&self) -> bool { self.catalogue_elem().is_some() }
    /// Memory/interop surface (0.11.0): arena block, handle pool, extern
    /// declaration, or a memory/lab intrinsic. Apps without any of it
    /// (hello, weather) carry no arena/handle/extern native code.
    pub(crate) fn has_memory_surface(&self) -> bool {
        fn stmts_have_arena(stmts: &[Stmt]) -> bool {
            stmts.iter().any(|s| match s {
                Stmt::Arena { .. } => true,
                Stmt::If { then, els, .. } => stmts_have_arena(then) || stmts_have_arena(els),
                Stmt::While { body, .. } | Stmt::Parallel { body, .. }
                | Stmt::WithTimeout { body, .. } => stmts_have_arena(body),
                _ => false,
            })
        }
        fn ui_have_arena(nodes: &[UiNode]) -> bool {
            nodes.iter().any(|n| stmts_have_arena(&n.handler) || ui_have_arena(&n.children))
        }
        if self.pool.is_some() || !self.externs.is_empty() { return true; }
        // Host tests reaching memory builtins through JNI (0.17.1:
        // memoryScenario afterGc -> labAllocStats, jniBatch ->
        // labJniWork) need the memory runtime defined, not just the
        // JNI wrapper — Matched crashed on the missing symbol.
        if self.uses_host_test("memoryScenario") || self.uses_host_test("jniBatch") {
            return true;
        }
        if ["arenaString", "arenaBytes", "arenaUsed", "arenaStats",
            "handleAlloc", "handleGet", "handleFree", "handleStats",
            "labAllocStats", "labAllocLeak", "labLayout", "labSoaScan",
            "labMemoryMachinery", "labSoaStored", "labJniWork"].iter().any(|n| self.uses_intrinsic(n)) { return true; }
        self.prog.decls.iter().any(|d| match d {
            Decl::Fun { body, .. } | Decl::Task { body, .. } | Decl::Background { body, .. } =>
                stmts_have_arena(body),
            Decl::Screen { body, .. } => ui_have_arena(body),
            _ => false,
        })
    }
    pub(crate) fn uses_host_test(&self, want: &str) -> bool {
        fn expr_has(e: &Expr, want: &str) -> bool {
            match e {
                Expr::Call(f, args, _, _) => {
                    if let Expr::Ident(n, _, _) = &**f {
                        if n == "hostTest" {
                            if let Some(Expr::Str(v)) = args.first().map(|a| &a.expr) {
                                if v == want { return true; }
                            }
                        }
                    }
                    expr_has(f, want) || args.iter().any(|a| expr_has(&a.expr, want))
                }
                Expr::Field(b, _) => expr_has(b, want),
                Expr::Index(b, i) => expr_has(b, want) || expr_has(i, want),
                Expr::Binary(a, _, b) => expr_has(a, want) || expr_has(b, want),
                Expr::Unary(_, b) => expr_has(b, want),
                Expr::List(items) => items.iter().any(|i| expr_has(i, want)),
                _ => false,
            }
        }
        fn stmts_has(stmts: &[Stmt], want: &str) -> bool {
            stmts.iter().any(|s| match s {
                Stmt::Val(_, _, e) | Stmt::Expr(e) => expr_has(e, want),
                Stmt::Assign(a, b) => expr_has(a, want) || expr_has(b, want),
                Stmt::Return(Some(e)) => expr_has(e, want),
                Stmt::If { cond, then, els } => expr_has(cond, want) || stmts_has(then, want) || stmts_has(els, want),
                Stmt::While { cond, body } => expr_has(cond, want) || stmts_has(body, want),
                Stmt::Arena { body, .. } | Stmt::Parallel { body, .. }
                | Stmt::WithTimeout { body, .. } => stmts_has(body, want),
                Stmt::Spawn { call, .. } => expr_has(call, want),
                Stmt::Return(None) => false,
            })
        }
        fn ui_has(nodes: &[UiNode], want: &str) -> bool {
            nodes.iter().any(|n| stmts_has(&n.handler, want) || ui_has(&n.children, want))
        }
        self.prog.decls.iter().any(|d| match d {
            Decl::Fun { body, .. } | Decl::Task { body, .. } | Decl::Background { body, .. } =>
                stmts_has(body, want),
            Decl::Screen { body, .. } => ui_has(body, want),
            _ => false,
        })
    }
    pub(crate) fn task_index(&self, name: &str) -> Option<usize> {
        self.tasks.iter().position(|(n, _, _, _)| n == name)
    }
    pub(crate) fn has_weather_facade(&self) -> bool {
        self.uses_intrinsic("fetchWeather") || self.uses_intrinsic("searchCity") || self.uses_intrinsic("currentLocation")
    }
    /// Android-correctness surface (0.9.0): share target / deep link
    /// declarations or share/SAF intrinsic use. Apps without any of it
    /// (hello, weather) carry no share/SAF host code or intent filters.
    pub(crate) fn has_android_surface(&self) -> bool {
        self.share_target.is_some() || self.deep_link.is_some()
            || self.uses_intrinsic("shareText") || self.uses_intrinsic("pickFile")
            || self.uses_intrinsic("createFile") || self.uses_intrinsic("saveToDownloads")
            || self.uses_intrinsic("pickLibraryFolder") || self.uses_intrinsic("launchAtomic")
    }
    pub(crate) fn deep_link_screen_index(&self) -> i64 {
        match &self.deep_link {
            Some((_, Some(target))) => self.screens.iter()
                .position(|(n, _, _)| n == target).map(|i| i as i64).unwrap_or(0),
            _ => 0,
        }
    }
    /// IME/a11y declarations counted from .laghu source (0.24.0):
    /// [inputType, autofill, imeAction, liveRegion, customAction,
    /// focusOrder]. The verdict reports these declared counts so it
    /// is nonzero without visiting the declaring screen or opening
    /// a keyboard; applied counters (views actually built) and
    /// composition events stay separately labelled.
    pub(crate) fn ime_a11y_declared(&self) -> [usize; 6] {
        fn walk(nodes: &[UiNode], counts: &mut [usize; 6]) {
            for n in nodes {
                for a in &n.args {
                    match a.name.as_deref() {
                        Some("inputType") => counts[0] += 1,
                        Some("autofill") => {
                            if !matches!(&a.expr, Expr::Str(v) if v == "none") { counts[1] += 1; }
                        }
                        Some("imeAction") => counts[2] += 1,
                        Some("liveRegion") => counts[3] += 1,
                        Some("customAction") => counts[4] += 1,
                        Some("focusOrder") => counts[5] += 1,
                        _ => {}
                    }
                }
                walk(&n.children, counts);
            }
        }
        let mut counts = [0usize; 6];
        for (_, _, body) in &self.screens { walk(body, &mut counts); }
        for (_, _, body) in &self.widgets { walk(body, &mut counts); }
        counts
    }
    pub(crate) fn generic_fun(&self, name: &str) -> Option<(Vec<String>, bool, Vec<Param>, Option<TypeExpr>)> {
        self.prog.decls.iter().find_map(|d| match d {
            Decl::Fun { name: n, type_params, specialize, params, ret, .. }
                if n == name && !type_params.is_empty() =>
                Some((type_params.clone(), *specialize, params.clone(), ret.clone())),
            _ => None,
        })
    }
    pub(crate) fn has_dictionary_generics(&self) -> bool {
        self.generic_modes.values().any(|m| m.dictionary)
    }
    pub(crate) fn has_phase4(&self) -> bool {
        self.prog.decls.iter().any(|d| match d {
            Decl::Fun { type_params, ret, params, .. } => !type_params.is_empty()
                || ret.as_ref().map(|r| matches!(r.name.as_str(), "Result" | "Option")).unwrap_or(false)
                || params.iter().any(|p| matches!(p.ty.name.as_str(), "Result" | "Option")),
            _ => false,
        }) || ["ok", "err", "some", "none"].iter().any(|n| self.uses_intrinsic(n))
    }
    pub(crate) fn exposed_funs(&self) -> Vec<(&String, &Vec<Param>, Cat)> {
        // Functions callable from the host: a state parameter plus
        // optional plain scalar parameters (0.30.3). Before this, a
        // calculator expression crossed JNI once per codepoint
        // (append-code setters) plus evaluate plus get-value; now
        // fun evaluate(state: S, expr: String) -> F64 is one
        // crossing carrying the whole input. Pure helpers without a
        // state parameter stay unexposed, so comparators and
        // filter/map functions do not flood the bridge.
        let mut out = Vec::new();
        for d in &self.prog.decls {
            if let Decl::Fun { name, params, ret, type_params, public, .. } = d {
                let has_state = params.iter().any(|p| self.state_types.contains(&p.ty.name));
                let scalar_ok = params.iter().all(|p| p.kind == ParamKind::Cap
                    || self.state_types.contains(&p.ty.name)
                    || (p.kind == ParamKind::Normal
                        && matches!(p.ty.name.as_str(), "Int" | "String" | "Bool" | "F64")
                        && p.ty.args.is_empty() && !p.ty.optional));
                // Scalar-parameter exposure is explicit (`pub fun`):
                // internal state+scalar helpers stay internal, so a
                // helper named setZoomProminent cannot collide with
                // the generated field setter (Channel 3L, 0.30.3 CI).
                let has_scalar = params.iter().any(|p| p.kind == ParamKind::Normal
                    && !self.state_types.contains(&p.ty.name));
                if type_params.is_empty() && has_state && scalar_ok && (!has_scalar || *public)
                    && !ret.as_ref().map(|r| matches!(r.name.as_str(), "Result" | "Option")).unwrap_or(false) {
                    out.push((name, params, ret.as_ref().map(cat_of_type).unwrap_or(Cat::Unit)));
                }
            }
        }
        out
    }
    /// Kotlin parameter list for an exposed fun: scalar params only,
    /// state/cap are supplied natively.
    pub(crate) fn exposed_kotlin_params(&self, params: &[Param]) -> String {
        params.iter()
            .filter(|p| p.kind == ParamKind::Normal && !self.state_types.contains(&p.ty.name))
            .map(|p| format!("{}: {}", p.name, match p.ty.name.as_str() {
                "String" => "String", "Bool" => "Boolean", "F64" => "Double", _ => "Long",
            }))
            .collect::<Vec<_>>().join(", ")
    }
    /// JNI parameter declarations + forwarding args for exposed scalars.
    pub(crate) fn exposed_jni_params(&self, params: &[Param]) -> (String, String) {
        let mut decls = Vec::new(); let mut args = Vec::new();
        for p in params.iter().filter(|p| p.kind == ParamKind::Normal && !self.state_types.contains(&p.ty.name)) {
            let jt = match p.ty.name.as_str() { "String" => "jstring", "Bool" => "jboolean", "F64" => "jdouble", _ => "jlong" };
            decls.push(format!(", {} {}", jt, p.name));
            args.push(format!(", {}", p.name));
        }
        (decls.join(""), args.join(""))
    }
    // `fun onBack(inout state: S)` (Channel 3L slice 1.0): Laghu-owned
    // Back policy at the navigation root. Declared = system Back is
    // always consumed (never exits); shape checked E3907.
    pub(crate) fn has_on_back(&self) -> bool { self.has_hook("onBack") }
    // `fun onPause(inout state: S)` (Channel 3L 1.2a): Laghu-owned
    // background hook. Host Activity.onPause calls it, drains the
    // facade queue, calls it again (commit what the drain
    // delivered), drains again, then persists — so a capture
    // queued on background commits before process death with no
    // poll. Shape checked E3907 like onBack.
    pub(crate) fn has_on_pause(&self) -> bool { self.has_hook("onPause") }
    // `fun onLaunch(inout state: S)` (0.31.0): host calls it once
    // per process start, after state restore and the appearance
    // event, before the first frame; the host persists after it.
    // First-launch seeding belongs here behind a versioned
    // seedVersion field, so updates never overwrite user edits.
    pub(crate) fn has_on_launch(&self) -> bool { self.has_hook("onLaunch") }
    fn has_hook(&self, hook: &str) -> bool {
        self.prog.decls.iter().any(|d| matches!(d,
            Decl::Fun { name, params, ret, .. }
            if name == hook && ret.is_none() && params.len() == 1
                && params[0].kind == ParamKind::Inout
                && self.state_types.contains(&params[0].ty.name)))
    }
}

pub(crate) fn c_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n")
}
pub(crate) fn cap_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() { Some(f) => f.to_uppercase().collect::<String>() + c.as_str(), None => String::new() }
}

// Pillar 3, state-migration discipline: persisted state carries a schema
// fingerprint (FNV-1a over state name + field names/types, in order) and,
// since Phase 1.1, a schema descriptor line naming every field+type and
// screen. Restore migrates by exact field name+type (added fields take
// defaults, removed fields drop, type-changed fields reset alone, nav is
// preserved by screen name), so state saved by a different app/schema
// (install-over, schema change) is never reinterpreted positionally into
// the wrong fields — the "Hello, 72" device find. Legacy saves without a
// descriptor restore positionally only when the fingerprint matches
// exactly (weather saves carry); otherwise they reset to defaults,
// labelled. The fingerprint computation itself is unchanged.
pub(crate) fn type_render(ty: &TypeExpr) -> String {
    let mut out = ty.name.clone();
    if !ty.args.is_empty() {
        out.push('<');
        out.push_str(&ty.args.iter().map(type_render).collect::<Vec<_>>().join(","));
        out.push('>');
    }
    if ty.optional { out.push('?'); }
    out
}
pub(crate) fn schema_canonical(gen: &Gen) -> String {
    let fields: Vec<String> = gen.fields.iter()
        .map(|f| format!("{}:{}{}", f.name, type_render(&f.ty), if f.transient { "!" } else { "" })).collect();
    let mut out = format!("{}({})", gen.state_name, fields.join(","));
    // Record element shapes are part of the schema: changing a record
    // field must reset persisted state, not reinterpret it. Apps with
    // no records (weather/hello) keep their exact 0.5.0 fingerprint.
    if !gen.records.is_empty() {
        let recs: Vec<String> = gen.records.iter().map(|(n, fs, _)| {
            format!("{}({})", n, fs.iter().map(|f| format!("{}:{}", f.name, type_render(&f.ty))).collect::<Vec<_>>().join(","))
        }).collect();
        out.push_str(&format!("|records:{}", recs.join(";")));
    }
    if gen.screens.len() > 1 {
        let names: Vec<&str> = gen.screens.iter().map(|(n, _, _)| n.as_str()).collect();
        out.push_str(&format!("|screens:{}", names.join(",")));
    }
    out
}
pub(crate) fn schema_fingerprint(gen: &Gen) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in schema_canonical(gen).bytes() {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("laghustate1:{:016x}", hash)
}

/// Descriptor type for one field (Phase 1.1): the rendered type, with
/// record element shapes and enum variant order embedded, so a
/// List<Record> whose record fields changed — or an enum whose
/// variants were reordered — is a type change (that field resets),
/// never a positional reinterpretation of its elements/variant index.
pub(crate) fn schema_type_render(gen: &Gen, ty: &TypeExpr) -> String {
    let mut out = if ty.name == "List" {
        match ty.args.first().and_then(|a| gen.record_fields(&a.name).map(|fs| (a, fs))) {
            Some((a, fs)) => format!("List<{}({})>", a.name,
                fs.iter().map(|f| format!("{}:{}", f.name, schema_type_render(gen, &f.ty)))
                    .collect::<Vec<_>>().join(";")),
            None => type_render(ty),
        }
    } else if let Some(variants) = gen.prog.decls.iter().find_map(|d| match d {
        Decl::Enum { name, variants } if *name == ty.name => Some(variants),
        _ => None,
    }) {
        format!("{}({})", ty.name, variants.join(";"))
    } else {
        type_render(ty)
    };
    if ty.optional && !out.ends_with('?') { out.push('?'); }
    out
}

/// The descriptor line written after the fingerprint header:
/// `schema2<TAB>f:<field>:<type>...<TAB>s:<screen>...` — field tokens
/// in declaration order (value lines follow in the same order), then
/// screen tokens so the trailing nav: indices can be mapped by screen
/// name across a schema change. Types contain no tabs, so tab is a
/// safe token separator.
pub(crate) fn schema_descriptor(gen: &Gen) -> String {
    let mut out = String::from("schema2");
    for f in &gen.fields {
        out.push_str(&format!("\tf:{}:{}{}", f.name, schema_type_render(gen, &f.ty), if f.transient { "!" } else { "" }));
    }
    for (name, _, _) in &gen.screens {
        out.push_str(&format!("\ts:{}", name));
    }
    out
}

// --- C expression / statement translation ---
#[derive(Clone, Default)]
pub(crate) struct Phase4Ctx {
    pub(crate) list_params: HashMap<String, String>, // local -> elem type name (generic List<T> clone, 0.24.0)
    pub(crate) box_locals: HashMap<String, String>, // local -> type param (dict generic)
    pub(crate) result_locals: HashMap<String, (Cat, Cat)>, // local -> (ok cat, err cat)
    pub(crate) ret_box: bool,
    pub(crate) ret_result: Option<(Cat, Cat)>,
    pub(crate) record_locals: HashMap<String, String>, // specialize clone record params (0.27.0)
    pub(crate) ret_record: Option<String>, // specialize clone record return (0.27.0)
    pub(crate) type_params: Vec<String>,
    #[allow(dead_code)] pub(crate) specialize: bool,
}

pub(crate) struct CCtx<'a> {
    pub(crate) gen: &'a Gen<'a>,
    pub(crate) state_var: Option<String>, // param name referring to state, if in a function
    pub(crate) locals: HashMap<String, Cat>,
    pub(crate) caps: BTreeSet<String>,
    pub(crate) in_task: bool,     // generating a task body: laghu_ctx is in scope (0.10.0)
    pub(crate) spawn_seq: usize,  // unique ids for generated spawn groups
    pub(crate) record_locals: HashMap<String, String>, // param name -> record type (Phase 1.2 filter/map fns)
    pub(crate) ret_record: Option<String>, // record return type: return item clones (owned)
    pub(crate) phase4: Phase4Ctx,
    // Owned record locals per block scope (0.30.1): a record local
    // cloned from a borrowed source (list element / another local)
    // or produced by a constructor/call is owned by its block and
    // released at scope exit and before every return. Before this,
    // clones were never released — a comparator binding two records
    // per comparison leaked ~4 records/comparison and grew a
    // resident process to ~4.2GB (openLauncher device find).
    // Entry: (name, record type, shadowed record type, shadowed cat).
    pub(crate) owned_scopes: Vec<Vec<(String, String, Option<String>, Option<Cat>)>>,
}

impl<'a> CCtx<'a> {
    /// sortWith call shape (0.30.3): a comparator declaring a
    /// leading read-only state parameter receives the resident
    /// state value as context, so ranking can read scores/records
    /// in state instead of precomputing keys into elements. The
    /// plain two-argument comparator keeps the old shape exactly.
    pub(crate) fn sort_with_expr(&self, pv: &str, access: &str, fname: &str, elem: &str) -> String {
        let state_aware = self.gen.prog.decls.iter().any(|d| matches!(d,
            Decl::Fun { name, params, .. } if name == fname && params.len() == 3
                && params[0].kind == ParamKind::Normal
                && self.gen.state_types.contains(&params[0].ty.name)));
        if !state_aware {
            return format!("{}_sort_with(&{}, laghu_{})", pv, access, fname);
        }
        let elem_c = match elem { "String" => "const char*".to_string(), "Int" => "long long".to_string(),
            other => format!("{}*", other) };
        let ctx = self.state_var.clone().unwrap_or_else(|| "&g_state".into());
        format!("{}_sort_with_ctx(&{}, (long long (*)(void*, {}, {}))laghu_{}, (void*){})",
            pv, access, elem_c, elem_c, fname, ctx)
    }
    pub(crate) fn state_access(&self, field: &str) -> String {
        match &self.state_var {
            Some(v) => format!("{}->{}", v, field),
            None => format!("g_state.{}", field),
        }
    }
    pub(crate) fn cat(&self, e: &Expr) -> Cat {
        match e {
            Expr::Str(_) => Cat::Str,
            Expr::Int(_) | Expr::Dp(_) => Cat::Int,
            Expr::Float(_) => Cat::Float,
            Expr::Bool(_) => Cat::Bool,
            Expr::Ident(name, _, _) => {
                if self.phase4.box_locals.contains_key(name) { return Cat::Box; }
                if self.phase4.result_locals.contains_key(name) { return Cat::Result; }
                self.locals.get(name).copied().unwrap_or(Cat::Str)
            }
            Expr::Field(base, field) => {
                if let Expr::Ident(v, _, _) = &**base {
                    if let Some((ok_cat, err_cat)) = self.phase4.result_locals.get(v) {
                        return match field.as_str() {
                            "value" => *ok_cat,
                            "error" => *err_cat,
                            "isOk" | "isErr" | "isSome" | "isNone" => Cat::Bool,
                            _ => Cat::Other,
                        };
                    }
                }
                if field == "count" {
                    if let Expr::Ident(v, _, _) = &**base {
                        if self.phase4.list_params.contains_key(v) { return Cat::Int; }
                    }
                    if let Expr::Field(b2, f2) = &**base {
                        if let Expr::Ident(v, _, _) = &**b2 {
                            if (Some(v) == self.state_var.as_ref() || v == "state")
                                && (self.gen.field_elem(f2).is_some()
                                    || self.gen.field_map(f2).is_some()
                                    || self.gen.field_set(f2).is_some()) {
                                return Cat::Int;
                            }
                        }
                    }
                }
                if let Expr::Ident(v, _, _) = &**base {
                    if Some(v) == self.state_var.as_ref() || v == "state" {
                        return self.gen.field_cat(field);
                    }
                    if let Some(rec) = self.record_locals.get(v) {
                        return self.gen.record_fields(rec)
                            .and_then(|fs| fs.iter().find(|f| &f.name == field).map(|f| cat_of_type(&f.ty)))
                            .unwrap_or(Cat::Other);
                    }
                }
                if let Expr::Index(b2, _) = &**base {
                    if let Expr::Field(bb, f2) = &**b2 {
                        if let Expr::Ident(v, _, _) = &**bb {
                            if Some(v) == self.state_var.as_ref() || v == "state" {
                                if let Some(elem) = self.gen.field_elem(f2) {
                                    return self.gen.record_fields(&elem)
                                        .and_then(|fs| fs.iter().find(|f| &f.name == field).map(|f| cat_of_type(&f.ty)))
                                        .unwrap_or(Cat::Other);
                                }
                            }
                        }
                    }
                }
                Cat::Other
            }
            Expr::Index(base, _) => {
                if let Expr::Ident(v, _, _) = &**base {
                    if let Some(elem) = self.phase4.list_params.get(v) {
                        return match elem.as_str() { "String" => Cat::Str, "Int" => Cat::Int, _ => Cat::Other };
                    }
                }
                if let Expr::Field(b2, f2) = &**base {
                    if let Expr::Ident(v, _, _) = &**b2 {
                        if Some(v) == self.state_var.as_ref() || v == "state" {
                            return match self.gen.field_elem(f2).as_deref() {
                                Some("String") => Cat::Str,
                                Some("Int") => Cat::Int,
                                _ => Cat::Other,
                            };
                        }
                    }
                }
                Cat::Other
            }
            Expr::Call(f, args, _, _) => {
                if let Expr::Field(b2, m) = &**f {
                    // Collection ops return Int: applied flag
                    // (remove/insert) or new count (sort/filter/map);
                    // map set/remove return the new entry count and
                    // map get returns the value cat (0.24.0).
                    if matches!(m.as_str(), "remove" | "insert" | "sort" | "sortBy" | "sortWith" | "filter" | "map" | "set" | "add") {
                        return Cat::Int;
                    }
                    if m == "contains" { return Cat::Bool; }
                    if m == "get" {
                        if let Expr::Field(bb, field) = &**b2 {
                            if let Expr::Ident(v, _, _) = &**bb {
                                if Some(v) == self.state_var.as_ref() || v == "state" {
                                    if let Some((_, val)) = self.gen.field_map(field) {
                                        return if val == "String" { Cat::Str } else { Cat::Int };
                                    }
                                }
                            }
                        }
                        return Cat::Int;
                    }
                }
                if let Expr::Ident(name, _, _) = &**f {
                    if matches!(name.as_str(), "ok" | "err" | "some" | "none") { return Cat::Result; }
                    if let Some((tps, _spec, params, ret)) = self.gen.generic_fun(name) {
                        // Inferred return cat: substitute type params
                        // from argument cats.
                        if let Some(r) = &ret {
                            if let Some(tp) = tps.iter().find(|tp| *tp == &r.name) {
                                for (prm, a) in params.iter().zip(args.iter()) {
                                    if &prm.ty.name == tp { return self.cat(&a.expr); }
                                    // List<T> param: T is the stored
                                    // list's element cat (0.24.0).
                                    if prm.ty.name == "List"
                                        && prm.ty.args.first().map(|x| &x.name) == Some(tp) {
                                        if let Expr::Field(bb, field) = &a.expr {
                                            if let Expr::Ident(v, _, _) = &**bb {
                                                if Some(v) == self.state_var.as_ref() || v == "state" {
                                                    return match self.gen.field_elem(field).as_deref() {
                                                        Some("String") => Cat::Str,
                                                        Some("Int") => Cat::Int,
                                                        _ => Cat::Other,
                                                    };
                                                }
                                            }
                                        }
                                        if let Expr::Ident(v, _, _) = &a.expr {
                                            if let Some(elem) = self.phase4.list_params.get(v) {
                                                return match elem.as_str() { "String" => Cat::Str, "Int" => Cat::Int, _ => Cat::Other };
                                            }
                                        }
                                    }
                                }
                                return Cat::Box;
                            }
                            return cat_of_type(r);
                        }
                        return Cat::Unit;
                    }
                    if name == "labNavDepth" || name == "labCurrentScreen" { return Cat::Int; }
                    match name.as_str() {
                        "todayDay" | "nowEpochMs" | "localEpochMs" | "epochLocalDay" | "epochLocalMinute" | "arenaBytes" | "arenaUsed" | "handleAlloc" | "handleGet" | "labJniWork" => return Cat::Int,
                        "handleFree" | "containsText" | "startsWith" | "endsWith" => return Cat::Bool,
                        "codepointCount" | "codepointAt" | "indexOfText" | "parseIntOr" => return Cat::Int,
                        "pow" | "parseF64Or" => return Cat::Float,
                        "fieldInt" => return Cat::Int,
                        "delay" | "cancelled" | "channelSend" => return Cat::Bool,
                        "channelReceive" | "taskNowMs" | "channelBackpressure" => return Cat::Int,
                        "cancelTasks" | "channelReset" => return Cat::Unit,
                        _ => {}
                    }
                    if builtin_effects(name).is_some() { return Cat::Str; }
                    return self.gen.fun_rets.get(name).copied().unwrap_or(Cat::Other);
                }
                Cat::Other
            }
            Expr::Binary(a, op, b) => match op.as_str() {
                "==" | "!=" | "<" | ">" | "<=" | ">=" | "&&" | "||" => Cat::Bool,
                // F64 binary (0.30.2): either side Float makes the
                // result Float, so return/local temps are double,
                // not long long truncating the fraction (calculator
                // vectors: 1.5+2.25, 7.0/2.0, pow()+0.5).
                _ if self.cat(a) == Cat::Float || self.cat(b) == Cat::Float => Cat::Float,
                _ if self.cat(a) == Cat::Str || self.cat(b) == Cat::Str => Cat::Str,
                _ => Cat::Int,
            },
            Expr::Unary(op, inner) => {
                if op == "?" {
                    if let Expr::Ident(v, _, _) = &**inner {
                        if let Some((ok_cat, _)) = self.phase4.result_locals.get(v) { return *ok_cat; }
                    }
                    if let Expr::Call(f, _, _, _) = &**inner {
                        if let Expr::Ident(n, _, _) = &**f {
                            if let Some(ret) = self.gen.prog.decls.iter().find_map(|d| match d {
                                Decl::Fun { name, ret, .. } if name == n => ret.clone(),
                                _ => None,
                            }) {
                                if let Some(a) = ret.args.first() { return cat_of_type(a); }
                            }
                        }
                    }
                    Cat::Int
                } else if op == "!" { Cat::Bool } else { self.cat(inner) }
            }
            Expr::List(_) => Cat::ListStr,
            Expr::When { .. } => Cat::Other,
        }
    }
    pub(crate) fn expr(&self, e: &Expr) -> String {
        match e {
            Expr::Int(n) => n.to_string(),
            Expr::Float(f) => float_lit(*f),
            Expr::Dp(v) => format!("{}", *v as i64),
            Expr::Bool(b) => if *b { "1".into() } else { "0".into() },
            Expr::Str(s) => {
                // Template strings materialize in EVERY expression
                // context (Clock 0.1.0 defect: record-field assignment
                // and constructor arguments once stripped ${...} to
                // literal text only, because only val/return/state
                // contexts routed through string_into). laghu_tpl
                // formats into rotating thread-local buffers, so
                // several templates in one expression stay distinct
                // until the consumer copies the value.
                if s.contains("${") {
                    let (fmt, args) = self.template_fmt(s);
                    if args.is_empty() {
                        format!("\"{}\"", c_escape(&fmt))
                    } else {
                        format!("laghu_tpl(\"{}\", {})", c_escape(&fmt), args.join(", "))
                    }
                } else {
                    format!("\"{}\"", c_escape(s))
                }
            }
            Expr::Ident(name, _, _) => {
                // Enum variant value (0.30.2): bare variant names
                // are their index when not a local.
                if !self.locals.contains_key(name) && !self.record_locals.contains_key(name) {
                    for (_, variants) in &self.gen.enums {
                        if let Some(i) = variants.iter().position(|v| v == name) {
                            return i.to_string();
                        }
                    }
                }
                name.clone()
            }
            Expr::Field(base, field) => {
                if let Expr::Ident(v, _, _) = &**base {
                    if self.phase4.result_locals.contains_key(v) {
                        return match field.as_str() {
                            "value" => format!("{}.s[0] ? {}.s : laghu_result_ll_str({}.i)", v, v, v),
                            // value/error payloads: string payload in .s,
                            // scalar in .i/.f — chosen by stored cats.
                            _ => {
                                let (_ok_cat, err_cat) = self.phase4.result_locals[v];
                                match field.as_str() {
                                    "error" => if err_cat == Cat::Str { format!("{}.s", v) } else { format!("{}.i", v) },
                                    "isOk" | "isSome" => format!("({}.tag == 1)", v),
                                    "isErr" | "isNone" => format!("({}.tag == 0)", v),
                                    _ => "0".into(),
                                }
                            }
                        }.replace(&format!("{}.s[0] ? {}.s : laghu_result_ll_str({}.i)", v, v, v),
                            &match self.phase4.result_locals[v].0 {
                                Cat::Str => format!("{}.s", v),
                                Cat::Float => format!("{}.f", v),
                                _ => format!("{}.i", v),
                            });
                    }
                }
                if field == "count" {
                    if let Expr::Ident(v, _, _) = &**base {
                        if let Some(elem) = self.phase4.list_params.get(v) {
                            return format!("{}_len(&{})", pv_fn(elem), v);
                        }
                    }
                    if let Expr::Field(b2, f2) = &**base {
                        if let Expr::Ident(v, _, _) = &**b2 {
                            if Some(v) == self.state_var.as_ref() || v == "state" {
                                if let Some(elem) = self.gen.field_elem(f2) {
                                    return format!("{}_len(&{})", pv_fn(&elem), self.state_access(f2));
                                }
                                if self.gen.field_map(f2).is_some() {
                                    return format!("LaghuPVMapEntry_len(&{})", self.state_access(f2));
                                }
                                if let Some(elem) = self.gen.field_set(f2) {
                                    return format!("{}_len(&{})", pv_fn(&elem), self.state_access(f2));
                                }
                            }
                        }
                    }
                }
                if let Expr::Ident(v, _, _) = &**base {
                    if Some(v) == self.state_var.as_ref() || v == "state" {
                        return self.state_access(field);
                    }
                    if let Some(rec) = self.record_locals.get(v).cloned() {
                        let is_str = self.gen.record_fields(&rec)
                            .map(|fs| fs.iter().any(|f| &f.name == field && cat_of_type(&f.ty) == Cat::Str))
                            .unwrap_or(false);
                        return if is_str { format!("laghu_str_cstr({}->{})", v, field) }
                               else { format!("{}->{}", v, field) };
                    }
                }
                if let Expr::Index(b2, idx) = &**base {
                    if let Expr::Field(bb, f2) = &**b2 {
                        if let Expr::Ident(v, _, _) = &**bb {
                            if Some(v) == self.state_var.as_ref() || v == "state" {
                                if let Some(elem) = self.gen.field_elem(f2) {
                                    if self.gen.record_fields(&elem).is_some() {
                                        let get = format!("{}_get(&{}, (int)({}))", pv_fn(&elem), self.state_access(f2), self.expr(idx));
                                        let is_str = self.gen.record_fields(&elem)
                                            .map(|fs| fs.iter().any(|f| &f.name == field && cat_of_type(&f.ty) == Cat::Str))
                                            .unwrap_or(false);
                                        return if is_str { format!("laghu_str_cstr({}->{})", get, field) }
                                               else { format!("{}->{}", get, field) };
                                    }
                                }
                            }
                        }
                    }
                }
                format!("{}.{}", self.expr(base), field)
            }
            Expr::Index(base, idx) => {
                if let Expr::Ident(v, _, _) = &**base {
                    if let Some(elem) = self.phase4.list_params.get(v).cloned() {
                        let get = format!("{}_get(&{}, (int)({}))", pv_fn(&elem), v, self.expr(idx));
                        return if elem == "String" { format!("laghu_str_cstr({})", get) } else { get };
                    }
                }
                if let Expr::Field(b2, f2) = &**base {
                    if let Expr::Ident(v, _, _) = &**b2 {
                        if Some(v) == self.state_var.as_ref() || v == "state" {
                            if let Some(elem) = self.gen.field_elem(f2) {
                                let get = format!("{}_get(&{}, (int)({}))", pv_fn(&elem), self.state_access(f2), self.expr(idx));
                                return if elem == "String" { format!("laghu_str_cstr({})", get) } else { get };
                            }
                        }
                    }
                }
                "0".into()
            }
            Expr::Call(f, args, _, _) => {
                // Collection methods on a state list field (Phase
                // 1.2): append/remove/insert/sort/sortBy/filter/map.
                // Each produces a new persistent vector in place;
                // retained snapshots keep the old root untouched.
                if let Expr::Field(b2, m) = &**f {
                    if let Expr::Ident(v, _, _) = &**b2 {
                        if let Some(elem) = self.phase4.list_params.get(v).cloned() {
                            let pv = pv_fn(&elem);
                            let arg = |i: usize| args.get(i).map(|a| &a.expr);
                            return match m.as_str() {
                                "append" => format!("{}_append(&{}, {})", pv, v, arg(0).map(|e| self.elem_expr(&elem, e)).unwrap_or_else(|| "0".into())),
                                "remove" => format!("{}_remove(&{}, (int)({}))", pv, v, arg(0).map(|e| self.expr(e)).unwrap_or_else(|| "0".into())),
                                "insert" => format!("{}_insert(&{}, (int)({}), {})", pv, v, arg(0).map(|e| self.expr(e)).unwrap_or_else(|| "0".into()), arg(1).map(|e| self.elem_expr(&elem, e)).unwrap_or_else(|| "0".into())),
                                "sort" => format!("{}_sort_cmp(&{}, {})", pv, v, if elem=="String" {"laghu_cmp_string"} else {"laghu_cmp_int"}),
                                "sortBy" => { let fname = match arg(0) { Some(Expr::Ident(n,_,_)) => n.clone(), _ => String::new() }; format!("{}_sort_cmp(&{}, {})", pv, v, cmp_name(&elem,&fname)) }
                                "sortWith" => { let fname = match arg(0) { Some(Expr::Ident(n,_,_)) => n.clone(), _ => String::new() }; self.sort_with_expr(&pv, v, &fname, &elem) }
                                "filter"|"map" => { let fname = match arg(0) { Some(Expr::Ident(n,_,_)) => n.clone(), _ => String::new() }; format!("{}_{}(&{}, laghu_{})", pv, m, v, fname) }
                                _ => "0".into(),
                            };
                        }
                    }
                    if let Expr::Field(bb, field) = &**b2 {
                        if let Expr::Ident(v, _, _) = &**bb {
                            if Some(v) == self.state_var.as_ref() || v == "state" {
                                if let Some(elem) = self.gen.field_set(field) {
                                    let access = self.state_access(field);
                                    let arg0 = args.first().map(|a| self.expr(&a.expr))
                                        .unwrap_or_else(|| if elem == "String" { "\"\"".into() } else { "0".into() });
                                    let kind = if elem == "String" { "str" } else { "int" };
                                    return match m.as_str() {
                                        "add" => format!("laghu_set_add_{}(&{}, {})", kind, access, arg0),
                                        "remove" => format!("laghu_set_remove_{}(&{}, {})", kind, access, arg0),
                                        "contains" => format!("laghu_set_contains_{}(&{}, {})", kind, access, arg0),
                                        _ => "0".into(),
                                    };
                                }
                                if let Some((_, val_ty)) = self.gen.field_map(field) {
                                    // Map<K, V> methods (0.24.0):
                                    // persistent-vector entries, path-copy
                                    // on set; get is a linear key scan.
                                    let access = self.state_access(field);
                                    let arg = |i: usize| args.get(i).map(|a| &a.expr);
                                    return match m.as_str() {
                                        "set" => format!("laghu_map_set_{}(&{}, {}, {})",
                                            if val_ty == "String" { "str" } else { "int" }, access,
                                            arg(0).map(|e| self.expr(e)).unwrap_or_else(|| "\"\"".into()),
                                            arg(1).map(|e| self.expr(e)).unwrap_or_else(|| "0".into())),
                                        "get" => format!("laghu_map_get_{}(&{}, {})",
                                            if val_ty == "String" { "str" } else { "int" }, access,
                                            arg(0).map(|e| self.expr(e)).unwrap_or_else(|| "\"\"".into())),
                                        "remove" => format!("laghu_map_remove(&{}, {})", access,
                                            arg(0).map(|e| self.expr(e)).unwrap_or_else(|| "\"\"".into())),
                                        _ => "0".into(),
                                    };
                                }
                                if let Some(elem) = self.gen.field_elem(field) {
                                    let pv = pv_fn(&elem);
                                    let access = self.state_access(field);
                                    let arg = |i: usize| args.get(i).map(|a| &a.expr);
                                    return match m.as_str() {
                                        "append" => format!("{}_append(&{}, {})", pv, access,
                                            arg(0).map(|e| self.elem_expr(&elem, e)).unwrap_or_else(|| "0".into())),
                                        "remove" => format!("{}_remove(&{}, (int)({}))", pv, access,
                                            arg(0).map(|e| self.expr(e)).unwrap_or_else(|| "0".into())),
                                        "insert" => format!("{}_insert(&{}, (int)({}), {})", pv, access,
                                            arg(0).map(|e| self.expr(e)).unwrap_or_else(|| "0".into()),
                                            arg(1).map(|e| self.elem_expr(&elem, e)).unwrap_or_else(|| "0".into())),
                                        "sort" => format!("{}_sort_cmp(&{}, {})", pv, access,
                                            if elem == "String" { "laghu_cmp_string".to_string() } else { "laghu_cmp_int".to_string() }),
                                        "sortBy" => {
                                            let fname = match arg(0) { Some(Expr::Ident(n, _, _)) => n.clone(), _ => String::new() };
                                            format!("{}_sort_cmp(&{}, {})", pv, access, cmp_name(&elem, &fname))
                                        }
                                        "sortWith" => {
                                            let fname = match arg(0) { Some(Expr::Ident(n, _, _)) => n.clone(), _ => String::new() };
                                            self.sort_with_expr(&pv, &access, &fname, &elem)
                                        }
                                        "filter" | "map" => {
                                            let fname = match arg(0) { Some(Expr::Ident(n, _, _)) => n.clone(), _ => String::new() };
                                            format!("{}_{}(&{}, laghu_{})", pv, m, access, fname)
                                        }
                                        _ => "0".into(),
                                    };
                                }
                            }
                        }
                    }
                }
                if let Expr::Ident(name, _, _) = &**f {
                    if name == "len" {
                        if let Some(Expr::Field(b2, f2)) = args.first().map(|a| &a.expr) {
                            if let Expr::Ident(v, _, _) = &**b2 {
                                if Some(v) == self.state_var.as_ref() || v == "state" {
                                    if let Some(elem) = self.gen.field_elem(f2) {
                                        return format!("{}_len(&{})", pv_fn(&elem), self.state_access(f2));
                                    }
                                }
                            }
                        }
                        return "0".into();
                    }
                    if matches!(name.as_str(), "ok" | "err" | "some" | "none") {
                        if name == "none" { return "laghu_option_none()".into(); }
                        let a = args.first().map(|a| &a.expr);
                        let acat = a.map(|e| self.cat(e)).unwrap_or(Cat::Int);
                        let aval = a.map(|e| self.expr(e)).unwrap_or_else(|| "0".into());
                        let kind = match acat { Cat::Str => "str", Cat::Float => "float", Cat::Bool => "bool", _ => "int" };
                        let tag = if name == "err" { "err" } else { "ok" };
                        return format!("laghu_result_{}_{}({})", tag, kind, aval);
                    }
                    if let Some((tps, spec, params, ret)) = self.gen.generic_fun(name) {
                        return self.generic_call(name, &tps, spec, &params, &ret, args);
                    }
                    if self.gen.record_fields(name).is_some() {
                        return self.record_ctor(name, args);
                    }
                    let c_args: Vec<String> = args.iter().map(|a| self.call_arg(&a.expr)).collect();
                    if name == "navigate" {
                        let idx = match args.first().map(|a| &a.expr) {
                            Some(Expr::Ident(t, _, _)) => self.gen.screens.iter().position(|(n, _, _)| n == t).unwrap_or(0),
                            _ => 0,
                        };
                        return format!("laghu_navigate({})", idx);
                    }
                    if name == "back" { return "laghu_back()".into(); }
                    match name.as_str() {
                        "delay" => return format!("laghu_task_delay(laghu_ctx, {})", c_args.first().cloned().unwrap_or_else(|| "0".into())),
                        "cancelled" => return "laghu_task_cancelled(laghu_ctx)".into(),
                        "channelSend" => return format!("laghu_task_channel_send(laghu_ctx, {})", c_args.first().cloned().unwrap_or_else(|| "0".into())),
                        "channelReceive" => return "laghu_task_channel_receive(laghu_ctx)".into(),
                        _ => {}
                    }
                    if builtin_effects(name).is_some() {
                        return format!("laghu_builtin_{}({})", name, c_args.join(", "));
                    }
                    if let Some((_, fparams, _, _, _, _, requires)) =
                        self.gen.facades.iter().find(|(n, _, _, _, _, _, _)| n == name).cloned() {
                        // Declared host facade (Phase 1.5): queues
                        // `facade:<name>\targs` on the pending bridge
                        // and returns a placeholder; the host slot's
                        // result lands in the declared into field.
                        // Typed seams (0.30.0): a record argument is
                        // evaluated once into a temp and flattened in
                        // declared field order; requires state fields
                        // append their current values. Scalar-only
                        // calls generate the old shape exactly.
                        let typed = !requires.is_empty() || fparams.iter()
                            .any(|prm| self.gen.record_fields(&prm.ty.name).is_some());
                        if !typed {
                            return format!("laghu_facade_{}({})", name, c_args.join(", "));
                        }
                        let mut temps: Vec<String> = Vec::new();
                        let mut flat_args: Vec<String> = Vec::new();
                        for (i, prm) in fparams.iter().enumerate() {
                            if let Some(rfs) = self.gen.record_fields(&prm.ty.name).cloned() {
                                let tmp = format!("laghu_seam_{}", i);
                                let value = args.get(i).map(|a| self.call_arg(&a.expr))
                                    .unwrap_or_else(|| "NULL".into());
                                temps.push(format!("{}* {} = ({})", prm.ty.name, tmp, value));
                                for rf in &rfs {
                                    if cat_of_type(&rf.ty) == Cat::Str {
                                        flat_args.push(format!(
                                            "({} ? laghu_str_cstr({}->{}) : \"\")", tmp, tmp, rf.name));
                                    } else {
                                        flat_args.push(format!(
                                            "({} ? {}->{} : 0)", tmp, tmp, rf.name));
                                    }
                                }
                            } else {
                                flat_args.push(c_args.get(i).cloned().unwrap_or_else(|| "0".into()));
                            }
                        }
                        for req in &requires {
                            flat_args.push(self.state_access(req));
                        }
                        let call = format!("laghu_facade_{}({})", name, flat_args.join(", "));
                        if temps.is_empty() { return call; }
                        return format!("({{ {}; {}; }})", temps.join("; "), call);
                    }
                    if self.gen.externs.iter().any(|(n, _, _, _)| n == name) {
                        // C ABI boundary (0.11.0): direct symbol call;
                        // String results are copied by the caller into
                        // Laghu-owned buffers immediately.
                        return format!("{}({})", name, c_args.join(", "));
                    }
                    return format!("laghu_{}({})", name, c_args.join(", "));
                }
                "0".into()
            }
            Expr::Binary(a, op, b) => {
                if (op == "==" || op == "!=") && self.cat(a) == Cat::Box {
                    let dict = match &**a {
                        Expr::Ident(v, _, _) => self.phase4.box_locals.get(v)
                            .map(|tp| format!("laghu_dict_{}", tp)).unwrap_or_else(|| "&laghu_dict_int".into()),
                        _ => "&laghu_dict_int".into(),
                    };
                    let neg = if op == "!=" { "!" } else { "" };
                    return format!("{}{}->equal({}, {})", neg, dict, self.expr(a), self.expr(b));
                }
                if (op == "==" || op == "!=")
                    && self.expr_type_name(a).map(|t| self.gen.record_fields(&t).is_some()).unwrap_or(false) {
                    let rec = self.expr_type_name(a).unwrap();
                    let neg = if op == "!=" { "!" } else { "" };
                    return format!("{}{}_equal({}, {})", neg, rec_fn(&rec), self.expr(a), self.expr(b));
                }
                if (op == "==" || op == "!=") && self.cat(a) == Cat::Str {
                    let neg = if op == "!=" { "!" } else { "" };
                    return format!("{}!strcmp({}, {})", neg, self.expr(a), self.expr(b));
                }
                format!("({} {} {})", self.expr(a), op, self.expr(b))
            }
            Expr::Unary(op, b) => {
                if op == "?" {
                    // Statement contexts (val/return) emit the early
                    // return; as a sub-expression, unwrap the payload.
                    match &**b {
                        Expr::Ident(v, _, _) if self.phase4.result_locals.contains_key(v) => {
                            match self.phase4.result_locals[v].0 {
                                Cat::Str => format!("{}.s", v),
                                Cat::Float => format!("{}.f", v),
                                _ => format!("{}.i", v),
                            }
                        }
                        _ => format!("({}).i", self.expr(b)),
                    }
                } else { format!("({}{})", op, self.expr(b)) }
            }
            Expr::List(_) => "0".into(),
            Expr::When { .. } => "0".into(),
        }
    }
    /// Static type name of an expression for generic inference
    /// (0.27.0: record payloads included).
    pub(crate) fn expr_type_name(&self, e: &Expr) -> Option<String> {
        match e {
            Expr::Str(_) => Some("String".into()),
            Expr::Int(_) | Expr::Dp(_) => Some("Int".into()),
            Expr::Float(_) => Some("F64".into()),
            Expr::Bool(_) => Some("Bool".into()),
            Expr::Ident(name, _, _) => {
                if let Some(rec) = self.record_locals.get(name) { return Some(rec.clone()); }
                match self.locals.get(name) {
                    Some(Cat::Str) => Some("String".into()),
                    Some(Cat::Bool) => Some("Bool".into()),
                    Some(Cat::Float) => Some("F64".into()),
                    Some(Cat::Int) => Some("Int".into()),
                    _ => None,
                }
            }
            Expr::Field(base, field) => {
                if let Expr::Ident(v, _, _) = &**base {
                    if Some(v) == self.state_var.as_ref() || v == "state" {
                        return self.gen.fields.iter().find(|f| &f.name == field)
                            .map(|f| f.ty.name.clone());
                    }
                    if let Some(rec) = self.record_locals.get(v) {
                        return self.gen.record_fields(rec)
                            .and_then(|fs| fs.iter().find(|f| &f.name == field).map(|f| f.ty.name.clone()));
                    }
                }
                None
            }
            Expr::Index(base, _) => {
                if let Expr::Ident(v, _, _) = &**base {
                    if let Some(elem) = self.phase4.list_params.get(v) { return Some(elem.clone()); }
                }
                if let Expr::Field(b2, f2) = &**base {
                    if let Expr::Ident(v, _, _) = &**b2 {
                        if Some(v) == self.state_var.as_ref() || v == "state" {
                            return self.gen.field_elem(f2);
                        }
                    }
                }
                None
            }
            Expr::Call(f, args, _, _) => {
                if let Expr::Ident(name, _, _) = &**f {
                    if self.gen.record_fields(name).is_some() { return Some(name.clone()); }
                    if let Some((tps, _spec, params, ret)) = self.gen.generic_fun(name) {
                        if let Some(r) = &ret {
                            if tps.contains(&r.name) {
                                for (prm, a) in params.iter().zip(args.iter()) {
                                    if prm.ty.name == r.name {
                                        return self.expr_type_name(&a.expr);
                                    }
                                    if prm.ty.name == "List"
                                        && prm.ty.args.first().map(|x| &x.name) == Some(&r.name) {
                                        if let Expr::Field(bb, field) = &a.expr {
                                            if let Expr::Ident(v, _, _) = &**bb {
                                                if Some(v) == self.state_var.as_ref() || v == "state" {
                                                    return self.gen.field_elem(field);
                                                }
                                            }
                                        }
                                        if let Expr::Ident(v, _, _) = &a.expr {
                                            return self.phase4.list_params.get(v).cloned();
                                        }
                                    }
                                }
                                return None;
                            }
                            return Some(r.name.clone());
                        }
                    }
                    // Declared function return type name.
                    return self.gen.prog.decls.iter().find_map(|d| match d {
                        Decl::Fun { name: n, ret, .. } if n == name =>
                            ret.as_ref().map(|r| r.name.clone()),
                        _ => None,
                    });
                }
                None
            }
            _ => None,
        }
    }
    /// Generic call (0.28.2 specialize-first): a concrete call site
    /// calls the per-type clone; a site whose payload is not known
    /// (inside a dictionary-fallback generic) calls the dictionary
    /// version with boxed values. Payloads are scalar/String/record
    /// and List<T> clones; records box by retained pointer with a
    /// per-record dictionary in the fallback.
    pub(crate) fn generic_call(&self, name: &str, tps: &[String], _spec: bool, params: &[Param],
                    ret: &Option<TypeExpr>, args: &[Arg]) -> String {
        let mut inferred: HashMap<String, String> = HashMap::new();
        for (prm, a) in params.iter().zip(args.iter()) {
            if tps.contains(&prm.ty.name) {
                if let Some(t) = self.expr_type_name(&a.expr) {
                    inferred.insert(prm.ty.name.clone(), t);
                }
            }
            if prm.ty.name == "List" {
                if let Some(tp) = prm.ty.args.first().filter(|x| tps.contains(&x.name)) {
                    let elem = match &a.expr {
                        Expr::Field(bb, field) if matches!(&**bb, Expr::Ident(v, _, _)
                            if Some(v) == self.state_var.as_ref() || v == "state") =>
                            self.gen.field_elem(field),
                        Expr::Ident(v, _, _) => self.phase4.list_params.get(v).cloned(),
                        _ => None,
                    };
                    if let Some(elem) = elem { inferred.insert(tp.name.clone(), elem); }
                }
            }
        }
        let mode = self.gen.generic_modes.get(name);
        let clone_suffix = tps.first().and_then(|tp| inferred.get(tp))
            .map(|t| generic_suffix(t))
            .filter(|suffix| mode.map(|m| m.insts.contains(suffix)).unwrap_or(false));
        if let Some(suffix) = clone_suffix {
            let c_args: Vec<String> = args.iter().map(|a| self.call_arg(&a.expr)).collect();
            return format!("laghu_{}_{}({})", name, suffix, c_args.join(", "));
        }
        let mut parts: Vec<String> = Vec::new();
        for tp in tps {
            if self.phase4.type_params.contains(tp) {
                parts.push(format!("laghu_dict_{}", tp));
            } else {
                let t = inferred.get(tp).cloned().unwrap_or_else(|| "Int".into());
                parts.push(format!("&laghu_dict_{}", generic_suffix(&t)));
            }
        }
        for (prm, a) in params.iter().zip(args.iter()) {
            if tps.contains(&prm.ty.name) {
                if self.cat(&a.expr) == Cat::Box {
                    parts.push(self.expr(&a.expr));
                } else {
                    let t = self.expr_type_name(&a.expr)
                        .unwrap_or_else(|| inferred.get(&prm.ty.name).cloned().unwrap_or_else(|| "Int".into()));
                    parts.push(format!("laghu_box_{}({})", generic_suffix(&t), self.expr(&a.expr)));
                }
            } else {
                parts.push(self.call_arg(&a.expr));
            }
        }
        let call = format!("laghu_{}_dict({})", name, parts.join(", "));
        match ret {
            Some(r) if tps.contains(&r.name) => {
                if self.phase4.type_params.contains(&r.name) { call }
                else {
                    let t = inferred.get(&r.name).cloned().unwrap_or_else(|| "Int".into());
                    format!("laghu_unbox_{}({})", generic_suffix(&t), call)
                }
            }
            _ => call,
        }
    }
    /// Convert a Laghu element expression to the C item value (ownership
    /// transferred to the persistent vector).
    pub(crate) fn elem_expr(&self, elem: &str, e: &Expr) -> String {
        match elem {
            "String" => format!("laghu_str_new({})", self.expr(e)),
            "Int" => format!("(long long)({})", self.expr(e)),
            other => {
                if let Expr::Call(f, args, _, _) = e {
                    if let Expr::Ident(name, _, _) = &**f {
                        if name == other { return self.record_ctor(other, args); }
                    }
                }
                if let Expr::Ident(name, _, _) = e {
                    if self.record_locals.get(name).map(|r| r.as_str()) == Some(other) {
                        return format!("{}_clone({})", rec_fn(other), name);
                    }
                }
                if let Expr::Index(_, _) = e {
                    // state.items[i] as an element: clone to own it.
                    return format!("{}_clone({})", rec_fn(other), self.expr(e));
                }
                "NULL".into()
            }
        }
    }
    pub(crate) fn record_ctor(&self, name: &str, args: &[Arg]) -> String {
        let fields = self.gen.record_fields(name).cloned().unwrap_or_default();
        let mut vals: Vec<String> = Vec::new();
        for (i, f) in fields.iter().enumerate() {
            // Named constructor arguments bind by field name; the
            // positional fallback applies only to wholly positional
            // calls. (Mixing them shifted values into wrong fields:
            // Alarm(id = 1, hour = 7) put 7 in the label slot.)
            let any_named = args.iter().any(|a| a.name.is_some());
            let arg = args.iter().find(|a| a.name.as_deref() == Some(f.name.as_str()))
                .or_else(|| if any_named { None } else { args.get(i) });
            match arg {
                Some(a) => vals.push(self.expr(&a.expr)),
                None => vals.push(match (&f.default, cat_of_type(&f.ty)) {
                    (Some(Expr::Str(s)), _) => format!("\"{}\"", c_escape(&strip_templates(s))),
                    (Some(Expr::Int(n)), _) => n.to_string(),
                    (Some(Expr::Unary(op, inner)), _) if op == "-" => match &**inner {
                        Expr::Int(n) => format!("-{}", n),
                        Expr::Float(v) => format!("-{}", float_lit(*v)),
                        _ => "0".into(),
                    },
                    (Some(Expr::Bool(b)), _) => if *b { "1".into() } else { "0".into() },
                    (Some(Expr::Float(v)), _) => float_lit(*v),
                    (_, Cat::Str) => "\"\"".into(),
                    _ => "0".into(),
                }),
            }
        }
        format!("{}_new({})", rec_fn(name), vals.join(", "))
    }
    pub(crate) fn call_arg(&self, e: &Expr) -> String {
        // Passing a stored List field to a generic List<T> clone
        // passes the persistent-vector value (root + len + shift):
        // the clone shares the snapshot, copies nothing (0.24.0).
        if let Expr::Field(b2, field) = e {
            if let Expr::Ident(v, _, _) = &**b2 {
                if (Some(v) == self.state_var.as_ref() || v == "state")
                    && self.gen.field_elem(field).is_some() {
                    return self.state_access(field);
                }
            }
        }
        // Passing the state value to a function passes its address (inout/read).
        if let Expr::Ident(v, _, _) = e {
            if Some(v) == self.state_var.as_ref() { return v.clone(); }
            if v == "state" && self.state_var.is_none() { return "&g_state".into(); }
            // capability argument: represented as a granted flag
            if self.caps.contains(v) { return "1".into(); }
        }
        self.expr(e)
    }
    /// Emit code writing string expr `e` into char buffer `dest` (size `sz`).
    pub(crate) fn string_into(&self, dest: &str, sz: &str, e: &Expr, out: &mut String, indent: &str) {
        if let Expr::Str(s) = e {
            if s.contains("${") {
                let (fmt, args) = self.template_fmt(s);
                let _ = writeln!(out, "{}laghu_trunc_mark({}, {}, snprintf({}, {}, \"{}\"{}));", indent, dest, sz, dest, sz, c_escape(&fmt),
                    if args.is_empty() { String::new() } else { format!(", {}", args.join(", ")) });
                return;
            }
        }
        let _ = writeln!(out, "{}laghu_str_copy({}, {}, {});", indent, dest, sz, self.expr(e));
    }
    pub(crate) fn template_fmt(&self, s: &str) -> (String, Vec<String>) {
        let mut fmt = String::new();
        let mut args = Vec::new();
        let mut rest = s;
        while let Some(start) = rest.find("${") {
            fmt.push_str(&rest[..start].replace('%', "%%"));
            let after = &rest[start + 2..];
            match after.find('}') {
                Some(end) => {
                    let inner = &after[..end];
                    // Re-lex/parse the inner expression for translation.
                    let parsed = lex(inner).ok().and_then(|toks| {
                        let mut p = Parser { toks, pos: 0 };
                        p.parse_expr().ok()
                    });
                    match parsed {
                        Some(e) => {
                            fmt.push_str(match self.cat(&e) { Cat::Str => "%s", Cat::Float => "%g", _ => "%lld" });
                            let v = self.expr(&e);
                            args.push(if self.cat(&e) == Cat::Int || self.cat(&e) == Cat::Bool {
                                format!("(long long)({})", v)
                            } else { v });
                        }
                        None => { fmt.push_str("%s"); args.push("\"\"".into()); }
                    }
                    rest = &after[end + 1..];
                }
                None => { fmt.push_str(&after.replace('%', "%%")); rest = ""; }
            }
        }
        fmt.push_str(&rest.replace('%', "%%"));
        (fmt, args)
    }
    /// Release every owned record local in one scope (0.30.1),
    /// restoring any shadowed outer binding's type info.
    pub(crate) fn release_owned_scope(&mut self, scope: Vec<(String, String, Option<String>, Option<Cat>)>, out: &mut String, indent: &str) {
        for (name, rec, prev_rec, prev_cat) in scope.into_iter().rev() {
            if let Some(elem) = rec.strip_prefix("list:") {
                let _ = writeln!(out, "{}{}_release(&{});", indent, pv_fn(elem), name);
                self.phase4.list_params.remove(&name);
            } else {
            let _ = writeln!(out, "{}{}_release({});", indent, rec_fn(&rec), name);
            }
            match prev_rec {
                Some(pr) => { self.record_locals.insert(name.clone(), pr); }
                None => { self.record_locals.remove(&name); }
            }
            match prev_cat {
                Some(pc) => { self.locals.insert(name, pc); }
                None => { self.locals.remove(&name); }
            }
        }
    }
    /// Release all owned record locals (before a return). Does not
    /// pop the Rust-side scopes: code after the return in the same
    /// block is unreachable on that path, and fall-through paths
    /// still release at block exit exactly once.
    pub(crate) fn release_all_owned(&self, out: &mut String, indent: &str) {
        for scope in self.owned_scopes.iter().rev() {
            for (name, rec, _, _) in scope.iter().rev() {
                if let Some(elem) = rec.strip_prefix("list:") {
                    let _ = writeln!(out, "{}{}_release(&{});", indent, pv_fn(elem), name);
                } else {
                    let _ = writeln!(out, "{}{}_release({});", indent, rec_fn(rec), name);
                }
            }
        }
    }
    pub(crate) fn stmts(&mut self, stmts: &[Stmt], out: &mut String, indent: &str) {
        self.owned_scopes.push(Vec::new());
        self.stmts_inner(stmts, out, indent);
        let scope = self.owned_scopes.pop().unwrap_or_default();
        self.release_owned_scope(scope, out, indent);
    }
    fn stmts_inner(&mut self, stmts: &[Stmt], out: &mut String, indent: &str) {
        for s in stmts {
            match s {
                Stmt::Val(name, ann, e) => {
                    // Phase 4.2 propagation: val x = expr?
                    if let Expr::Unary(op, inner) = e {
                        if op == "?" {
                            let tmp = format!("laghu_try_{}", name);
                            let (ok_cat, err_cat) = match &**inner {
                                Expr::Ident(v, _, _) => self.phase4.result_locals.get(v).copied().unwrap_or((Cat::Int, Cat::Str)),
                                Expr::Call(f, _, _, _) => {
                                    let mut cats = (Cat::Int, Cat::Str);
                                    if let Expr::Ident(n, _, _) = &**f {
                                        if let Some(ret) = self.gen.prog.decls.iter().find_map(|d| match d {
                                            Decl::Fun { name: fn_, ret, .. } if fn_ == n => ret.clone(),
                                            _ => None,
                                        }) {
                                            cats = (ret.args.first().map(cat_of_type).unwrap_or(Cat::Int),
                                                    ret.args.get(1).map(cat_of_type).unwrap_or(Cat::Str));
                                        }
                                    }
                                    cats
                                }
                                _ => (Cat::Int, Cat::Str),
                            };
                            let _ = writeln!(out, "{}LaghuResult {} = {};", indent, tmp, self.expr(inner));
                            self.phase4.result_locals.insert(tmp.clone(), (ok_cat, err_cat));
                            let _ = writeln!(out, "{}if ({}.tag == 0) {{", indent, tmp);
                            self.release_all_owned(out, &format!("{}    ", indent));
                            let _ = writeln!(out, "{}    return {}; }}", indent, tmp);
                            let payload = match ok_cat { Cat::Str => format!("{}.s", tmp), Cat::Float => format!("{}.f", tmp), _ => format!("{}.i", tmp) };
                            self.locals.insert(name.clone(), ok_cat);
                            match ok_cat {
                                Cat::Str => {
                                    let _ = writeln!(out, "{}char {}[4096];", indent, name);
                                    let _ = writeln!(out, "{}laghu_str_copy({}, sizeof({}), {});", indent, name, name, payload);
                                }
                                Cat::Float => { let _ = writeln!(out, "{}double {} = {};", indent, name, payload); }
                                Cat::Bool => { let _ = writeln!(out, "{}int {} = (int){};", indent, name, payload); }
                                _ => { let _ = writeln!(out, "{}long long {} = {};", indent, name, payload); }
                            }
                            continue;
                        }
                    }
                    // Result/Option local (annotated or inferred).
                    let ann_result = ann.as_ref().filter(|a| matches!(a.name.as_str(), "Result" | "Option"));
                    if ann_result.is_some() || self.cat(e) == Cat::Result {
                        let (ok_cat, err_cat) = match ann_result {
                            Some(a) => (a.args.first().map(cat_of_type).unwrap_or(Cat::Int),
                                        a.args.get(1).map(cat_of_type).unwrap_or(Cat::Str)),
                            None => match e {
                                Expr::Call(f, _, _, _) => {
                                    let mut cats = (Cat::Int, Cat::Str);
                                    if let Expr::Ident(n, _, _) = &**f {
                                        if let Some(ret) = self.gen.prog.decls.iter().find_map(|d| match d {
                                            Decl::Fun { name: fn_, ret, .. } if fn_ == n => ret.clone(),
                                            _ => None,
                                        }) {
                                            cats = (ret.args.first().map(cat_of_type).unwrap_or(Cat::Int),
                                                    ret.args.get(1).map(cat_of_type).unwrap_or(Cat::Str));
                                        }
                                    }
                                    cats
                                }
                                _ => (Cat::Int, Cat::Str),
                            },
                        };
                        self.phase4.result_locals.insert(name.clone(), (ok_cat, err_cat));
                        self.locals.insert(name.clone(), Cat::Result);
                        let _ = writeln!(out, "{}LaghuResult {} = {};", indent, name, self.expr(e));
                        continue;
                    }
                    if let Some(ann) = ann.as_ref().filter(|a| a.name == "List") {
                        // Arena list local (0.30.2): PV value on the
                        // stack, released at arena/block exit via
                        // owned scope (record slot carries elem type,
                        // release uses PV release in release_owned).
                        let elem = ann.args.first().map(|a| a.name.clone()).unwrap_or_else(|| "Int".into());
                        let pv = pv_fn(&elem);
                        self.phase4.list_params.insert(name.clone(), elem.clone());
                        self.locals.insert(name.clone(), Cat::ListInt);
                        if let Some(scope) = self.owned_scopes.last_mut() {
                            scope.push((name.clone(), format!("list:{}", elem), None, None));
                        }
                        match e {
                            Expr::List(items) if items.is_empty() => {
                                let _ = writeln!(out, "{}{} {} = {{0}};", indent, pv, name);
                            }
                            Expr::Field(b2, f2) if matches!(&**b2, Expr::Ident(v,_,_) if v=="state" || Some(v)==self.state_var.as_ref()) => {
                                let _ = writeln!(out, "{}{} {} = {{0}}; {}_assign(&{}, {});", indent, pv, name, pv, name, self.state_access(f2));
                            }
                            Expr::Ident(v,_,_) if self.phase4.list_params.contains_key(v) => {
                                let _ = writeln!(out, "{}{} {} = {{0}}; {}_assign(&{}, {});", indent, pv, name, pv, name, v);
                            }
                            _ => {
                                let _ = writeln!(out, "{}{} {} = {{0}};", indent, pv, name);
                                // Non-empty literal: append each element.
                                if let Expr::List(items) = e {
                                    for it in items {
                                        let _ = writeln!(out, "{}{}_append(&{}, {});", indent, pv, name, self.elem_expr(&elem, it));
                                    }
                                }
                            }
                        }
                        continue;
                    }
                    if let Some(rec) = self.expr_type_name(e)
                        .filter(|t| self.gen.record_fields(t).is_some()) {
                        // Record local (0.27.0): owned pointer.
                        // Constructor/generic results are already
                        // owned; a borrowed source (record local or
                        // list element) is cloned copy-on-write.
                        let borrowed = matches!(e, Expr::Ident(v, _, _) if self.record_locals.contains_key(v))
                            || matches!(e, Expr::Index(_, _));
                        let value = if borrowed {
                            format!("{}_clone({})", rec_fn(&rec), self.expr(e))
                        } else { self.expr(e) };
                        let prev_rec = self.record_locals.insert(name.clone(), rec.clone());
                        let prev_cat = self.locals.insert(name.clone(), Cat::Other);
                        if let Some(scope) = self.owned_scopes.last_mut() {
                            scope.push((name.clone(), rec.clone(), prev_rec, prev_cat));
                        }
                        let _ = writeln!(out, "{}{}* {} = {};", indent, rec, name, value);
                        continue;
                    }
                    if self.cat(e) == Cat::Box {
                        self.phase4.box_locals.insert(name.clone(),
                            self.phase4.type_params.first().cloned().unwrap_or_else(|| "T".into()));
                        self.locals.insert(name.clone(), Cat::Box);
                        let _ = writeln!(out, "{}LaghuBox {} = {};", indent, name, self.expr(e));
                        continue;
                    }
                    let cat = self.cat(e);
                    self.locals.insert(name.clone(), cat);
                    match cat {
                        Cat::Str => {
                            let _ = writeln!(out, "{}char {}[4096];", indent, name);
                            self.string_into(name, &format!("sizeof({})", name), e, out, indent);
                        }
                        Cat::Float => { let _ = writeln!(out, "{}double {} = {};", indent, name, self.expr(e)); }
                        Cat::Bool => { let _ = writeln!(out, "{}int {} = {};", indent, name, self.expr(e)); }
                        _ => { let _ = writeln!(out, "{}long long {} = {};", indent, name, self.expr(e)); }
                    }
                }
                Stmt::Assign(path, e) => {
                    if let Expr::Index(base, idx) = path {
                        if let Expr::Ident(v, _, _) = &**base {
                            if let Some(elem) = self.phase4.list_params.get(v).cloned() {
                                let _ = writeln!(out, "{}{}_set(&{}, (int)({}), {});", indent, pv_fn(&elem), v, self.expr(idx), self.elem_expr(&elem, e));
                                continue;
                            }
                        }
                    }
                    // state.items[i] = element (copy-on-write path copy)
                    if let Expr::Index(base, idx) = path {
                        if let Expr::Field(b2, f2) = &**base {
                            if let Expr::Ident(v, _, _) = &**b2 {
                                if Some(v) == self.state_var.as_ref() || v == "state" {
                                    if let Some(elem) = self.gen.field_elem(f2) {
                                        let el = self.elem_expr(&elem, e);
                                        let _ = writeln!(out, "{}{}_set(&{}, (int)({}), {});", indent, pv_fn(&elem), self.state_access(f2), self.expr(idx), el);
                                        continue;
                                    }
                                }
                            }
                        }
                    }
                    // state.items[i].value = x (clone item CoW, set, store)
                    if let Expr::Field(base, rfield) = path {
                        if let Expr::Index(b2, idx) = &**base {
                            if let Expr::Field(bb, f2) = &**b2 {
                                if let Expr::Ident(v, _, _) = &**bb {
                                    if Some(v) == self.state_var.as_ref() || v == "state" {
                                        if let Some(elem) = self.gen.field_elem(f2) {
                                            if self.gen.record_fields(&elem).is_some() {
                                                let pv = pv_fn(&elem);
                                                let access = self.state_access(f2);
                                                let _ = writeln!(out, "{}{{ {}* laghu_item = {}_clone({}_get(&{}, (int)({})));", indent, elem, rec_fn(&elem), pv, access, self.expr(idx));
                                                let rf_cat = self.gen.record_fields(&elem)
                                                    .and_then(|fs| fs.iter().find(|f| &f.name == rfield).map(|f| cat_of_type(&f.ty)))
                                                    .unwrap_or(Cat::Int);
                                                if rf_cat == Cat::Str {
                                                    let _ = writeln!(out, "{}    laghu_str_release(laghu_item->{}); laghu_item->{} = laghu_str_new({});", indent, rfield, rfield, self.expr(e));
                                                } else {
                                                    let _ = writeln!(out, "{}    laghu_item->{} = {};", indent, rfield, self.expr(e));
                                                }
                                                let _ = writeln!(out, "{}    {}_set(&{}, (int)({}), laghu_item); }}", indent, pv, access, self.expr(idx));
                                                continue;
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if let Expr::Field(base, field) = path {
                        if let Expr::Ident(v, _, _) = &**base {
                            if Some(v) == self.state_var.as_ref() || v == "state" {
                                let dest = self.state_access(field);
                                if let Some(elem) = self.gen.field_set(field) {
                                    match e {
                                        Expr::List(items) if items.is_empty() => {
                                            let _ = writeln!(out, "{}{}_release(&{});", indent, pv_fn(&elem), dest);
                                        }
                                        Expr::Field(b2, f2) => {
                                            if let Expr::Ident(v2, _, _) = &**b2 {
                                                if Some(v2) == self.state_var.as_ref() || v2 == "state" {
                                                    let src = self.state_access(f2);
                                                    let _ = writeln!(out, "{}{}_assign(&{}, {});", indent, pv_fn(&elem), dest, src);
                                                }
                                            }
                                        }
                                        _ => {}
                                    }
                                } else if self.gen.field_map(field).is_some() {
                                    match e {
                                        Expr::List(items) if items.is_empty() => {
                                            let _ = writeln!(out, "{}LaghuPVMapEntry_release(&{});", indent, dest);
                                        }
                                        Expr::Field(b2, f2) => {
                                            if let Expr::Ident(v2, _, _) = &**b2 {
                                                if Some(v2) == self.state_var.as_ref() || v2 == "state" {
                                                    let src = self.state_access(f2);
                                                    let _ = writeln!(out, "{}LaghuPVMapEntry_assign(&{}, {});", indent, dest, src);
                                                }
                                            }
                                        }
                                        _ => {}
                                    }
                                } else if let Some(elem) = self.gen.field_elem(field) {
                                    // state.items = [] clears; = state.other
                                    // retains (snapshot semantics).
                                    match e {
                                        Expr::List(items) if items.is_empty() => {
                                            let _ = writeln!(out, "{}{}_release(&{});", indent, pv_fn(&elem), dest);
                                        }
                                        Expr::Field(b2, f2) => {
                                            if let Expr::Ident(v2, _, _) = &**b2 {
                                                if Some(v2) == self.state_var.as_ref() || v2 == "state" {
                                                    let src = self.state_access(f2);
                                                    let _ = writeln!(out, "{}{}_assign(&{}, {});", indent, pv_fn(&elem), dest, src);
                                                }
                                            }
                                        }
                                        _ => {}
                                    }
                                } else if self.gen.field_cat(field) == Cat::Str {
                                    self.string_into(&dest, &format!("sizeof({})", dest), e, out, indent);
                                } else {
                                    let _ = writeln!(out, "{}{} = {};", indent, dest, self.expr(e));
                                }
                                continue;
                            }
                        }
                    }
                    if let Expr::Ident(name, _, _) = path {
                        if let Some(rec) = self.record_locals.get(name).cloned() {
                            // Rebinding an owned record local (0.30.1):
                            // materialise the new value (clone when
                            // borrowed), release the old, then assign —
                            // the previous clone no longer leaks.
                            let borrowed = matches!(e, Expr::Ident(v, _, _) if self.record_locals.contains_key(v))
                                || matches!(e, Expr::Index(_, _));
                            let value = if borrowed {
                                format!("{}_clone({})", rec_fn(&rec), self.expr(e))
                            } else { self.expr(e) };
                            let owned = self.owned_scopes.iter().flatten().any(|(n, _, _, _)| n == name);
                            let _ = writeln!(out, "{}{{ {}* laghu_rebind = {};", indent, rec, value);
                            if owned {
                                let _ = writeln!(out, "{}    {}_release({});", indent, rec_fn(&rec), name);
                            } else if let Some(scope) = self.owned_scopes.last_mut() {
                                // Borrowed parameter rebound to an owned
                                // value: this block owns it now.
                                scope.push((name.clone(), rec.clone(), Some(rec.clone()), Some(Cat::Other)));
                            }
                            let _ = writeln!(out, "{}    {} = laghu_rebind; }}", indent, name);
                            continue;
                        }
                        if self.locals.get(name) == Some(&Cat::Str) {
                            self.string_into(name, &format!("sizeof({})", name), e, out, indent);
                            continue;
                        }
                    }
                    let _ = writeln!(out, "{}{} = {};", indent, self.expr(path), self.expr(e));
                }
                Stmt::Expr(Expr::When { subject, branches, .. }) => {
                    // Phase 4.2 exhaustive when codegen (Result/Option/
                    // enum): if/else chain on the tag/variant index.
                    let subj = self.expr(subject);
                    let is_result = matches!(&**subject, Expr::Ident(v, _, _) if self.phase4.result_locals.contains_key(v))
                        || self.cat(subject) == Cat::Result;
                    let enum_variants: Vec<String> = match &**subject {
                        Expr::Field(b, f) if matches!(&**b, Expr::Ident(v, _, _) if v == "state" || Some(v) == self.state_var.as_ref()) => {
                            let ty_name = self.gen.fields.iter().find(|x| &x.name == f).map(|x| x.ty.name.clone()).unwrap_or_default();
                            self.gen.prog.decls.iter().find_map(|d| match d {
                                Decl::Enum { name, variants } if *name == ty_name => Some(variants.clone()),
                                _ => None,
                            }).unwrap_or_default()
                        }
                        _ => Vec::new(),
                    };
                    let mut first = true;
                    for (variant, body, _, _) in branches {
                        if variant == "else" {
                            if first { let _ = writeln!(out, "{}{{", indent); }
                            else { let _ = writeln!(out, "{}}} else {{", indent); }
                        } else {
                            let cond = if is_result {
                                if matches!(variant.as_str(), "ok" | "some") { format!("({}).tag == 1", subj) }
                                else { format!("({}).tag == 0", subj) }
                            } else {
                                let idx = enum_variants.iter().position(|v| v == variant).unwrap_or(0);
                                format!("({}) == {}", subj, idx)
                            };
                            if first { let _ = writeln!(out, "{}if ({}) {{", indent, cond); }
                            else { let _ = writeln!(out, "{}}} else if ({}) {{", indent, cond); }
                        }
                        first = false;
                        self.stmts(body, out, &format!("{}    ", indent));
                    }
                    if !first { let _ = writeln!(out, "{}}}", indent); }
                }
                Stmt::Expr(e) => {
                    // Template-string arguments (e.g. copyText report)
                    // must be materialized, not stripped to literals.
                    if let Expr::Call(f, args, l, c) = e {
                        if args.iter().any(|a| matches!(&a.expr, Expr::Str(t) if t.contains("${"))) {
                            let mut new_args: Vec<Arg> = Vec::new();
                            for (ai, a) in args.iter().enumerate() {
                                if let Expr::Str(t) = &a.expr {
                                    if t.contains("${") {
                                        let tmp = format!("laghu_arg{}", ai);
                                        let _ = writeln!(out, "{}char {}[65536];", indent, tmp);
                                        self.string_into(&tmp, &format!("sizeof({})", tmp), &a.expr, out, indent);
                                        self.locals.insert(tmp.clone(), Cat::Str);
                                        new_args.push(Arg { name: a.name.clone(), expr: Expr::Ident(tmp, *l, *c) });
                                        continue;
                                    }
                                }
                                new_args.push(a.clone());
                            }
                            let call = Expr::Call(f.clone(), new_args, *l, *c);
                            let _ = writeln!(out, "{}{};", indent, self.expr(&call));
                            continue;
                        }
                    }
                    let _ = writeln!(out, "{}{};", indent, self.expr(e));
                }
                Stmt::Return(Some(e)) => {
                    // Owned record locals release before every return
                    // (0.30.1); the result is materialised into a temp
                    // first so releasing cannot invalidate it.
                    if self.phase4.ret_box {
                        let _ = writeln!(out, "{}{{ LaghuBox laghu_ret_tmp = {};", indent, self.expr(e));
                        self.release_all_owned(out, &format!("{}    ", indent));
                        let _ = writeln!(out, "{}    return laghu_ret_tmp; }}", indent);
                        continue;
                    }
                    if self.phase4.ret_result.is_some() {
                        let _ = writeln!(out, "{}{{ LaghuResult laghu_ret_tmp = {};", indent, self.expr(e));
                        self.release_all_owned(out, &format!("{}    ", indent));
                        let _ = writeln!(out, "{}    return laghu_ret_tmp; }}", indent);
                        continue;
                    }
                    if let Some(rec) = self.ret_record.clone() {
                        // Owned record result: constructor already
                        // owned; returning a local/parameter clones it
                        // (copy-on-write, strings shared by retain),
                        // then the local itself releases.
                        let value = if matches!(e, Expr::Ident(name, _, _) if self.record_locals.contains_key(name))
                            || matches!(e, Expr::Index(_, _)) {
                            format!("{}_clone({})", rec_fn(&rec), self.expr(e))
                        } else { self.expr(e) };
                        let _ = writeln!(out, "{}{{ {}* laghu_ret_tmp = {};", indent, rec, value);
                        self.release_all_owned(out, &format!("{}    ", indent));
                        let _ = writeln!(out, "{}    return laghu_ret_tmp; }}", indent);
                    } else if self.cat(e) == Cat::Str {
                        let _ = writeln!(out, "{}static _Thread_local char laghu_ret_buf[131072];", indent);
                        self.string_into("laghu_ret_buf", "sizeof(laghu_ret_buf)", e, out, indent);
                        self.release_all_owned(out, indent);
                        let _ = writeln!(out, "{}return laghu_ret_buf;", indent);
                    } else {
                        let cat = self.cat(e);
                        let _ = writeln!(out, "{}{{ {} laghu_ret_tmp = {};", indent, c_type(cat), self.expr(e));
                        self.release_all_owned(out, &format!("{}    ", indent));
                        let _ = writeln!(out, "{}    return laghu_ret_tmp; }}", indent);
                    }
                }
                Stmt::Return(None) => {
                    self.release_all_owned(out, indent);
                    let _ = writeln!(out, "{}return;", indent);
                }
                Stmt::If { cond, then, els } => {
                    let _ = writeln!(out, "{}if ({}) {{", indent, self.expr(cond));
                    self.stmts(then, out, &format!("{}    ", indent));
                    if els.is_empty() {
                        let _ = writeln!(out, "{}}}", indent);
                    } else {
                        let _ = writeln!(out, "{}}} else {{", indent);
                        self.stmts(els, out, &format!("{}    ", indent));
                        let _ = writeln!(out, "{}}}", indent);
                    }
                }
                Stmt::While { cond, body } => {
                    let _ = writeln!(out, "{}while ({}) {{", indent, self.expr(cond));
                    self.stmts(body, out, &format!("{}    ", indent));
                    let _ = writeln!(out, "{}}}", indent);
                }
                Stmt::Arena { body, .. } => {
                    // Frame arena (0.11.0): bump temporaries, freed
                    // whole at block end; counters in the runtime.
                    let _ = writeln!(out, "{}laghu_arena_begin();", indent);
                    self.stmts(body, out, indent);
                    let _ = writeln!(out, "{}laghu_arena_end();", indent);
                }
                Stmt::Spawn { .. } => {
                    self.emit_spawn_group(std::slice::from_ref(s), 0, out, indent);
                }
                Stmt::Parallel { body, .. } => {
                    self.emit_spawn_group(body, 0, out, indent);
                }
                Stmt::WithTimeout { ms, body, .. } => {
                    let mut spawns: Vec<Stmt> = Vec::new();
                    for b in body {
                        match b {
                            Stmt::Parallel { body: inner, .. } => spawns.extend(inner.iter().cloned()),
                            other => spawns.push(other.clone()),
                        }
                    }
                    let ms_code = self.expr(ms);
                    self.emit_spawn_group_ms(&spawns, &ms_code, out, indent);
                }
            }
        }
    }
    /// Emit one structured spawn group (single spawn, parallel, or
    /// withTimeout). Handler groups deliver into state fields on the UI
    /// thread via the runtime; task groups join before continuing and
    /// assign locals in declaration order.
    pub(crate) fn emit_spawn_group(&mut self, spawns: &[Stmt], timeout_ms: i64, out: &mut String, indent: &str) {
        self.emit_spawn_group_ms(spawns, &timeout_ms.to_string(), out, indent);
    }
    pub(crate) fn emit_spawn_group_ms(&mut self, spawns: &[Stmt], timeout_code: &str, out: &mut String, indent: &str) {
        self.spawn_seq += 1;
        let g = self.spawn_seq;
        let parent = if self.in_task { "laghu_ctx" } else { "NULL" };
        let _ = writeln!(out, "{}LaghuTaskGroup* laghu_grp{} = laghu_task_group_new({}, {}, {});",
            indent, g, spawns.len().max(1), timeout_code, parent);
        let mut locals_out: Vec<(String, Cat)> = Vec::new();
        for (i, s) in spawns.iter().enumerate() {
            if let Stmt::Spawn { call, target, .. } = s {
                if let Expr::Call(f, args, _, _) = call {
                    if let Expr::Ident(name, _, _) = &**f {
                        let idx = self.gen.task_index(name).unwrap_or(0);
                        let (params, ret) = self.gen.tasks.get(idx)
                            .map(|(_, ps, r, _)| (ps.clone(), r.clone()))
                            .unwrap_or_default();
                        let _ = writeln!(out, "{}{{ long long laghu_sargs{}[4] = {{0,0,0,0}}; char laghu_sstrs{}[4][2048]; memset(laghu_sstrs{}, 0, sizeof(laghu_sstrs{}));",
                            indent, g, g, g, g);
                        for (ai, a) in args.iter().enumerate().take(4) {
                            let pcat = params.get(ai).map(|p| cat_of_type(&p.ty)).unwrap_or(Cat::Int);
                            if pcat == Cat::Str {
                                let dest = format!("laghu_sstrs{}[{}]", g, ai);
                                self.string_into(&dest.clone(), &format!("sizeof({})", dest), &a.expr, out, &format!("{}    ", indent));
                            } else {
                                let _ = writeln!(out, "{}    laghu_sargs{}[{}] = (long long)({});", indent, g, ai, self.expr(&a.expr));
                            }
                        }
                        let (tkind, tid) = if self.in_task {
                            let local = match target {
                                Some(Expr::Ident(n, _, _)) => n.clone(),
                                _ => "laghu_unused".into(),
                            };
                            locals_out.push((local, ret.as_ref().map(cat_of_type).unwrap_or(Cat::Unit)));
                            (1, i as i64)
                        } else {
                            let field = match target {
                                Some(Expr::Field(_, fld)) => fld.clone(),
                                _ => String::new(),
                            };
                            let fid = self.gen.fields.iter().position(|f| f.name == field).unwrap_or(0);
                            (0, fid as i64)
                        };
                        let _ = writeln!(out, "{}    laghu_task_spawn({}, \"{}\", {}, {}, laghu_sargs{}, laghu_sstrs{}, laghu_grp{}, {}); }}",
                            indent, idx, name, tkind, tid, g, g, g, i);
                    }
                }
            }
        }
        if self.in_task {
            let _ = writeln!(out, "{}LaghuTaskResult laghu_results{}[16]; memset(laghu_results{}, 0, sizeof(laghu_results{}));",
                indent, g, g, g);
            let _ = writeln!(out, "{}laghu_task_join(laghu_grp{}, laghu_results{});", indent, g, g);
            for (i, (local, cat)) in locals_out.iter().enumerate() {
                match cat {
                    Cat::Str => {
                        if !self.locals.contains_key(local) {
                            let _ = writeln!(out, "{}char {}[4096];", indent, local);
                            self.locals.insert(local.clone(), Cat::Str);
                        }
                        let _ = writeln!(out, "{}laghu_str_copy({}, sizeof({}), laghu_results{}[{}].str);",
                            indent, local, local, g, i);
                    }
                    Cat::Bool => {
                        if !self.locals.contains_key(local) {
                            let _ = writeln!(out, "{}int {} = 0;", indent, local);
                            self.locals.insert(local.clone(), Cat::Bool);
                        }
                        let _ = writeln!(out, "{}{} = (int)laghu_results{}[{}].ll;", indent, local, g, i);
                    }
                    Cat::Unit => {}
                    _ => {
                        if !self.locals.contains_key(local) {
                            let _ = writeln!(out, "{}long long {} = 0;", indent, local);
                            self.locals.insert(local.clone(), Cat::Int);
                        }
                        let _ = writeln!(out, "{}{} = laghu_results{}[{}].ll;", indent, local, g, i);
                    }
                }
            }
        }
    }
}

pub(crate) fn strip_templates(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        match rest[start..].find('}') {
            Some(end) => { rest = &rest[start + end + 1..]; }
            None => { rest = ""; }
        }
    }
    out.push_str(rest);
    out
}

pub(crate) fn c_type(cat: Cat) -> &'static str {
    match cat { Cat::Str => "const char*", Cat::Int => "long long", Cat::Bool => "int", Cat::Float => "double", Cat::Box => "LaghuBox", Cat::Result => "LaghuResult", _ => "void" }
}
pub(crate) fn kotlin_type(cat: Cat) -> &'static str {
    match cat { Cat::Str => "String", Cat::Int => "Long", Cat::Bool => "Boolean", Cat::Float => "Double", _ => "Unit" }
}
