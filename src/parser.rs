// parser — part of the laghu compiler (module map in main.rs).
use crate::*;

// ---------- parser ----------

pub(crate) struct Parser { pub(crate) toks: Vec<Token>, pub(crate) pos: usize }

pub(crate) type PResult<T> = Result<T, Diag>;

impl Parser {
    pub(crate) fn cur(&self) -> &Token { &self.toks[usize::min(self.pos, self.toks.len() - 1)] }
    pub(crate) fn bump(&mut self) -> Token { let t = self.cur().clone(); if self.pos < self.toks.len() - 1 { self.pos += 1; } t }
    pub(crate) fn at_sym(&self, s: &str) -> bool { matches!(&self.cur().tok, Tok::Sym(x) if x == s) }
    pub(crate) fn at_ident(&self, s: &str) -> bool { matches!(&self.cur().tok, Tok::Ident(x) if x == s) }
    pub(crate) fn eat_sym(&mut self, s: &str) -> bool { if self.at_sym(s) { self.bump(); true } else { false } }
    pub(crate) fn eat_ident(&mut self, s: &str) -> bool { if self.at_ident(s) { self.bump(); true } else { false } }
    pub(crate) fn err(&self, msg: &str, fix: &str) -> Diag {
        Diag::new("E0001", format!("{} (found {})", msg, describe(&self.cur().tok)), self.cur().line, self.cur().col, fix)
    }
    pub(crate) fn expect_sym(&mut self, s: &str) -> PResult<()> {
        if self.eat_sym(s) { Ok(()) } else { Err(self.err(&format!("expected '{}'", s), "check the syntax here")) }
    }
    pub(crate) fn expect_ident(&mut self) -> PResult<(String, usize, usize)> {
        let t = self.cur().clone();
        match t.tok { Tok::Ident(s) => { self.bump(); Ok((s, t.line, t.col)) } _ => Err(self.err("expected a name", "give this a name")) }
    }

    pub(crate) fn parse_program(&mut self) -> PResult<Vec<Decl>> {
        let mut decls = Vec::new();
        while !matches!(self.cur().tok, Tok::Eof) {
            decls.push(self.parse_decl()?);
        }
        Ok(decls)
    }

    // `{ key = value, ... }` declaration fields for budget/notification/
    // wakeLock. Values: Int, duration (15m / 3h, returned as minutes with
    // a trailing 'm' marker stripped by the caller via the unit), or Str.
    pub(crate) fn parse_decl_fields(&mut self) -> PResult<Vec<(String, DeclFieldValue)>> {
        self.expect_sym("{")?;
        let mut fields = Vec::new();
        while !self.at_sym("}") {
            let (key, _, _) = self.expect_ident()?;
            if !self.eat_sym("=") { self.expect_sym(":")?; }
            let value = match self.cur().tok.clone() {
                Tok::Int(n) => {
                    self.bump();
                    // Duration literal: 15m / 3h directly after the number.
                    if self.at_ident("m") || self.at_ident("h") {
                        let unit = self.expect_ident()?.0;
                        DeclFieldValue::Minutes(if unit == "h" { n * 60 } else { n })
                    } else { DeclFieldValue::Int(n) }
                }
                Tok::Str(s) => { self.bump(); DeclFieldValue::Str(s) }
                Tok::Float(f) => { self.bump(); DeclFieldValue::Float(f) }
                Tok::Ident(ref id) if id == "true" || id == "false" => {
                    let v = id == "true"; self.bump(); DeclFieldValue::Bool(v)
                }
                _ => return Err(self.err("expected a number, duration like 15m/3h, boolean, or quoted string",
                    "write fields as wakeupsPerDay = 8, backgroundIntervalMin = 15m, channel = \"alerts\", min = 4.5, tabular = true")),
            };
            fields.push((key, value));
            self.eat_sym(",");
            self.eat_sym(";");
        }
        self.expect_sym("}")?;
        Ok(fields)
    }

