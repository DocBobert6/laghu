// ast — part of the laghu compiler (module map in main.rs).

// ---------- AST ----------

#[derive(Clone, Debug)]
pub(crate) struct TypeExpr { pub(crate) name: String, pub(crate) args: Vec<TypeExpr>, pub(crate) optional: bool, pub(crate) is_fn: bool, pub(crate) line: usize, pub(crate) col: usize }

#[derive(Clone, Debug)]
pub(crate) struct Arg { pub(crate) name: Option<String>, pub(crate) expr: Expr }

#[derive(Clone, Debug)]
pub(crate) enum Expr {
    Int(i64), Float(f64), Str(String), Bool(bool), Dp(f64),
    Ident(String, usize, usize),
    Field(Box<Expr>, String),
    Index(Box<Expr>, Box<Expr>),
    Call(Box<Expr>, Vec<Arg>, usize, usize),
    Binary(Box<Expr>, String, Box<Expr>),
    Unary(String, Box<Expr>),
    List(Vec<Expr>),
    When { subject: Box<Expr>, branches: Vec<(String, Vec<Stmt>, usize, usize)>, has_else: bool },
}

#[derive(Clone, Debug)]
pub(crate) enum Stmt {
    Val(String, Option<TypeExpr>, Expr),
    Assign(Expr, Expr),
    Expr(Expr),
    Return(Option<Expr>),
    If { cond: Expr, then: Vec<Stmt>, els: Vec<Stmt> },
    While { cond: Expr, body: Vec<Stmt> },
    // Structured concurrency (0.10.0, spec §9): spawn a declared task in
    // the current screen scope; its plain-value result is delivered into
    // a state field (handler) or local (task) — never by mutating state
    // from a worker thread.
    Spawn { call: Expr, target: Option<Expr>, line: usize, col: usize },
    // Frame arena (0.11.0, spec §4.2): bump-allocated temporaries freed
    // whole at block end. Arena values may not escape into state
    // (E1801); arena in draw/background/widget or nested is E1802.
    Arena { #[allow(dead_code)] name: Option<String>, body: Vec<Stmt>, line: usize, col: usize },
    Parallel { body: Vec<Stmt>, line: usize, col: usize },
    WithTimeout { ms: Expr, body: Vec<Stmt>, line: usize, col: usize },
}

#[derive(Clone, Debug)]
pub(crate) struct UiNode {
    pub(crate) kind: String,
    pub(crate) args: Vec<Arg>,
    pub(crate) children: Vec<UiNode>,
    pub(crate) handler: Vec<Stmt>,
    pub(crate) line: usize,
    pub(crate) col: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ParamKind { Normal, Inout, Cap }

#[derive(Clone, Debug)]
pub(crate) struct Param { pub(crate) kind: ParamKind, pub(crate) name: String, pub(crate) ty: TypeExpr }

#[derive(Clone, Debug)]
// `transient` state fields (Channel 3L slice 1.0) reset to their
// default on every launch/restore: serialized as an empty line,
// never restored. Record fields are never transient (E3907).
pub(crate) struct Field { pub(crate) name: String, pub(crate) ty: TypeExpr, pub(crate) default: Option<Expr>, pub(crate) transient: bool }

#[derive(Clone, Debug)]
pub(crate) enum Decl {
    State { name: String, fields: Vec<Field>, #[allow(dead_code)] line: usize, #[allow(dead_code)] col: usize },
    // `record LabItem { id: Int, title: String, value: Int }` — plain
    // serializable element type for List<LabItem> (0.6.0 collections).
    Record { name: String, fields: Vec<Field>, layout: Option<String>, line: usize, col: usize, private: bool },
    Enum { name: String, variants: Vec<String> },
    Fun { name: String, params: Vec<Param>, ret: Option<TypeExpr>, declared_effects: Vec<String>, draw: bool, polling_reason: Option<String>, body: Vec<Stmt>, line: usize, col: usize, type_params: Vec<String>, specialize: bool, private: bool, public: bool },
    // Phase 4.3 modules: `import "modules/math.laghu"` (vendored deps
    // under vendor/ counted transitively); `module name` labels a file.
    Import { path: String, line: usize, col: usize },
    Module { #[allow(dead_code)] name: String, #[allow(dead_code)] line: usize, #[allow(dead_code)] col: usize },
    // Phase 4.5: cleartext HTTP refused (E3801) unless declared with reason.
    AllowCleartext { reason: String, line: usize, col: usize },
    // `orientation "sensorLandscape"` — manifest screenOrientation
    // lock declared in source (Channel 3L landscape-only ruling).
    Orientation { value: String, line: usize, col: usize },
    // `fullscreen true` — immersive edge-to-edge host, no root
    // padding/diag surface, canvas fills the screen (Channel 3L room).
    Fullscreen { line: usize, col: usize },
    Screen { name: String, params: Vec<Param>, body: Vec<UiNode>, line: usize, col: usize },
    // `background refresh every 3h { ... }` — declared, constrained,
    // budgeted background work (spec §5.4/§7.5, pillar 2 energy contracts).
    Background { interval_minutes: i64, body: Vec<Stmt>, line: usize, col: usize },
    // `tick every 1s { ... }` foreground heartbeat; `tick every 100ms
    // when swRunning { ... }` runs fast only while the named Bool state
    // field is true, else at the 1s heartbeat (energy contract).
    Tick { millis: i64, when_field: Option<String>, body: Vec<Stmt>, line: usize, col: usize },
    // `widget Weather { text(state.location) ... }` — home-screen widget
    // lines rendered from the persisted state value (spec §7.6).
    Widget { name: String, label: Option<String>, body: Vec<UiNode>, line: usize, col: usize },
    // `app "Laghu Lab"` — display label (default: "<FirstScreen> (Laghu)").
    App { label: String, package: Option<String>, version_name: Option<String>, version_code: Option<i64>, line: usize, col: usize },
    // `theme = "material"` — opt-in Material-like preset for the
    // generated host (colours, shape, type scale). Host styling
    // only; no Material library is linked. Unknown or repeated
    // values are E3903.
    Theme { name: String, line: usize, col: usize },
    // `budget { wakeupsPerDay = 8, backgroundIntervalMin = 15m }` —
    // declared energy budget (spec §5.4, 0.8.0). The compiler checks the
    // background declaration against it with wakeup arithmetic (E2201).
    Budget { wakeups_per_day: Option<i64>, background_interval_min_minutes: Option<i64>, pss_cap_mb: Option<i64>, heap_cap_mb: Option<i64>, handler_alloc_bytes: Option<i64>, frame_alloc_bytes: Option<i64>, cold_start_cap_ms: Option<i64>, apk_cap_kb: Option<i64>, native_cap_kb: Option<i64>, vendored_cap_kb: Option<i64>, line: usize, col: usize },
    // `notification alerts { channel = "alerts", name = "Alerts" }` —
    // declared notification surface (spec §7.6, 0.8.0). Generates the
    // channel + POST_NOTIFICATIONS; notify() without it is E2204.
    Notification { name: String, channel: String, display_name: String, line: usize, col: usize },
    // `wakeLock { justification = "...", timeout = 10m }` — the only way
    // the wakeLock effect may appear (spec §5.2, E2203): declared,
    // justified, and time-bounded. Unbounded wake locks do not compile.
    WakeLock { justification: String, timeout_minutes: Option<i64>, line: usize, col: usize },
    // `shareTarget { mime = "text/plain", field = "sharedText" }` —
    // inbound share sheet target (spec §7.6, 0.9.0). The generated host
    // declares the SEND intent-filter and delivers EXTRA_TEXT into the
    // named String state field, persisted before any processing.
    // No receiving field is E1601; unsupported mime is E1602.
    ShareTarget { mime: String, field: Option<String>, line: usize, col: usize },
    // `deepLink "laghu://lab/android" -> AndroidSection` — typed deep
    // link (spec §7.6, 0.9.0): VIEW/BROWSABLE intent-filter generated,
    // host validates scheme/host/path before native code sees it and
    // navigates to the named screen. Malformed URI is E1603.
    DeepLink { uri: String, screen: Option<String>, line: usize, col: usize },
    // `task cpuChunk(seed: Int) -> Int { ... }` — lifecycle-scoped unit
    // of structured concurrency (spec §9, 0.10.0). Plain-value params and
    // result only; no state/capability capture (E1703).
    Task { name: String, params: Vec<Param>, ret: Option<TypeExpr>, body: Vec<Stmt>, line: usize, col: usize },
    // `channel mailbox capacity 16` — one bounded Int mailbox between
    // tasks, with backpressure counting (0.10.0). Send/receive block the
    // worker (never the UI thread) and are cancellation-aware.
    Channel { name: String, capacity: i64, line: usize, col: usize },
    // `pool scratch capacity 64` — generational handle pool (0.11.0,
    // spec §4.3): alloc/get/free with generation check; a stale handle
    // reads as a labelled error value, never a dangling pointer.
    Pool { name: String, capacity: i64, line: usize, col: usize },
    // `extern "C" fun labCrc32(text: String) -> Int source "lab_native.c"`
    // — C ABI FFI (0.11.0, spec §10.1): plain types only (E1902), the
    // bundled source is linked into the app (missing source is E1903),
    // and draw code may not call it (E1901). Declared effects are
    // inferred onto callers alongside the `ffi` effect.
    Extern { name: String, params: Vec<Param>, ret: Option<TypeExpr>, declared_effects: Vec<String>, source: Option<String>, line: usize, col: usize },
    // `facade fun labDeviceInfo() -> String into rFacade effects []` /
    // `facade fun labVibrate(ms: Int) -> String into rFacadeVibrate
    // effects [io] permission "android.permission.VIBRATE"` — declared
    // host intrinsic (Phase 1.5): name/signature/effects/permission in
    // .laghu source, generated pending-queue bridge + host dispatch +
    // LaghuFacade stub slot. The call queues `facade:<name>\targs` and
    // returns a placeholder; the host executes the slot and delivers
    // the result into the declared `into` state field (E2303 checks it
    // exists and matches), then persist+refresh. No synchronous return
    // and no arbitrary Kotlin in source in this slice (ceilings).
    Facade { name: String, params: Vec<Param>, ret: Option<TypeExpr>, into: Option<String>, declared_effects: Vec<String>, permission: Option<String>, requires: Vec<String>, line: usize, col: usize },
    // `font display { family = "sans-serif", weight = 700,
    // axes = "opsz=32,WONK=0", features = "tnum", tabular = true,
    // opsz = 32 }` — per-role font declaration (0.30.0 F3). Roles are
    // referenced by name from text(font = "display") and
    // drawText(font = "display"); the host applies family/weight,
    // variable-font axes (fontVariationSettings), OpenType features
    // (fontFeatureSettings, tabular adds 'tnum') and opsz per role
    // instead of one pinned host-side setting. Unknown role, bad
    // axis/feature tag, out-of-range weight/opsz: E4003.
    Font { name: String, family: Option<String>, weight: Option<i64>, axes: Vec<(String, f64)>, features: Vec<String>, tabular: bool, opsz: Option<f64>, italic: bool, line: usize, col: usize },
    // `contrast skyLabel { foreground = "#FFFFFF",
    // background = "#0A192F", min = 4.5 }` — declared colour pair
    // checked at compile time with WCAG relative-luminance ratio
    // (0.30.0). Below min is E4008 unless `waiver = "reason"` is
    // declared (non-empty; the waiver is the auditable exception,
    // same shape as allowCleartext). Inline color+background args
    // on text/drawText are checked the same way with an optional
    // contrastWaiver = "reason" argument.
    Contrast { name: String, foreground: String, background: String, min_ratio: f64, waiver: Option<String>, line: usize, col: usize },
    // `event padInput: PadEvent into pad` /
    // `event libraryChanged: String into libraryStatus` — generic
    // declared event-into-state (0.30.0): host glue pushes a typed
    // value through the generated LaghuEvents.emit<Name>(...) slot;
    // the host writes the checked state field(s) (a record payload
    // flattens to into<Field> state fields, each existence+type
    // checked, E4005), then persist+refresh exactly once. No
    // polling, no timer, no idle frames: nothing runs until an
    // event is emitted. Ceiling: an event emitted with no live
    // activity is dropped (emit returns false), never queued —
    // producers re-emit current state on attach.
    Event { name: String, ty: TypeExpr, into: String, line: usize, col: usize },
    // `brain` (0.30.2): library/brain mode. No dummy screen: the
    // generated host is a LaghuBrain bridge class (typed setters/
    // getters + exposed funs), manifest carries no launcher activity.
    Brain { line: usize, col: usize },
}

#[derive(Clone, Debug)]
pub(crate) enum DeclFieldValue { Int(i64), Minutes(i64), Str(String), Float(f64), Bool(bool) }