    pub(crate) fn parse_decl(&mut self) -> PResult<Decl> {
        // `@polling(reason = "...")` — explicit opt-in acknowledgement at
        // the declaration site (spec §5.2). Polling without it is E2202.
        let mut polling_reason: Option<String> = None;
        let mut layout_ann: Option<String> = None;
        let mut specialize = false;
        let mut private = false;
        let mut public = false;
        if self.eat_ident("private") { private = true; }
        else if self.eat_ident("pub") { public = true; }
        if self.eat_sym("@") {
            let (ann, aline, acol) = self.expect_ident()?;
            if ann == "layout" {
                // `@layout(soa|aos|packed)` before a record: pins the
                // data layout the compiler reports (spec §4.5, 0.11.0).
                self.expect_sym("(")?;
                layout_ann = Some(self.expect_ident()?.0);
                self.expect_sym(")")?;
            } else if ann == "specialize" {
                specialize = true;
            } else if ann != "polling" {
                return Err(Diag::new("E0001", format!("unknown annotation '@{}'", ann), aline, acol,
                    "annotations are @polling(reason = \"...\"), @layout(soa|aos|packed), and @specialize before a generic fun"));
            } else {
            self.expect_sym("(")?;
            let (key, _, _) = self.expect_ident()?;
            if key != "reason" {
                return Err(self.err("expected reason = \"...\" in @polling", "write @polling(reason = \"why polling is correct here\")"));
            }
            self.expect_sym("=")?;
            match self.bump().tok {
                Tok::Str(s) => polling_reason = Some(s),
                _ => return Err(self.err("expected a quoted polling reason", "write @polling(reason = \"why polling is correct here\")")),
            }
            self.expect_sym(")")?;
            }
        }
        let mut draw = false;
        if self.at_ident("draw") || self.at_ident("view") { draw = true; self.bump(); }
        if layout_ann.is_some() && !self.at_ident("record") {
            let t = self.cur().clone();
            return Err(Diag::new("E1804", "@layout pins a record's data layout — it belongs before a record declaration, where the layout report can check it".to_string(),
                t.line, t.col, "move @layout(soa|aos|packed) above the record it describes"));
        }
        if self.eat_ident("import") {
            let t = self.cur().clone();
            match self.bump().tok {
                Tok::Str(path) => Ok(Decl::Import { path, line: t.line, col: t.col }),
                _ => Err(self.err("expected a quoted import path", "write: import \"modules/math.laghu\"")),
            }
        } else if self.eat_ident("module") {
            let (name, line, col) = self.expect_ident()?;
            Ok(Decl::Module { name, line, col })
        } else if self.eat_ident("allowCleartext") {
            let t = self.cur().clone();
            match self.bump().tok {
                Tok::Str(reason) => Ok(Decl::AllowCleartext { reason, line: t.line, col: t.col }),
                _ => Err(self.err("expected a quoted cleartext reason", "write: allowCleartext \"local dev server only\"")),
            }
        } else if self.eat_ident("orientation") {
            let t = self.cur().clone();
            match self.bump().tok {
                Tok::Str(value) => Ok(Decl::Orientation { value, line: t.line, col: t.col }),
                _ => Err(self.err("expected a quoted orientation", "write: orientation \"sensorLandscape\"")),
            }
        } else if self.eat_ident("fullscreen") {
            let t = self.cur().clone();
            if self.eat_ident("true") { Ok(Decl::Fullscreen { line: t.line, col: t.col }) }
            else { Err(self.err("expected fullscreen true", "write: fullscreen true")) }
        } else if self.at_ident("brain") {
            let t = self.bump();
            Ok(Decl::Brain { line: t.line, col: t.col })
        } else if self.eat_ident("state") {
            let (name, line, col) = self.expect_ident()?;
            self.expect_sym("{")?;
            let mut fields = Vec::new();
            while !self.at_sym("}") {
                // `transient power: Bool = false` — resets to the
                // default on every launch/restore (slice 1.0).
                let transient = self.eat_ident("transient");
                let (fname, _, _) = self.expect_ident()?;
                self.expect_sym(":")?;
                let ty = self.parse_type()?;
                let default = if self.eat_sym("=") { Some(self.parse_expr()?) } else { None };
                fields.push(Field { name: fname, ty, default, transient });
                self.eat_sym(",");
                self.eat_sym(";");
            }
            self.expect_sym("}")?;
            Ok(Decl::State { name, fields, line, col })
        } else if self.eat_ident("record") {
            let (name, line, col) = self.expect_ident()?;
            self.expect_sym("{")?;
            let mut fields = Vec::new();
            while !self.at_sym("}") {
                if self.at_ident("transient") {
                    let t = self.cur().clone();
                    return Err(Diag::new("E3907", "record fields cannot be transient: records are persisted values inside state lists; transient applies to top-level state fields only".to_string(), t.line, t.col, "drop transient, or move the field into the state declaration"));
                }
                let (fname, _, _) = self.expect_ident()?;
                self.expect_sym(":")?;
                let ty = self.parse_type()?;
                let default = if self.eat_sym("=") { Some(self.parse_expr()?) } else { None };
                fields.push(Field { name: fname, ty, default, transient: false });
                self.eat_sym(",");
                self.eat_sym(";");
            }
            self.expect_sym("}")?;
            Ok(Decl::Record { name, fields, layout: layout_ann, line, col, private })
        } else if self.eat_ident("enum") {
            let (name, _, _) = self.expect_ident()?;
            self.expect_sym("{")?;
            let mut variants = Vec::new();
            while !self.at_sym("}") {
                variants.push(self.expect_ident()?.0);
                self.eat_sym(",");
            }
            self.expect_sym("}")?;
            Ok(Decl::Enum { name, variants })
        } else if self.eat_ident("fun") {
            let (name, line, col) = self.expect_ident()?;
            // Phase 4.1 generics: fun name<T, U>(...) — dictionary-passing
            // by default, @specialize clones per instantiation.
            let mut type_params: Vec<String> = Vec::new();
            if self.eat_sym("<") {
                while !self.at_sym(">") { type_params.push(self.expect_ident()?.0); self.eat_sym(","); }
                self.expect_sym(">")?;
            }
            let params = self.parse_params()?;
            let ret = if self.eat_sym("->") { Some(self.parse_type()?) } else { None };
            let mut declared_effects = Vec::new();
            if self.eat_ident("effects") {
                self.expect_sym("[")?;
                while !self.at_sym("]") {
                    declared_effects.push(self.expect_ident()?.0);
                    self.eat_sym(",");
                }
                self.expect_sym("]")?;
            }
            let body = if self.eat_sym("=") {
                vec![Stmt::Return(Some(self.parse_expr()?))]
            } else {
                self.parse_block()?
            };
            let is_draw = draw || name.starts_with("draw") || name.starts_with("view");
            Ok(Decl::Fun { name, params, ret, declared_effects, draw: is_draw, polling_reason, body, line, col, type_params, specialize, private, public })
        } else if self.eat_ident("screen") {
            let (name, line, col) = self.expect_ident()?;
            let params = self.parse_params()?;
            self.expect_sym("{")?;
            let mut body = Vec::new();
            while !self.at_sym("}") { body.push(self.parse_ui()?); }
            self.expect_sym("}")?;
            Ok(Decl::Screen { name, params, body, line, col })
        } else if self.at_ident("background") {
            let t = self.bump();
            if !self.eat_ident("refresh") {
                return Err(self.err("expected 'refresh' after 'background'", "write: background refresh every 3h { ... }"));
            }
            if !self.eat_ident("every") {
                return Err(self.err("expected 'every' and an interval", "write: background refresh every 3h { ... }"));
            }
            let n = match self.cur().tok.clone() {
                Tok::Int(n) => { self.bump(); n }
                _ => return Err(self.err("expected an interval like 3h or 90m", "write: background refresh every 3h { ... }")),
            };
            let (unit, _, _) = self.expect_ident()?;
            let interval_minutes = match unit.as_str() {
                "m" => n,
                "h" => n * 60,
                _ => return Err(self.err("interval unit must be m (minutes) or h (hours)", "write: background refresh every 3h { ... }")),
            };
            let body = self.parse_block()?;
            Ok(Decl::Background { interval_minutes, body, line: t.line, col: t.col })
        } else if self.at_ident("tick") {
            let t = self.bump();
            if !self.eat_ident("every") {
                return Err(self.err("expected 'every' and an interval", "write: tick every 1s { onTick(state) }"));
            }
            let n = match self.cur().tok.clone() {
                Tok::Int(n) => { self.bump(); n }
                _ => return Err(self.err("expected an interval like 1s", "write: tick every 1s { onTick(state) }")),
            };
            let (unit, _, _) = self.expect_ident()?;
            let millis = match unit.as_str() {
                "s" => n * 1000,
                "ms" => n,
                _ => return Err(self.err("tick interval unit must be s or ms", "write: tick every 1s { onTick(state) } or tick every 100ms when running { onTick(state) }")),
            };
            let when_field = if self.eat_ident("when") {
                Some(self.expect_ident()?.0)
            } else { None };
            let body = self.parse_block()?;
            Ok(Decl::Tick { millis, when_field, body, line: t.line, col: t.col })
        } else if self.at_ident("theme") {
            let t = self.bump();
            self.expect_sym("=")?;
            match self.bump().tok {
                Tok::Str(name) => Ok(Decl::Theme { name, line: t.line, col: t.col }),
                _ => Err(self.err("expected a quoted theme name", "write: theme = \"material\"")),
            }
        } else if self.at_ident("app") {
            let t = self.bump();
            let label = match self.bump().tok {
                Tok::Str(label) => label,
                _ => return Err(self.err("expected a quoted app label", "write: app \"My App\" package \"app.example.myapp\" version \"1.0.0\" code 1")),
            };
            // Optional identity clauses (0.29.0): package / version /
            // code, any order, each at most once. Absent clauses keep
            // the prototype defaults (app.laghu.proto, compiler
            // version), so existing apps are unaffected.
            let (mut package, mut version_name, mut version_code) = (None, None, None);
            loop {
                if self.eat_ident("package") {
                    if package.is_some() { return Err(Diag::new("E3904", "app package declared twice".to_string(), t.line, t.col, "keep one package clause")); }
                    match self.bump().tok { Tok::Str(v) => package = Some(v),
                        _ => return Err(self.err("expected a quoted package", "write: package \"app.example.myapp\"")) }
                } else if self.eat_ident("version") {
                    if version_name.is_some() { return Err(Diag::new("E3904", "app version declared twice".to_string(), t.line, t.col, "keep one version clause")); }
                    match self.bump().tok { Tok::Str(v) => version_name = Some(v),
                        _ => return Err(self.err("expected a quoted version", "write: version \"1.0.0\"")) }
                } else if self.eat_ident("code") {
                    if version_code.is_some() { return Err(Diag::new("E3904", "app version code declared twice".to_string(), t.line, t.col, "keep one code clause")); }
                    match self.bump().tok { Tok::Int(n) => version_code = Some(n),
                        _ => return Err(self.err("expected an integer version code", "write: code 1")) }
                } else { break; }
            }
            Ok(Decl::App { label, package, version_name, version_code, line: t.line, col: t.col })
        } else if self.eat_ident("widget") {
            let (name, line, col) = self.expect_ident()?;
            // Optional picker label (0.29.0): widget Digital label "Laghu Clock" { }
            let label = if self.eat_ident("label") {
                match self.bump().tok { Tok::Str(s) => Some(s),
                    _ => return Err(self.err("expected a quoted widget label", "write: widget Digital label \"Laghu Clock\" { ... }")) }
            } else { None };
            self.expect_sym("{")?;
            let mut body = Vec::new();
            while !self.at_sym("}") { body.push(self.parse_ui()?); }
            self.expect_sym("}")?;
            Ok(Decl::Widget { name, label, body, line, col })
        } else if self.at_ident("budget") {
            let t = self.bump();
            let fields = self.parse_decl_fields()?;
            let mut wakeups_per_day = None;
            let mut background_interval_min_minutes = None;
            let (mut pss_cap_mb, mut heap_cap_mb, mut handler_alloc_bytes, mut frame_alloc_bytes,
                 mut cold_start_cap_ms, mut apk_cap_kb, mut native_cap_kb, mut vendored_cap_kb) = (None,None,None,None,None,None,None,None);
            for (key, value) in fields {
                match (key.as_str(), value) {
                    ("wakeupsPerDay", DeclFieldValue::Int(n)) => wakeups_per_day = Some(n),
                    ("backgroundIntervalMin", DeclFieldValue::Minutes(m)) => background_interval_min_minutes = Some(m),
                    ("backgroundIntervalMin", DeclFieldValue::Int(m)) => background_interval_min_minutes = Some(m),
                    ("memoryPssCapMb", DeclFieldValue::Int(n)) => pss_cap_mb = Some(n),
                    ("memoryHeapCapMb", DeclFieldValue::Int(n)) => heap_cap_mb = Some(n),
                    ("handlerAllocBudgetBytes", DeclFieldValue::Int(n)) => handler_alloc_bytes = Some(n),
                    ("frameAllocBudgetBytes", DeclFieldValue::Int(n)) => frame_alloc_bytes = Some(n),
                    ("coldStartCapMs", DeclFieldValue::Int(n)) => cold_start_cap_ms = Some(n),
                    ("apkCapKb", DeclFieldValue::Int(n)) => apk_cap_kb = Some(n),
                    ("nativeLibCapKb", DeclFieldValue::Int(n)) => native_cap_kb = Some(n),
                    ("vendoredCapKb", DeclFieldValue::Int(n)) => vendored_cap_kb = Some(n),
                    _ => return Err(Diag::new("E0001", format!("unknown budget field '{}'", key), t.line, t.col,
                        "budget fields are wakeupsPerDay, backgroundIntervalMin, memoryPssCapMb, memoryHeapCapMb, handlerAllocBudgetBytes, frameAllocBudgetBytes, coldStartCapMs, apkCapKb, nativeLibCapKb, vendoredCapKb")),
                }
            }
            Ok(Decl::Budget { wakeups_per_day, background_interval_min_minutes, pss_cap_mb, heap_cap_mb, handler_alloc_bytes, frame_alloc_bytes, cold_start_cap_ms, apk_cap_kb, native_cap_kb, vendored_cap_kb, line: t.line, col: t.col })
        } else if self.at_ident("notification") {
            let t = self.bump();
            let (name, _, _) = self.expect_ident()?;
            let fields = self.parse_decl_fields()?;
            let mut channel = String::new();
            let mut display_name = String::new();
            for (key, value) in fields {
                match (key.as_str(), value) {
                    ("channel", DeclFieldValue::Str(s)) => channel = s,
                    ("name", DeclFieldValue::Str(s)) => display_name = s,
                    _ => return Err(Diag::new("E0001", format!("unknown notification field '{}'", key), t.line, t.col,
                        "notification fields are channel = \"alerts\" and name = \"Alerts\"")),
                }
            }
            if display_name.is_empty() { display_name = name.clone(); }
            Ok(Decl::Notification { name, channel, display_name, line: t.line, col: t.col })
        } else if self.at_ident("wakeLock") {
            let t = self.bump();
            let fields = self.parse_decl_fields()?;
            let mut justification = String::new();
            let mut timeout_minutes = None;
            for (key, value) in fields {
                match (key.as_str(), value) {
                    ("justification", DeclFieldValue::Str(s)) => justification = s,
                    ("timeout", DeclFieldValue::Minutes(m)) => timeout_minutes = Some(m),
                    ("timeout", DeclFieldValue::Int(m)) => timeout_minutes = Some(m),
                    _ => return Err(Diag::new("E0001", format!("unknown wakeLock field '{}'", key), t.line, t.col,
                        "wakeLock fields are justification = \"...\" and timeout = 10m")),
                }
            }
            Ok(Decl::WakeLock { justification, timeout_minutes, line: t.line, col: t.col })
        } else if self.at_ident("shareTarget") {
            let t = self.bump();
            let fields = self.parse_decl_fields()?;
            let mut mime = String::new();
            let mut field = None;
            for (key, value) in fields {
                match (key.as_str(), value) {
                    ("mime", DeclFieldValue::Str(v)) => mime = v,
                    ("field", DeclFieldValue::Str(v)) => field = Some(v),
                    _ => return Err(Diag::new("E0001", format!("unknown shareTarget field '{}'", key), t.line, t.col,
                        "shareTarget fields are mime = \"text/plain\" and field = \"sharedText\"")),
                }
            }
            Ok(Decl::ShareTarget { mime, field, line: t.line, col: t.col })
        } else if self.at_ident("deepLink") {
            let t = self.bump();
            let uri = match self.bump().tok {
                Tok::Str(v) => v,
                _ => return Err(self.err("expected a quoted deep-link URI", "write: deepLink \"laghu://lab/android\" -> AndroidSection")),
            };
            let screen = if self.eat_sym("->") { Some(self.expect_ident()?.0) } else { None };
            Ok(Decl::DeepLink { uri, screen, line: t.line, col: t.col })
        } else if self.eat_ident("task") {
            let (name, line, col) = self.expect_ident()?;
            let params = self.parse_params()?;
            let ret = if self.eat_sym("->") { Some(self.parse_type()?) } else { None };
            let body = self.parse_block()?;
            Ok(Decl::Task { name, params, ret, body, line, col })
        } else if self.at_ident("channel") {
            let t = self.bump();
            let (name, _, _) = self.expect_ident()?;
            if !self.eat_ident("capacity") {
                return Err(self.err("expected 'capacity' and a bound", "write: channel mailbox capacity 16"));
            }
            let capacity = match self.cur().tok.clone() {
                Tok::Int(n) => { self.bump(); n }
                _ => return Err(self.err("expected a channel capacity number", "write: channel mailbox capacity 16")),
            };
            Ok(Decl::Channel { name, capacity, line: t.line, col: t.col })
        } else if self.at_ident("pool") {
            let t = self.bump();
            let (name, _, _) = self.expect_ident()?;
            if !self.eat_ident("capacity") {
                return Err(self.err("expected 'capacity' and a bound", "write: pool scratch capacity 64"));
            }
            let capacity = match self.cur().tok.clone() {
                Tok::Int(n) => { self.bump(); n }
                _ => return Err(self.err("expected a pool capacity number", "write: pool scratch capacity 64")),
            };
            Ok(Decl::Pool { name, capacity, line: t.line, col: t.col })
        } else if self.at_ident("extern") {
            self.bump();
            match self.bump().tok {
                Tok::Str(abi) if abi == "C" => {}
                _ => return Err(self.err("expected \"C\" after extern", "write: extern \"C\" fun name(args) -> Type source \"file.c\"")),
            }
            if !self.eat_ident("fun") {
                return Err(self.err("expected 'fun' after extern \"C\"", "write: extern \"C\" fun name(args) -> Type source \"file.c\""));
            }
            let (name, line, col) = self.expect_ident()?;
            let params = self.parse_params()?;
            let ret = if self.eat_sym("->") { Some(self.parse_type()?) } else { None };
            let mut declared_effects = Vec::new();
            if self.eat_ident("effects") {
                self.expect_sym("[")?;
                while !self.at_sym("]") {
                    declared_effects.push(self.expect_ident()?.0);
                    self.eat_sym(",");
                }
                self.expect_sym("]")?;
            }
            let source = if self.eat_ident("source") {
                match self.bump().tok {
                    Tok::Str(v) => Some(v),
                    _ => return Err(self.err("expected a quoted source file after source", "write: source \"lab_native.c\"")),
                }
            } else { None };
            Ok(Decl::Extern { name, params, ret, declared_effects, source, line, col })
        } else if self.at_ident("facade") {
            let t = self.bump();
            if !self.eat_ident("fun") {
                return Err(self.err("expected 'fun' after facade", "write: facade fun name(args) -> Type into field effects [io] permission \"android.permission.VIBRATE\""));
            }
            let (name, line, col) = self.expect_ident()?;
            let params = self.parse_params()?;
            let ret = if self.eat_sym("->") { Some(self.parse_type()?) } else { None };
            // Clauses in any order: into <field>, effects [...],
            // permission "..." — each at most once (a repeat is a
            // syntax error here; semantic validity is E2301/E2303).
            let mut into: Option<String> = None;
            let mut declared_effects: Vec<String> = Vec::new();
            let mut effects_seen = false;
            let mut permission: Option<String> = None;
            let mut requires: Vec<String> = Vec::new();
            loop {
                if self.eat_ident("into") {
                    if into.is_some() {
                        return Err(Diag::new("E2301", format!("facade '{}' declares its result field twice — one delivery field keeps the result's landing place unambiguous", name), t.line, t.col,
                            "keep a single into <field> clause"));
                    }
                    into = Some(self.expect_ident()?.0);
                } else if self.at_ident("effects") {
                    self.bump();
                    if effects_seen {
                        return Err(Diag::new("E2301", format!("facade '{}' declares effects twice — merge them into one effects [...] list so the contract is one set", name), t.line, t.col,
                            "keep a single effects [...] clause"));
                    }
                    effects_seen = true;
                    self.expect_sym("[")?;
                    while !self.at_sym("]") {
                        declared_effects.push(self.expect_ident()?.0);
                        self.eat_sym(",");
                    }
                    self.expect_sym("]")?;
                } else if self.eat_ident("requires") {
                    // Typed-seam required state (0.30.0): the command
                    // carries this state field's current value to the
                    // host slot, checked to exist (E4006). Repeatable.
                    requires.push(self.expect_ident()?.0);
                } else if self.eat_ident("permission") {
                    if permission.is_some() {
                        return Err(Diag::new("E2301", format!("facade '{}' declares a permission twice — one facade, one Android permission, so the manifest surface stays auditable", name), t.line, t.col,
                            "keep a single permission \"...\" clause; split into two facades for two permissions"));
                    }
                    match self.bump().tok {
                        Tok::Str(v) => permission = Some(v),
                        _ => return Err(self.err("expected a quoted permission after permission", "write: permission \"android.permission.VIBRATE\"")),
                    }
                } else { break; }
            }
            Ok(Decl::Facade { name, params, ret, into, declared_effects, permission, requires, line, col })
        } else if self.at_ident("font") {
            let t = self.bump();
            let (name, line, col) = self.expect_ident()?;
            let fields = self.parse_decl_fields()?;
            let (mut family, mut weight, mut axes, mut features) = (None, None, Vec::new(), Vec::new());
            let (mut tabular, mut opsz, mut italic) = (false, None, false);
            for (key, value) in fields {
                match (key.as_str(), value) {
                    ("family", DeclFieldValue::Str(v)) => family = Some(v),
                    ("weight", DeclFieldValue::Int(n)) => weight = Some(n),
                    ("axes", DeclFieldValue::Str(v)) => {
                        for part in v.split(',').map(|x| x.trim()).filter(|x| !x.is_empty()) {
                            match part.split_once('=') {
                                Some((tag, val)) => match val.trim().parse::<f64>() {
                                    Ok(n) => axes.push((tag.trim().to_string(), n)),
                                    Err(_) => return Err(Diag::new("E4003",
                                        format!("font '{}' axis '{}' has no numeric value", name, part), t.line, t.col,
                                        "write axes = \"wght=700,opsz=32,WONK=0\"")),
                                },
                                None => return Err(Diag::new("E4003",
                                    format!("font '{}' axis '{}' is not tag=value", name, part), t.line, t.col,
                                    "write axes = \"wght=700,opsz=32,WONK=0\"")),
                            }
                        }
                    }
                    ("features", DeclFieldValue::Str(v)) => {
                        features = v.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
                    }
                    ("tabular", DeclFieldValue::Bool(v)) => tabular = v,
                    ("opsz", DeclFieldValue::Int(n)) => opsz = Some(n as f64),
                    ("opsz", DeclFieldValue::Float(f)) => opsz = Some(f),
                    ("italic", DeclFieldValue::Bool(v)) => italic = v,
                    _ => return Err(Diag::new("E4003", format!("unknown font field '{}'", key), t.line, t.col,
                        "font fields are family = \"sans-serif\", weight = 700, axes = \"opsz=32,WONK=0\", features = \"tnum\", tabular = true, opsz = 32, italic = false")),
                }
            }
            Ok(Decl::Font { name, family, weight, axes, features, tabular, opsz, italic, line, col })
        } else if self.at_ident("contrast") {
            let t = self.bump();
            let (name, line, col) = self.expect_ident()?;
            let fields = self.parse_decl_fields()?;
            let (mut foreground, mut background, mut min_ratio, mut waiver) =
                (String::new(), String::new(), 4.5f64, None);
            for (key, value) in fields {
                match (key.as_str(), value) {
                    ("foreground", DeclFieldValue::Str(v)) => foreground = v,
                    ("background", DeclFieldValue::Str(v)) => background = v,
                    ("min", DeclFieldValue::Float(f)) => min_ratio = f,
                    ("min", DeclFieldValue::Int(n)) => min_ratio = n as f64,
                    ("waiver", DeclFieldValue::Str(v)) => waiver = Some(v),
                    _ => return Err(Diag::new("E4008", format!("unknown contrast field '{}'", key), t.line, t.col,
                        "contrast fields are foreground = \"#FFFFFF\", background = \"#0A192F\", min = 4.5, waiver = \"reason\"")),
                }
            }
            Ok(Decl::Contrast { name, foreground, background, min_ratio, waiver, line, col })
        } else if self.at_ident("event") {
            let t = self.bump();
            let (name, line, col) = self.expect_ident()?;
            self.expect_sym(":")?;
            let ty = self.parse_type()?;
            if !self.eat_ident("into") {
                return Err(Diag::new("E4005",
                    format!("event '{}' names no state landing place — an event-into-state declaration must say which checked state field(s) the host writes", name),
                    t.line, t.col, "write: event padInput: PadEvent into pad"));
            }
            let into = self.expect_ident()?.0;
            Ok(Decl::Event { name, ty, into, line, col })
        } else {
            Err(self.err("expected a declaration: state, record, enum, fun, screen, background, widget, budget, notification, wakeLock, shareTarget, deepLink, task, channel, pool, extern, facade, font, contrast, or event", "start a declaration with state, record, enum, fun, screen, background, widget, budget, notification, wakeLock, shareTarget, deepLink, task, channel, pool, extern, facade, font, contrast, or event"))
        }
    }

    pub(crate) fn parse_params(&mut self) -> PResult<Vec<Param>> {
        self.expect_sym("(")?;
        let mut params = Vec::new();
        while !self.at_sym(")") {
            let kind = if self.eat_ident("inout") { ParamKind::Inout }
                else if self.eat_ident("cap") { ParamKind::Cap }
                else { ParamKind::Normal };
            let (first, line, col) = self.expect_ident()?;
            let (name, ty) = if self.eat_sym(":") {
                (first, self.parse_type()?)
            } else if kind == ParamKind::Cap {
                // `cap Location` — name is the lowercased type name.
                let mut n = first.clone();
                if let Some(c) = n.get_mut(0..1) { c.make_ascii_lowercase(); }
                (n, TypeExpr { name: first, args: vec![], optional: false, is_fn: false, line, col })
            } else {
                return Err(self.err("expected ':' and a type after the parameter name", "write parameters as name: Type"));
            };
            params.push(Param { kind, name, ty });
            self.eat_sym(",");
        }
        self.expect_sym(")")?;
        Ok(params)
    }

    pub(crate) fn parse_type(&mut self) -> PResult<TypeExpr> {
        let t = self.cur().clone();
        if self.eat_sym("(") {
            // function type: (A, B) -> C
            while !self.at_sym(")") { self.parse_type()?; self.eat_sym(","); }
            self.expect_sym(")")?;
            self.expect_sym("->")?;
            self.parse_type()?;
            return Ok(TypeExpr { name: "Function".into(), args: vec![], optional: false, is_fn: true, line: t.line, col: t.col });
        }
        let (name, line, col) = self.expect_ident()?;
        let mut args = Vec::new();
        if self.eat_sym("<") {
            while !self.at_sym(">") { args.push(self.parse_type()?); self.eat_sym(","); }
            self.expect_sym(">")?;
        }
        let optional = self.eat_sym("?");
        Ok(TypeExpr { name, args, optional, is_fn: false, line, col })
    }

    pub(crate) fn parse_block(&mut self) -> PResult<Vec<Stmt>> {
        self.expect_sym("{")?;
        let mut stmts = Vec::new();
        while !self.at_sym("}") { stmts.push(self.parse_stmt()?); }
        self.expect_sym("}")?;
        Ok(stmts)
    }

    pub(crate) fn parse_stmt(&mut self) -> PResult<Stmt> {
        if self.eat_ident("val") || self.eat_ident("var") {
            let (name, _, _) = self.expect_ident()?;
            let ann = if self.eat_sym(":") { Some(self.parse_type()?) } else { None };
            self.expect_sym("=")?;
            let e = self.parse_expr()?;
            self.eat_sym(";");
            return Ok(Stmt::Val(name, ann, e));
        }
        if self.eat_ident("return") {
            if self.at_sym("}") { return Ok(Stmt::Return(None)); }
            let e = self.parse_expr()?;
            self.eat_sym(";");
            return Ok(Stmt::Return(Some(e)));
        }
        if self.eat_ident("if") {
            self.expect_sym("(")?;
            let cond = self.parse_expr()?;
            self.expect_sym(")")?;
            let then = self.parse_block()?;
            let els = if self.eat_ident("else") {
                if self.at_ident("if") { vec![self.parse_stmt()?] } else { self.parse_block()? }
            } else { vec![] };
            return Ok(Stmt::If { cond, then, els });
        }
        if self.eat_ident("while") {
            self.expect_sym("(")?;
            let cond = self.parse_expr()?;
            self.expect_sym(")")?;
            let body = self.parse_block()?;
            return Ok(Stmt::While { cond, body });
        }
        if self.at_ident("spawn") {
            let t = self.bump();
            let call = self.parse_expr()?;
            let target = if self.eat_sym("->") { Some(self.parse_expr()?) } else { None };
            self.eat_sym(";");
            return Ok(Stmt::Spawn { call, target, line: t.line, col: t.col });
        }
        if self.at_ident("arena") {
            let t = self.bump();
            // Optional arena name: `arena scratch { ... }`.
            let name = if matches!(self.cur().tok, Tok::Ident(_)) {
                Some(self.expect_ident()?.0)
            } else { None };
            let body = self.parse_block()?;
            return Ok(Stmt::Arena { name, body, line: t.line, col: t.col });
        }
        if self.at_ident("parallel") {
            let t = self.bump();
            let body = self.parse_block()?;
            return Ok(Stmt::Parallel { body, line: t.line, col: t.col });
        }
        if self.at_ident("withTimeout") {
            let t = self.bump();
            self.expect_sym("(")?;
            let ms = self.parse_expr()?;
            self.expect_sym(")")?;
            let body = self.parse_block()?;
            return Ok(Stmt::WithTimeout { ms, body, line: t.line, col: t.col });
        }
        let e = self.parse_expr()?;
        if self.eat_sym("=") {
            let v = self.parse_expr()?;
            self.eat_sym(";");
            return Ok(Stmt::Assign(e, v));
        }
        self.eat_sym(";");
        Ok(Stmt::Expr(e))
    }

    pub(crate) fn parse_ui(&mut self) -> PResult<UiNode> {
        let (kind, line, col) = self.expect_ident()?;
        let mut args = Vec::new();
        if self.eat_sym("(") {
            while !self.at_sym(")") {
                // named arg lookahead: Ident '='
                let save = self.pos;
                let named = if let Tok::Ident(n) = &self.cur().tok {
                    let n = n.clone();
                    self.bump();
                    if self.eat_sym("=") { Some(n) } else { self.pos = save; None }
                } else { None };
                let expr = self.parse_expr()?;
                args.push(Arg { name: named, expr });
                self.eat_sym(",");
            }
            self.expect_sym(")")?;
        }
        let mut children = Vec::new();
        let mut handler = Vec::new();
        if self.at_sym("{") {
            match kind.as_str() {
                // Canvas children are draw commands (rect/circle/line/
                // drawText), compiled to a native display list (0.7.0).
                "column" | "row" | "flow" | "list" | "canvas" | "engineView" | "scene" | "background" | "layer" | "sheet" | "dialog" => {
                    self.expect_sym("{")?;
                    while !self.at_sym("}") { children.push(self.parse_ui()?); }
                    self.expect_sym("}")?;
                }
                _ => { handler = self.parse_block()?; }
            }
        }
        Ok(UiNode { kind, args, children, handler, line, col })
    }

    pub(crate) fn parse_expr(&mut self) -> PResult<Expr> { self.parse_or() }

    pub(crate) fn parse_or(&mut self) -> PResult<Expr> {
        let mut e = self.parse_and()?;
        while self.eat_sym("||") { let r = self.parse_and()?; e = Expr::Binary(Box::new(e), "||".into(), Box::new(r)); }
        Ok(e)
    }
    pub(crate) fn parse_and(&mut self) -> PResult<Expr> {
        let mut e = self.parse_cmp()?;
        while self.eat_sym("&&") { let r = self.parse_cmp()?; e = Expr::Binary(Box::new(e), "&&".into(), Box::new(r)); }
        Ok(e)
    }
    pub(crate) fn parse_cmp(&mut self) -> PResult<Expr> {
        let mut e = self.parse_add()?;
        loop {
            let op = ["==", "!=", "<=", ">=", "<", ">"].iter().find(|op| self.at_sym(op)).map(|s| s.to_string());
            match op { Some(op) => { self.bump(); let r = self.parse_add()?; e = Expr::Binary(Box::new(e), op, Box::new(r)); } None => break }
        }
        Ok(e)
    }
    pub(crate) fn parse_add(&mut self) -> PResult<Expr> {
        let mut e = self.parse_mul()?;
        loop {
            if self.eat_sym("+") { let r = self.parse_mul()?; e = Expr::Binary(Box::new(e), "+".into(), Box::new(r)); }
            else if self.eat_sym("-") { let r = self.parse_mul()?; e = Expr::Binary(Box::new(e), "-".into(), Box::new(r)); }
            else { break; }
        }
        Ok(e)
    }
    pub(crate) fn parse_mul(&mut self) -> PResult<Expr> {
        let mut e = self.parse_unary()?;
        loop {
            if self.eat_sym("*") { let r = self.parse_unary()?; e = Expr::Binary(Box::new(e), "*".into(), Box::new(r)); }
            else if self.eat_sym("/") { let r = self.parse_unary()?; e = Expr::Binary(Box::new(e), "/".into(), Box::new(r)); }
            else if self.eat_sym("%") { let r = self.parse_unary()?; e = Expr::Binary(Box::new(e), "%".into(), Box::new(r)); }
            else { break; }
        }
        Ok(e)
    }
    pub(crate) fn parse_unary(&mut self) -> PResult<Expr> {
        if self.eat_sym("!") { return Ok(Expr::Unary("!".into(), Box::new(self.parse_unary()?))); }
        if self.eat_sym("-") { return Ok(Expr::Unary("-".into(), Box::new(self.parse_unary()?))); }
        self.parse_postfix()
    }
    pub(crate) fn parse_postfix(&mut self) -> PResult<Expr> {
        let mut e = self.parse_primary()?;
        loop {
            if self.at_sym(".") {
                // dp literal: 48.dp
                let save = self.pos;
                self.bump();
                if self.at_ident("dp") {
                    self.bump();
                    let v = match e { Expr::Int(n) => n as f64, Expr::Float(f) => f, _ => {
                        return Err(Diag::new("E0001", ".dp is only allowed on a number literal", self.cur().line, self.cur().col, "write a size like 48.dp"));
                    } };
                    e = Expr::Dp(v);
                } else if let Tok::Ident(field) = &self.cur().tok {
                    let f = field.clone(); self.bump();
                    e = Expr::Field(Box::new(e), f);
                } else {
                    self.pos = save;
                    break;
                }
            } else if self.at_sym("[") {
                self.bump();
                let idx = self.parse_expr()?;
                self.expect_sym("]")?;
                e = Expr::Index(Box::new(e), Box::new(idx));
            } else if self.at_sym("?") {
                // Phase 4.2 Result/Option propagation: expr?
                self.bump();
                e = Expr::Unary("?".into(), Box::new(e));
            } else if self.at_sym("(") {
                let (line, col) = (self.cur().line, self.cur().col);
                self.bump();
                let mut args = Vec::new();
                while !self.at_sym(")") {
                    let save = self.pos;
                    let named = if let Tok::Ident(n) = &self.cur().tok {
                        let n = n.clone(); self.bump();
                        if self.eat_sym("=") { Some(n) } else { self.pos = save; None }
                    } else { None };
                    args.push(Arg { name: named, expr: self.parse_expr()? });
                    self.eat_sym(",");
                }
                self.expect_sym(")")?;
                e = Expr::Call(Box::new(e), args, line, col);
            } else { break; }
        }
        Ok(e)
    }
    pub(crate) fn parse_primary(&mut self) -> PResult<Expr> {
        let t = self.cur().clone();
        match t.tok {
            Tok::Int(n) => { self.bump(); Ok(Expr::Int(n)) }
            Tok::Float(f) => { self.bump(); Ok(Expr::Float(f)) }
            Tok::Str(s) => { self.bump(); Ok(Expr::Str(s)) }
            Tok::Ident(name) => {
                if name == "true" { self.bump(); return Ok(Expr::Bool(true)); }
                if name == "false" { self.bump(); return Ok(Expr::Bool(false)); }
                if name == "when" {
                    self.bump();
                    self.expect_sym("(")?;
                    let subject = self.parse_expr()?;
                    self.expect_sym(")")?;
                    self.expect_sym("{")?;
                    let mut branches = Vec::new();
                    let mut has_else = false;
                    while !self.at_sym("}") {
                        let (variant, l, c) = self.expect_ident()?;
                        if variant == "else" { has_else = true; }
                        self.expect_sym("->")?;
                        let body = if self.at_sym("{") { self.parse_block()? } else { vec![self.parse_stmt()?] };
                        branches.push((variant, body, l, c));
                        self.eat_sym(",");
                    }
                    self.expect_sym("}")?;
                    return Ok(Expr::When { subject: Box::new(subject), branches, has_else });
                }
                self.bump();
                Ok(Expr::Ident(name, t.line, t.col))
            }
            Tok::Sym(ref s) if s == "(" => {
                self.bump();
                let e = self.parse_expr()?;
                self.expect_sym(")")?;
                Ok(e)
            }
            Tok::Sym(ref s) if s == "[" => {
                self.bump();
                let mut items = Vec::new();
                while !self.at_sym("]") { items.push(self.parse_expr()?); self.eat_sym(","); }
                self.expect_sym("]")?;
                Ok(Expr::List(items))
            }
            _ => Err(self.err("expected an expression", "write a value, name, or call here")),
        }
    }
}

pub(crate) fn describe(t: &Tok) -> String {
    match t {
        Tok::Ident(s) => format!("'{}'", s),
        Tok::Int(n) => format!("'{}'", n),
        Tok::Float(f) => format!("'{}'", f),
        Tok::Str(_) => "a string".into(),
        Tok::Sym(s) => format!("'{}'", s),
        Tok::Eof => "end of file".into(),
    }
}
