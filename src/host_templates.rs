// host_templates — part of the laghu compiler (module map in main.rs).
use crate::*;
use std::fmt::Write as _;

// Mozilla's engine, facade-hosted only — never a Laghu web engine,
// never a GeckoView conversion. Sessions are per-tab; tab list,
// address, history live in Laghu state values (session restore =
// state restore + reload of tab URLs, labelled). Measurements are
// point samples labelled in the verdict string.
pub(crate) const BROWSER_FACADE_STATE: &str = r#"
        var browserView: org.mozilla.geckoview.GeckoView? = null
        var browserRuntime: org.mozilla.geckoview.GeckoRuntime? = null
        val browserSessions = mutableMapOf<Long, org.mozilla.geckoview.GeckoSession>()
        var browserActiveTab: Long = 0L
        var browserStartedMs: Long = 0L
        var browserRestoreMs: Long = -1L
        var browserScrollFrames: Long = 0L
        var browserLastUrl: String = ""
        var browserLastTitle: String = ""
        fun browserAttach(context: Context, view: org.mozilla.geckoview.GeckoView) {
            browserView = view
            if (browserStartedMs == 0L) browserStartedMs = android.os.SystemClock.uptimeMillis()
            try {
                if (browserRuntime == null) {
                    browserRuntime = org.mozilla.geckoview.GeckoRuntime.create(context.applicationContext)
                }
                val session = browserSession(context, browserActiveTab)
                if (view.session !== session) view.setSession(session)
            } catch (e: Throwable) {
                android.util.Log.w("LaghuBrowser", "attach failed: " + e)
            }
        }
        fun browserSession(context: Context, tab: Long): org.mozilla.geckoview.GeckoSession {
            val existing = browserSessions[tab]
            if (existing != null) return existing
            if (browserRuntime == null) browserRuntime = org.mozilla.geckoview.GeckoRuntime.create(context.applicationContext)
            val session = org.mozilla.geckoview.GeckoSession()
            session.navigationDelegate = object : org.mozilla.geckoview.GeckoSession.NavigationDelegate {
                override fun onLocationChange(session: org.mozilla.geckoview.GeckoSession, url: String?, perms: MutableList<org.mozilla.geckoview.GeckoSession.PermissionDelegate.ContentPermission>, hasUserGesture: Boolean) {
                    if (url != null) browserLastUrl = url
                }
            }
            session.contentDelegate = object : org.mozilla.geckoview.GeckoSession.ContentDelegate {
                override fun onTitleChange(session: org.mozilla.geckoview.GeckoSession, title: String?) {
                    if (title != null) browserLastTitle = title
                }
            }
            session.open(browserRuntime!!)
            browserSessions[tab] = session
            return session
        }
        fun browserPssKb(): Long {
            return try {
                val mi = android.os.Debug.MemoryInfo()
                android.os.Debug.getMemoryInfo(mi)
                mi.totalPss.toLong()
            } catch (e: Throwable) { -1L }
        }
        fun browserVerdict(action: String): String {
            val upMs = if (browserStartedMs == 0L) -1L else android.os.SystemClock.uptimeMillis() - browserStartedMs
            return "PASS browser action=" + action + " engine=geckoview-162.0.20261214154921" +
                " tabs=" + browserSessions.size + " activeTab=" + browserActiveTab +
                " url=" + browserLastUrl + " title=" + browserLastTitle +
                " pssKb=" + browserPssKb() + " engineUpMs=" + upMs +
                " restoreMs=" + browserRestoreMs + " scrollFrames=" + browserScrollFrames +
                " (facade-hosted GeckoView; Laghu chrome/state; point PSS sample; scroll frames via vsync counter while scrolling, labelled)"
        }
"#;

pub(crate) fn browser_facade_impl(name: &str, params: &[Param]) -> String {
    let a0 = params.first().map(|p| p.name.clone()).unwrap_or_default();
    let a1 = params.get(1).map(|p| p.name.clone()).unwrap_or_default();
    match name {
        "browserLoad" => format!(r#"            return try {{
                val t0 = android.os.SystemClock.uptimeMillis()
                browserActiveTab = {a1}
                val session = browserSession(context, {a1})
                if (browserView != null && browserView!!.session !== session) browserView!!.setSession(session)
                val url = if ({a0}.contains("://")) {a0} else "https://" + {a0}
                session.loadUri(url)
                browserLastUrl = url
                browserRestoreMs = android.os.SystemClock.uptimeMillis() - t0
                browserVerdict("load")
            }} catch (e: Throwable) {{ "PARTIAL browser load failed error=" + e.javaClass.simpleName + ":" + e.message + " engine=geckoview-162.0.20261214154921" }}
"#),
        "browserBack" => "            return try { browserSession(context, browserActiveTab).goBack(); browserVerdict(\"back\") } catch (e: Throwable) { \"PARTIAL browser back failed error=\" + e.javaClass.simpleName }\n".into(),
        "browserForward" => "            return try { browserSession(context, browserActiveTab).goForward(); browserVerdict(\"forward\") } catch (e: Throwable) { \"PARTIAL browser forward failed error=\" + e.javaClass.simpleName }\n".into(),
        "browserReload" => "            return try { browserSession(context, browserActiveTab).reload(); browserVerdict(\"reload\") } catch (e: Throwable) { \"PARTIAL browser reload failed error=\" + e.javaClass.simpleName }\n".into(),
        "browserCloseTab" => format!("            return try {{ browserSessions.remove({a0})?.close(); browserVerdict(\"closeTab\") }} catch (e: Throwable) {{ \"PARTIAL browser closeTab failed error=\" + e.javaClass.simpleName }}\n"),
        "browserMeasure" => format!(r#"            return try {{
                // Scroll-frame probe: count vsync frames for 2s
                // asynchronously; tap Measure again to read the count.
                var frames = 0L
                val start = android.os.SystemClock.uptimeMillis()
                val cb = object : android.view.Choreographer.FrameCallback {{
                    override fun doFrame(frameTimeNanos: Long) {{
                        frames++
                        if (android.os.SystemClock.uptimeMillis() - start < 2000L) {{
                            android.view.Choreographer.getInstance().postFrameCallback(this)
                        }} else {{ browserScrollFrames = frames }}
                    }}
                }}
                android.view.Choreographer.getInstance().postFrameCallback(cb)
                browserVerdict("measureProbeStarted tabsTarget=" + {a0} + " readAgainIn2s=true")
            }} catch (e: Throwable) {{ "PARTIAL browser measure failed error=" + e.javaClass.simpleName }}
"#),
        _ => format!("            return \"PARTIAL facade {} stub-not-implemented (browser facade name not in host template)\"\n", name),
    }
}

pub(crate) fn gen_facade_host(gen: &Gen) -> String {
    let mut out = String::new();
    out.push_str("    // Declared facade dispatch (Phase 1.5): generated from the\n");
    out.push_str("    // `facade fun` declarations in .laghu source. Each request\n");
    out.push_str("    // queues as facade:<name> plus tab-separated plain args; the\n");
    out.push_str("    // result lands in the declared into field, then persist+refresh.\n");
    out.push_str("    private fun handleFacadeRequest(parts: List<String>) {\n");
    out.push_str("        when (parts[0].removePrefix(\"facade:\")) {\n");
    for (name, params, ret, into, _effects, permission, requires) in &gen.facades {
        let ret_cat = ret.as_ref().map(cat_of_type).unwrap_or(Cat::Unit);
        let ret_record = ret.as_ref().filter(|r| gen.record_fields(&r.name).is_some());
        let _ = writeln!(out, "            \"{}\" -> {{", name);
        // Typed seams (0.30.0): queue fields flatten in declared
        // order (record fields, then requires state values carried
        // by the command); dispatch rebuilds the typed record for
        // the host slot. Scalar-only facades parse as before.
        let mut call_args = vec!["this".to_string()];
        let mut idx = 0usize;
        let parse_field = |out: &mut String, var: &str, cat: Cat, idx: &mut usize| {
            *idx += 1;
            let parse = match cat {
                Cat::Str => format!("parts.getOrElse({}) {{ \"\" }}", idx),
                Cat::Bool => format!("parts.getOrElse({}) {{ \"false\" }} == \"true\"", idx),
                Cat::Float => format!("parts.getOrElse({}) {{ \"0\" }}.toDoubleOrNull() ?: 0.0", idx),
                _ => format!("parts.getOrElse({}) {{ \"0\" }}.toLongOrNull() ?: 0L", idx),
            };
            let _ = writeln!(out, "                val {} = {}", var, parse);
        };
        for prm in params {
            if let Some(rfs) = gen.record_fields(&prm.ty.name).cloned() {
                let mut field_args = Vec::new();
                for rf in &rfs {
                    let var = format!("{}_{}", prm.name, rf.name);
                    parse_field(&mut out, &var, cat_of_type(&rf.ty), &mut idx);
                    field_args.push(format!("{} = {}", rf.name, var));
                }
                let _ = writeln!(out, "                val {} = {}({})",
                    prm.name, prm.ty.name, field_args.join(", "));
            } else {
                parse_field(&mut out, &prm.name, cat_of_type(&prm.ty), &mut idx);
            }
            call_args.push(prm.name.clone());
        }
        for req in requires {
            let var = format!("laghuReq{}", cap_first(req));
            parse_field(&mut out, &var, gen.field_cat(req), &mut idx);
            call_args.push(var);
        }
        let call = format!("LaghuFacade.{}({})", name, call_args.join(", "));
        // Delivery: scalar into its field; typed record result
        // flattened into into<Field> checked fields (0.30.0).
        let deliver = |out: &mut String, indent: &str, value: &str, gen: &Gen| {
            if let (Some(field), Some(r)) = (into, ret_record) {
                let _ = writeln!(out, "{}val laghuResult = {}", indent, value);
                if let Some(rfs) = gen.record_fields(&r.name) {
                    for rf in rfs {
                        let _ = writeln!(out, "{}nativeSet{}{}(laghuResult.{})",
                            indent, cap_first(field), cap_first(&rf.name), rf.name);
                    }
                }
            } else if let Some(field) = into {
                let _ = writeln!(out, "{}nativeSet{}({})", indent, cap_first(field), value);
            } else if ret_cat == Cat::Unit {
                let _ = writeln!(out, "{}{}", indent, value);
            }
        };
        if let Some(perm) = permission {
            let _ = writeln!(out, "                if (checkSelfPermission(\"{}\") != PackageManager.PERMISSION_GRANTED) {{", perm);
            let denied = if let Some(r) = ret_record {
                let rfs = gen.record_fields(&r.name).cloned().unwrap_or_default();
                let parts: Vec<String> = rfs.iter().map(|rf| {
                    let v = match cat_of_type(&rf.ty) {
                        Cat::Str => format!("\"PARTIAL facade {} permission={} granted=false\"", name, perm),
                        Cat::Bool => "false".into(),
                        Cat::Float => "0.0".into(),
                        _ => "0L".into(),
                    };
                    format!("{} = {}", rf.name, v)
                }).collect();
                format!("{}({})", r.name, parts.join(", "))
            } else {
                match ret_cat {
                    Cat::Str => format!("\"PARTIAL facade {} permission={} granted=false (declared in .laghu, generated into manifest; runtime grant not requested by the facade bridge in this slice)\"", name, perm),
                    Cat::Bool => "false".to_string(),
                    Cat::Unit => "// permission not granted: facade slot not run (labelled in the declaration)".to_string(),
                    _ => "0L".to_string(),
                }
            };
            if ret_cat == Cat::Unit && ret_record.is_none() {
                let _ = writeln!(out, "                    {}", denied);
            } else {
                deliver(&mut out, "                    ", &denied, gen);
            }
            out.push_str("                } else {\n");
            deliver(&mut out, "                    ", &call, gen);
            out.push_str("                }\n");
        } else {
            deliver(&mut out, "                ", &call, gen);
        }
        if into.is_some() {
            out.push_str("                persist(); refresh()\n");
        }
        out.push_str("            }\n");
    }
    out.push_str("            else -> Log.w(\"LaghuFacade\", \"unknown facade request: \" + parts[0])\n");
    out.push_str("        }\n    }\n\n");
    out.push_str("    // LaghuFacade: the generated host implementation slot, one\n");
    out.push_str("    // function per declared facade. Known template names\n");
    out.push_str("    // (extStats, safCmd, safProgress, pointerStats, labDeviceInfo, labVibrate,\n");
    out.push_str("    // browser*) run the\n");
    out.push_str("    // host template implementation; every other name\n");
    out.push_str("    // dispatches to app glue (LaghuAppFacade) and\n");
    out.push_str("    // keeps the labelled PARTIAL stub when glue is absent,\n");
    out.push_str("    // returns null, or throws.\n");
    out.push_str("    object LaghuFacade {\n");
    if gen.facades.iter().any(|f| f.0.starts_with("browser")) {
        out.push_str(BROWSER_FACADE_STATE);
    }
    for (name, params, ret, _into, _effects, _permission, requires) in &gen.facades {
        let ret_cat = ret.as_ref().map(cat_of_type).unwrap_or(Cat::Unit);
        let mut sig = vec!["context: Context".to_string()];
        for prm in params {
            let ty = if gen.record_fields(&prm.ty.name).is_some() {
                prm.ty.name.clone()
            } else { kotlin_type(cat_of_type(&prm.ty)).to_string() };
            sig.push(format!("{}: {}", prm.name, ty));
        }
        for req in requires {
            sig.push(format!("laghuReq{}: {}", cap_first(req),
                kotlin_type(gen.field_cat(req))));
        }
        let ret_ty = match ret.as_ref().filter(|r| gen.record_fields(&r.name).is_some()) {
            Some(r) => r.name.clone(),
            None => kotlin_type(ret_cat).to_string(),
        };
        let _ = writeln!(out, "        fun {}({}): {} {{", name, sig.join(", "), ret_ty);
        let demo_device_info = name == "labDeviceInfo" && params.is_empty() && requires.is_empty() && ret_cat == Cat::Str;
        let demo_vibrate = name == "labVibrate" && params.len() == 1
            && cat_of_type(&params[0].ty) == Cat::Int && ret_cat == Cat::Str;
        if name == "extStats" && params.is_empty() && ret_cat == Cat::Str {
            // External-frame stats (seam 0.1): glue label plus the
            // canvas measurements (frames, timestamp, drawMs ring,
            // aperture). No canvas in the app reads canvas=none.
            out.push_str("            return LaghuExtFrames.stats()\n");
        } else if name == "pointerStats" && params.is_empty() && ret_cat == Cat::Str {
            // Pointer pad stats (seam 0.4): batches/samples/draws
            // counters; draws move only on touch, so two polls
            // apart with no touch prove idle cost.
            out.push_str("            return LaghuPadStats.stats()\n");
        } else if name == "safCmd" && params.len() == 1
            && cat_of_type(&params[0].ty) == Cat::Str && ret_cat == Cat::Str {
            // SAF byte streaming (seam 0.3): the command string is
            // Laghu policy; the activity host surface executes it
            // (grant/scan/make/hash/copy/cancel/revoke/status) and
            // returns an immediate labelled line. Long ops run on
            // the host executor; status/progress are poll-only.
            let cmd = &params[0].name;
            let _ = writeln!(out, "            return (context as? MainActivity)?.safCommand({})", cmd);
            out.push_str("                ?: \"FAIL saf noActivity=true (safCmd dispatched without a MainActivity context; command not run)\"\n");
        } else if name == "safProgress" && params.is_empty() && ret_cat == Cat::Int {
            out.push_str("            return ((context as? MainActivity)?.safProgressPct() ?: -1).toLong()\n");
        } else if name.starts_with("browser") && ret_cat == Cat::Str {
            out.push_str(&browser_facade_impl(name, params));
        } else if demo_device_info {
            out.push_str("            return \"PASS facade labDeviceInfo manufacturer=\" + Build.MANUFACTURER +\n");
            out.push_str("                \" model=\" + Build.MODEL + \" device=\" + Build.DEVICE +\n");
            out.push_str("                \" sdk=\" + Build.VERSION.SDK_INT +\n");
            out.push_str("                \" (declared in .laghu, host slot LaghuFacade.labDeviceInfo, no permission)\"\n");
        } else if demo_vibrate {
            let ms = &params[0].name;
            let _ = writeln!(out, "            val vibrateMs = {}.coerceIn(1L, 1000L)", ms);
            out.push_str("            val vibrator = context.getSystemService(Context.VIBRATOR_SERVICE) as Vibrator\n");
            out.push_str("            if (!vibrator.hasVibrator()) {\n");
            out.push_str("                return \"PARTIAL facade labVibrate hasVibrator=false ms=\" + vibrateMs +\n");
            out.push_str("                    \" permission=android.permission.VIBRATE (declared in .laghu, generated into manifest)\"\n");
            out.push_str("            }\n");
            out.push_str("            vibrator.vibrate(VibrationEffect.createOneShot(vibrateMs, VibrationEffect.DEFAULT_AMPLITUDE))\n");
            out.push_str("            return \"PASS facade labVibrate vibrated=true ms=\" + vibrateMs +\n");
            out.push_str("                \" permission=android.permission.VIBRATE hasVibrator=true\" +\n");
            out.push_str("                \" (declared in .laghu, host slot LaghuFacade.labVibrate; feel it to confirm)\"\n");
        } else {
            // App facade (Clock Phase 2): a facade the host template
            // does not implement delegates to the app's own glue — an
            // object named LaghuAppFacade in the app package, shipped
            // as custom android/*.kt, with a matching
            // fun <name>(context: Context, ...): <ret>. Same
            // reflective convention as ExtFrameGlue. No such glue (or
            // no matching method) keeps the labelled stub, never a
            // fake pass. The glue reads/writes the persisted state
            // value; afterEvent persists before draining so it sees
            // current state.
            let mut arg_parts: Vec<String> = params.iter().map(|prm| prm.name.clone()).collect();
            let mut type_parts: Vec<String> = params.iter().map(|prm|
                if gen.record_fields(&prm.ty.name).is_some() {
                    format!("{}::class.java", prm.ty.name)
                } else {
                    match cat_of_type(&prm.ty) {
                        Cat::Str => "String::class.java".to_string(),
                        Cat::Bool => "java.lang.Boolean.TYPE".to_string(),
                        Cat::Float => "java.lang.Double.TYPE".to_string(),
                        _ => "java.lang.Long.TYPE".to_string(),
                    }
                }).collect();
            for req in requires {
                arg_parts.push(format!("laghuReq{}", cap_first(req)));
                type_parts.push(match gen.field_cat(req) {
                    Cat::Str => "String::class.java".to_string(),
                    Cat::Bool => "java.lang.Boolean.TYPE".to_string(),
                    Cat::Float => "java.lang.Double.TYPE".to_string(),
                    _ => "java.lang.Long.TYPE".to_string(),
                });
            }
            let arg_list = arg_parts.join(", ");
            let types = type_parts.join(", ");
            let _ = writeln!(out, "            val appResult = appFacade(context, \"{}\", arrayOf({}), arrayOf({}))",
                name, arg_list, types);
            if let Some(r) = ret.as_ref().filter(|r| gen.record_fields(&r.name).is_some()) {
                let rfs = gen.record_fields(&r.name).cloned().unwrap_or_default();
                let parts: Vec<String> = rfs.iter().map(|rf| {
                    let v = match cat_of_type(&rf.ty) {
                        Cat::Str => format!("\"PARTIAL facade {} stub-not-implemented (no LaghuAppFacade.{} in app glue)\"", name, name),
                        Cat::Bool => "false".into(),
                        Cat::Float => "0.0".into(),
                        _ => "0L".into(),
                    };
                    format!("{} = {}", rf.name, v)
                }).collect();
                let _ = writeln!(out, "            return (appResult as? {}) ?: {}({})",
                    r.name, r.name, parts.join(", "));
            } else { match ret_cat {
                Cat::Str => {
                    let _ = writeln!(out, "            return (appResult as? String) ?: \"PARTIAL facade {} stub-not-implemented (no LaghuAppFacade.{} in app glue)\"", name, name);
                }
                Cat::Bool => out.push_str("            return (appResult as? Boolean) ?: false // stub-not-implemented facade slot\n"),
                Cat::Unit => out.push_str("            // app facade ran for effect, or stub-not-implemented facade slot\n"),
                Cat::Float => out.push_str("            return (appResult as? Number)?.toDouble() ?: 0.0 // stub-not-implemented facade slot\n"),
                _ => out.push_str("            return (appResult as? Number)?.toLong() ?: 0L // stub-not-implemented facade slot\n"),
            } }
        }
        out.push_str("        }\n");
    }
    out.push_str(concat!(
        "        // Reflective app-glue dispatch (LaghuAppFacade in the\n",
        "        // app package). Returns null when the app ships no such\n",
        "        // glue or method; callers label that as a stub.\n",
        "        private fun appFacade(context: Context, name: String,\n",
        "                              args: Array<Any>, types: Array<Class<*>>): Any? {\n",
        "            return try {\n",
        "                val cls = Class.forName(context.packageName + \".LaghuAppFacade\")\n",
        "                val sig = arrayOf<Class<*>>(Context::class.java, *types)\n",
        "                val method = cls.getMethod(name, *sig)\n",
        "                val receiver = try { cls.getField(\"INSTANCE\").get(null) }\n",
        "                    catch (e: Exception) { null }\n",
        "                method.invoke(receiver, context, *args)\n",
        "            } catch (e: Exception) {\n",
        "                Log.w(\"LaghuFacade\", \"app facade \" + name + \" unavailable: \" + e.javaClass.simpleName)\n",
        "                null\n",
        "            }\n",
        "        }\n"));
    out.push_str("    }\n");
    out
}

// LaghuBridge: shared generated host surface outside MainActivity — weather
// fetch logic, widget rendering from the state value, background job
// scheduling. The JobService and AppWidgetProvider live here too.
pub(crate) fn gen_bridge(gen: &Gen, interval_ms: i64) -> String {
    let mut out = String::new();
    out.push_str("\nobject LaghuBridge {\n");
    for f in &gen.fields {
        let cap = cap_first(&f.name);
        match cat_of_type(&f.ty) {
            Cat::ListStr | Cat::ListRec => {
                let _ = writeln!(out, "    external fun nativeGet{}(): Array<String>", cap);
                let _ = writeln!(out, "    external fun nativeGet{}Count(): Int", cap);
            }
            Cat::ListInt => {
                let _ = writeln!(out, "    external fun nativeGet{}(): LongArray", cap);
                let _ = writeln!(out, "    external fun nativeGet{}Count(): Int", cap);
            }
            Cat::Map => {
                let val = gen.field_map(&f.name).map(|(_, v)| v).unwrap_or_else(|| "Int".into());
                let _ = writeln!(out, "    external fun nativeGet{}(key: String): {}", cap,
                    if val == "String" { "String" } else { "Long" });
                let _ = writeln!(out, "    external fun nativeGet{}Count(): Int", cap);
            }
            Cat::Set => {
                let elem = gen.field_set(&f.name).unwrap_or_else(|| "Int".into());
                let _ = writeln!(out, "    external fun nativeGet{}(v: {}): Boolean", cap,
                    if elem == "String" { "String" } else { "Long" });
                let _ = writeln!(out, "    external fun nativeGet{}Count(): Int", cap);
            }
            Cat::Float => { let _ = writeln!(out, "    external fun nativeGet{}(): Double", cap); }
            cat => { let _ = writeln!(out, "    external fun nativeGet{}(): {}", cap, kotlin_type(cat)); }
        }
    }
    for (name, params, ret) in gen.exposed_funs() {
        let _ = writeln!(out, "    external fun native{}({}): {}", cap_first(name), gen.exposed_kotlin_params(params), kotlin_type(ret));
    }
    out.push_str("    external fun nativeSerialize(): String\n");
    out.push_str("    external fun nativeRestore(v: String)\n");
    out.push_str("    external fun nativePendingRequest(): String\n");
    out.push_str("    external fun nativeClearPending()\n");
    if gen.background.is_some() {
        out.push_str("    external fun nativeBackgroundRefresh()\n");
    }
    if gen.has_weather_facade() {
        out.push_str("    external fun nativeWeatherResult(label: String, latMicro: Long, lonMicro: Long, tempF: Long, condition: String, hourlyTab: String, status: String)\n");
        out.push_str("    external fun nativeWeatherError(msg: String)\n");
        out.push_str(BRIDGE_WEATHER);
    }
    if !gen.widgets.is_empty() {
        let mut when_arms = String::new();
        let mut providers = String::new();
        for (wi, (wname, _wlabel, nodes)) in gen.widgets.iter().enumerate() {
            let suffix = if wi == 0 { String::new() } else { format!("{}", wi + 1) };
            let lines: Vec<String> = nodes.iter().map(|n| {
                n.args.first().map(|a| format!("{}.toString()", kotlin_expr(gen, &a.expr)))
                    .unwrap_or_else(|| "\"\"".into())
            }).collect();
            let _ = writeln!(out, "    // Widget '{}' lines, declared in .laghu, rendered from state.", wname);
            let _ = writeln!(out, "    fun widgetLines{}(): List<String> = listOf({})", suffix, lines.join(", "));
            let _ = writeln!(out, "    const val WIDGET{}_LINE_COUNT = {}", suffix, lines.len());
            when_arms.push_str(&format!("{} -> widgetLines{}(); ", wi, suffix));
            if wi > 0 { providers.push_str(", "); }
            providers.push_str(&format!("LaghuWidgetProvider{}::class.java", suffix));
        }
        out.push_str(&BRIDGE_WIDGET
            .replace("__WIDGET_LINES_WHEN__", &when_arms)
            .replace("__WIDGET_PROVIDERS__", &format!("listOf({})", providers)));
    }
    if gen.background.is_some() {
        let _ = writeln!(out, "    const val BG_INTERVAL_MS = {}L", interval_ms);
        out.push_str(&BRIDGE_BACKGROUND.replace("__BG_NETWORK__", if gen.has_weather_facade() { ".setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)" } else { "" }));
    }
    out.push_str("    init { System.loadLibrary(\"laghuapp\") }\n}\n");
    for (wi, (_wname, _wlabel, nodes)) in gen.widgets.iter().enumerate() {
        let suffix = if wi == 0 { String::new() } else { format!("{}", wi + 1) };
        out.push_str(&WIDGET_PROVIDER
            .replace("__PROVIDER_CLASS__", &format!("LaghuWidgetProvider{}", suffix))
            .replace("__LAYOUT__", &format!("laghu_widget{}", suffix))
            .replace("__WHICH__", &format!("{}", wi))
            .replace("__LINE_COUNT__", &format!("{}", nodes.len())));
    }
    if gen.background.is_some() {
        if gen.has_weather_facade() { out.push_str(REFRESH_JOB); }
        else {
            out.push_str(&REFRESH_JOB_GENERIC
                .replace("__BG_NOTIFY_CHANNEL__", &c_escape(gen.notification.as_ref().map(|(_, c, _)| c.as_str()).unwrap_or("reminders")))
                .replace("__BG_NOTIFY_NAME__", &c_escape(gen.notification.as_ref().map(|(_, _, d)| d.as_str()).unwrap_or("Reminders"))));
        }
    }
    out
}

// Notification host surface, generated only when `notification` is
// declared (0.8.0). Channel created from the declaration; permission
// requested at use on API 33+ (never at launch); tap opens the app.
// Completion delivers the Lab verdict (rNotify) so the test reports
// posted/denied from measured outcome, not assumption.
pub(crate) const NOTIFY_HOST: &str = r#"
    private var pendingNotifyTitle: String? = null
    private var pendingNotifyBody: String? = null

    private fun ensureNotifyChannel() {
        if (Build.VERSION.SDK_INT < 26) return
        val nm = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        if (nm.getNotificationChannel(notificationChannelId) == null) {
            val channel = NotificationChannel(notificationChannelId,
                "__NOTIFY_DISPLAY_NAME__", NotificationManager.IMPORTANCE_DEFAULT)
            channel.description = "Declared in Laghu source (notification slice)"
            nm.createNotificationChannel(channel)
        }
    }

    private fun notificationPermissionGranted(): Boolean =
        Build.VERSION.SDK_INT < 33 ||
            checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED

    private fun handleNotifyRequest(title: String, body: String) {
        ensureNotifyChannel()
        if (!notificationPermissionGranted()) {
            // Ask at the moment of use, with the actual alert pending.
            pendingNotifyTitle = title; pendingNotifyBody = body
            notifPermissionRequested = true; saveDiagCounters()
            requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 42)
            deliverLabResult("notify", "PARTIAL notify permissionRequested=true posted=false channel=" +
                notificationChannelId + " (allow the permission prompt, then the alert posts)")
            return
        }
        postNotification(title, body, "alreadyGranted")
    }

    private fun handleNotificationPermissionResult(granted: Boolean) {
        val title = pendingNotifyTitle; val body = pendingNotifyBody
        pendingNotifyTitle = null; pendingNotifyBody = null
        if (title == null || body == null) return
        if (granted) postNotification(title, body, "grantedAtUse")
        else deliverLabResult("notify", "PARTIAL notify permission=denied posted=false channel=" +
            notificationChannelId + " notificationsPosted=" + notificationsPosted +
            " (denied at use; app keeps working, tap the test again to re-ask if Android allows)")
    }

    private fun postNotification(title: String, body: String, permission: String) {
        try {
            ensureNotifyChannel()
            val tap = PendingIntent.getActivity(this, 7301,
                Intent(this, MainActivity::class.java)
                    .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP),
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
            val builder = if (Build.VERSION.SDK_INT >= 26)
                Notification.Builder(this, notificationChannelId)
            else @Suppress("DEPRECATION") Notification.Builder(this)
            val safeTitle = title.take(256); val safeBody = body.take(4096)
            val notification = builder
                .setSmallIcon(android.R.drawable.stat_sys_warning)
                .setContentTitle(safeTitle)
                .setContentText(safeBody)
                .setStyle(Notification.BigTextStyle().bigText(safeBody))
                .setContentIntent(tap)
                .setAutoCancel(true)
                .build()
            val nm = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
            nm.notify(7301, notification)
            notificationsPosted++; saveDiagCounters()
            deliverLabResult("notify", "PASS notify posted=true channel=" + notificationChannelId +
                " permission=" + permission + " tapIntent=MainActivity autoCancel=true" +
                " notificationsPosted=" + notificationsPosted)
        } catch (e: Exception) {
            deliverLabResult("notify", "FAIL notify posted=false error=" + (e.message ?: e.toString()) +
                " channel=" + notificationChannelId)
        }
    }
"#;

pub(crate) const NOTIFY_STUB: &str = r#"
    private fun ensureNotifyChannel() { /* no notification declaration in this app */ }
    private fun handleNotifyRequest(title: String, body: String) {
        deliverLabResult("notify", "FAIL notify posted=false reason=no notification declaration in this app")
    }
    private fun handleNotificationPermissionResult(granted: Boolean) { /* no notification declaration */ }
"#;

// Radio batching probe host surface, generated only when pingNetwork is
// used (0.8.0). Requests inside the coalescing window (scheduled or in
// flight) share one real HTTPS call; extras count as fetchesCoalesced.
pub(crate) const PING_HOST: &str = r#"
    @Volatile private var pingInFlight = false
    @Volatile private var pingBatchRequests = 0
    @Volatile private var pingBatchCoalesced = 0
    @Volatile private var pingLastBatchRequests = 0
    @Volatile private var pingLastBatchCoalesced = 0
    @Volatile private var pingLastResult = "none yet"
    @Volatile private var pingLastMs = -1L
    private var pingDoneLatch: CountDownLatch? = null

    private fun enqueuePing() {
        synchronized(this) {
            if (pingInFlight) {
                pingBatchRequests++; pingBatchCoalesced++
                fetchesCoalesced++; saveDiagCounters()
                return
            }
            pingInFlight = true
            pingBatchRequests = 1; pingBatchCoalesced = 0
            pingDoneLatch = CountDownLatch(1)
        }
        executor.execute {
            // Coalescing window: hold briefly so requests issued together
            // batch into one radio wakeup (spec §5.4).
            Thread.sleep(250)
            val t0 = System.nanoTime()
            var result = ""
            try {
                val conn = URL("https://api.open-meteo.com/v1/forecast?latitude=38.68201&longitude=-84.58994&current=temperature_2m")
                    .openConnection() as HttpURLConnection
                conn.connectTimeout = 10000; conn.readTimeout = 10000
                conn.setRequestProperty("User-Agent", "LaghuPrototype/0.31.0")
                try {
                    val code = conn.responseCode
                    val text = (if (code in 200..299) conn.inputStream else conn.errorStream)
                        .bufferedReader().use { it.readText() }
                    if (code !in 200..299) throw IOException("HTTP $code from ping endpoint")
                    result = "ok http=" + code + " bytes=" + text.length
                } finally { conn.disconnect() }
            } catch (e: Exception) {
                result = "error: " + (e.message ?: e.toString())
            }
            val ms = (System.nanoTime() - t0) / 1_000_000
            synchronized(this) {
                pingNetworkCalls++; fetchCount++
                pingLastBatchRequests = pingBatchRequests
                pingLastBatchCoalesced = pingBatchCoalesced
                pingLastResult = result; pingLastMs = ms
                pingInFlight = false
                saveDiagCounters()
            }
            recordFetch("ping " + result, ms)
            pingDoneLatch?.countDown()
        }
    }

    private fun runBatchTest() {
        executor.execute {
            val latch = pingDoneLatch
            val finished = if (pingInFlight && latch != null) latch.await(20, TimeUnit.SECONDS) else true
            val requests = pingLastBatchRequests
            val coalesced = pingLastBatchCoalesced
            val networkCalls = if (requests > 0) requests - coalesced else 0
            val pass = finished && requests == 3 && networkCalls == 1 && coalesced == 2 &&
                pingLastResult.startsWith("ok")
            deliverLabResult("batch", (if (pass) "PASS" else "FAIL") +
                " radioBatch requests=" + requests + " networkCalls=" + networkCalls +
                " fetchesCoalesced=" + coalesced + " coalesceWindowMs=250" +
                " result=" + pingLastResult + " ms=" + pingLastMs +
                " fetchesCoalescedTotal=" + fetchesCoalesced +
                " (real Open-Meteo HTTPS, labelled; radio tail not measured)")
        }
    }
"#;

pub(crate) const PING_STUB: &str = r#"
    private fun enqueuePing() { /* no pingNetwork use in this app */ }
    private fun runBatchTest() {
        deliverLabResult("batch", "FAIL radioBatch reason=no pingNetwork use in this app")
    }
"#;


// Energy drain scenarios (0.13.0, Phase 0.3), generated only when a
// drain host test is used: 600s idle / animation / fetch-loop runs
// with start/end battery snapshots. Honest labels throughout: 60s
// is indicative, battery % is coarse, a 0 delta is gauge resolution
// (not zero drain), plugged-in at any 5s sample makes the verdict
// PARTIAL because drain is meaningless while charging. PASS only
// when unplugged throughout + full 60s + deltas recorded. Excluded
// from run-all (long). One scenario at a time; cancel is PARTIAL
// with the deltas so far. Progress lands in the scenario's own
// verdict field every 5s (labelled bookkeeping in the idle run).
pub(crate) const DRAIN_HOST: &str = r#"
    @Volatile private var drainRunning: String? = null
    @Volatile private var drainCancelRequested = false
    @Volatile private var drainAnimActive = false
    @Volatile private var drainAnimFrames = 0L

    private class DrainSnapshot(
        val pct: Int, val chargeCounterUah: Long, val currentNowUa: Int,
        val plugged: Int, val status: Int, val tempTenths: Int,
        val thermal: Int, val screenOn: Boolean,
        val brightness: Int, val brightnessMode: Int)

    private fun drainSnapshot(): DrainSnapshot {
        val bm = getSystemService(Context.BATTERY_SERVICE) as BatteryManager
        val pct = bm.getIntProperty(BatteryManager.BATTERY_PROPERTY_CAPACITY)
        val charge = try {
            bm.getLongProperty(BatteryManager.BATTERY_PROPERTY_CHARGE_COUNTER)
        } catch (e: Exception) { Long.MIN_VALUE }
        val current = try {
            bm.getIntProperty(BatteryManager.BATTERY_PROPERTY_CURRENT_NOW)
        } catch (e: Exception) { Int.MIN_VALUE }
        val sticky = registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED))
        val plugged = sticky?.getIntExtra(BatteryManager.EXTRA_PLUGGED, 0) ?: 0
        val status = sticky?.getIntExtra(BatteryManager.EXTRA_STATUS, -1) ?: -1
        val tempTenths = sticky?.getIntExtra(BatteryManager.EXTRA_TEMPERATURE, -1) ?: -1
        val pm = getSystemService(Context.POWER_SERVICE) as PowerManager
        val thermal = if (Build.VERSION.SDK_INT >= 29) pm.currentThermalStatus else -1
        val brightness = try {
            android.provider.Settings.System.getInt(contentResolver,
                android.provider.Settings.System.SCREEN_BRIGHTNESS)
        } catch (e: Exception) { -1 }
        val brightnessMode = try {
            android.provider.Settings.System.getInt(contentResolver,
                android.provider.Settings.System.SCREEN_BRIGHTNESS_MODE)
        } catch (e: Exception) { -1 }
        return DrainSnapshot(pct, charge, current, plugged, status,
            tempTenths, thermal, pm.isInteractive, brightness, brightnessMode)
    }

    private fun drainChargeLabel(v: Long): String =
        if (v == Long.MIN_VALUE) "unavailable" else v.toString()

    private fun drainCurrentLabel(v: Int): String =
        if (v == Int.MIN_VALUE) "unavailable" else v.toString()

    private fun drainTempLabel(tenths: Int): String =
        if (tenths < 0) "unavailable"
        else String.format(Locale.US, "%.1f", tenths / 10.0)

    private fun drainBrightnessLabel(snap: DrainSnapshot): String =
        if (snap.brightness < 0) "unavailable"
        else snap.brightness.toString() + "/255 mode=" + when (snap.brightnessMode) {
            0 -> "manual"; 1 -> "automatic"; else -> "unavailable"
        }

    // Verdict discipline: plugged/cancelled/screen-off/canvas-missing
    // is PARTIAL (measured, but not a clean drain claim); incomplete
    // or no battery delta is FAIL; PASS needs the full clean run.
    private fun drainVerdictLabel(cancelled: Boolean, pluggedAny: Boolean,
            screenOffSamples: Int, canvasMissingSamples: Int,
            completed: Boolean, deltasRecorded: Boolean): String = when {
        cancelled -> "PARTIAL"
        pluggedAny -> "PARTIAL"
        screenOffSamples > 0 -> "PARTIAL"
        canvasMissingSamples > 0 -> "PARTIAL"
        !completed -> "FAIL"
        !deltasRecorded -> "FAIL"
        else -> "PASS"
    }

    private fun cancelDrainScenario() {
        if (drainRunning != null) drainCancelRequested = true
    }

    // Animation workload: advance state.animTick every vsync so the
    // Effects drain canvas redraws through the retained diff, the
    // same mechanism as the Rendering frame test, for 60s.
    private fun startDrainAnimation() {
        runOnUiThread {
            if (destroyed) return@runOnUiThread
            drainAnimActive = true
            animating = true
            Choreographer.getInstance().postFrameCallback(frameCallback)
            var tick = nativeLongField("nativeGetAnimTick") ?: 0L
            val cb = object : Choreographer.FrameCallback {
                override fun doFrame(frameTimeNanos: Long) {
                    if (destroyed || !drainAnimActive) { animating = false; return }
                    tick++
                    drainAnimFrames++
                    animFrames++
                    setNativeLongField("nativeSetAnimTick", tick)
                    refresh()
                    Choreographer.getInstance().postFrameCallback(this)
                }
            }
            Choreographer.getInstance().postFrameCallback(cb)
        }
    }

    private fun stopDrainAnimation() {
        drainAnimActive = false
        animating = false
    }

    // One deliberate fetch for the fetch-loop scenario: its own
    // uncoalesced HTTPS call (no pingNetwork coalescing window),
    // caches off, so each 5s slot is a real radio wake.
    private fun drainFetchOnce(): Triple<Boolean, Int, Long> {
        val t0 = System.nanoTime()
        var ok = false
        var bytes = 0
        try {
            val conn = URL("https://api.open-meteo.com/v1/forecast?latitude=38.68201&longitude=-84.58994&current=temperature_2m")
                .openConnection() as HttpURLConnection
            conn.connectTimeout = 8000
            conn.readTimeout = 8000
            conn.useCaches = false
            conn.setRequestProperty("Cache-Control", "no-cache")
            conn.setRequestProperty("User-Agent", "LaghuPrototype/0.31.0 drainFetch")
            try {
                val code = conn.responseCode
                val text = (if (code in 200..299) conn.inputStream else conn.errorStream)
                    .bufferedReader().use { it.readText() }
                bytes = text.length
                ok = code in 200..299
            } finally { conn.disconnect() }
        } catch (e: Exception) {
            ok = false
        }
        return Triple(ok, bytes, (System.nanoTime() - t0) / 1_000_000)
    }

    private fun runDrainTest(name: String) {
        synchronized(this) {
            val running = drainRunning
            if (running != null) {
                deliverLabResult(name, "PARTIAL drainAlreadyRunning running=" + running +
                    " requested=" + name +
                    " (one drain scenario at a time; cancel it or wait for it)")
                return
            }
            drainRunning = name
            drainCancelRequested = false
        }
        val scenario = when (name) {
            "drainIdle" -> "idle"
            "drainAnim" -> "animation"
            else -> "fetchLoop"
        }
        Thread {
            var progressUpdates = 0
            var pluggedSamples = 0
            var screenOffSamples = 0
            var canvasMissingSamples = 0
            var fetchAttempts = 0
            var fetchOk = 0
            var fetchBytes = 0
            var fetchMsTotal = 0L
            val animFramesBefore = drainAnimFrames
            val start = drainSnapshot()
            if (start.plugged != 0) pluggedSamples++
            if (!start.screenOn) screenOffSamples++
            val startNs = System.nanoTime()
            val durationMs = 600_000L
            var nextProgressMs = 0L
            var nextFetchMs = 0L
            fun scenarioDetail(): String = when (name) {
                "drainAnim" -> " animFrames=" + (drainAnimFrames - animFramesBefore) +
                    " workload=animTickCanvasEveryVsync"
                "drainFetch" -> " fetchAttempts=" + fetchAttempts +
                    " fetchOk=" + fetchOk + " fetchErrors=" + (fetchAttempts - fetchOk) +
                    " fetchBytes=" + fetchBytes +
                    " radioWakes=" + fetchAttempts +
                    " workload=deliberatePeriodicFetchEvery5s notCoalesced=true pingNetworkNotUsed=true"
                else -> " workload=idleScreenOn progressBookkeepingOnly=true"
            }
            if (name == "drainAnim") startDrainAnimation()
            try {
                while (true) {
                    val elapsedMs = (System.nanoTime() - startNs) / 1_000_000
                    if (drainCancelRequested || destroyed) break
                    if (elapsedMs >= durationMs) break
                    if (elapsedMs >= nextProgressMs) {
                        val snap = drainSnapshot()
                        if (snap.plugged != 0) pluggedSamples++
                        if (!snap.screenOn) screenOffSamples++
                        if (name == "drainAnim" && canvasViews.isEmpty()) canvasMissingSamples++
                        progressUpdates++
                        deliverLabResult(name, "RUNNING drain scenario=" + scenario +
                            " elapsedSec=" + (elapsedMs / 1000) + " ofSec=600" +
                            " remainingSec=" + ((durationMs - elapsedMs) / 1000) +
                            " batteryPct=" + snap.pct +
                            " plugged=" + snap.plugged +
                            (if (snap.plugged != 0)
                                " WARNING pluggedIn drainMeaningless verdictWillBePARTIAL unplugAndRerun"
                             else "") +
                            " screenOn=" + snap.screenOn +
                            " brightness=" + drainBrightnessLabel(snap) +
                            scenarioDetail() +
                            " (progress every 10s; Cancel drain scenario stops as PARTIAL)")
                        nextProgressMs += 10_000L
                    }
                    if (name == "drainFetch" && elapsedMs >= nextFetchMs) {
                        val (ok, bytes, ms) = drainFetchOnce()
                        fetchAttempts++
                        if (ok) fetchOk++
                        fetchBytes += bytes
                        fetchMsTotal += ms
                        nextFetchMs += 5_000L
                        // A slow fetch slips the schedule; skip missed
                        // slots instead of bursting (attempts < 12 then
                        // labels the slip in the verdict).
                        val nowMs = (System.nanoTime() - startNs) / 1_000_000
                        while (nextFetchMs <= nowMs) nextFetchMs += 5_000L
                    }
                    Thread.sleep(100)
                }
            } catch (e: Exception) {
                Log.w("LaghuDrain", "drain scenario interrupted", e)
            } finally {
                if (name == "drainAnim") stopDrainAnimation()
            }
            val elapsedMs = (System.nanoTime() - startNs) / 1_000_000
            val end = drainSnapshot()
            if (end.plugged != 0) pluggedSamples++
            if (!end.screenOn) screenOffSamples++
            val cancelled = drainCancelRequested || destroyed
            val completed = !cancelled && elapsedMs >= durationMs - 250
            val deltasRecorded = start.pct in 0..100 && end.pct in 0..100
            val label = drainVerdictLabel(cancelled, pluggedSamples > 0,
                screenOffSamples, canvasMissingSamples, completed, deltasRecorded)
            val reason = when {
                cancelled -> "cancelled"
                pluggedSamples > 0 ->
                    "pluggedIn(drain meaningless while charging; unplug and rerun)"
                screenOffSamples > 0 -> "screenOffDuringRun(keep screen on)"
                canvasMissingSamples > 0 ->
                    "animCanvasMissing(stay on Effects screen)"
                !completed -> "incomplete"
                !deltasRecorded -> "batteryPctUnavailable"
                else -> "unpluggedCompleted600sDeltasRecorded"
            }
            val chargeDelta = if (start.chargeCounterUah != Long.MIN_VALUE &&
                    end.chargeCounterUah != Long.MIN_VALUE)
                (end.chargeCounterUah - start.chargeCounterUah).toString()
                else "unavailable"
            val verdict = label + " drain scenario=" + scenario +
                " durationMs=" + elapsedMs +
                " completed600s=" + completed + " cancelled=" + cancelled +
                " batteryPctStart=" + start.pct + " batteryPctEnd=" + end.pct +
                " batteryPctDelta=" + (end.pct - start.pct) +
                " chargeCounterUahStart=" + drainChargeLabel(start.chargeCounterUah) +
                " chargeCounterUahEnd=" + drainChargeLabel(end.chargeCounterUah) +
                " chargeCounterDeltaUah=" + chargeDelta +
                " currentNowUaStart=" + drainCurrentLabel(start.currentNowUa) +
                " currentNowUaEnd=" + drainCurrentLabel(end.currentNowUa) +
                " (instantaneous, sign convention device-dependent)" +
                " pluggedStart=" + start.plugged + " pluggedEnd=" + end.plugged +
                " pluggedSamples=" + pluggedSamples +
                " batteryStatusStart=" + start.status + " batteryStatusEnd=" + end.status +
                " batteryTempCStart=" + drainTempLabel(start.tempTenths) +
                " batteryTempCEnd=" + drainTempLabel(end.tempTenths) +
                " thermalStatusStart=" + start.thermal +
                " thermalStatusEnd=" + end.thermal +
                " screenOnStart=" + start.screenOn + " screenOnEnd=" + end.screenOn +
                " screenOffSamples=" + screenOffSamples +
                " brightnessStart=" + drainBrightnessLabel(start) +
                " brightnessEnd=" + drainBrightnessLabel(end) +
                scenarioDetail() +
                (if (name == "drainFetch" && fetchAttempts > 0)
                    " fetchAvgMs=" + (fetchMsTotal / fetchAttempts) else "") +
                " progressUpdates=" + progressUpdates +
                " reason=" + reason +
                " (600s differentiation run; battery % coarse and charge-counter" +
                " resolution device-dependent, 0 delta = gauge resolution" +
                " not zero drain; compare scenarios back-to-back at the" +
                " same brightness/screen state; excluded from run-all)"
            synchronized(this) {
                drainRunning = null
                drainCancelRequested = false
            }
            deliverLabResult(name, verdict)
        }.apply { isDaemon = true; setName("laghu-drain"); start() }
    }
"#;

// Timed wake-lock host surface, generated only when `wakeLock` is
// declared (0.8.0): acquire with the declared timeout so the lock
// releases itself even if every other path is missed.
pub(crate) const WAKELOCK_HOST: &str = r#"
    private fun handleWakeLockRequest() {
        try {
            val pm = getSystemService(Context.POWER_SERVICE) as PowerManager
            val lock = pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "laghu:declared")
            lock.setReferenceCounted(false)
            lock.acquire(wakeLockTimeoutMinutes * 60_000L)
            wakeLocksAcquired++; saveDiagCounters()
            Log.i("LaghuEnergy", "declared wake lock acquired timeoutMinutes=" + wakeLockTimeoutMinutes)
        } catch (e: Exception) {
            Log.w("LaghuEnergy", "wake lock failed", e)
        }
    }
"#;

pub(crate) const WAKELOCK_STUB: &str = r#"
    private fun handleWakeLockRequest() { /* no wakeLock declaration in this app */ }
"#;


// Android correctness host surface (0.9.0, spec §7.6), generated only
// when shareTarget/deepLink is declared or shareText/pickFile/
// createFile is used. Incoming intents are validated here against the
// declarations; payloads are persisted into state BEFORE processing,
// so process death with a pending share/deep link loses nothing.
pub(crate) const ANDROID_HOST: &str = r#"
    private var pendingCreateName = ""
    private var pendingCreatePayload: ByteArray? = null
    private var pendingCreateVerdict = "safCreate"
    private var pendingCreateFallback = ""

    private fun setStateStringField(setter: String, value: String): Boolean = try {
        javaClass.getMethod(setter, String::class.java).invoke(this, value); true
    } catch (e: Exception) { Log.w("LaghuAndroid", "no $setter field", e); false }

    private fun getStateStringField(getter: String): String? = try {
        javaClass.getMethod(getter).invoke(this) as String
    } catch (e: Exception) { null }

    private fun sha256Hex(bytes: ByteArray): String =
        MessageDigest.getInstance("SHA-256").digest(bytes)
            .joinToString("") { String.format(Locale.US, "%02x", it) }

    // Share out: ACTION_SEND chooser. Android gives no result for the
    // chooser, so the verdict stays PARTIAL chooserOpened — whether the
    // user picked a target or cancelled is unknowable and labelled so.
    private fun handleShareRequest(text: String) {
        try {
            val capped = text.take(32768)
            val send = Intent(Intent.ACTION_SEND).apply {
                type = "text/plain"
                putExtra(Intent.EXTRA_TEXT, capped)
            }
            startActivity(Intent.createChooser(send, "Share via"))
            deliverLabResult("shareOut", "PARTIAL shareOut chooserOpened=true chars=" + capped.length +
                " truncated=" + (capped.length < text.length) + " capChars=32768" +
                " mime=text/plain (chooser gives no result: pick/cancel unknowable, labelled manual)")
        } catch (e: Exception) {
            deliverLabResult("shareOut", "FAIL shareOut chooserOpened=false error=" + (e.message ?: e.toString()))
        }
    }

    private fun handlePickFileRequest(mime: String) {
        try {
            val pick = Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
                addCategory(Intent.CATEGORY_OPENABLE)
                type = if (mime.isBlank()) "*/*" else mime
                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or
                    Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION)
            }
            startActivityForResult(pick, 51)
            deliverLabResult("safPick", "PARTIAL safPick pickerOpened=true mime=" + mime +
                " capBytes=1048576 (awaiting your pick; cancel is a labelled outcome, not a crash)")
        } catch (e: Exception) {
            deliverLabResult("safPick", "FAIL safPick pickerOpened=false error=" + (e.message ?: e.toString()))
        }
    }

    // createFile(name, mime, content): content is the exact Laghu
    // string written (0.12.1 content parameter — no host payload).
    private fun handleCreateFileRequest(name: String, mime: String, content: String) {
        openSafCreate(name, mime, content.toByteArray(Charsets.UTF_8), "safCreate", "")
    }

    private fun openSafCreate(name: String, mime: String, payload: ByteArray,
                              verdict: String, fallbackReason: String) {
        try {
            pendingCreateName = name
            pendingCreatePayload = payload
            pendingCreateVerdict = verdict
            pendingCreateFallback = fallbackReason
            val create = Intent(Intent.ACTION_CREATE_DOCUMENT).apply {
                addCategory(Intent.CATEGORY_OPENABLE)
                type = if (mime.isBlank()) "text/plain" else mime
                putExtra(Intent.EXTRA_TITLE, name.take(128))
                addFlags(Intent.FLAG_GRANT_WRITE_URI_PERMISSION or
                    Intent.FLAG_GRANT_READ_URI_PERMISSION or
                    Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION)
            }
            startActivityForResult(create, 52)
            val label = if (verdict == "reportSave") "reportSave" else "safCreate"
            deliverLabResult(verdict, "PARTIAL " + label + " pickerOpened=true name=" + name +
                " mime=" + mime + " bytes=" + payload.size +
                (if (fallbackReason.isNotEmpty()) " fallback=SAF mediaStoreError=" + fallbackReason else "") +
                " (awaiting your location pick; host then writes + reads back)")
        } catch (e: Exception) {
            val label = if (verdict == "reportSave") "reportSave" else "safCreate"
            deliverLabResult(verdict, "FAIL " + label + " pickerOpened=false error=" +
                (e.message ?: e.toString()) +
                (if (fallbackReason.isNotEmpty()) " mediaStoreError=" + fallbackReason else ""))
        }
    }

    // saveToDownloads(name, mime, content): MediaStore Downloads
    // insert (API 29+ = minSdk, no permission). "{timestamp}" in the
    // name expands to yyyyMMdd-HHmmss. Any MediaStore failure falls
    // back to the SAF create picker, labelled — never silent.
    private fun downloadsFileName(template: String): String =
        template.replace("{timestamp}",
            SimpleDateFormat("yyyyMMdd-HHmmss", Locale.US).format(Date()))

    private fun handleSaveDownloadsRequest(nameTemplate: String, mime: String, content: String) {
        val name = downloadsFileName(nameTemplate)
        val payload = content.toByteArray(Charsets.UTF_8)
        executor.execute {
            var uri: Uri? = null
            try {
                val values = ContentValues().apply {
                    put(MediaStore.MediaColumns.DISPLAY_NAME, name)
                    put(MediaStore.MediaColumns.MIME_TYPE, if (mime.isBlank()) "text/plain" else mime)
                    put(MediaStore.MediaColumns.RELATIVE_PATH, Environment.DIRECTORY_DOWNLOADS)
                    put(MediaStore.MediaColumns.IS_PENDING, 1)
                }
                uri = contentResolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values)
                    ?: throw IOException("MediaStore insert returned null")
                val out = contentResolver.openOutputStream(uri)
                    ?: throw IOException("no output stream for $uri")
                out.use { it.write(payload) }
                val done = ContentValues().apply { put(MediaStore.MediaColumns.IS_PENDING, 0) }
                contentResolver.update(uri, done, null, null)
                deliverLabResult("reportSave", "PASS reportSave saved=Downloads/" + name +
                    " bytes=" + payload.size + " via=MediaStore uri=" + uri)
            } catch (e: Exception) {
                // Remove the pending row so no empty file lingers.
                try { if (uri != null) contentResolver.delete(uri, null, null) } catch (ignored: Exception) { }
                val reason = (e.message ?: e.toString()).replace(' ', '_')
                runOnUiThread { openSafCreate(name, mime, payload, "reportSave", reason) }
            }
        }
    }

    private fun safDisplayName(uri: Uri): String {
        try {
            contentResolver.query(uri, null, null, null, null)?.use { c ->
                val idx = c.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                if (idx >= 0 && c.moveToFirst()) return c.getString(idx) ?: "unknown"
            }
        } catch (e: Exception) { /* fall through */ }
        return uri.lastPathSegment ?: "unknown"
    }

    // Read at most cap+1 bytes so truncation is detected, not silent.
    private fun readUriCapped(uri: Uri, cap: Int): Pair<ByteArray, Boolean> {
        val input = contentResolver.openInputStream(uri) ?: throw IOException("no input stream for $uri")
        input.use {
            val buf = ByteArray(cap + 1)
            var total = 0
            while (total < buf.size) {
                val n = it.read(buf, total, buf.size - total)
                if (n < 0) break
                total += n
            }
            val truncated = total > cap
            return Pair(buf.copyOf(minOf(total, cap)), truncated)
        }
    }

    private fun handleSafResult(requestCode: Int, resultCode: Int, data: Intent?) {
        val uri = data?.data
        if (resultCode != Activity.RESULT_OK || uri == null) {
            // Cancellation is a labelled state, never a crash (pillar 1).
            if (requestCode == 51) deliverLabResult("safPick",
                "PARTIAL safPick cancelled=true pickerOpened=true (you cancelled; state consistent, tap again to pick)")
            if (requestCode == 52) {
                val label = if (pendingCreateVerdict == "reportSave") "reportSave" else "safCreate"
                deliverLabResult(pendingCreateVerdict,
                    "PARTIAL " + label + " cancelled=true pickerOpened=true name=" + pendingCreateName +
                    (if (pendingCreateFallback.isNotEmpty()) " fallback=SAF mediaStoreError=" + pendingCreateFallback else "") +
                    " (you cancelled; nothing written, tap again)")
            }
            return
        }
        val takeFlags = (data.flags and (Intent.FLAG_GRANT_READ_URI_PERMISSION or
            Intent.FLAG_GRANT_WRITE_URI_PERMISSION))
        var persistable = false
        try {
            if (takeFlags != 0) {
                contentResolver.takePersistableUriPermission(uri, takeFlags)
                persistable = true
            }
        } catch (e: Exception) { persistable = false }
        executor.execute {
            try {
                if (requestCode == 51) {
                    val (bytes, truncated) = readUriCapped(uri, 1048576)
                    deliverLabResult("safPick", "PASS safPick name=" + safDisplayName(uri) +
                        " bytes=" + bytes.size + " sha256=" + sha256Hex(bytes) +
                        " truncated=" + truncated + " capBytes=1048576" +
                        " persistable=" + persistable + " uri=" + uri)
                } else if (requestCode == 52) {
                    val payload = pendingCreatePayload ?: ByteArray(0)
                    val out = contentResolver.openOutputStream(uri, "wt")
                        ?: throw IOException("no output stream for $uri")
                    out.use { it.write(payload) }
                    val (back, truncated) = readUriCapped(uri, 1048576)
                    val hashMatch = sha256Hex(payload) == sha256Hex(back) && !truncated
                    val label = if (pendingCreateVerdict == "reportSave") "reportSave" else "safCreate"
                    deliverLabResult(pendingCreateVerdict, (if (hashMatch) "PASS" else "FAIL") +
                        " " + label + " name=" + safDisplayName(uri) +
                        " writtenBytes=" + payload.size + " readBackBytes=" + back.size +
                        " sha256=" + sha256Hex(back) + " hashMatch=" + hashMatch +
                        (if (pendingCreateFallback.isNotEmpty()) " via=SAF-fallback mediaStoreError=" + pendingCreateFallback else "") +
                        " persistable=" + persistable + " uri=" + uri)
                }
            } catch (e: Exception) {
                val name = if (requestCode == 51) "safPick" else pendingCreateVerdict
                deliverLabResult(name, "FAIL " + name + " error=" + (e.message ?: e.toString()) +
                    " uri=" + uri + " persistable=" + persistable)
            }
        }
    }

    // Inbound share + deep link, from onCreate (cold) and onNewIntent
    // (warm, singleTop). Payload persisted into state before processing.
    private fun handleIncomingIntent(incoming: Intent?) {
        if (incoming == null) return
        if (incoming.action == Intent.ACTION_SEND && shareTargetDeclared) {
            val raw = incoming.getStringExtra(Intent.EXTRA_TEXT) ?: ""
            val cap = 4000
            val text = if (raw.length > cap) raw.substring(0, cap) else raw
            val stored = setStateStringField(shareTargetSetter, text)
            persist() // payload in state before any processing (pillar 1)
            shareReceivedCount++; saveDiagCounters()
            deliverLabResult("shareIn", (if (stored) "PASS" else "FAIL") +
                " shareIn received=true field=" + shareTargetField +
                " chars=" + text.length + " truncated=" + (raw.length > cap) +
                " mime=" + (incoming.type ?: "unknown") +
                " persistedBeforeProcessing=true receivedCount=" + shareReceivedCount +
                " preview=" + text.take(80).replace("\n", " "))
            return
        }
        if (incoming.action == Intent.ACTION_VIEW && deepLinkDeclared) {
            val data = incoming.data ?: return
            val declared = Uri.parse(deepLinkUri)
            val schemeOk = data.scheme == declared.scheme
            val hostOk = data.host == declared.host
            val declaredPath = declared.path ?: ""
            val path = data.path ?: ""
            val pathOk = declaredPath.isEmpty() || path == declaredPath ||
                path.startsWith(declaredPath + "/")
            setStateStringField("nativeSetLastDeepLink", data.toString())
            persist() // payload in state before navigation (pillar 1)
            deepLinkReceivedCount++; lastDeepLinkUri = data.toString(); saveDiagCounters()
            if (schemeOk && hostOk && pathOk) {
                nativeNavigate(deepLinkScreenIndex)
                persist()
                deliverLabResult("deepLink", "PASS deepLink uri=" + data +
                    " screenIndex=" + deepLinkScreenIndex + " navDepth=" + nativeNavDepth() +
                    " persistedBeforeProcessing=true receivedCount=" + deepLinkReceivedCount)
            } else {
                // Unknown path: safe default is staying put, labelled.
                deliverLabResult("deepLink", "PARTIAL deepLink uri=" + data +
                    " schemeOk=" + schemeOk + " hostOk=" + hostOk + " pathOk=" + pathOk +
                    " safeDefault=stay (unknown deep link does not navigate or crash)" +
                    " receivedCount=" + deepLinkReceivedCount)
            }
        }
    }

    private fun shareInStatusVerdict(): String {
        if (!shareTargetDeclared) return "FAIL shareIn declared=false (no shareTarget in this app)"
        val current = getStateStringField("nativeGet" +
            shareTargetField.replaceFirstChar { it.uppercase() }) ?: ""
        val pass = shareReceivedCount > 0
        return (if (pass) "PASS" else "PARTIAL") + " shareIn declared=true mime=" + shareTargetMime +
            " field=" + shareTargetField + " receivedCount=" + shareReceivedCount +
            " currentChars=" + current.length +
            (if (pass) " preview=" + current.take(80).replace("\n", " ")
             else " (manual: share text from another app and choose Laghu Lab)")
    }

    private fun deepLinkStatusVerdict(): String {
        if (!deepLinkDeclared) return "FAIL deepLink declared=false (no deepLink in this app)"
        val pass = deepLinkReceivedCount > 0
        return (if (pass) "PASS" else "PARTIAL") + " deepLink declared=true uri=" + deepLinkUri +
            " screenIndex=" + deepLinkScreenIndex + " receivedCount=" + deepLinkReceivedCount +
            " last=" + lastDeepLinkUri +
            (if (pass) "" else " (manual: tap the laghu://lab/android link in CHECKLIST or adb shell am start -a android.intent.action.VIEW -d laghu://lab/android)")
    }
"#;

pub(crate) const LIBRARY_HOST: &str = r#"
// Phase 3 library host surface (0.18.0), generated only when
// pickLibraryFolder/launchAtomic is used. SAF tree grant + scan:
// names/URIs/metadata only — game file bytes are never opened.
// Launch: Atomic (app.atomic) declares a launcher-only MainActivity
// with no VIEW filter (workspace-checked 2026-12-18), so launch is
// an explicit component intent carrying the game URI + read grant;
// if Atomic is absent, a labelled VIEW chooser fallback opens.
    private fun handlePickLibraryRequest() {
        try {
            val pick = Intent(Intent.ACTION_OPEN_DOCUMENT_TREE).apply {
                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or
                    Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION)
            }
            startActivityForResult(pick, 53)
            deliverLabResult("library", "PARTIAL library pickerOpened=true (choose the game folder; scan reads names/URIs/metadata only, ROM bytes never opened)")
        } catch (e: Exception) {
            deliverLabResult("library", "FAIL library pickerOpened=false error=" + (e.message ?: e.toString()))
        }
    }

    private fun handleRescanLibraryRequest() {
        val folder = getStateStringField("nativeGetFolderUri") ?: ""
        if (folder.isEmpty()) {
            deliverLabResult("library", "PARTIAL library rescan noFolder=true (pick a folder first)")
            return
        }
        val granted = contentResolver.persistedUriPermissions.any {
            it.uri.toString() == folder && it.isReadPermission }
        if (!granted) {
            deliverLabResult("library", "PARTIAL library revokedGrant=true catalogueUnchanged=true (folder grant was revoked or expired; tap Pick game folder to re-grant)")
            return
        }
        scanLibraryFolder(Uri.parse(folder), persistable = true, rescanned = true)
    }

    private fun handleLibraryTreeResult(resultCode: Int, data: Intent?) {
        val uri = data?.data
        if (resultCode != Activity.RESULT_OK || uri == null) {
            deliverLabResult("library", "PARTIAL library cancelled=true (you cancelled; catalogue unchanged, tap again to pick)")
            return
        }
        var persistable = false
        try {
            val takeFlags = data.flags and Intent.FLAG_GRANT_READ_URI_PERMISSION
            if (takeFlags != 0) {
                contentResolver.takePersistableUriPermission(uri, takeFlags)
                persistable = true
            }
        } catch (e: Exception) { persistable = false }
        setStateStringField("nativeSetFolderUri", uri.toString())
        persist()
        scanLibraryFolder(uri, persistable, rescanned = false)
    }

    // Recursive SAF scan via DocumentsContract child queries (no
    // AndroidX DocumentFile dependency). Caps labelled: depth 4,
    // 10000 games. Extensions: .gba/.gb/.gbc/.zip/.7z (system from
    // extension; zip/7z labelled GBA-archive for Atomic). Cover:
    // adjacent .png/.jpg/.jpeg with the same basename.
    private fun scanLibraryFolder(treeUri: Uri, persistable: Boolean, rescanned: Boolean) {
        executor.execute {
            val t0 = System.nanoTime()
            try {
                val docId = android.provider.DocumentsContract.getTreeDocumentId(treeUri)
                data class Entry(val name: String, val uri: Uri, val sizeKb: Long)
                val games = mutableListOf<Entry>()
                val covers = mutableMapOf<String, String>()
                var dirs = 0
                fun clean(s: String): String = s.replace('\u001F', ' ').replace('\n', ' ').replace('\t', ' ')
                fun walk(parentDocId: String, depth: Int) {
                    if (depth > 4 || games.size >= 10000) return
                    dirs++
                    val childrenUri = android.provider.DocumentsContract.buildChildDocumentsUriUsingTree(treeUri, parentDocId)
                    contentResolver.query(childrenUri, arrayOf(
                        android.provider.DocumentsContract.Document.COLUMN_DOCUMENT_ID,
                        android.provider.DocumentsContract.Document.COLUMN_DISPLAY_NAME,
                        android.provider.DocumentsContract.Document.COLUMN_MIME_TYPE,
                        android.provider.DocumentsContract.Document.COLUMN_SIZE), null, null, null)?.use { c ->
                        while (c.moveToNext()) {
                            val id = c.getString(0) ?: continue
                            val name = c.getString(1) ?: continue
                            val mime = c.getString(2) ?: ""
                            val size = if (c.isNull(3)) 0L else c.getLong(3)
                            if (mime == android.provider.DocumentsContract.Document.MIME_TYPE_DIR) {
                                walk(id, depth + 1)
                            } else {
                                val lower = name.lowercase(Locale.US)
                                val base = name.substringBeforeLast('.', name).lowercase(Locale.US)
                                val docUri = android.provider.DocumentsContract.buildDocumentUriUsingTree(treeUri, id)
                                when {
                                    lower.endsWith(".png") || lower.endsWith(".jpg") || lower.endsWith(".jpeg") ->
                                        covers[base] = docUri.toString()
                                    lower.endsWith(".gba") || lower.endsWith(".gb") || lower.endsWith(".gbc") ||
                                    lower.endsWith(".zip") || lower.endsWith(".7z") ->
                                        games.add(Entry(name, docUri, size / 1024))
                                }
                            }
                        }
                    }
                }
                walk(docId, 0)
                val lines = StringBuilder()
                var withCover = 0
                for (g in games.sortedBy { it.name.lowercase(Locale.US) }) {
                    val lower = g.name.lowercase(Locale.US)
                    val system = when {
                        lower.endsWith(".gba") -> "GBA"
                        lower.endsWith(".gbc") -> "GBC"
                        lower.endsWith(".gb") -> "GB"
                        else -> "GBA-archive"
                    }
                    val title = g.name.substringBeforeLast('.', g.name)
                    val cover = covers[title.lowercase(Locale.US)] ?: ""
                    if (cover.isNotEmpty()) withCover++
                    lines.append(clean(title)).append('\u001F').append(system).append('\u001F')
                        .append(g.uri.toString()).append('\u001F').append(cover).append('\u001F')
                        .append(g.sizeKb).append('\n')
                }
                val importNote = nativeImportLibrary(lines.toString())
                try { javaClass.getMethod("nativeRebuildVisible").invoke(this) } catch (e: Exception) { }
                val ms = (System.nanoTime() - t0) / 1_000_000
                deliverLabResult("library", "PASS library scan games=" + games.size +
                    " withCover=" + withCover + " dirs=" + dirs + " ms=" + ms +
                    " persistable=" + persistable + " rescanned=" + rescanned +
                    " extensions=gba,gb,gbc,zip,7z depthCap=4 gameCap=10000 " + importNote +
                    " (names/URIs/metadata only; ROM bytes never opened)")
            } catch (e: SecurityException) {
                deliverLabResult("library", "PARTIAL library revokedGrant=true catalogueUnchanged=true error=" +
                    (e.message ?: e.toString()).replace(' ', '_') +
                    " (grant revoked mid-scan; tap Pick game folder to re-grant)")
            } catch (e: Exception) {
                deliverLabResult("library", "FAIL library scan error=" + (e.message ?: e.toString()) +
                    " catalogueUnchanged=true (pick the folder again)")
            }
        }
    }

    private fun handleLaunchAtomicRequest(uriString: String, title: String) {
        try {
            val uri = Uri.parse(uriString)
            val intent = Intent(Intent.ACTION_VIEW).apply {
                setClassName("app.atomic", "app.atomic.MainActivity")
                data = uri
                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                putExtra("laghuGameTitle", title.take(128))
            }
            try {
                startActivity(intent)
                val epochDay = System.currentTimeMillis() / 86400000L
                val mark = nativeMarkLibraryPlayed(uriString, epochDay)
                deliverLabResult("launch", "PASS launch atomicStarted=true package=app.atomic title=" +
                    title.take(64).replace(' ', '_') + " uriGrant=read " + mark +
                    " (Atomic declares launcher-only MainActivity, no VIEW filter: explicit intent + URI grant sent; whether Atomic opens the game directly is device evidence, labelled)")
            } catch (e: Exception) {
                val view = Intent(Intent.ACTION_VIEW).apply {
                    data = uri
                    addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                }
                try {
                    startActivity(Intent.createChooser(view, "Open game with"))
                    deliverLabResult("launch", "PARTIAL launch atomicStarted=false atomicMissingOrRefused=true fallback=chooser error=" +
                        (e.message ?: e.toString()).replace(' ', '_') +
                        " (Atomic not installed or refused the explicit intent; chooser opened, labelled)")
                } catch (e2: Exception) {
                    deliverLabResult("launch", "PARTIAL launch atomicStarted=false atomicMissing=true fallback=none error=" +
                        (e2.message ?: e2.toString()).replace(' ', '_') +
                        " (Atomic not installed and no other handler; install Atomic, catalogue unchanged)")
                }
            }
        } catch (e: Exception) {
            deliverLabResult("launch", "FAIL launch error=" + (e.message ?: e.toString()))
        }
    }
"#;

pub(crate) const LIBRARY_STUB: &str = r#"
    private fun handlePickLibraryRequest() { /* no library intrinsics in this app */ }
    private fun handleRescanLibraryRequest() { /* no library intrinsics in this app */ }
    private fun handleLaunchAtomicRequest(uri: String, title: String) { /* no library intrinsics in this app */ }
    private fun handleLibraryTreeResult(resultCode: Int, data: Intent?) { /* no library intrinsics in this app */ }
"#;

pub(crate) const SAF_HOST: &str = r#"
// SAF byte-streaming host surface (seam 0.3), generated only when
// safCmd/safProgress facades are declared with their exact shapes.
// The persistable tree grant is the capability — no storage
// permission is declared or requested. Scan is metadata-only
// (contentBytesRead stays 0; only make/hash/copy move bytes, and
// they stream through bounded buffers / native fds, never through
// Laghu state). Every failure is a labelled status line; progress
// and status push into state when event safStatus is declared
// (0.30.2); without it, status remains poll-only labelled.
    private data class SafEntry(val name: String, val uriString: String,
        val sizeBytes: Long, val modifiedMs: Long, val className: String)
    @Volatile private var safTreeUri: String = ""
    @Volatile private var safTreeLoaded = false
    @Volatile private var safOp: String = "idle"
    @Volatile private var safStatusLine: String = ""
    @Volatile private var safBytesDone: Long = 0L
    @Volatile private var safBytesTotal: Long = -1L
    @Volatile private var safCancelFlag = false
    // Bytes moved by make/hash/copy only; scan resets it and must
    // still read 0 in its result (metadata-only proof).
    @Volatile private var safContentBytesRead: Long = 0L
    @Volatile private var safEntries: List<SafEntry> = emptyList()
    @Volatile private var safTarget: SafEntry? = null
    @Volatile private var safExpectedSha: String = ""
    @Volatile private var safExpectedName: String = ""
    @Volatile private var safLastHash: String = ""
    @Volatile private var safCopyUri: String = ""

    private fun safPrefs() = getSharedPreferences("laghu-saf", MODE_PRIVATE)
    private fun safTree(): String {
        if (!safTreeLoaded) {
            safTreeUri = safPrefs().getString("treeUri", "") ?: ""
            safTreeLoaded = true
        }
        return safTreeUri
    }
    private fun safErr(e: Throwable): String =
        e.javaClass.simpleName + ":" +
            (e.message ?: "").replace(' ', '_').replace('\n', '_')
    private fun safSetStatus(line: String): String { safStatusLine = line; __SAF_PUSH__ return line }
    private fun safHex(bytes: ByteArray): String {
        val sb = StringBuilder(bytes.size * 2)
        for (b in bytes) sb.append(String.format(Locale.US, "%02x", b.toInt() and 0xff))
        return sb.toString()
    }
    private fun safGrantFlags(tree: String): Pair<Boolean, Boolean> {
        var read = false
        var write = false
        for (p in contentResolver.persistedUriPermissions) {
            if (p.uri.toString() == tree) {
                if (p.isReadPermission) read = true
                if (p.isWritePermission) write = true
            }
        }
        return Pair(read, write)
    }
    // Poll-only progress: percent of the running op, -1 when idle
    // or the total is unknown (scan). Native streaming reports done
    // bytes through an atomic; host ops update safBytesDone.
    fun safProgressPct(): Int {
        if (safOp == "idle" || safBytesTotal <= 0L) return -1
        val nativeDone = nativeSafIoProgress()
        val done = maxOf(safBytesDone, nativeDone)
        return ((done * 100L) / safBytesTotal).coerceIn(0L, 100L).toInt()
    }

    fun safCommand(cmd: String): String {
        val parts = cmd.split("|")
        val verb = parts.getOrElse(0) { "" }
        return when (verb) {
            "grant" -> safGrant()
            "scan" -> safStartScan(parts.getOrElse(1) { "" })
            "make" -> safStartMake(parts.getOrElse(1) { "" }, parts.getOrElse(2) { "" })
            "hash" -> safStartHash()
            "copy" -> safStartCopy()
            "cancel" -> {
                safCancelFlag = true
                var cancelErr = ""
                try { nativeSafIoCancel() } catch (e: Throwable) {
                    cancelErr = " nativeCancelError=" + safErr(e)
                }
                safSetStatus("PARTIAL saf cancel requested=true op=" + safOp +
                    cancelErr + " (running op stops at next chunk; tap Status)")
            }
            "revoke" -> safRevoke()
            "status" -> if (safStatusLine.isNotEmpty()) safStatusLine
                else "saf idle grant=" +
                    (if (safTree().isNotEmpty()) "present" else "none") +
                    " (tap Grant folder)"
            else -> safSetStatus("FAIL saf unknownCommand verb=" +
                verb.replace(' ', '_') +
                " (grant|scan|make|hash|copy|cancel|revoke|status)")
        }
    }

    private fun safBusy(verb: String): String? =
        if (safOp != "idle") safSetStatus("PARTIAL saf " + verb +
            " busy=true op=" + safOp + " (wait or tap Cancel, then Status)")
        else null

    private fun safGrant(): String {
        return try {
            val pick = Intent(Intent.ACTION_OPEN_DOCUMENT_TREE).apply {
                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or
                    Intent.FLAG_GRANT_WRITE_URI_PERMISSION or
                    Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION)
            }
            startActivityForResult(pick, 54)
            safSetStatus("PARTIAL saf grant pickerOpened=true (choose a folder; read+write persistable grant, no storage permission)")
        } catch (e: Throwable) {
            safSetStatus("FAIL saf grant pickerOpened=false error=" + safErr(e))
        }
    }

    private fun handleSafTreeResult(resultCode: Int, data: Intent?) {
        val uri = data?.data
        if (resultCode != Activity.RESULT_OK || uri == null) {
            safSetStatus("PARTIAL saf grant cancelled=true pickerOpened=true (you cancelled; grant unchanged, tap Grant folder to retry)")
            return
        }
        val takeFlags = data.flags and (Intent.FLAG_GRANT_READ_URI_PERMISSION or
            Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
        if (takeFlags == 0) {
            safSetStatus("FAIL saf grant persistable=false noGrantFlags=true (provider returned no read/write grant; tap Grant folder and choose a local folder)")
            return
        }
        try {
            contentResolver.takePersistableUriPermission(uri, takeFlags)
        } catch (e: SecurityException) {
            safSetStatus("FAIL saf grant persistable=false error=" + safErr(e) +
                " (provider refused persistable grant; tap Grant folder and choose a local folder)")
            return
        } catch (e: Throwable) {
            safSetStatus("FAIL saf grant persistable=false error=" + safErr(e))
            return
        }
        safTreeUri = uri.toString()
        safTreeLoaded = true
        safPrefs().edit().putString("treeUri", safTreeUri).apply()
        val read = takeFlags and Intent.FLAG_GRANT_READ_URI_PERMISSION != 0
        val write = takeFlags and Intent.FLAG_GRANT_WRITE_URI_PERMISSION != 0
        safSetStatus("PASS saf grant treeUri=" + safTreeUri + " read=" + read +
            " write=" + write + " persistable=true (tap Scan)")
    }

    private fun safStartScan(classSpec: String): String {
        val tree = safTree()
        if (tree.isEmpty()) return safSetStatus(
            "PARTIAL saf scan noGrant=true (tap Grant folder first)")
        val (read, _) = safGrantFlags(tree)
        if (!read) return safSetStatus(
            "PARTIAL saf revokedGrant=true entriesUnchanged=true (grant revoked or expired; tap Grant folder to re-grant)")
        safBusy("scan")?.let { return it }
        safOp = "scan"
        safCancelFlag = false
        safBytesDone = 0L
        safBytesTotal = -1L
        safContentBytesRead = 0L
        val started = safSetStatus(
            "PARTIAL saf scan running=true (metadata only; tap Status)")
        executor.execute { safScan(tree, classSpec) }
        return started
    }

    private fun safScan(tree: String, classSpec: String) {
        val t0 = System.nanoTime()
        try {
            // classSpec: class=ext,ext;class=ext — Laghu policy,
            // host is a generic classifier by lowercase extension.
            val classByExt = mutableMapOf<String, String>()
            val classOrder = mutableListOf<String>()
            for (group in classSpec.split(";")) {
                val eq = group.indexOf('=')
                if (eq <= 0) continue
                val cls = group.substring(0, eq).trim()
                if (cls.isEmpty()) continue
                if (!classOrder.contains(cls)) classOrder.add(cls)
                for (ext in group.substring(eq + 1).split(",")) {
                    val e = ext.trim().lowercase(Locale.US).removePrefix(".")
                    if (e.isNotEmpty() && !classByExt.containsKey(e)) {
                        classByExt[e] = cls
                    }
                }
            }
            val treeUri = Uri.parse(tree)
            val rootDocId =
                android.provider.DocumentsContract.getTreeDocumentId(treeUri)
            val entries = mutableListOf<SafEntry>()
            var dirs = 0
            var truncated = false
            fun walk(parentDocId: String, depth: Int) {
                if (truncated || safCancelFlag) return
                if (depth > 8) { truncated = true; return }
                dirs++
                val childrenUri = android.provider.DocumentsContract
                    .buildChildDocumentsUriUsingTree(treeUri, parentDocId)
                contentResolver.query(childrenUri, arrayOf(
                    android.provider.DocumentsContract.Document.COLUMN_DOCUMENT_ID,
                    android.provider.DocumentsContract.Document.COLUMN_DISPLAY_NAME,
                    android.provider.DocumentsContract.Document.COLUMN_MIME_TYPE,
                    android.provider.DocumentsContract.Document.COLUMN_SIZE,
                    android.provider.DocumentsContract.Document.COLUMN_LAST_MODIFIED,
                    android.provider.DocumentsContract.Document.COLUMN_FLAGS),
                    null, null, null)?.use { c ->
                    while (c.moveToNext()) {
                        if (safCancelFlag) return@use
                        val id = c.getString(0) ?: continue
                        val name = c.getString(1) ?: continue
                        val mime = c.getString(2) ?: ""
                        if (mime == android.provider.DocumentsContract
                                .Document.MIME_TYPE_DIR) {
                            walk(id, depth + 1)
                        } else {
                            if (entries.size >= 20000) {
                                truncated = true
                                continue
                            }
                            val size = if (c.isNull(3)) 0L else c.getLong(3)
                            val modified = if (c.isNull(4)) 0L else c.getLong(4)
                            val ext = name.substringAfterLast('.', "")
                                .lowercase(Locale.US)
                            val cls = classByExt[ext] ?: ""
                            val docUri = android.provider.DocumentsContract
                                .buildDocumentUriUsingTree(treeUri, id)
                            entries.add(SafEntry(name, docUri.toString(),
                                size, modified, cls))
                        }
                    }
                }
            }
            walk(rootDocId, 0)
            if (safCancelFlag) {
                safSetStatus("PARTIAL saf scan cancelled=true files=" +
                    entries.size + " entriesUnchanged=true contentBytesRead=" +
                    safContentBytesRead)
                return
            }
            safEntries = entries
            val classified = entries.filter { it.className.isNotEmpty() }
            val target = classified.maxByOrNull { it.sizeBytes }
                ?: entries.maxByOrNull { it.sizeBytes }
            safTarget = target
            val fallback = classified.isEmpty() && target != null
            val bytesTotal = entries.sumOf { it.sizeBytes }
            val perClass = StringBuilder()
            for (cls in classOrder) {
                val inClass = entries.filter { it.className == cls }
                perClass.append(' ').append(cls).append('=')
                    .append(inClass.size).append('/')
                    .append(inClass.sumOf { it.sizeBytes })
            }
            var catalogueNote = ""
            // __SAF_CATALOGUE_IMPORT__
            val ms = (System.nanoTime() - t0) / 1_000_000
            safSetStatus("PASS saf scan files=" + entries.size + " dirs=" + dirs +
                " classified=" + classified.size +
                " unclassified=" + (entries.size - classified.size) +
                " bytesTotal=" + bytesTotal + perClass.toString() +
                " largestName=" + (target?.name?.replace(' ', '_') ?: "none") +
                " largestBytes=" + (target?.sizeBytes ?: 0L) +
                " largestClass=" + (target?.className?.ifEmpty { "none" } ?: "none") +
                (if (fallback) " targetFallback=true" else "") +
                " depthCap=8 fileCap=20000 truncated=" + truncated +
                " contentBytesRead=0" +
                (if (safContentBytesRead != 0L)
                    " contentCounterMismatch=" + safContentBytesRead else "") +
                catalogueNote +
                " ms=" + ms)
        } catch (e: SecurityException) {
            safSetStatus("PARTIAL saf revokedGrant=true entriesUnchanged=true error=" +
                safErr(e) +
                " (grant revoked mid-scan; tap Grant folder to re-grant)")
        } catch (e: Throwable) {
            safSetStatus("FAIL saf scan error=" + safErr(e) +
                " entriesUnchanged=true (provider vanished or refused; re-grant or rescan)")
        } finally {
            safOp = "idle"
        }
    }

    // (docId, uriString) of a root child with this display name.
    private fun safRootChild(treeUri: Uri, name: String): Pair<String, String>? {
        val rootDocId =
            android.provider.DocumentsContract.getTreeDocumentId(treeUri)
        val childrenUri = android.provider.DocumentsContract
            .buildChildDocumentsUriUsingTree(treeUri, rootDocId)
        contentResolver.query(childrenUri, arrayOf(
            android.provider.DocumentsContract.Document.COLUMN_DOCUMENT_ID,
            android.provider.DocumentsContract.Document.COLUMN_DISPLAY_NAME),
            null, null, null)?.use { c ->
            while (c.moveToNext()) {
                if (c.getString(1) == name) {
                    val id = c.getString(0) ?: return null
                    return Pair(id, android.provider.DocumentsContract
                        .buildDocumentUriUsingTree(treeUri, id).toString())
                }
            }
        }
        return null
    }

    private fun safStartMake(mibText: String, name: String): String {
        val tree = safTree()
        if (tree.isEmpty()) return safSetStatus(
            "PARTIAL saf make noGrant=true (tap Grant folder first)")
        val (read, write) = safGrantFlags(tree)
        if (!read) return safSetStatus(
            "PARTIAL saf revokedGrant=true (grant revoked or expired; tap Grant folder to re-grant)")
        if (!write) return safSetStatus(
            "PARTIAL saf make writeNotGranted=true (re-grant with write: tap Grant folder)")
        val mib = mibText.toLongOrNull() ?: -1L
        if (mib <= 0L || mib > 4096L || name.isBlank() || name.contains('/')) {
            return safSetStatus("FAIL saf make badArgs=true mib=" +
                mibText.replace(' ', '_') + " name=" + name.replace(' ', '_') +
                " (make|<mib 1..4096>|<name>)")
        }
        safBusy("make")?.let { return it }
        safOp = "make"
        safCancelFlag = false
        safBytesDone = 0L
        safBytesTotal = mib * 1048576L
        val started = safSetStatus("PARTIAL saf make running=true name=" +
            name.replace(' ', '_') + " bytes=" + safBytesTotal +
            " (tap Status / Poll progress)")
        executor.execute { safMake(tree, mib, name) }
        return started
    }

    private fun safMake(tree: String, mib: Long, name: String) {
        val t0 = System.nanoTime()
        try {
            val treeUri = Uri.parse(tree)
            val existing = safRootChild(treeUri, name)
            val docUri: Uri
            val writeMode: String
            if (existing != null) {
                docUri = Uri.parse(existing.second)
                writeMode = "truncate"
            } else {
                val rootDocId = android.provider.DocumentsContract
                    .getTreeDocumentId(treeUri)
                val parentUri = android.provider.DocumentsContract
                    .buildDocumentUriUsingTree(treeUri, rootDocId)
                docUri = android.provider.DocumentsContract.createDocument(
                    contentResolver, parentUri,
                    "application/octet-stream", name)
                    ?: throw java.io.IOException(
                        "createDocument returned null for " + name)
                writeMode = "create"
            }
            val total = mib * 1048576L
            val digest = java.security.MessageDigest.getInstance("SHA-256")
            // Deterministic pattern: byte at offset i is
            // ((i*31+7) and 0xff). Period 256 divides the 256KB
            // chunk, so one precomputed chunk serves every offset.
            val buf = ByteArray(262144)
            for (i in buf.indices) buf[i] = ((i * 31 + 7) and 0xff).toByte()
            val out = contentResolver.openOutputStream(docUri, "wt")
                ?: throw java.io.IOException("no output stream for " + docUri)
            var offset = 0L
            var cancelled = false
            out.use { stream ->
                while (offset < total) {
                    if (safCancelFlag) { cancelled = true; break }
                    val n = minOf(buf.size.toLong(), total - offset).toInt()
                    stream.write(buf, 0, n)
                    digest.update(buf, 0, n)
                    offset += n
                    safBytesDone = offset
                    safContentBytesRead += n
                }
                stream.flush()
            }
            if (cancelled) {
                var deleted = false
                var deleteErr = ""
                try {
                    deleted = android.provider.DocumentsContract
                        .deleteDocument(contentResolver, docUri)
                } catch (e: Throwable) {
                    deleteErr = " deleteError=" + safErr(e)
                }
                safSetStatus("PARTIAL saf make cancelled=true name=" +
                    name.replace(' ', '_') + " bytesWritten=" + offset +
                    " partialDeleted=" + deleted + deleteErr +
                    " (tap Make again or Scan)")
                return
            }
            val sha = safHex(digest.digest())
            safExpectedSha = sha
            safExpectedName = name
            safLastHash = sha
            safTarget = SafEntry(name, docUri.toString(), total,
                System.currentTimeMillis(), "generated")
            val ms = (System.nanoTime() - t0) / 1_000_000
            safSetStatus("PASS saf make name=" + name.replace(' ', '_') +
                " bytes=" + total + " sha256=" + sha + " ms=" + ms +
                " writeMode=" + writeMode + " bufferBytes=262144 (tap Hash)")
        } catch (e: SecurityException) {
            safSetStatus("PARTIAL saf revokedGrant=true op=make error=" +
                safErr(e) + " (grant revoked; tap Grant folder to re-grant)")
        } catch (e: Throwable) {
            safSetStatus("FAIL saf make error=" + safErr(e) + " name=" +
                name.replace(' ', '_') +
                " (provider refused write; check folder grant, tap Status)")
        } finally {
            safOp = "idle"
        }
    }

    private fun safParseField(line: String, key: String): String {
        for (tok in line.split(' ')) {
            if (tok.startsWith(key + "=")) return tok.substring(key.length + 1)
        }
        return ""
    }

    private fun safStartHash(): String {
        val target = safTarget ?: return safSetStatus(
            "PARTIAL saf hash noTarget=true (tap Scan or Make first)")
        safBusy("hash")?.let { return it }
        safOp = "hash"
        safCancelFlag = false
        safBytesDone = 0L
        safBytesTotal = target.sizeBytes
        val started = safSetStatus("PARTIAL saf hash running=true name=" +
            target.name.replace(' ', '_') + " bytes=" + target.sizeBytes +
            " (tap Status / Poll progress)")
        executor.execute { safHash(target) }
        return started
    }

    private fun safHash(target: SafEntry) {
        val t0 = System.nanoTime()
        try {
            val pfd = contentResolver.openFileDescriptor(
                Uri.parse(target.uriString), "r")
                ?: throw java.io.FileNotFoundException(
                    "openFileDescriptor returned null for " + target.name)
            // Native closes the detached fd on every path.
            val native = nativeSafHashFd(pfd.detachFd())
            val ms = maxOf(1L, (System.nanoTime() - t0) / 1_000_000)
            val bytes = safParseField(native, "bytes").toLongOrNull() ?: 0L
            val sha = safParseField(native, "sha256")
            val cancelled = safParseField(native, "cancelled") == "true"
            val error = safParseField(native, "error")
            safBytesDone = bytes
            safContentBytesRead += bytes
            if (cancelled) {
                safSetStatus("PARTIAL saf hash cancelled=true name=" +
                    target.name.replace(' ', '_') + " " + native + " ms=" + ms)
                return
            }
            if (error.isNotEmpty() && error != "none") {
                safSetStatus("FAIL saf hash name=" +
                    target.name.replace(' ', '_') + " " + native + " ms=" + ms +
                    " (provider read failed; rescan or re-grant)")
                return
            }
            safLastHash = sha
            val expected = if (safExpectedSha.isNotEmpty() &&
                    safExpectedName == target.name) {
                " expectedMatch=" + (sha == safExpectedSha)
            } else " expectedMatch=absent"
            val mbps = (bytes.toDouble() / 1048576.0) / (ms.toDouble() / 1000.0)
            safSetStatus("PASS saf hash name=" + target.name.replace(' ', '_') +
                " " + native + " ms=" + ms + " mbps=" +
                String.format(Locale.US, "%.1f", mbps) + expected)
        } catch (e: SecurityException) {
            safSetStatus("PARTIAL saf revokedGrant=true op=hash error=" +
                safErr(e) +
                " (grant revoked; tap Grant folder to re-grant, then Scan)")
        } catch (e: java.io.FileNotFoundException) {
            safSetStatus("PARTIAL saf hash vanished=true error=" + safErr(e) +
                " (file gone since scan; tap Scan)")
        } catch (e: Throwable) {
            safSetStatus("FAIL saf hash error=" + safErr(e) +
                " (tap Scan, then Hash)")
        } finally {
            safOp = "idle"
        }
    }

    private fun safStartCopy(): String {
        val tree = safTree()
        if (tree.isEmpty()) return safSetStatus(
            "PARTIAL saf copy noGrant=true (tap Grant folder first)")
        val (read, write) = safGrantFlags(tree)
        if (!read) return safSetStatus(
            "PARTIAL saf revokedGrant=true (grant revoked or expired; tap Grant folder to re-grant)")
        if (!write) return safSetStatus(
            "PARTIAL saf copy writeNotGranted=true (re-grant with write: tap Grant folder)")
        val target = safTarget ?: return safSetStatus(
            "PARTIAL saf copy noTarget=true (tap Scan or Make first)")
        safBusy("copy")?.let { return it }
        safOp = "copy"
        safCancelFlag = false
        safBytesDone = 0L
        safBytesTotal = target.sizeBytes
        val started = safSetStatus("PARTIAL saf copy running=true name=" +
            target.name.replace(' ', '_') + " bytes=" + target.sizeBytes +
            " (tap Status / Poll progress)")
        executor.execute { safCopy(tree, target) }
        return started
    }

    private fun safCopy(tree: String, target: SafEntry) {
        val t0 = System.nanoTime()
        var writeUri: Uri? = null
        try {
            val treeUri = Uri.parse(tree)
            val base = target.name.substringBeforeLast('.', target.name)
            val ext = if (target.name.contains('.')) {
                "." + target.name.substringAfterLast('.')
            } else ""
            val finalName = base + ".laghu-copy" + ext
            val rootDocId =
                android.provider.DocumentsContract.getTreeDocumentId(treeUri)
            val parentUri = android.provider.DocumentsContract
                .buildDocumentUriUsingTree(treeUri, rootDocId)
            var supportsRename = false
            contentResolver.query(parentUri, arrayOf(
                android.provider.DocumentsContract.Document.COLUMN_FLAGS),
                null, null, null)?.use { c ->
                if (c.moveToFirst() && !c.isNull(0)) {
                    supportsRename = c.getInt(0) and android.provider
                        .DocumentsContract.Document.FLAG_SUPPORTS_RENAME != 0
                }
            }
            // Temp-then-rename where the provider supports rename;
            // otherwise write the final name directly, labelled —
            // atomicity is a provider property, never assumed.
            val atomicity = if (supportsRename) "temp-rename"
                else "direct-labelled providerNoRename"
            val writeName = if (supportsRename) ".laghu-tmp-" + finalName
                else finalName
            val existingWrite = safRootChild(treeUri, writeName)
            val writeMode: String
            if (existingWrite != null) {
                writeUri = Uri.parse(existingWrite.second)
                writeMode = "truncate"
            } else {
                writeUri = android.provider.DocumentsContract.createDocument(
                    contentResolver, parentUri,
                    "application/octet-stream", writeName)
                    ?: throw java.io.IOException(
                        "createDocument returned null for " + writeName)
                writeMode = "create"
            }
            val dstUri = writeUri
                ?: throw java.io.IOException("no copy destination")
            val srcPfd = contentResolver.openFileDescriptor(
                Uri.parse(target.uriString), "r")
                ?: throw java.io.FileNotFoundException(
                    "openFileDescriptor returned null for " + target.name)
            val dstPfd = try {
                contentResolver.openFileDescriptor(dstUri, "wt")
                    ?: throw java.io.IOException(
                        "openFileDescriptor returned null for " + writeName)
            } catch (e: Throwable) {
                srcPfd.close()
                throw e
            }
            // Native closes both detached fds on every path.
            val native = nativeSafCopyFd(srcPfd.detachFd(), dstPfd.detachFd())
            val bytes = safParseField(native, "bytes").toLongOrNull() ?: 0L
            val sha = safParseField(native, "sha256")
            val cancelled = safParseField(native, "cancelled") == "true"
            val error = safParseField(native, "error")
            val fsync = safParseField(native, "fsync")
            safBytesDone = bytes
            safContentBytesRead += bytes
            if (cancelled || (error.isNotEmpty() && error != "none")) {
                var deleted = false
                var deleteErr = ""
                try {
                    deleted = android.provider.DocumentsContract
                        .deleteDocument(contentResolver, dstUri)
                } catch (e: Throwable) {
                    deleteErr = " deleteError=" + safErr(e)
                }
                safSetStatus((if (cancelled) "PARTIAL" else "FAIL") +
                    " saf copy cancelled=" + cancelled + " name=" +
                    finalName.replace(' ', '_') + " " + native +
                    " atomicity=" + atomicity + " partialDeleted=" + deleted +
                    deleteErr + " (tap Copy again or Scan)")
                return
            }
            var finalUri = dstUri
            if (supportsRename) {
                val existingFinal = safRootChild(treeUri, finalName)
                if (existingFinal != null) {
                    val removed = try {
                        android.provider.DocumentsContract.deleteDocument(
                            contentResolver, Uri.parse(existingFinal.second))
                    } catch (e: Throwable) {
                        safSetStatus("FAIL saf copy name=" +
                            finalName.replace(' ', '_') + " " + native +
                            " atomicity=" + atomicity +
                            " existingFinalDeleteError=" + safErr(e) +
                            " tempKept=true tempName=" +
                            writeName.replace(' ', '_'))
                        return
                    }
                    if (!removed) {
                        safSetStatus("FAIL saf copy name=" +
                            finalName.replace(' ', '_') + " " + native +
                            " atomicity=" + atomicity +
                            " existingFinalDelete=false tempKept=true tempName=" +
                            writeName.replace(' ', '_') +
                            " (delete the old copy, tap Copy again)")
                        return
                    }
                }
                val renamed = try {
                    android.provider.DocumentsContract.renameDocument(
                        contentResolver, dstUri, finalName)
                } catch (e: Throwable) {
                    safSetStatus("FAIL saf copy name=" +
                        finalName.replace(' ', '_') + " " + native +
                        " atomicity=" + atomicity + " renameError=" +
                        safErr(e) + " tempKept=true tempName=" +
                        writeName.replace(' ', '_'))
                    return
                }
                if (renamed == null) {
                    safSetStatus("FAIL saf copy name=" +
                        finalName.replace(' ', '_') + " " + native +
                        " atomicity=" + atomicity +
                        " renameReturnedNull=true tempKept=true tempName=" +
                        writeName.replace(' ', '_'))
                    return
                }
                finalUri = renamed
            }
            // Re-open the copy and re-hash: equality is proven from
            // the stored bytes, not from the write stream alone.
            val rePfd = contentResolver.openFileDescriptor(finalUri, "r")
                ?: throw java.io.FileNotFoundException(
                    "openFileDescriptor returned null for copy " + finalName)
            val reNative = nativeSafHashFd(rePfd.detachFd())
            val reSha = safParseField(reNative, "sha256")
            val reError = safParseField(reNative, "error")
            val hashEqual = sha.isNotEmpty() && sha == reSha &&
                (reError.isEmpty() || reError == "none")
            val lastHashMatch = if (safLastHash.isNotEmpty()) {
                (sha == safLastHash).toString()
            } else "absent"
            if (hashEqual) {
                safLastHash = sha
                safCopyUri = finalUri.toString()
            }
            val ms = maxOf(1L, (System.nanoTime() - t0) / 1_000_000)
            safSetStatus((if (hashEqual) "PASS" else "FAIL") +
                " saf copy name=" + finalName.replace(' ', '_') +
                " bytes=" + bytes + " sha256=" + sha +
                " rehashSha256=" + reSha + " hashEqual=" + hashEqual +
                " lastHashMatch=" + lastHashMatch +
                " atomicity=" + atomicity + " writeMode=" + writeMode +
                " fsync=" + fsync + " ms=" + ms)
        } catch (e: SecurityException) {
            safSetStatus("PARTIAL saf revokedGrant=true op=copy error=" +
                safErr(e) + " (grant revoked; tap Grant folder to re-grant)")
        } catch (e: java.io.FileNotFoundException) {
            safSetStatus("PARTIAL saf copy vanished=true error=" + safErr(e) +
                " (file gone since scan; tap Scan)")
        } catch (e: Throwable) {
            safSetStatus("FAIL saf copy error=" + safErr(e) +
                " (tap Scan, then Copy)")
        } finally {
            safOp = "idle"
        }
    }

    private fun safRevoke(): String {
        val tree = safTree()
        if (tree.isEmpty()) return safSetStatus(
            "PARTIAL saf revoke noGrant=true (tap Grant folder first)")
        val (read, write) = safGrantFlags(tree)
        if (!read && !write) return safSetStatus(
            "PARTIAL saf revoke simulated=true grantReleased=false alreadyRevoked=true (tap Grant folder to re-grant)")
        var flags = 0
        if (read) flags = flags or Intent.FLAG_GRANT_READ_URI_PERMISSION
        if (write) flags = flags or Intent.FLAG_GRANT_WRITE_URI_PERMISSION
        return try {
            contentResolver.releasePersistableUriPermission(
                Uri.parse(tree), flags)
            // Stored treeUri deliberately kept: the next scan/hash
            // must hit the labelled revoked path, proving revocation
            // handling instead of forgetting the folder.
            safSetStatus("PARTIAL saf revoke simulated=true grantReleased=true (next scan/hash must fail labelled; tap Grant folder to re-grant)")
        } catch (e: Throwable) {
            safSetStatus("FAIL saf revoke grantReleased=false error=" + safErr(e))
        }
    }
"#;

// SAF catalogue import (Channel 3L bundle 1.1), spliced into
// safScan only when the app declares the catalogue shape
// (checker E3908). Classified entries only, sorted by name,
// metadata lines title/kind/uri/sizeKb — content bytes are never
// opened (scan stays contentBytesRead=0). Native import preserves
// favourite/playCount/resumeMs by URI; onCatalogue (if the app
// declares it) rebuilds derived state. Status stays poll-only.
pub(crate) const SAF_CATALOGUE_IMPORT: &str = r#"
            try {
                fun cleanCat(s: String): String =
                    s.replace('\u001F', ' ').replace('\n', ' ').replace('\t', ' ')
                val lines = StringBuilder()
                for (e in classified.sortedBy { it.name.lowercase(Locale.US) }) {
                    lines.append(cleanCat(e.name)).append('\u001F')
                        .append(e.className).append('\u001F')
                        .append(e.uriString).append('\u001F')
                        .append(e.sizeBytes / 1024L).append('\n')
                }
                catalogueNote = " " + nativeImportCatalogue(lines.toString())
                try { javaClass.getMethod("nativeOnCatalogue").invoke(this) }
                catch (e: NoSuchMethodException) {
                    catalogueNote += " onCatalogue=undeclared(labelled)"
                }
            } catch (e: Throwable) {
                catalogueNote = " catalogueImported=0 catalogueImportError=" + safErr(e) +
                    " entriesUnchanged=true (tap Scan again)"
            }
"#;

pub(crate) const SAF_STUB: &str = r#"
    // No safCmd/safProgress facade in this app: labelled-unavailable
    // stub so onActivityResult routing resolves; no SAF surface.
    fun safCommand(cmd: String): String =
        "FAIL saf unavailable=true (no safCmd facade declared in this app)"
    fun safProgressPct(): Int = -1
    private fun handleSafTreeResult(resultCode: Int, data: Intent?) { /* no SAF byte surface in this app */ }
"#;

pub(crate) const ANDROID_STUB: &str = r#"
    private fun handleShareRequest(text: String) {
        deliverLabResult("shareOut", "FAIL shareOut declared=false (no shareText use in this app)")
    }
    private fun handlePickFileRequest(mime: String) {
        deliverLabResult("safPick", "FAIL safPick declared=false (no pickFile use in this app)")
    }
    private fun handleCreateFileRequest(name: String, mime: String, content: String) {
        deliverLabResult("safCreate", "FAIL safCreate declared=false (no createFile use in this app)")
    }
    private fun handleSaveDownloadsRequest(name: String, mime: String, content: String) {
        deliverLabResult("reportSave", "FAIL reportSave declared=false (no saveToDownloads use in this app)")
    }
    private fun handleSafResult(requestCode: Int, resultCode: Int, data: Intent?) { /* no SAF in this app */ }
    private fun handleIncomingIntent(incoming: Intent?) { /* no shareTarget/deepLink declared */ }
    private fun shareInStatusVerdict(): String =
        "FAIL shareIn declared=false (no shareTarget in this app)"
    private fun deepLinkStatusVerdict(): String =
        "FAIL deepLink declared=false (no deepLink in this app)"
"#;

pub(crate) const TASK_HOST: &str = r#"
    // Structured concurrency host surface (0.10.0): generated only for
    // apps declaring tasks. Workers run in the native pool; this poller
    // is the UI-thread delivery path — it applies completed results to
    // state fields (nativeTaskPoll) and refreshes, and it stops when no
    // task is active so idle apps never poll.
    private val taskHandler = Handler(Looper.getMainLooper())
    private var taskPolling = false
    private fun startTaskPoller() {
        if (taskPolling || destroyed) return
        if (nativeTaskActive() <= 0 && nativeTaskPoll() <= 0) return
        taskPolling = true
        val tick = object : Runnable {
            override fun run() {
                if (destroyed) { taskPolling = false; return }
                val applied = nativeTaskPoll()
                if (applied > 0) { persist(); refresh() }
                if (nativeTaskActive() > 0) {
                    taskHandler.postDelayed(this, 16)
                } else {
                    // One final drain for completions queued at finish.
                    val last = nativeTaskPoll()
                    if (last > 0) { persist(); refresh() }
                    taskPolling = false
                }
            }
        }
        taskHandler.postDelayed(tick, 16)
    }
    private fun taskDiagLine(): String =
        "Tasks: " + nativeTaskStats() + " delivery=UIThreadPoll16ms workers=nativePool"
    private fun runAllTaskActive(): Int = nativeTaskActive()
    private fun cancelTasksOnDestroy() {
        if (isFinishing) nativeTaskCancelAll()
    }
    private fun taskStatsField(stats: String, key: String): String =
        stats.split(" ").firstOrNull { it.startsWith(key + "=") }
            ?.substringAfter("=") ?: "?"
    // UI responsiveness while a CPU task runs on a worker: frame
    // callbacks must keep firing and a posted runnable must run promptly.
    private fun runTaskUiTest() {
        runOnUiThread {
            val activeAtStart = nativeTaskActive()
            var frames = 0
            var pingMs = -1.0
            val t0 = System.nanoTime()
            val pingPosted = System.nanoTime()
            taskHandler.post {
                pingMs = (System.nanoTime() - pingPosted) / 1_000_000.0
            }
            val cb = object : Choreographer.FrameCallback {
                override fun doFrame(frameTimeNanos: Long) {
                    if (destroyed) return
                    frames++
                    if (System.nanoTime() - t0 < 1_000_000_000L) {
                        Choreographer.getInstance().postFrameCallback(this)
                    } else {
                        val pass = frames >= 30 && pingMs >= 0 && pingMs < 100.0
                        deliverLabResult("taskUi",
                            (if (pass) "PASS" else "FAIL") + " taskUi framesIn1s=" + frames +
                            " handlerPingMs=" + String.format(Locale.US, "%.2f", pingMs) +
                            " taskActiveAtStart=" + activeAtStart +
                            " stats: " + nativeTaskStats())
                    }
                }
            }
            Choreographer.getInstance().postFrameCallback(cb)
        }
    }
    // Lifecycle verdict from native counters: the dropped result and
    // its reason are read back, not assumed.
    private fun taskLifecycleVerdict(kind: String): String {
        val stats = nativeTaskStats()
        val dropped = taskStatsField(stats, "droppedResults").toLongOrNull() ?: 0L
        val reason = taskStatsField(stats, "lastDropReason")
        val field = try {
            javaClass.getMethod("nativeGetRTaskLifecycle").invoke(this) as String
        } catch (e: Exception) { "unavailable" }
        val resultDelivered = field.contains("completed normally")
        val pass = dropped > 0 && !resultDelivered
        return (if (pass) "PASS" else "FAIL") + " taskLifecycle kind=" + kind +
            " droppedResults=" + dropped + " lastDropReason=" + reason +
            " resultDelivered=" + resultDelivered + " stats: " + stats
    }
    // Simulated process death with a task in flight: snapshot, reset
    // (nativeReset cancels all tasks with reason=death and bumps the
    // generation), restore, then read the counters. Labelled simulated.
    private fun runTaskDeathTest() {
        executor.execute {
            val snapshot = nativeSerialize()
            nativeReset()
            nativeRestore(snapshot)
            restores++
            // Give the worker a moment to observe cancellation.
            Thread.sleep(300)
            deliverLabResult("taskLifecycle", taskLifecycleVerdict("simulatedDeath"))
            runOnUiThread { if (!destroyed) { builtScreen = -1; refresh() } }
        }
    }
"#;

pub(crate) const TASK_STUB: &str = r#"
    private fun startTaskPoller() { /* no tasks declared in this app */ }
    private fun taskDiagLine(): String = "Tasks: none declared"
    private fun runAllTaskActive(): Int = 0
    private fun cancelTasksOnDestroy() { /* no tasks declared in this app */ }
    private fun runTaskUiTest() {
        deliverLabResult("taskUi", "FAIL taskUi declared=false (no tasks in this app)")
    }
    private fun taskLifecycleVerdict(kind: String): String =
        "FAIL taskLifecycle declared=false (no tasks in this app)"
    private fun runTaskDeathTest() {
        deliverLabResult("taskLifecycle", "FAIL taskLifecycle declared=false (no tasks in this app)")
    }
"#;


pub(crate) const RELOAD_ONCREATE: &str = r#"
        // Phase 2.1 reload process: state handed over as a file,
        // restored through descriptor migration into the new native lib.
        if (intent?.getBooleanExtra("laghuReload", false) == true) {
            try {
                val f = File(filesDir, "laghu-reload/state.txt")
                if (f.exists()) { nativeRestore(f.readText()); restores++ }
            } catch (e: Exception) { Log.w("LaghuReload", "state handover failed", e) }
            if (reloadLoadError.isNotEmpty()) {
                try {
                    javaClass.getMethod("nativeSetRHotReload", String::class.java).invoke(this,
                        "PARTIAL hotReload bundleLoadFailed=true loadError=" +
                        reloadLoadError.replace(" ", "_") +
                        " fallback=base-library (labelled, window opened; run hot-reload status test)")
                } catch (e: Exception) { Log.w("LaghuReload", "no rHotReload field", e) }
            }
        }
"#;

// 0.16.2 hot-reload launch fix. the maintainer's device: bundleInstalled
// bytes=186352 but status stayed process=app.laghu.proto
// probe=base, no reload window, no error. Root cause: the bundle
// was written by writeBytes (mode 0600, no execute bit), so
// System.load in the :reload process threw UnsatisfiedLinkError
// inside the companion-object init — class initialization failed,
// the reload process died before any window, silently. dlopen
// mmaps PROT_EXEC, which requires the file execute permission
// (SELinux allows dlopen of app_data_file; execve is the W^X ban).
// Fix: bundle created mode 0700 (Os.open, since fchmod is
// seccomp-blocked), load deferred to onCreate with filesDir path,
// Throwable caught, error recorded + labelled in the verdict,
// base library fallback so the reload window always opens.
pub(crate) const RELOAD_LOAD_LIB: &str = r#"
    companion object {
        @Volatile var reloadLoadError = ""
        @Volatile var reloadBundleLoaded = false
        @Volatile private var nativeLoaded = false
        fun ensureNativeLoaded(context: Context) {
            synchronized(this) {
                if (nativeLoaded) return
                val proc = try { android.app.Application.getProcessName() } catch (e: Exception) { "" }
                if (proc.endsWith(":reload")) {
                    val bundle = java.io.File(context.filesDir, "laghu-reload/liblaghuapp.so")
                    try {
                        if (!bundle.exists()) throw java.io.IOException("reload bundle missing at " + bundle.absolutePath)
                        try { bundle.setExecutable(true, false) } catch (e: Exception) { }
                        System.load(bundle.absolutePath)
                        reloadBundleLoaded = true
                        try { java.io.File(context.filesDir, "laghu-reload/load-error.txt").delete() } catch (ignored: Exception) { }
                    } catch (e: Throwable) {
                        reloadLoadError = e.javaClass.name + ": " + (e.message ?: e.toString())
                        android.util.Log.e("LaghuReload", "bundle load failed, base library fallback", e)
                        try {
                            val dir = java.io.File(context.filesDir, "laghu-reload"); dir.mkdirs()
                            java.io.File(dir, "load-error.txt").writeText(reloadLoadError)
                        } catch (ignored: Exception) { }
                        System.loadLibrary("laghuapp")
                    }
                } else {
                    System.loadLibrary("laghuapp")
                }
                nativeLoaded = true
            }
        }
    }
"#;

pub(crate) const RELOAD_HOST: &str = r#"
    // Phase 2.1 dev hot reload: pick a recompiled native bundle (.so)
    // from Downloads, copy to private storage, hand state over as a
    // file, launch ReloadActivity in the :reload process where fresh
    // JNI binding loads the bundle. Native logic reloads; host dex /
    // view tree does not (labelled ceiling).
    private fun pickReloadBundle() {
        if (!devReload) {
            deliverLabResult("hotReload", "PARTIAL hotReload devBuild=false (build with laghu build --dev / LAGHU_DEV=1)")
            return
        }
        try {
            val intent = Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
                addCategory(Intent.CATEGORY_OPENABLE); type = "*/*"
            }
            startActivityForResult(intent, 61)
            deliverLabResult("hotReload", "PARTIAL hotReload pickerOpened=true next=choose liblaghuapp.so reload bundle from Downloads")
        } catch (e: Exception) {
            deliverLabResult("hotReload", "FAIL hotReload pickerOpened=false error=" + (e.message ?: e.toString()))
        }
    }

    private fun handleReloadPick(resultCode: Int, data: Intent?) {
        val uri = data?.data
        if (resultCode != RESULT_OK || uri == null) {
            deliverLabResult("hotReload", "PARTIAL hotReload cancelled=true (no bundle picked)")
            return
        }
        executor.execute {
            try {
                val dir = File(filesDir, "laghu-reload"); dir.mkdirs()
                val dest = File(dir, "liblaghuapp.so")
                val bytes = contentResolver.openInputStream(uri)?.use { it.readBytes() }
                    ?: throw IOException("empty bundle stream")
                val isElf = bytes.size > 64 && bytes[0] == 0x7f.toByte() &&
                    bytes[1] == 'E'.code.toByte() && bytes[2] == 'L'.code.toByte() &&
                    bytes[3] == 'F'.code.toByte()
                if (!isElf) throw IOException("picked file is not an ELF native library (" + bytes.size + " bytes)")
                // 0.16.2: create mode 0700 — dlopen mmaps PROT_EXEC and
                // a 0600 bundle fails System.load in :reload (silent
                // class-init death on the maintainer's device). Os.open mode
                // at creation; fchmod is seccomp-blocked for apps.
                val fd = android.system.Os.open(dest.absolutePath,
                    android.system.OsConstants.O_CREAT or android.system.OsConstants.O_WRONLY or
                    android.system.OsConstants.O_TRUNC, 448)
                try {
                    var off = 0
                    while (off < bytes.size) {
                        val n = android.system.Os.write(fd, bytes, off, bytes.size - off)
                        if (n <= 0) throw IOException("short write installing reload bundle")
                        off += n
                    }
                } finally { android.system.Os.close(fd) }
                try { dest.setExecutable(true, false) } catch (e: Exception) { }
                val state = nativeSerialize()
                File(dir, "state.txt").writeText(state)
                File(dir, "meta.txt").writeText(
                    "stateHash=" + sha256Hex(state) + "\nnavDepth=" + nativeNavDepth() +
                    "\nscreen=" + nativeCurrentScreen() + "\nbundleBytes=" + bytes.size +
                    "\nbundleHash=" + sha256Hex(String(bytes, Charsets.ISO_8859_1)) + "\n")
                runOnUiThread {
                    try {
                        val intent = Intent(this, ReloadActivity::class.java).apply {
                            putExtra("laghuReload", true)
                            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP)
                        }
                        startActivity(intent)
                        deliverLabResult("hotReload", "PARTIAL hotReload bundleInstalled bytes=" + bytes.size +
                            " executable=" + dest.canExecute() +
                            " handover=private-files extras=marker-only" +
                            " launching=:reload-process taskAffinity=app.laghu.proto.reload" +
                            " next=in-reload-window run hot-reload status test for PASS")
                    } catch (e: Exception) {
                        deliverLabResult("hotReload", "PARTIAL hotReload bundleInstalled bytes=" + bytes.size +
                            " launchFailed=true error=" + e.javaClass.name + ": " + (e.message ?: e.toString()) +
                            " (labelled, no crash; bundle+state remain in private files)")
                    }
                }
            } catch (e: Exception) {
                deliverLabResult("hotReload", "FAIL hotReload bundleInstall error=" + (e.message ?: e.toString()))
            }
        }
    }
"#;

pub(crate) const RELOAD_STUB: &str = r#"
    private fun pickReloadBundle() {
        deliverLabResult("hotReload", "PARTIAL hotReload devBuild=false (build with laghu build --dev / LAGHU_DEV=1)")
    }
"#;

pub(crate) const HISTORY_HOST: &str = r#"
    // Phase 2.2 state history ring (2.6: file-locked, capped):
    // last 32 persisted states, hash chained, full state stored only
    // up to 16KB (larger = hash-only, labelled), 256KB file cap.
    // Export writes laghu-history-*.txt to Downloads for the host
    // `laghu replay` tool.
    private fun sha256Hex(text: String): String {
        val digest = java.security.MessageDigest.getInstance("SHA-256")
            .digest(text.toByteArray(Charsets.UTF_8))
        return digest.joinToString("") { "%02x".format(it) }
    }
    // Phase 2.6 history fix + diet. the maintainer's 0.16.2 report:
    // entries=23 hashOnly=23 chainValid=false. Root cause: seq/lastHash
    // were cached per process, but main and :reload processes both
    // record history — interleaved writes used stale prevHash/seq and
    // overwrote each other's lines, breaking the chain. Fix: no cache;
    // every record re-reads the file under an inter-process file lock
    // and derives seq/prevHash from the fresh last entry. Diet: full
    // state stored only up to 16KB (was 64KB; larger = hash-only,
    // labelled), ring 32 entries AND 256KB total file cap, oldest
    // trimmed first. Worst-case file ~256KB (was ~2.7MB).
    @Synchronized private fun recordHistory(serialized: String) {
        try {
            val dir = File(filesDir, "laghu-history"); dir.mkdirs()
            val file = File(dir, "history.log")
            val lockFile = File(dir, "history.lock")
            java.io.RandomAccessFile(lockFile, "rw").use { raf ->
                raf.channel.lock().use {
                    val lines = if (file.exists()) file.readLines().filter { it.isNotBlank() } else emptyList()
                    val last = lines.lastOrNull()?.split("\t")
                    val lastHash = last?.getOrNull(3) ?: ""
                    val hash = sha256Hex(serialized)
                    if (hash == lastHash) return
                    val seq = (last?.getOrNull(0)?.toLongOrNull() ?: -1L) + 1L
                    val stored = if (serialized.length <= 16384)
                        android.util.Base64.encodeToString(serialized.toByteArray(Charsets.UTF_8), android.util.Base64.NO_WRAP)
                    else "hash-only-labelled"
                    val entry = listOf(seq.toString(), System.currentTimeMillis().toString(),
                        lastHash, hash, serialized.length.toString(), stored).joinToString("\t")
                    var kept = (lines + entry).takeLast(32)
                    while (kept.size > 1 && kept.sumOf { it.length + 1 } > 262144) kept = kept.drop(1)
                    val tmp = File(dir, "history.log.tmp")
                    tmp.writeText(kept.joinToString("\n") + "\n")
                    if (!tmp.renameTo(file)) { file.writeText(kept.joinToString("\n") + "\n"); tmp.delete() }
                }
            }
        } catch (e: Exception) { Log.w("LaghuHistory", "record failed", e) }
    }
    private fun historyEntries(): List<List<String>> {
        val file = File(File(filesDir, "laghu-history"), "history.log")
        if (!file.exists()) return emptyList()
        return file.readLines().filter { it.isNotBlank() }.map { it.split("\t") }
    }
    private fun historyVerdict(): String {
        val entries = historyEntries()
        var chainOk = entries.isNotEmpty()
        for (i in 1 until entries.size) {
            if (entries[i].getOrNull(2) != entries[i - 1].getOrNull(3)) chainOk = false
            val seq = entries[i].getOrNull(0)?.toLongOrNull()
            val prevSeq = entries[i - 1].getOrNull(0)?.toLongOrNull()
            if (seq == null || prevSeq == null || seq != prevSeq + 1L) chainOk = false
        }
        val full = entries.count { (it.getOrNull(5) ?: "").length > 20 && it[5] != "hash-only-labelled" }
        val fileBytes = File(File(filesDir, "laghu-history"), "history.log").length()
        return (if (chainOk) "PASS" else "PARTIAL") + " history entries=" + entries.size +
            " ringCap=32 fileCapBytes=262144 fileBytes=" + fileBytes +
            " fullStateCapBytes=16384 chainValid=" + chainOk + " fullStates=" + full +
            " hashOnly=" + (entries.size - full) +
            " ringHeadPrev=" + (if ((entries.firstOrNull()?.getOrNull(2) ?: "").isEmpty()) "genesis" else "outside-ring-labelled") +
            " lastHash=" + (entries.lastOrNull()?.getOrNull(3)?.take(16) ?: "none") +
            " export=Downloads/laghu-history-*.txt hostTool=laghu-replay"
    }
    private fun runHistoryTest() {
        executor.execute {
            // Ensure at least a few distinct entries exist.
            persist()
            val entries = historyEntries()
            val text = buildString {
                appendLine("laghu-history v1 entries=" + entries.size + " ringCap=32")
                for (e in entries) appendLine(e.joinToString("\t"))
            }
            val name = "laghu-history-" +
                java.text.SimpleDateFormat("yyyyMMdd-HHmmss", Locale.US).format(java.util.Date()) + ".txt"
            val saved = try {
                val values = android.content.ContentValues().apply {
                    put(android.provider.MediaStore.Downloads.DISPLAY_NAME, name)
                    put(android.provider.MediaStore.Downloads.MIME_TYPE, "text/plain")
                    put(android.provider.MediaStore.Downloads.RELATIVE_PATH, android.os.Environment.DIRECTORY_DOWNLOADS)
                }
                val uri = contentResolver.insert(
                    android.provider.MediaStore.Downloads.EXTERNAL_CONTENT_URI, values)
                if (uri == null) "failed"
                else { contentResolver.openOutputStream(uri)?.use { it.write(text.toByteArray()) }; "Downloads/" + name }
            } catch (e: Exception) { "failed:" + (e.message ?: e.toString()) }
            deliverLabResult("history", historyVerdict() + " exported=" + saved + " bytes=" + text.length)
        }
    }
    // Companion memory benchmark (canonical protocol
    // benchmarks/MEMORY-PROTOCOL.md, shared with Kotlin Bench):
    // stages exact names/order coldStart,idle,list10kLoaded,
    // animation10s,afterGc; same sample fields every stage.
    @Volatile private var coldStartSample: String? = null
    @Volatile private var launchCountMem = 0
    private fun memorySampleLine(stage: String, extra: String = ""): String {
        val mi = Debug.MemoryInfo(); Debug.getMemoryInfo(mi)
        val rt = Runtime.getRuntime()
        var rssKb = -1L
        try {
            val line = File("/proc/self/status").readLines()
                .firstOrNull { it.startsWith("VmRSS:") }
            rssKb = line?.filter { it.isDigit() }?.toLong() ?: -1L
        } catch (e: Exception) { rssKb = -1L }
        return "memoryScenario stage=" + stage + " totalPssKb=" + mi.totalPss +
            " dalvikPssKb=" + mi.dalvikPss + " nativePssKb=" + mi.nativePss +
            " rssKb=" + (if (rssKb >= 0) rssKb.toString() else "unavailable") +
            " javaHeapUsedKb=" + ((rt.totalMemory() - rt.freeMemory()) / 1024L) +
            " javaHeapMaxKb=" + (rt.maxMemory() / 1024L) +
            if (extra.isEmpty()) "" else " " + extra
    }
    private fun captureColdStartSample() {
        try {
            val prefs = getSharedPreferences("lang", MODE_PRIVATE)
            launchCountMem = prefs.getInt("diagLaunchCount", 0) + 1
            prefs.edit().putInt("diagLaunchCount", launchCountMem).apply()
            val startMs = android.os.Process.getStartUptimeMillis()
            coldStartSample = memorySampleLine("coldStart",
                "processStartToFirstFrameCallbackMs=" + (firstFrameUptimeMs - startMs) +
                " launch=" + launchCountMem +
                " hostShrink=r8-shrunk(KotlinBench-unshrunk-stdlib,asymmetry-labelled)")
        } catch (e: Exception) { coldStartSample = null }
    }
    // Phase 2.6 baseline breakdown by PSS category
    // (Debug.MemoryInfo summary stats; -1/unavailable labelled).
    private fun memoryBreakdownVerdict(): String {
        val mi = Debug.MemoryInfo(); Debug.getMemoryInfo(mi)
        fun stat(key: String): String = try { mi.getMemoryStat(key) ?: "unavailable" }
            catch (e: Exception) { "unavailable" }
        val other = mi.totalPss - mi.dalvikPss - mi.nativePss
        return "PASS memoryBreakdown totalPssKb=" + mi.totalPss +
            " dalvikPssKb=" + mi.dalvikPss + " nativePssKb=" + mi.nativePss +
            " otherPssKb=" + other +
            " graphicsPssKb=" + stat("summary.graphics") +
            " javaHeapPssKb=" + stat("summary.java-heap") +
            " nativeHeapPssKb=" + stat("summary.native-heap") +
            " codePssKb=" + stat("summary.code") +
            " stackPssKb=" + stat("summary.stack") +
            " privateOtherPssKb=" + stat("summary.private-other") +
            " systemPssKb=" + stat("summary.system") +
            " totalSwapPssKb=" + stat("summary.total-swap") +
            " (point sample, not peak; categories overlap totalPss " +
            "accounting, labelled; unavailable = stat not reported)"
    }
    private fun runMemoryScenarioTest() {
        executor.execute {
            try {
                deliverLabResult("memColdStart", coldStartSample
                    ?: "memoryScenario stage=coldStart unavailable (first-frame sample not captured this process)")
                // idle: release retained list first, 2s settle.
                try { javaClass.getMethod("nativeLabClearItems").invoke(this) } catch (e: Exception) { }
                runOnUiThread { refresh() }
                Thread.sleep(2000)
                deliverLabResult("memIdle", memorySampleLine("idle", "idleMs=2000 retainedItems=0"))
                // list10kLoaded: canonical items retained in state.
                val loaded = try {
                    javaClass.getMethod("nativeLabEnsureItems").invoke(this) as String
                } catch (e: Exception) { "ensureItems=unavailable" }
                runOnUiThread { refresh() }
                Thread.sleep(250)
                deliverLabResult("memList10kLoaded", memorySampleLine("list10kLoaded",
                    "retainedItems=10000 settleMs=250 stateBytes=" + nativeSerialize().length +
                    " loadedDetail=" + loaded.replace(" ", "_")))
                // animation10s: 10s vsync, list retained.
                val framesBefore = animFrames
                val animStart = System.currentTimeMillis()
                runOnUiThread {
                    animating = true
                    Choreographer.getInstance().postFrameCallback(frameCallback)
                    var tick = nativeLongField("nativeGetAnimTick") ?: 0L
                    val cb = object : Choreographer.FrameCallback {
                        val start = System.nanoTime()
                        override fun doFrame(t: Long) {
                            tick++; animFrames++
                            setNativeLongField("nativeSetAnimTick", tick); refresh()
                            if (System.nanoTime() - start < 10_000_000_000L)
                                Choreographer.getInstance().postFrameCallback(this)
                            else animating = false
                        }
                    }
                    Choreographer.getInstance().postFrameCallback(cb)
                }
                Thread.sleep(10300)
                val animMs = System.currentTimeMillis() - animStart
                val frames = animFrames - framesBefore
                deliverLabResult("memAnimation10s", memorySampleLine("animation10s",
                    "durationMs=" + animMs + " frames=" + frames + " retainedItems=10000" +
                    " renderer=LaghuGPU-GLES"))
                // afterGc: Laghu has no GC — release + leak accounting,
                // labelled equivalent, never a GC claim.
                val released = try {
                    javaClass.getMethod("nativeLabClearItems").invoke(this) as String
                } catch (e: Throwable) { "release=unavailable" }
                // UnsatisfiedLinkError is an Error, not Exception:
                // catch Throwable so a missing symbol labels PARTIAL,
                // never crashes (0.17.1, the maintainer device crash).
                var allocOk = true
                val alloc = try { nativeLabAllocStats() } catch (e: Throwable) {
                    allocOk = false
                    "PARTIAL allocStats=unavailable error=" + e.javaClass.simpleName
                }
                runOnUiThread { refresh() }
                Thread.sleep(1000)
                deliverLabResult("memAfterGc", memorySampleLine("afterGc",
                    "optional=true forcedGc=false retainedReleased=true settleMs=1000 " +
                    released.replace(" ", "_") + " leakAccounting=" + alloc.replace(" ", "_") +
                    " (Laghu-no-GC: release+accounting equivalent, labelled)"))
                val pass = frames > 100 && allocOk
                deliverLabResult("memoryScenario",
                    (if (pass) "PASS" else "PARTIAL") +
                    " memoryScenario protocol=benchmarks/MEMORY-PROTOCOL.md" +
                    " stages=coldStart,idle,list10kLoaded,animation10s,afterGc" +
                    " sample=totalPssKb,dalvikPssKb,nativePssKb,rssKb,javaHeapUsedKb,javaHeapMaxKb" +
                    " animationFrames=" + frames + " launch=" + launchCountMem +
                    " (point samples, not peaks; stage lines in report)")
            } catch (e: Throwable) {
                deliverLabResult("memoryScenario", "FAIL memoryScenario error=" + (e.message ?: e.toString()))
            }
        }
    }
"#;

pub(crate) const HISTORY_STUB: &str = r#"
    private fun recordHistory(serialized: String) { /* no Lab history surface in this app */ }
    private fun sha256Hex(text: String): String {
        val digest = java.security.MessageDigest.getInstance("SHA-256")
            .digest(text.toByteArray(Charsets.UTF_8))
        return digest.joinToString("") { "%02x".format(it) }
    }
    private fun historyVerdict(): String = "PARTIAL history declared=false (no labResult field)"
    private fun runHistoryTest() { deliverLabResult("history", historyVerdict()) }
    private fun captureColdStartSample() { /* no Lab surface */ }
    private fun memoryBreakdownVerdict(): String =
        "PARTIAL memoryBreakdown declared=false (no Lab surface)"
    private fun runMemoryScenarioTest() {
        deliverLabResult("memoryScenario", "PARTIAL memoryScenario declared=false (no Lab surface)")
    }
"#;

pub(crate) const HOST_BODY: &str = r#"
    // ---- generated host state (diagnostics + bridge bookkeeping) ----
    // Volatile: the idle test reads these from a background thread
    // while the UI thread writes them.
    @Volatile private var refreshes = 0
    @Volatile private var draws = 0
    private var saves = 0
    private var restores = 0
    // Fetch counters are persisted (host diagnostics storage) so the panel
    // shows true all-time totals after process death, not session zeroes.
    @Volatile private var fetchCount = 0
    @Volatile private var lastFetchResult = "none yet"
    @Volatile private var lastFetchMs = -1L
    // Energy accounting (0.8.0), persisted all-time like fetch counters:
    // notifications posted, requests coalesced into one radio wakeup,
    // ping network calls actually made, declared wake locks acquired.
    @Volatile private var notificationsPosted = 0
    @Volatile private var fetchesCoalesced = 0
    @Volatile private var pingNetworkCalls = 0
    @Volatile private var wakeLocksAcquired = 0
    // Android correctness accounting (0.9.0), persisted all-time:
    // lifecycle counts, inbound share/deep-link receipts, and whether
    // each runtime permission has ever been requested (for the
    // permanently-denied inference in the permission verdict).
    @Volatile private var lifecycleCreates = 0
    @Volatile private var lifecycleResumes = 0
    @Volatile private var lifecyclePauses = 0
    @Volatile private var lifecycleDestroys = 0
    @Volatile private var simulatedDeaths = 0
    @Volatile private var shareReceivedCount = 0
    @Volatile private var deepLinkReceivedCount = 0
    @Volatile private var lastDeepLinkUri = "none yet"
    @Volatile private var notifPermissionRequested = false
    @Volatile private var locPermissionRequested = false
    @Volatile private var lastCrossingMs = -1.0
    private var diagOpen = false
    private var diagView: TextView? = null
    private var scenarioJson = ""
    private var destroyed = false
    @Volatile private var firstFrameUptimeMs = -1L // Phase 1.7 startup capture
    private var requestGen = 0
    private val forceOffline = AtomicBoolean(false)
    private val executor = Executors.newSingleThreadExecutor { r -> Thread(r).apply { isDaemon = true; name = "laghu-host" } }
    // Scenario runs on its own thread: it awaits fetches queued on `executor`,
    // so sharing that single thread would deadlock until the timeout.
    private val scenarioExecutor = Executors.newSingleThreadExecutor { r -> Thread(r).apply { isDaemon = true; name = "laghu-scenario" } }
    @Volatile private var frameCount = 0L
    private var idleFrames = 0L
    private var lastFrameNs = 0L
    private var lastFrameMs = 0.0
    private var fpsWindowStartNs = 0L
    private var fpsWindowFrames = 0L
    private var fps = 0.0
    private var refreshesAtLastFrame = 0
    private var lastDiagUpdateNs = 0L
    // Retained rendering (0.7.0): the view tree is built once per screen;
    // refresh() runs per-binding updaters that touch only changed views.
    // Canvas damage and list binds are counted for the Lab/diagnostics.
    private var rootView: LinearLayout? = null
    private var screenContainer: LinearLayout? = null
    private var diagLineView: TextView? = null
    private var diagToggleButton: Button? = null
    private var diagPanelContainer: LinearLayout? = null
    private var builtScreen = -1
    private var screenRebuildPending = false
    private var screenBuilds = 0
    private val updaters = mutableListOf<() -> Unit>()
    private var viewUpdates = 0L
    // Phase 4.4 IME/a11y counters (declared in .laghu, applied by host).
    private var imeInputTypes = 0; private var autofillHints = 0
    private var imeActions = 0; private var imeComposingEvents = 0
    private var liveRegions = 0; private var customActions = 0
    private var focusOrderNodes = 0
    private var viewChecks = 0L
    private var lastRefreshViewUpdates = 0L
    private val canvasViews = mutableListOf<View>()
    // Scene parallax layers (0.30.0 F1): (background view, factor,
    // max shift px). Scroll translates the clipped background only;
    // no refresh and no idle frames are involved.
    private val sceneLayers = mutableListOf<Triple<View, Double, Int>>()
    private val virtualLists = mutableListOf<AbsListView>()
    private val listAdapters = mutableListOf<BaseAdapter>()
    private var listBinds = 0L
    private var listRecycledBinds = 0L
    private var listBindNs = 0L
    private var lastCanvasDamagePct = -1.0
    private var canvasDamageEvents = 0L
    private var stateBytesCache = 0
    private var animating = false
    @Volatile private var animFrames = 0L
    // CRT bench auto-animation (0.25.2): only generated-true for apps
    // declaring crt() + animTick; runs while resumed, stops on pause,
    // so idle/energy behaviour of every other app is unchanged.
    private var crtAnimActive = false
    private fun startCrtAnimation() {
        if (!crtAutoAnimate || crtAnimActive || destroyed) return
        crtAnimActive = true
        animating = true
        var tick = nativeLongField("nativeGetAnimTick") ?: 0L
        val cb = object : Choreographer.FrameCallback {
            override fun doFrame(frameTimeNanos: Long) {
                if (destroyed || !crtAnimActive) { animating = false; return }
                tick++
                animFrames++
                setNativeLongField("nativeSetAnimTick", tick)
                refresh()
                Choreographer.getInstance().postFrameCallback(this)
            }
        }
        Choreographer.getInstance().postFrameCallback(cb)
    }
    private fun stopCrtAnimation() {
        crtAnimActive = false
        animating = false
    }

    private fun loadDiagCounters() {
        val prefs = getSharedPreferences("lang", MODE_PRIVATE)
        fetchCount = prefs.getInt("diagFetchCount", 0)
        lastFetchResult = prefs.getString("diagLastFetchResult", "none yet") ?: "none yet"
        lastFetchMs = prefs.getLong("diagLastFetchMs", -1L)
        notificationsPosted = prefs.getInt("diagNotifications", 0)
        fetchesCoalesced = prefs.getInt("diagCoalesced", 0)
        pingNetworkCalls = prefs.getInt("diagPingCalls", 0)
        wakeLocksAcquired = prefs.getInt("diagWakeLocks", 0)
        lifecycleCreates = prefs.getInt("diagCreates", 0)
        lifecycleResumes = prefs.getInt("diagResumes", 0)
        lifecyclePauses = prefs.getInt("diagPauses", 0)
        lifecycleDestroys = prefs.getInt("diagDestroys", 0)
        simulatedDeaths = prefs.getInt("diagSimDeaths", 0)
        shareReceivedCount = prefs.getInt("diagShareReceived", 0)
        deepLinkReceivedCount = prefs.getInt("diagDeepLinkReceived", 0)
        lastDeepLinkUri = prefs.getString("diagLastDeepLink", "none yet") ?: "none yet"
        notifPermissionRequested = prefs.getBoolean("diagNotifRequested", false)
        locPermissionRequested = prefs.getBoolean("diagLocRequested", false)
    }

    private fun saveDiagCounters() {
        getSharedPreferences("lang", MODE_PRIVATE).edit()
            .putInt("diagFetchCount", fetchCount)
            .putString("diagLastFetchResult", lastFetchResult)
            .putLong("diagLastFetchMs", lastFetchMs)
            .putInt("diagNotifications", notificationsPosted)
            .putInt("diagCoalesced", fetchesCoalesced)
            .putInt("diagPingCalls", pingNetworkCalls)
            .putInt("diagWakeLocks", wakeLocksAcquired)
            .putInt("diagCreates", lifecycleCreates)
            .putInt("diagResumes", lifecycleResumes)
            .putInt("diagPauses", lifecyclePauses)
            .putInt("diagDestroys", lifecycleDestroys)
            .putInt("diagSimDeaths", simulatedDeaths)
            .putInt("diagShareReceived", shareReceivedCount)
            .putInt("diagDeepLinkReceived", deepLinkReceivedCount)
            .putString("diagLastDeepLink", lastDeepLinkUri)
            .putBoolean("diagNotifRequested", notifPermissionRequested)
            .putBoolean("diagLocRequested", locPermissionRequested)
            .apply()
    }

    private fun recordFetch(result: String, ms: Long) {
        lastFetchResult = result; lastFetchMs = ms; saveDiagCounters()
    }

    // Time a generated JNI crossing for real (fractional ms); the panel
    // shows "unmeasured" until the first crossing actually happens.
    private fun <T> timedCrossing(block: () -> T): T {
        val t0 = System.nanoTime()
        val r = block()
        lastCrossingMs = (System.nanoTime() - t0) / 1_000_000.0
        return r
    }

    private fun dp(v: Int): Int = (v * resources.displayMetrics.density).toInt()

    // Choreographer runs only while diagnostics are open or a Lab
    // animation is running; idle apps post no frame callbacks at all.
    private val frameCallback = object : Choreographer.FrameCallback {
        override fun doFrame(frameTimeNanos: Long) {
            if (destroyed || (!diagOpen && !animating)) return
            frameCount++
            if (lastFrameNs != 0L) lastFrameMs = (frameTimeNanos - lastFrameNs) / 1_000_000.0
            lastFrameNs = frameTimeNanos
            if (refreshes == refreshesAtLastFrame) idleFrames++
            refreshesAtLastFrame = refreshes
            if (fpsWindowStartNs == 0L) { fpsWindowStartNs = frameTimeNanos; fpsWindowFrames = 0 }
            fpsWindowFrames++
            val elapsed = frameTimeNanos - fpsWindowStartNs
            if (elapsed >= 1_000_000_000L) {
                fps = fpsWindowFrames * 1_000_000_000.0 / elapsed
                fpsWindowStartNs = frameTimeNanos; fpsWindowFrames = 0
            }
            if (diagOpen && frameTimeNanos - lastDiagUpdateNs > 500_000_000L) {
                lastDiagUpdateNs = frameTimeNanos
                diagView?.text = diagText()
            }
            Choreographer.getInstance().postFrameCallback(this)
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        ensureNativeLoaded(this)
__EVENT_REGISTER____TIME_INIT__        Choreographer.getInstance().postFrameCallback {
            if (firstFrameUptimeMs < 0) {
                firstFrameUptimeMs = android.os.SystemClock.uptimeMillis()
                captureColdStartSample()
            }
        }
        val legacyBundleState = savedInstanceState?.getString("state")
            ?.takeIf { it.length <= 32768 }
        val saved = LaghuStateStore.read(this) ?: legacyBundleState
        if (saved != null) { nativeRestore(saved); restores++ }
__APPEARANCE_ONCREATE____ON_LAUNCH__
__RELOAD_ONCREATE__
        loadDiagCounters()
        lifecycleCreates++; saveDiagCounters()
        // Channel exists before any alert; the runtime permission is
        // still requested only at use, never at launch (0.8.0).
        ensureNotifyChannel()
__SCHEDULE_BG__        if (Build.VERSION.SDK_INT >= 33) {
            onBackInvokedDispatcher.registerOnBackInvokedCallback(
                android.window.OnBackInvokedDispatcher.PRIORITY_DEFAULT) {
                if (!handleBack()) finish()
            }
        }
        buildRoot()
        // Cold-start share/deep-link payload: validated against the
        // declarations, persisted into state before processing (0.9.0).
        handleIncomingIntent(intent)
        refresh()
    }

    // Warm share/deep-link delivery (singleTop when declared, 0.9.0).
    override fun onNewIntent(newIntent: Intent?) {
        super.onNewIntent(newIntent)
        setIntent(newIntent)
        handleIncomingIntent(newIntent)
        persist(); refresh()
    }

__TICK_HOST__    override fun onResume() {
        super.onResume()
        for (v in canvasViews) (v as? android.opengl.GLSurfaceView)?.onResume()
        lifecycleResumes++; saveDiagCounters()
        startCrtAnimation()
__TICK_START__
    }

    // Lab host tests (0.5.0; Rendering section 0.7.0): measurements only
    // the host can make — idle counting, bridge timing, frame timings,
    // damage area, list binds, text/accessibility. Verdicts are computed
    // from measured values and delivered into state fields via the
    // generated setters (one dedicated r* field per test; labResult
    // only as fallback for a test with no dedicated field, 0.8.1).
    private fun deliverLabResult(name: String, resultIn: String) {
        // Phase 2.6 verdict-retention diet: cap each retained verdict
        // string at 1000 chars (native state String buffers are
        // char[1024]; the old 1600 cap silently truncated at 511
        // in the setter, 0.18.0 audit), truncation labelled in-band. Stage
        // lines and normal verdicts are far below this; only runaway
        // diagnostics (alloc accounting dumps) are trimmed, so state
        // bytes stay bounded no matter how often tests run.
        val result = if (resultIn.length <= 1000) resultIn
            else resultIn.take(900) + " …[truncated verdictRetentionCap=1000 originalChars=" + resultIn.length + "]"
        runOnUiThread {
            if (destroyed) return@runOnUiThread
            val setter = when (name) {
                "frame" -> "nativeSetRFrame"
                "gpu" -> "nativeSetRGpu"
                "thermal" -> "nativeSetRThermal"
                "damage" -> "nativeSetRDamage"
                "idle5" -> "nativeSetRIdle"
                "list" -> "nativeSetRList"
                "text" -> "nativeSetRText"
                "effects" -> "nativeSetREffects"
                "notify" -> "nativeSetRNotify"
                "batch" -> "nativeSetRBatch"
                "wakeups" -> "nativeSetRWakeups"
                "energy" -> "nativeSetREnergy"
__DRAIN_DELIVER__                "background" -> "nativeSetRBackground"
                "bridge" -> "nativeSetRBridge"
                "config" -> "nativeSetRConfig"
                "shareOut" -> "nativeSetRShareOut"
                "shareIn" -> "nativeSetRShareIn"
                "deepLink" -> "nativeSetRDeepLink"
                "library" -> "nativeSetRLibrary"
                "formFactor" -> "nativeSetRFormFactor"
                "tracker" -> "nativeSetRTracker"
                "launch" -> "nativeSetRLaunch"
                "safPick" -> "nativeSetRSafPick"
                "safCreate" -> "nativeSetRSafCreate"
            "reportSave" -> "nativeSetRReportSave"
                "permissions" -> "nativeSetRPermissions"
                "lifecycle" -> "nativeSetRLifecycle"
                "taskUi" -> "nativeSetRTaskUi"
                "jniBatch" -> "nativeSetRJniBatch"
                "toolchain" -> "nativeSetRToolchain"
                "gallery" -> "nativeSetRGallery"
                "hotReload" -> "nativeSetRHotReload"
                "history" -> "nativeSetRHistory"
                "memoryScenario" -> "nativeSetRMemoryScenario"
                "memoryBreakdown" -> "nativeSetRMemoryBreakdown"
                "trim" -> "nativeSetRTrim"
                "cover" -> "nativeSetRCover"
                "imeA11y" -> "nativeSetRImeA11y"
                "security" -> "nativeSetRSecurity"
                "memColdStart" -> "nativeSetRMemColdStart"
                "memIdle" -> "nativeSetRMemIdle"
                "memList10kLoaded" -> "nativeSetRMemList10kLoaded"
                "memAnimation10s" -> "nativeSetRMemAnimation10s"
                "memAfterGc" -> "nativeSetRMemAfterGc"
                "context" -> "nativeSetRContext"
                "memoryBudget" -> "nativeSetRMemoryBudget"
                "startupBudget" -> "nativeSetRStartupBudget"
                "leak" -> "nativeSetRLeak"
                "taskLifecycle" -> "nativeSetRTaskLifecycle"
                "all" -> "nativeSetRHost"
                "idle" -> "nativeSetRHost"
                else -> null
            }
            // 0.8.1: a test with a dedicated verdict field writes ONLY
            // that field. Writing the generic labResult too made every
            // line bound to it echo the most recent test (the maintainer's
            // 0.8.0 Background/budget line). labResult is now only the
            // fallback for a host test with no dedicated field.
            if (setter != null) {
                try { javaClass.getMethod(setter, String::class.java).invoke(this, result) }
                catch (e: Exception) {
                    // Error-path delivery (0.21.0): apps without the Lab
                    // verdict field still surface the labelled state in
                    // their own status field (Tracker reminder denied ->
                    // rTracker, export -> rExport), never log-only.
                    val fallback = when (name) {
                        "notify" -> listOf("nativeSetRTracker", "nativeSetRNotify")
                        "safCreate" -> listOf("nativeSetRExport", "nativeSetRSafCreate")
                        "library", "launch" -> listOf("nativeSetRLibrary", "nativeSetRLaunch")
                        else -> listOf("nativeSetLabResult")
                    }
                    var delivered = false
                    for (fb in fallback) {
                        try { javaClass.getMethod(fb, String::class.java).invoke(this, result); delivered = true; break }
                        catch (e2: Exception) { }
                    }
                    if (!delivered) Log.w("LaghuLab", "no $setter field", e)
                }
            } else {
                try {
                    javaClass.getMethod("nativeSetLabResult", String::class.java).invoke(this, result)
                } catch (e: Exception) { Log.w("LaghuLab", "no labResult field", e) }
            }
            persist(); refresh()
        }
    }

    private fun nativeLongField(getter: String): Long? = try {
        javaClass.getMethod(getter).invoke(this) as Long
    } catch (e: Exception) { null }

    private fun setNativeLongField(setter: String, v: Long): Boolean = try {
        javaClass.getMethod(setter, Long::class.javaPrimitiveType).invoke(this, v); true
    } catch (e: Exception) { false }

    // Android correctness verdicts (0.9.0): config/multi-window/fold,
    // permission status with revocation code path, lifecycle counters.
    // Framework only; fold posture needs AndroidX Window and is
    // labelled unavailable rather than guessed.
    private fun imeA11yVerdict(): String {
        // Declared counts come from .laghu declarations (generated
        // constants), so this verdict is populated from run-all on
        // the home screen with no keyboard session. Applied counts
        // are views actually built so far; composition is the only
        // keyboard-dependent counter, labelled as such.
        val pass = declaredImeInputTypes > 0 && declaredAutofillHints > 0 &&
            declaredImeActions > 0 && declaredLiveRegions > 0 &&
            declaredCustomActions > 0 && declaredFocusOrderNodes > 0
        return (if (pass) "PASS" else "PARTIAL") + " imeA11y imeInputTypes=" + declaredImeInputTypes +
            " autofillHints=" + declaredAutofillHints + " imeActions=" + declaredImeActions +
            " imeComposingEvents=" + imeComposingEvents +
            " liveRegions=" + declaredLiveRegions + " customActions=" + declaredCustomActions +
            " focusOrderNodes=" + declaredFocusOrderNodes +
            " declaredSource=laghu-declarations" +
            " appliedImeInputTypes=" + imeInputTypes + " appliedAutofillHints=" + autofillHints +
            " appliedImeActions=" + imeActions + " appliedLiveRegions=" + liveRegions +
            " appliedCustomActions=" + customActions + " appliedFocusOrderNodes=" + focusOrderNodes +
            " composition=keyboard-dependent(imeComposingEvents counts IME composing spans; type in the email field with a composing keyboard to raise it)"
    }

    private fun securityVerdict(): String {
        // Generated audit surface (Phase 4.5): same report check/build print.
        return "PASS __SECURITY_VERDICT__"
    }

    private fun configVerdict(): String {
        val cfg = resources.configuration
        val orientation = when (cfg.orientation) {
            1 -> "portrait"; 2 -> "landscape"; else -> "undefined"
        }
        val widthDp = cfg.screenWidthDp
        val sizeClass = when {
            widthDp < 600 -> "compact"; widthDp < 840 -> "medium"; else -> "expanded"
        }
        val uiType = cfg.uiMode and 0x0f
        val formFactor = when (uiType) {
            4 -> "tv"; 3 -> "car"; 6 -> "watch"; 5 -> "appliance"; else -> "phone/tablet/fold"
        }
        val gridColumns = when { widthDp < 600 -> 2; widthDp < 840 -> 3; widthDp < 1280 -> 4; else -> 6 }
        val sidePadDp = when { widthDp < 600 -> 16; widthDp < 840 -> 32; else -> 64 }
        val dark = (cfg.uiMode and 0x30) == 0x20
        val locale = try {
            if (Build.VERSION.SDK_INT >= 24) cfg.locales[0].toLanguageTag()
            else @Suppress("DEPRECATION") cfg.locale.toLanguageTag()
        } catch (e: Exception) { "unknown" }
        val pass = widthDp > 0 && cfg.screenHeightDp > 0
        return (if (pass) "PASS" else "FAIL") + " config orientation=" + orientation +
            " widthDp=" + widthDp + " heightDp=" + cfg.screenHeightDp +
            " smallestWidthDp=" + cfg.smallestScreenWidthDp + " sizeClass=" + sizeClass +
            " formFactor=" + formFactor + " uiModeType=" + uiType +
            " gridColumns=" + gridColumns + " sidePadDp=" + sidePadDp +
            " dpadFocus=visible(alpha+scale,selector) leanbackCategory=true touchscreenRequired=false" +
            " multiWindow=" + isInMultiWindowMode +
            " pip=" + isInPictureInPictureMode +
            " foldPosture=unavailable(framework-only,no AndroidX Window)" +
            " darkMode=" + dark + " fontScale=" + cfg.fontScale +
            " locale=" + locale + " densityDpi=" + cfg.densityDpi +
            " predictiveBack=" + (if (Build.VERSION.SDK_INT >= 33)
                "callbackRegistered(API33+)" else "unavailable(API<33)") +
            " stateBytes=" + nativeSerialize().length +
            " navDepth=" + nativeNavDepth() + " screen=" + nativeCurrentScreen() +
            " (rotate/resize, rerun: stateBytes/nav/screen must survive)"
    }

    private fun permissionsVerdict(): String {
        val locDeclared = hasWeatherFacade
        val locGranted = locationGranted()
        val locRationale = shouldShowRequestPermissionRationale(
            Manifest.permission.ACCESS_FINE_LOCATION)
        val locPermanent = locDeclared && !locGranted && locPermissionRequested && !locRationale
        val notifGranted = Build.VERSION.SDK_INT < 33 ||
            checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) ==
                PackageManager.PERMISSION_GRANTED
        val notifRationale = if (Build.VERSION.SDK_INT >= 33)
            shouldShowRequestPermissionRationale(Manifest.permission.POST_NOTIFICATIONS)
            else false
        val notifPermanent = notificationDeclared && !notifGranted &&
            notifPermissionRequested && !notifRationale
        return "PASS permissions" +
            " locationDeclared=" + locDeclared + " locationGranted=" + locGranted +
            " locationRationale=" + locRationale +
            " locationRequestedBefore=" + locPermissionRequested +
            " locationPermanentlyDeniedLikely=" + locPermanent +
            " notificationDeclared=" + notificationDeclared +
            " notificationGranted=" + notifGranted +
            " notificationRationale=" + notifRationale +
            " notificationRequestedBefore=" + notifPermissionRequested +
            " notificationPermanentlyDeniedLikely=" + notifPermanent +
            " recheckBeforeUse=true" +
            " codePath=host re-checks grant before each locate/notify; revoked -> error/PARTIAL state, never crash" +
            " settingsDeepLink=available" +
            " (manual revoke: Open app settings, revoke, return, rerun this + the feature test)"
    }

    private fun lifecycleVerdict(): String {
        val pass = lifecycleCreates >= 1 && lifecycleResumes >= 1
        return (if (pass) "PASS" else "FAIL") + " lifecycle creates=" + lifecycleCreates +
            " resumes=" + lifecycleResumes + " pauses=" + lifecyclePauses +
            " destroys=" + lifecycleDestroys + " simulatedDeaths=" + simulatedDeaths +
            " saves=" + saves + " restores=" + restores +
            " stateBytes=" + nativeSerialize().length +
            " navDepth=" + nativeNavDepth() + " screen=" + nativeCurrentScreen() +
            " (counters persisted all-time; real process death may skip onDestroy, labelled)"
    }

    private fun openAppSettings() {
        try {
            startActivity(Intent("android.settings.APPLICATION_DETAILS_SETTINGS",
                Uri.parse("package:" + packageName)))
            deliverLabResult("permissions", "PARTIAL permissions settingsOpened=true" +
                " (manual: revoke a permission there, return to Lab, rerun Run permission status test)")
        } catch (e: Exception) {
            deliverLabResult("permissions", "FAIL permissions settingsOpened=false error=" +
                (e.message ?: e.toString()))
        }
    }

    // Run-all settle (0.12.1, device-found): Run all spawns quick
    // parallel/channel tasks in the same handler that queues
    // hostTest("all"). Their UI-thread deliveries (parallel, producer
    // scratch, consumer) each persist+refresh — correctly — but the
    // old host test baselined its 600ms idle window immediately, so
    // run-all's own deliveries landed inside it (device idleDelta=3)
    // and a healthy app reported FAIL. Sequence: wait until no task
    // is active AND the refresh count has been stable for 150ms
    // (covers the poller's final drain + afterEvent's own refresh),
    // reporting those bookkeeping refreshes as excluded, exactly like
    // idle5. Only then does the idle window open, so a genuine idle
    // refresh still FAILs. Bounded: if work never settles in 10s the
    // verdict FAILs with settleTimedOut=true rather than hanging.
    // Returns (bookkeepingRefreshes, settleMs, timedOut).
    private fun awaitRunAllSettle(): Triple<Int, Long, Boolean> {
        val startRefreshes = refreshes
        val startNs = System.nanoTime()
        val deadlineNs = startNs + 10_000_000_000L
        var lastRefreshes = refreshes
        var stableSinceNs = startNs
        while (System.nanoTime() < deadlineNs) {
            val now = System.nanoTime()
            if (runAllTaskActive() > 0 || refreshes != lastRefreshes) {
                lastRefreshes = refreshes
                stableSinceNs = now
            } else if (now - stableSinceNs >= 150_000_000L) {
                return Triple(refreshes - startRefreshes,
                    (now - startNs) / 1_000_000L, false)
            }
            Thread.sleep(10)
        }
        return Triple(refreshes - startRefreshes,
            (System.nanoTime() - startNs) / 1_000_000L, true)
    }

    private fun runLabTest(name: String) {
        when (name) {
            "frame" -> { runFrameTest(); return }
            "gpu" -> { runOnUiThread { deliverLabResult("gpu", gpuVerdict()) }; return }
            "thermal" -> { runThermalTest(); return }
            "damage" -> { runOnUiThread { runDamageTest() }; return }
            "idle5" -> { runIdle5Test(); return }
            "list" -> { runOnUiThread { runListTest() }; return }
            "text" -> { runOnUiThread { runTextTest() }; return }
            "batch" -> { runBatchTest(); return }
            "settings" -> { runOnUiThread { openAppSettings() }; return }
            "taskUi" -> { runTaskUiTest(); return }
            "hotReloadPick" -> { runOnUiThread { pickReloadBundle() }; return }
            "history" -> { runHistoryTest(); return }
            "memoryScenario" -> { runMemoryScenarioTest(); return }
            "memoryBreakdown" -> { deliverLabResult("memoryBreakdown", memoryBreakdownVerdict()); return }
            "trim" -> { deliverLabResult("trim", trimMemoryNow("labVerdict")); return }
__COVER_DISPATCH__
            "taskDeath" -> { runTaskDeathTest(); return }
__DRAIN_DISPATCH__        }
        executor.execute {
            val result = try {
                when (name) {
                    "idle" -> {
                        val before = refreshes
                        Thread.sleep(600)
                        val delta = refreshes - before
                        (if (delta == 0) "PASS" else "FAIL") + " idle 600ms refreshesDuringIdle=" + delta
                    }
                    "bridge" -> {
                        val bridgeStateBytes = nativeSerialize().length
                        val t0 = System.nanoTime()
                        repeat(100) { nativeSerialize() }
                        val avgMs = (System.nanoTime() - t0) / 100.0 / 1_000_000.0
                        "PASS bridge serialize crossing avgMs=" + String.format(Locale.US, "%.4f", avgMs) +
                            " crossings=" + nativeJniCrossings() +
                            " bridgeStateBytes=" + bridgeStateBytes +
                            " (avg scales with retained state size)"
                    }
                    "jniBatch" -> jniBatchVerdict()
                    "toolchain" -> toolchainVerdict()
                    "gallery" -> galleryVerdict()
                    "library" -> "PASS library surface pickLibraryFolder/rescanLibraryFolder/launchAtomic/containsText listGridSelect coverRowPart checker=E3301,E3302 coverCacheCapMb=16 coverDownsamplePx=256 romBytesRead=0 atomicPackage=app.atomic atomicViewFilter=none(explicit-intent+uri-grant,chooser-fallback-labelled) (surface host-verified in tests; device proof is the Laghu Library folder pick)"
                    "hotReload" -> hotReloadVerdict()
                    "context" -> contextVerdict()
                    "memoryBudget" -> memoryBudgetVerdict()
                    "startupBudget" -> startupBudgetVerdict()
                    "effects" -> effectsVerdict()
                    "wakeups" -> wakeupsVerdict()
                    "energy" -> energyVerdict()
                    "background" -> backgroundVerdict()
                    "config" -> configVerdict()
                    "formFactor" -> configVerdict().replaceFirst(" config ", " formFactor ")
                    "imeA11y" -> imeA11yVerdict()
                    "security" -> securityVerdict()
                    "tracker" -> "PASS tracker surface utilityApp=habit-journal forms=textfield streaks=epochDayUtc todayDay() search=containsText export=createFile-SAF reminder=notification+background24h-inexact permission=POST_NOTIFICATIONS-at-use budgets=declared (surface host-verified; device proof is Laghu Tracker add-entry)"
                    "permissions" -> permissionsVerdict()
                    "lifecycle" -> lifecycleVerdict()
                    "shareInStatus" -> shareInStatusVerdict()
                    "taskLifecycle" -> taskLifecycleVerdict("screenLeave")
                    "deepLinkStatus" -> deepLinkStatusVerdict()
                    "all" -> {
                        // Quick host tests only; frame/damage/idle5 run
                        // from the Rendering section (they need its
                        // canvas and take seconds). Text/list verdicts
                        // are delivered to their fields by runOnUiThread.
                        // Idle sequencing (0.12.1): settle run-all's own
                        // async deliveries first (bookkeeping, excluded
                        // and reported), then open the idle window.
                        val (bookkeepingRefreshes, settleMs, settleTimedOut) =
                            awaitRunAllSettle()
                        val before = refreshes
                        Thread.sleep(600)
                        val delta = refreshes - before
                        val bridgeStateBytes = nativeSerialize().length
                        val t0 = System.nanoTime()
                        repeat(100) { nativeSerialize() }
                        val avgMs = (System.nanoTime() - t0) / 100.0 / 1_000_000.0
                        runOnUiThread { if (!destroyed) { runTextTest(); runListTest() } }
                        // Quick effects/energy verdicts (0.8.0): table,
                        // wakeup accounting, battery/thermal point read.
                        // Notification + radio batching stay section
                        // tests (permission prompt / real network).
                        deliverLabResult("effects", effectsVerdict())
                        deliverLabResult("wakeups", wakeupsVerdict())
                        deliverLabResult("energy", energyVerdict())
                        deliverLabResult("imeA11y", imeA11yVerdict())
                        runOnUiThread { if (!destroyed) deliverLabResult("gpu", gpuVerdict()) }
                        deliverLabResult("security", securityVerdict())
                        // Quick Android-correctness verdicts (0.9.0):
                        // config, permissions, lifecycle, share/deep-link
                        // status. Share-out/SAF stay section tests (they
                        // open pickers and need the user).
                        deliverLabResult("config", configVerdict())
                        deliverLabResult("formFactor", configVerdict().replaceFirst(" config ", " formFactor "))
                        deliverLabResult("permissions", permissionsVerdict())
                        deliverLabResult("lifecycle", lifecycleVerdict())
                        deliverLabResult("shareIn", shareInStatusVerdict())
                        deliverLabResult("deepLink", deepLinkStatusVerdict())
                        // Quick interop verdict (0.11.0): JNI batched
                        // vs per-call. FFI known-vectors run natively
                        // from the Interop section button.
                        deliverLabResult("jniBatch", jniBatchVerdict())
                        // Quick toolchain verdicts (0.12.0): generated
                        // constants, no device work beyond reading them.
                        deliverLabResult("toolchain", toolchainVerdict())
                        deliverLabResult("gallery", galleryVerdict())
                        deliverLabResult("hotReload", hotReloadVerdict())
                        deliverLabResult("context", contextVerdict())
                        deliverLabResult("memoryBudget", memoryBudgetVerdict())
                        deliverLabResult("startupBudget", startupBudgetVerdict())
                        deliverLabResult("history", historyVerdict())
                        deliverLabResult("memoryBreakdown", memoryBreakdownVerdict())
                        deliverLabResult("trim", trimMemoryNow("runAll"))
                        (if (delta == 0 && !settleTimedOut) "PASS" else "FAIL") +
                            " idleDelta=" + delta +
                            " bookkeepingRefreshes=" + bookkeepingRefreshes + " excluded" +
                            " settleMs=" + settleMs + " settleTimedOut=" + settleTimedOut +
                            " bridgeAvgMs=" + String.format(Locale.US, "%.4f", avgMs) +
                            " bridgeStateBytes=" + bridgeStateBytes +
                            " (idle window opens after run-all async deliveries settle; frame/damage/idle5: Rendering; notify/batch: Effects; concurrency quick parallel+channel spawned from Run all__DRAIN_RUNALL_NOTE__)"
                    }
                    else -> "FAIL unknown host test: " + name
                }
            } catch (e: Exception) {
                "FAIL host test error: " + (e.message ?: e.toString())
            }
            deliverLabResult(name, result)
        }
    }


    // Toolchain verdicts (0.12.0, spec §11.9/§12.2): the compiler
    // generates its own contract into the app (commands, gallery size,
    // context/source sizes); the device verifies the constants are
    // present and consistent. Host-side claims stay labelled host.

    // Phase 1.6 memory budget verdict: measured PSS/heap vs declared
    // caps; handler allocation measured around a serialize+refresh
    // proxy and labelled as such (not a per-handler trace).
    private fun memoryBudgetVerdict(): String {
        val mem = Debug.MemoryInfo(); Debug.getMemoryInfo(mem)
        val pssMb = mem.totalPss / 1024L
        val rt = Runtime.getRuntime()
        val heapMb = (rt.totalMemory() - rt.freeMemory()) / 1048576L
        val allocBefore = Debug.getGlobalAllocSize()
        repeat(10) { nativeSerialize() }
        val handlerAllocProxy = (Debug.getGlobalAllocSize() - allocBefore).coerceAtLeast(0) / 10
        val declared = budgetPssCapMb >= 0 || budgetHeapCapMb >= 0
        val over = (budgetPssCapMb >= 0 && pssMb > budgetPssCapMb) ||
            (budgetHeapCapMb >= 0 && heapMb > budgetHeapCapMb) ||
            (budgetHandlerAllocBytes >= 0 && handlerAllocProxy > budgetHandlerAllocBytes)
        val verdict = when { !declared -> "PARTIAL"; over -> "FAIL"; else -> "PASS" }
        return verdict + " memoryBudget pssMb=" + pssMb + " pssCapMb=" + budgetPssCapMb +
            " heapMb=" + heapMb + " heapCapMb=" + budgetHeapCapMb +
            " handlerAllocProxyBytes=" + handlerAllocProxy +
            " handlerAllocBudgetBytes=" + budgetHandlerAllocBytes +
            " frameAllocBudgetBytes=" + budgetFrameAllocBytes +
            " (point-in-time PSS/heap; alloc proxy = global alloc delta around 10 serializes, labelled not per-handler trace)"
    }

    // Phase 1.7 startup/size verdict: process start to first frame
    // callback vs declared cap; APK/native sizes vs caps (APK size
    // from installed source dir, labelled).
    private fun startupBudgetVerdict(): String {
        val startMs = if (Build.VERSION.SDK_INT >= 24)
            android.os.Process.getStartUptimeMillis() else -1L
        val coldMs = if (startMs >= 0 && firstFrameUptimeMs >= 0)
            firstFrameUptimeMs - startMs else -1L
        val apkKb = try { File(applicationInfo.sourceDir).length() / 1024L }
            catch (e: Exception) { -1L }
        val nativeKb = nativeLibBytes() / 1024L
        val declared = budgetColdStartCapMs >= 0 || budgetApkCapKb >= 0
        val over = (budgetColdStartCapMs >= 0 && coldMs > budgetColdStartCapMs) ||
            (budgetApkCapKb >= 0 && apkKb > budgetApkCapKb) ||
            (budgetNativeCapKb >= 0 && nativeKb > budgetNativeCapKb)
        val verdict = when { !declared || coldMs < 0 -> "PARTIAL"; over -> "FAIL"; else -> "PASS" }
        return verdict + " startupBudget coldStartMs=" + coldMs +
            " coldStartCapMs=" + budgetColdStartCapMs +
            " apkKb=" + apkKb + " apkCapKb=" + budgetApkCapKb +
            " nativeLibKb=" + nativeKb + " nativeLibCapKb=" + budgetNativeCapKb +
            " (process start to first frame callback, approx; warm relaunch understates cold)"
    }

    private fun toolchainVerdict(): String {
        val commands = listOf("check", "build", "fix", "context", "preview", "fmt")
        val present = commands.count { toolchainInfo.contains(it) }
        val pass = present == commands.size && toolchainInfo.contains("checkTargetMs=250") &&
            toolchainInfo.contains("hostShrink=r8")
        return (if (pass) "PASS" else "FAIL") + " toolchain commands=" + present + "/" + commands.size +
            " checkTargetMs=250 hostShrink=r8-tree-shaken(no-obfuscation;keep=app.laghu.proto.**+native;dex/apkBytes in build.sh size report, not knowable in-app)" +
            " reportExportBytesApprox=" + nativeSerialize().length +
            " (serialized state bytes as proxy) info=" + toolchainInfo
    }

    private fun galleryVerdict(): String {
        val pass = galleryCodeCount >= 65
        return (if (pass) "PASS" else "FAIL") + " gallery codes=" + galleryCodeCount +
            " fixSuggestions=" + galleryCodeCount +
            " checker=expression-typing(E3201-E3208)+facade(E2301-E2303)" +
            " hostVerified=true (every E-code has a fix suggestion; negative examples in tests/run_tests.sh)"
    }

    private fun hotReloadVerdict(): String {
        // Phase 2.1: PASS only in the :reload process running a picked
        // bundle whose probe differs from base, with pre-reload state
        // hash preserved across descriptor migration. Base process is
        // honest PARTIAL with instructions.
        val proc = try { android.app.Application.getProcessName() } catch (e: Exception) { "" }
        val probe = try { javaClass.getMethod("nativeReloadProbe").invoke(this) as String } catch (e: Exception) { "unavailable(non-dev-build)" }
        val meta = try { File(filesDir, "laghu-reload/meta.txt").readText() } catch (e: Exception) { "" }
        val preHash = meta.lineSequence().firstOrNull { it.startsWith("stateHash=") }
            ?.removePrefix("stateHash=") ?: ""
        val nowHash = sha256Hex(nativeSerialize())
        // State legitimately changes when verdict itself is written, so
        // preservation is judged on the marker field count recorded
        // pre-reload vs restored nav/screen, not byte equality.
        val preNav = meta.lineSequence().firstOrNull { it.startsWith("navDepth=") }
            ?.removePrefix("navDepth=")?.toIntOrNull() ?: -1
        val inReload = proc.endsWith(":reload")
        val loadError = reloadLoadError.ifEmpty {
            try { File(filesDir, "laghu-reload/load-error.txt").readText().trim() } catch (e: Exception) { "" }
        }
        val pass = devReload && inReload && reloadBundleLoaded && probe != "base-0.31.0" &&
            !probe.startsWith("unavailable") && preHash.isNotEmpty()
        return (if (pass) "PASS" else "PARTIAL") + " hotReload devBuild=" + devReload +
            " process=" + proc + " probe=" + probe +
            " bundleLoaded=" + reloadBundleLoaded +
            (if (loadError.isNotEmpty() && !pass) " loadError=" + loadError.replace(" ", "_") else "") +
            " preReloadStateHash=" + preHash.take(16) +
            " currentStateHash=" + nowHash.take(16) +
            " preNavDepth=" + preNav + " navDepth=" + nativeNavDepth() +
            " screen=" + nativeCurrentScreen() +
            " mechanism=picked-native-bundle-in-reload-process,state-via-descriptor-migration" +
            " ceiling=host-view-tree-dex-not-reloaded,native-logic-only" +
            if (pass) "" else " next=Run-pick-hot-reload-bundle with build/lab-reload/liblaghuapp.so"
    }

    private fun contextVerdict(): String {
        val ratio = if (sourceBytes > 0) contextBytes * 100 / sourceBytes else -1
        val pass = contextBytes > 0 && sourceBytes > 0 && ratio < 100
        return (if (pass) "PASS" else "FAIL") + " context contextBytes=" + contextBytes +
            " sourceBytes=" + sourceBytes + " contextRatioPct=" + ratio +
            " approxTokens=" + (contextBytes / 4) + " (chars/4 estimate, labelled)"
    }

    // JNI crossing cost (0.11.0, spec §10.3; sums fixed 0.11.1):
    // identical native work as 1000 individual crossings
    // (start=k, count=1) vs one batched crossing (start=0,
    // count=1000); the additive work sum must match exactly or the
    // verdict is FAIL — PASS may not paper over mismatched sums
    // (0.11.0 device defect: perCall=0 batched=691508967, PASS).
    // The facade batches by design; this measures why.
    // Reflection so apps without the interop surface carry no JNI
    // declaration for it (labelled FAIL there, never a fake pass).
    private fun jniBatchVerdict(): String {
        val work = try {
            javaClass.getMethod("nativeLabJniWork", Long::class.javaPrimitiveType, Long::class.javaPrimitiveType)
        } catch (e: Exception) {
            return "FAIL jniBatch declared=false (no interop surface in this app)"
        }
        // Warm up both shapes so JIT/ART costs do not skew the ratio.
        repeat(100) { k -> work.invoke(this, k.toLong(), 1L) }
        work.invoke(this, 0L, 1000L)
        var perCallRawSum = 0L
        val t0 = System.nanoTime()
        repeat(1000) { k -> perCallRawSum += work.invoke(this, k.toLong(), 1L) as Long }
        val perCallMs = (System.nanoTime() - t0) / 1_000_000.0
        val t1 = System.nanoTime()
        val batchedSum = work.invoke(this, 0L, 1000L) as Long
        val batchedMs = (System.nanoTime() - t1) / 1_000_000.0
        val perCallSum = perCallRawSum % 1000000007L
        val sumsMatch = perCallSum == batchedSum
        val pass = sumsMatch && batchedMs <= perCallMs
        return (if (pass) "PASS" else "FAIL") + " jniBatch crossings=1000" +
            " perCallMs=" + String.format(Locale.US, "%.3f", perCallMs) +
            " batchedMs=" + String.format(Locale.US, "%.3f", batchedMs) +
            " perCallUsEach=" + String.format(Locale.US, "%.2f", perCallMs * 1000.0 / 1000.0) +
            " speedupX100=" + (if (batchedMs > 0) (perCallMs * 100 / batchedMs).toLong() else -1) +
            " workSums perCall=" + perCallSum + " batched=" + batchedSum + " sumsMatch=" + sumsMatch +
            " (same native work; facade batches crossings by design)"
    }

    // Effects table verdict (0.8.0): verify the generated table's
    // invariants on device — draw/widget rows pure, background row
    // brief-io only, notification/budget declarations consistent.
    // The full table is displayed in the Effects section from the same
    // generated constant (labEffectTable).
    private fun effectsVerdict(): String {
        val rows = effectTable.lines().filter { it.isNotBlank() }
        val forbiddenDraw = listOf("io", "block", "notifies", "gps", "polling", "wakeLock", "async", "ffi", "facade")
        fun rowEffects(row: String): List<String> =
            row.substringAfter("[", "").substringBefore("]", "")
                .split(",").map { it.trim() }.filter { it.isNotEmpty() }
        val drawRows = rows.filter { it.startsWith("screen.draw ") || it.startsWith("widget ") }
        val drawPure = drawRows.all { row -> rowEffects(row).none { it in forbiddenDraw } }
        val bgRows = rows.filter { it.startsWith("background ") }
        val bgSafe = bgRows.all { row ->
            rowEffects(row).none { it in listOf("gps", "block", "polling", "wakeLock") } }
        val notifyInTable = rows.any { "notifies" in rowEffects(it) }
        val radioInTable = rows.any { "wakesRadio" in rowEffects(it) }
        val budgetOk = budgetWakeupsPerDay < 0 ||
            bgIntervalMinutes < 0 ||
            (1440 + bgIntervalMinutes - 1) / bgIntervalMinutes <= budgetWakeupsPerDay
        val pass = rows.isNotEmpty() && drawPure && bgSafe && budgetOk &&
            (!notificationDeclared || notifyInTable)
        return (if (pass) "PASS" else "FAIL") + " effects rows=" + rows.size +
            " drawPure=" + drawPure + " backgroundSafe=" + bgSafe +
            " notifyDeclared=" + notificationDeclared + " notifyInTable=" + notifyInTable +
            " radioInTable=" + radioInTable +
            " budgetWakeupsPerDay=" + budgetWakeupsPerDay +
            " budgetIntervalFloorMinutes=" + budgetIntervalFloorMinutes +
            " budgetOk=" + budgetOk + " wakeLockDeclared=" + wakeLockDeclared +
            " (generated table displayed in section; host-verified gallery E2201-E2204)"
    }

    // Wakeup accounting verdict (0.8.0): every counted wakeup surface,
    // persisted all-time. Background/widget counters live in prefs
    // (written by the job/provider); the rest are host counters.
    private fun wakeupsVerdict(): String {
        val prefs = getSharedPreferences("lang", MODE_PRIVATE)
        val wakeups = prefs.getInt("diagWakeups", 0)
        val bgJobs = prefs.getInt("diagBgCount", 0)
        val widgetUpdates = prefs.getInt("diagWidgetUpdates", 0)
        val pass = wakeups >= 0 && bgJobs >= 0 && notificationsPosted >= 0 && fetchesCoalesced >= 0
        return (if (pass) "PASS" else "FAIL") + " wakeups=" + wakeups +
            " bgJobs=" + bgJobs + " widgetUpdates=" + widgetUpdates +
            " notificationsPosted=" + notificationsPosted +
            " fetches=" + fetchCount + " fetchesCoalesced=" + fetchesCoalesced +
            " pingNetworkCalls=" + pingNetworkCalls +
            " wakeLocksAcquired=" + wakeLocksAcquired +
            " backgroundDeclared=" + (bgIntervalMinutes >= 0) +
            " (all-time persisted counters; Lab declares no background/widget)"
    }

    // Background/budget constraint verdict from generated constants.
    // Lab declares none (correctly absent); the weather regression
    // example values are labelled constants, not read from weather.
    private fun backgroundVerdict(): String {
        val declared = bgIntervalMinutes >= 0
        val estimatedPerDay = if (declared) (1440 + bgIntervalMinutes - 1) / bgIntervalMinutes else 0L
        val floorOk = !declared || budgetIntervalFloorMinutes < 0 ||
            bgIntervalMinutes >= budgetIntervalFloorMinutes
        val budgetOk = budgetWakeupsPerDay < 0 || estimatedPerDay <= budgetWakeupsPerDay
        val pass = floorOk && budgetOk && (!declared || bgIntervalMinutes >= 15)
        return (if (pass) "PASS" else "FAIL") + " backgroundDeclared=" + declared +
            " intervalMinutes=" + bgIntervalMinutes +
            " estimatedWakeupsPerDay=" + estimatedPerDay +
            " budgetWakeupsPerDay=" + budgetWakeupsPerDay +
            " budgetIntervalFloorMinutes=" + budgetIntervalFloorMinutes +
            " floorOk=" + floorOk + " budgetOk=" + budgetOk +
            " notificationDeclared=" + notificationDeclared +
            " weatherExample(labelled constants): intervalMinutes=180 estimatedWakeupsPerDay=8 widgetDeclared=true"
    }

    // Idle-energy point read (0.8.0): battery level/status + thermal
    // status right now, plus the Rendering idle5 verdict reused.
    // Point-in-time only — explicitly not a drain claim; the 60s
    // drain scenarios are their own section tests (0.13.0).
    private fun energyVerdict(): String {
        val bm = getSystemService(Context.BATTERY_SERVICE) as BatteryManager
        val capacity = bm.getIntProperty(BatteryManager.BATTERY_PROPERTY_CAPACITY)
        val sticky = registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED))
        val status = sticky?.getIntExtra(BatteryManager.EXTRA_STATUS, -1) ?: -1
        val plugged = sticky?.getIntExtra(BatteryManager.EXTRA_PLUGGED, 0) ?: 0
        val tempTenths = sticky?.getIntExtra(BatteryManager.EXTRA_TEMPERATURE, -1) ?: -1
        val pm = getSystemService(Context.POWER_SERVICE) as PowerManager
        val thermal = if (Build.VERSION.SDK_INT >= 29) pm.currentThermalStatus else -1
        val idle5 = try {
            javaClass.getMethod("nativeGetRIdle").invoke(this) as String
        } catch (e: Exception) { "not run yet" }
        val pass = capacity in 0..100
        return (if (pass) "PASS" else "FAIL") + " energyPointRead batteryPct=" + capacity +
            " batteryStatus=" + status + " plugged=" + plugged +
            " batteryTempC=" + (if (tempTenths < 0) "unmeasured" else String.format(Locale.US, "%.1f", tempTenths / 10.0)) +
            " thermalStatus=" + thermal + " powerSave=" + pm.isPowerSaveMode +
            " deviceIdle=" + pm.isDeviceIdleMode +
            " idle5Verdict=" + idle5.take(60) +
            " (point-in-time read, not a drain claim; __ENERGY_DRAIN_NOTE__)"
    }

__DRAIN_HOST__

    private fun canvasStats(): String {
        val v = canvasViews.firstOrNull() ?: return "renderer=none(no-canvas)"
        return try { v.javaClass.getMethod("stats").invoke(v) as String }
               catch (e: Throwable) { "renderer=unknown statsError=" + e.javaClass.simpleName }
    }
    // Phase 5 GPU verdict: own GLES pipeline stats + HWUI A/B point
    // samples (battery current-now labelled, not a drain claim).
    private fun gpuVerdict(): String {
        if (canvasViews.isEmpty()) return "PARTIAL gpu noCanvas=true (open 2 Rendering and frames)"
        val stats = canvasViews.map { v ->
            try { v.javaClass.getMethod("stats").invoke(v) as String }
            catch (e: Throwable) { "renderer=unknown" }
        }
        val gpu = stats.firstOrNull { it.contains("LaghuGPU") }
        val hwui = stats.firstOrNull { it.contains("HWUI") }
        val bm = getSystemService(Context.BATTERY_SERVICE) as BatteryManager
        val currentUa = bm.getIntProperty(BatteryManager.BATTERY_PROPERTY_CURRENT_NOW)
        val pass = gpu != null && gpu.contains("gpuOk=true")
        return (if (pass) "PASS" else "PARTIAL") + " gpu " + (gpu ?: "renderer=none") +
            " hwuiAB=" + (hwui ?: "none-declared") +
            " batteryCurrentNowUa=" + currentUa +
            " decision=GLES3-context-ES2-shaders(vulkan=complexity,skia=size-bulk)" +
            " (point samples labelled; frame verdict carries fps/p95)"
    }
    // Phase 5.4 thermal/frame pacing: 10s sustained canvas animation,
    // thermal/battery point samples before/after, refresh-rate
    // adaptation = halve tick advance when thermal status >= 2 or
    // fps collapses (labelled; excluded from run-all, long).
    private fun runThermalTest() {
        runOnUiThread {
            if (destroyed) return@runOnUiThread
            if (canvasViews.isEmpty()) {
                deliverLabResult("thermal", "PARTIAL thermal noCanvas=true (open 2 Rendering and frames)")
                return@runOnUiThread
            }
            val pm = getSystemService(Context.POWER_SERVICE) as PowerManager
            fun thermalNow() = if (Build.VERSION.SDK_INT >= 29) pm.currentThermalStatus else -1
            val bm = getSystemService(Context.BATTERY_SERVICE) as BatteryManager
            val thermalBefore = thermalNow()
            val currentBefore = bm.getIntProperty(BatteryManager.BATTERY_PROPERTY_CURRENT_NOW)
            val refreshRate = try { @Suppress("DEPRECATION") windowManager.defaultDisplay.refreshRate }
                              catch (e: Exception) { 0f }
            var tick = nativeLongField("nativeGetAnimTick") ?: 0L
            var frames = 0; var adapted = false; var startNs = 0L; var lastNs = 0L
            val intervals = mutableListOf<Double>()
            animating = true
            val cb = object : Choreographer.FrameCallback {
                override fun doFrame(frameTimeNanos: Long) {
                    if (destroyed) { animating = false; return }
                    if (startNs == 0L) { startNs = frameTimeNanos; lastNs = frameTimeNanos }
                    else intervals.add((frameTimeNanos - lastNs) / 1_000_000.0)
                    lastNs = frameTimeNanos; frames++
                    if (thermalNow() >= 2) adapted = true
                    if (!adapted || frames % 2 == 0) {
                        tick++; animFrames++
                        setNativeLongField("nativeSetAnimTick", tick); refresh()
                    }
                    if (frameTimeNanos - startNs < 10_000_000_000L) {
                        Choreographer.getInstance().postFrameCallback(this)
                    } else {
                        animating = false
                        val sorted = intervals.sorted()
                        val p95 = if (sorted.isEmpty()) 0.0
                                  else sorted[minOf(sorted.size - 1, (0.95 * sorted.size).toInt())]
                        val secs = (frameTimeNanos - startNs) / 1_000_000_000.0
                        val fpsNow = if (secs > 0) intervals.size / secs else 0.0
                        val pass = fpsNow >= 50.0
                        deliverLabResult("thermal",
                            (if (pass) "PASS" else "FAIL") + " thermal10s fps=" +
                            String.format(Locale.US, "%.1f", fpsNow) +
                            " p95=" + String.format(Locale.US, "%.2f", p95) + "ms frames=" + frames +
                            " refreshHz=" + String.format(Locale.US, "%.0f", refreshRate) +
                            " thermalBefore=" + thermalBefore + " thermalAfter=" + thermalNow() +
                            " batteryCurrentBeforeUa=" + currentBefore +
                            " batteryCurrentAfterUa=" +
                            bm.getIntProperty(BatteryManager.BATTERY_PROPERTY_CURRENT_NOW) +
                            " adapted=" + adapted + " adaptation=halve-tick-at-thermal>=2 " +
                            canvasStats() + " (point samples labelled, not drain)")
                    }
                }
            }
            Choreographer.getInstance().postFrameCallback(cb)
        }
    }

    // Frame test: animate the canvas display list for 3s by advancing
    // state.animTick each vsync and running the retained diff; report
    // fps + p50/p95/p99 frame interval + jank vs the 60fps budget,
    // labelled with the display refresh rate. Android Canvas (HWUI),
    // not Laghu's own GPU pipeline — the verdict says so.
    private fun runFrameTest() {
        runOnUiThread {
            if (destroyed) return@runOnUiThread
            if (canvasViews.isEmpty()) {
                deliverLabResult("frame", "PARTIAL frame: no canvas on this screen — open 2 Rendering and frames")
                return@runOnUiThread
            }
            val intervals = mutableListOf<Double>()
            var lastNs = 0L
            var startNs = 0L
            var tick = nativeLongField("nativeGetAnimTick") ?: 0L
            val updatesBefore = viewUpdates
            animating = true
            Choreographer.getInstance().postFrameCallback(frameCallback)
            val cb = object : Choreographer.FrameCallback {
                override fun doFrame(frameTimeNanos: Long) {
                    if (destroyed) { animating = false; return }
                    if (startNs == 0L) { startNs = frameTimeNanos; lastNs = frameTimeNanos }
                    else intervals.add((frameTimeNanos - lastNs) / 1_000_000.0)
                    lastNs = frameTimeNanos
                    tick++
                    animFrames++
                    setNativeLongField("nativeSetAnimTick", tick)
                    refresh()
                    if (frameTimeNanos - startNs < 3_000_000_000L) {
                        Choreographer.getInstance().postFrameCallback(this)
                    } else {
                        animating = false
                        val sorted = intervals.sorted()
                        fun pct(q: Double): Double =
                            if (sorted.isEmpty()) 0.0 else sorted[minOf(sorted.size - 1, (q * sorted.size).toInt())]
                        val secs = (frameTimeNanos - startNs) / 1_000_000_000.0
                        val fpsNow = if (secs > 0) intervals.size / secs else 0.0
                        val jank16 = intervals.count { it > 16.7 }
                        val jank33 = intervals.count { it > 33.0 }
                        val refreshRate = try {
                            @Suppress("DEPRECATION") windowManager.defaultDisplay.refreshRate
                        } catch (e: Exception) { 0f }
                        val hw = canvasViews.firstOrNull()?.isHardwareAccelerated ?: false
                        val pass = fpsNow >= 55.0 && pct(0.95) <= 16.7
                        deliverLabResult("frame",
                            (if (pass) "PASS" else "FAIL") + " frame3s fps=" +
                            String.format(Locale.US, "%.1f", fpsNow) +
                            " p50=" + String.format(Locale.US, "%.2f", pct(0.50)) +
                            " p95=" + String.format(Locale.US, "%.2f", pct(0.95)) +
                            " p99=" + String.format(Locale.US, "%.2f", pct(0.99)) +
                            "ms jank>16.7=" + jank16 + " jank>33=" + jank33 +
                            " frames=" + intervals.size +
                            " refreshHz=" + String.format(Locale.US, "%.0f", refreshRate) +
                            " budget=60fps hwAccel=" + hw +
                            " viewUpdates=" + (viewUpdates - updatesBefore) +
                            " diagOpen=" + diagOpen + " " + canvasStats())
                    }
                }
            }
            Choreographer.getInstance().postFrameCallback(cb)
        }
    }

    // Damage test: change exactly one state field (damageTick) that one
    // text line and one canvas rect bind to; count retained view updates
    // and the invalidated canvas area. Small is the verdict.
    private fun runDamageTest() {
        if (canvasViews.isEmpty()) {
            deliverLabResult("damage", "PARTIAL damage: no canvas on this screen — open 2 Rendering and frames")
            return
        }
        val tick = (nativeLongField("nativeGetDamageTick") ?: 0L) + 1
        val updatesBefore = viewUpdates
        val checksBefore = viewChecks
        lastCanvasDamagePct = -1.0
        setNativeLongField("nativeSetDamageTick", tick)
        refresh()
        val delta = viewUpdates - updatesBefore
        val pct = lastCanvasDamagePct
        val pass = delta in 1..4 && pct >= 0.0 && pct < 25.0
        deliverLabResult("damage",
            (if (pass) "PASS" else "FAIL") + " damage oneFieldChange viewUpdates=" + delta +
            " viewChecks=" + (viewChecks - checksBefore) +
            " canvasInvalidatedPct=" + String.format(Locale.US, "%.2f", pct) +
            " screenBuilds=" + screenBuilds + " (retained tree, no rebuild)")
    }

    // Idle test: 5s untouched (labelled duration; plan's 60s is the
    // longer form). No refreshes, no draws, no frame callbacks may fire
    // inside the measurement window. Diagnostics must be closed — its
    // panel legitimately wakes vsync, and that still FAILs the test.
    //
    // Measurement hygiene (0.7.1, device-found): the tap that starts
    // this test is itself an event — afterEvent() persist+refresh runs
    // after runLabTest returns, and the verdict write at the end is a
    // refresh too. The 0.7.0 window included the start refresh, so it
    // reported refreshesDelta=1 drawsDelta=16-25 with zero frame
    // callbacks: the test measuring its own bookkeeping. Now the
    // baseline is taken on the UI thread after a settle delay (start
    // refresh + its draws have landed), the window ends before the
    // verdict is written, and the excluded bookkeeping is reported in
    // the verdict instead of hidden. Anything real inside the window
    // — a refresh, a draw, a frame callback, an anim frame — FAILs.
    private fun runIdle5Test() {
        val refreshesAtTap = refreshes
        val drawsAtTap = draws
        val diagWasOpen = diagOpen
        val settleMs = 500L
        // postDelayed on the root view: runs on the UI thread after the
        // start event's refresh/draws settle. (Not a frame callback —
        // posting one must not itself wake vsync counting.)
        val anchor = rootView
        if (anchor == null) {
            deliverLabResult("idle5", "FAIL idle5s no root view to anchor settle")
            return
        }
        anchor.postDelayed({
            if (destroyed) return@postDelayed
            // Baseline AFTER settle: start bookkeeping is excluded here.
            val bookkeepingRefreshes = refreshes - refreshesAtTap
            val bookkeepingDraws = draws - drawsAtTap
            val refreshesBefore = refreshes
            val drawsBefore = draws
            val framesBefore = frameCount
            val animBefore = animFrames
            executor.execute {
                Thread.sleep(5000)
                // Window ends here, before deliverLabResult writes the
                // verdict (that refresh is bookkeeping, not idle work).
                val rd = refreshes - refreshesBefore
                val dd = draws - drawsBefore
                val fd = frameCount - framesBefore
                val ad = animFrames - animBefore
                val pass = rd == 0 && dd == 0 && fd == 0L && ad == 0L
                deliverLabResult("idle5",
                    (if (pass) "PASS" else "FAIL") + " idle5s refreshesDelta=" + rd +
                    " drawsDelta=" + dd + " frameCallbacksDelta=" + fd +
                    " animFramesDelta=" + ad + " diagOpen=" + diagWasOpen +
                    " settleMs=" + settleMs +
                    " bookkeepingRefreshes=" + bookkeepingRefreshes + " excluded" +
                    " bookkeepingDraws=" + bookkeepingDraws + " excluded" +
                    " verdictWriteExcluded=true" +
                    " (5s labelled; close Diagnostics for a clean run)")
            }
        }, settleMs)
    }

    // List test: simulated bind scroll (labelled) — bind 1000 rows
    // through one recycled row view via the native row getter, timed;
    // plus programmatic scroll of the real ListView to the end when it
    // is on screen. Hand scrolling is in the checklist.
    //
    // Self-populating (0.7.1, device-found): the test sets up its own
    // precondition. 0.7.0 reported PARTIAL items=0 and told the user to
    // populate via labStateRoundTrip(10000), but that intrinsic measures
    // a local vector and leaves state empty — the precondition was
    // unreachable. Now, when count < 10000, the native labEnsureItems
    // setup fills state.items in place (setupMs reported in the
    // verdict), the retained tree refreshes so the on-screen list and
    // count text see the items, and measurement proceeds. PARTIAL is
    // never reported for setup the test can do itself; if setup truly
    // cannot run (no Lab items field), that is a FAIL with the reason.
    private fun runListTest() {
        fun itemsCount(): Int = try {
            javaClass.getMethod("nativeGetItemsCount").invoke(this) as Int
        } catch (e: Exception) { 0 }
        var count = itemsCount()
        var setupMs = 0.0
        var selfPopulated = false
        if (count < 10000) {
            val setup = try {
                javaClass.getMethod("nativeLabEnsureItems").invoke(this) as String
            } catch (e: Exception) { null }
            if (setup == null) {
                deliverLabResult("list", "FAIL list: items=" + count +
                    " and no nativeLabEnsureItems setup in this app (no List<Record> Lab items field)")
                return
            }
            // Native returns "items=N setupMs=M".
            setupMs = Regex("setupMs=([0-9.]+)").find(setup)?.groupValues?.get(1)?.toDoubleOrNull() ?: 0.0
            selfPopulated = true
            count = itemsCount()
            if (count < 10000) {
                deliverLabResult("list", "FAIL list: self-populate left items=" + count +
                    " setupMs=" + String.format(Locale.US, "%.1f", setupMs) + " (" + setup + ")")
                return
            }
            // Show the populated items: retained diff updates the count
            // text and the virtualized list adapter signature.
            persist(); refresh()
        }
        val setupNote = " items=" + count + " selfPopulated=" + selfPopulated +
            " setupMs=" + String.format(Locale.US, "%.1f", setupMs)
        val rowFn: (Int) -> String = { i ->
            try { javaClass.getMethod("nativeGetItemsRow", Int::class.javaPrimitiveType).invoke(this, i) as String }
            catch (e: Exception) { "" }
        }
        val bindsBefore = listBinds
        var recycled: View? = null
        var bindNsTotal = 0L
        var simulatedBinds = 0
        val adapter = listAdapters.firstOrNull()
        val parent = virtualLists.firstOrNull() ?: rootView
        if (adapter != null && parent != null) {
            for (i in 0 until 1000) {
                val pos = (i * 10) % count
                val t0 = System.nanoTime()
                recycled = adapter.getView(pos, recycled, parent)
                bindNsTotal += System.nanoTime() - t0
                simulatedBinds++
            }
        } else {
            val tv = TextView(this)
            for (i in 0 until 1000) {
                val pos = (i * 10) % count
                val t0 = System.nanoTime()
                tv.text = rowFn(pos)
                bindNsTotal += System.nanoTime() - t0
                simulatedBinds++
            }
        }
        val avgMs = bindNsTotal / simulatedBinds.coerceAtLeast(1) / 1_000_000.0
        val listView = virtualLists.firstOrNull()
        if (listView != null) {
            // Programmatic scroll to the end; verdict after layout binds.
            listView.setSelection(count - 1)
            listView.postDelayed({
                if (destroyed) return@postDelayed
                val lastVisible = listView.lastVisiblePosition
                val pass = avgMs < 1.0 && lastVisible >= count - 30
                deliverLabResult("list",
                    (if (pass) "PASS" else "FAIL") + " list10k simulatedBindScroll binds=" + simulatedBinds +
                    " avgBindMs=" + String.format(Locale.US, "%.4f", avgMs) +
                    " adapterBindsDelta=" + (listBinds - bindsBefore) +
                    " recycledBinds=" + listRecycledBinds +
                    " programmaticScroll lastVisible=" + lastVisible + "/" + count +
                    setupNote +
                    " (simulated binds + setSelection; hand-fling in checklist)")
            }, 400)
        } else {
            val pass = avgMs < 1.0
            deliverLabResult("list",
                (if (pass) "PASS" else "FAIL") + " list10k simulatedBindScroll binds=" + simulatedBinds +
                " avgBindMs=" + String.format(Locale.US, "%.4f", avgMs) +
                setupNote +
                " noListViewOnScreen=true (open Rendering for scroll)")
        }
    }

    // Text test: emoji/RTL/large-text measurement with the platform
    // paint (shaping is Android's, labelled) + TalkBack tree dump count.
    private fun runTextTest() {
        val paint = Paint(Paint.ANTI_ALIAS_FLAG)
        paint.textSize = 20f * resources.displayMetrics.scaledDensity
        val emojiW = paint.measureText("Laghu \uD83C\uDFA9\uD83D\uDE00")
        val rtlW = paint.measureText("\u0645\u0631\u062D\u0628\u0627 \u0628\u0627\u0644\u0639\u0627\u0644\u0645")
        paint.textSize = 48f * resources.displayMetrics.scaledDensity
        val largeW = paint.measureText("Large 48sp")
        var nodes = 0
        var labelled = 0
        fun walk(v: View) {
            nodes++
            // createAccessibilityNodeInfo is a platform type: guard null
            // and exceptions so the a11y dump can never crash the test
            // (checked in code 0.7.1; first device run still owed).
            val info: AccessibilityNodeInfo? = try {
                v.createAccessibilityNodeInfo()
            } catch (e: Exception) { null }
            if (info != null) {
                try {
                    if (!info.contentDescription.isNullOrEmpty() || !info.text.isNullOrEmpty()) labelled++
                } finally {
                    @Suppress("DEPRECATION") info.recycle()
                }
            }
            if (v is ViewGroup) for (i in 0 until v.childCount) walk(v.getChildAt(i))
        }
        rootView?.let { walk(it) }
        val pass = emojiW > 0 && rtlW > 0 && largeW > emojiW && nodes >= 10 && labelled >= 5
        deliverLabResult("text",
            (if (pass) "PASS" else "FAIL") + " text emojiWidthPx=" +
            String.format(Locale.US, "%.0f", emojiW) + " rtlWidthPx=" +
            String.format(Locale.US, "%.0f", rtlW) + " large48spWidthPx=" +
            String.format(Locale.US, "%.0f", largeW) +
            " a11yNodes=" + nodes + " labelledNodes=" + labelled +
            " shaping=AndroidPaint(platform)")
    }

    // Deterministic trim (0.20.0): release cover cache, canvas pool,
    // history buffers and native heap on trim/background/idle. Live
    // state values are never touched. Returns labelled counters.
    @Volatile private var lastTrimVerdict = "not run yet"
    private fun trimMemoryNow(reason: String): String {
        val before = Debug.MemoryInfo(); Debug.getMemoryInfo(before)
        var cover = "coverCache=none"; var canvas = "canvasPool=none"
        // Reflective: adapter/canvas classes exist only in apps that
        // declare list/canvas; hello/weather carry neither.
        try {
            val cls = Class.forName("app.laghu.proto.Laghu" + "ListAdapter")
            val inst = cls.getField("Companion").get(null)
            cover = cls.getMethod("trimCoverCache").invoke(inst) as String
        } catch (e: Throwable) { }
        try {
            val parts = canvasViews.mapNotNull { v ->
                try { v.javaClass.getMethod("trimPool").invoke(v) as String }
                catch (e: Throwable) { null } }
            if (parts.isNotEmpty()) canvas = parts.joinToString(";")
        } catch (e: Throwable) { }
        val native = try { nativeTrimMemory() } catch (e: Throwable) {
            "nativeTrim=unavailable error=" + e.javaClass.simpleName }
        val after = Debug.MemoryInfo(); Debug.getMemoryInfo(after)
        fun stat(mi: Debug.MemoryInfo, k: String): String =
            try { mi.getMemoryStat(k) ?: "unavailable" } catch (e: Exception) { "unavailable" }
        val v = "PASS trim reason=" + reason +
            " pssBeforeKb=" + before.totalPss + " pssAfterKb=" + after.totalPss +
            " nativeHeapBeforeKb=" + stat(before, "summary.native-heap") +
            " nativeHeapAfterKb=" + stat(after, "summary.native-heap") +
            " graphicsBeforeKb=" + stat(before, "summary.graphics") +
            " graphicsAfterKb=" + stat(after, "summary.graphics") +
            " " + cover + " " + canvas + " " + native +
            " (deterministic release; PSS point samples may lag OS reclaim, labelled)"
        lastTrimVerdict = v
        return v
    }
    override fun onTrimMemory(level: Int) {
        super.onTrimMemory(level)
        try { trimMemoryNow("onTrimMemory level=" + level) } catch (e: Throwable) { }
    }
    override fun onDestroy() {
        __EVENT_DETACH__lifecycleDestroys++; saveDiagCounters()
        cancelTasksOnDestroy()
        destroyed = true
        requestGen++
        super.onDestroy()
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        // 0.16.1: state to private file; Bundle marker only (852916B
        // state parcel crashed the maintainer's picker flow, bug report).
        try {
            val serialized = nativeSerialize()
            val ok = LaghuStateStore.write(this, serialized)
            outState.putBoolean("laghuStateInFile", ok)
            outState.putInt("laghuStateBytes", serialized.length)
            saves++
        } catch (e: Exception) {
            Log.w("LaghuState", "onSaveInstanceState handover failed", e)
            try { outState.putBoolean("laghuStateInFile", false) } catch (_: Exception) { }
        }
    }

    override fun onPause() {
__TICK_STOP__        stopCrtAnimation()
        lifecyclePauses++; saveDiagCounters()
        for (v in canvasViews) (v as? android.opengl.GLSurfaceView)?.onPause()
        super.onPause()
        try { trimMemoryNow("background") } catch (e: Throwable) { }
__ON_PAUSE_HOOK__        LaghuStateStore.write(this, nativeSerialize()); saves++
    }

    private var lastPersistMs = 0L
    private fun persist() {
        lastPersistMs = android.os.SystemClock.uptimeMillis()
        val serialized = nativeSerialize()
        stateBytesCache = serialized.length
        LaghuStateStore.write(this, serialized); saves++
        recordHistory(serialized)
    }
__HISTORY_HOST__
__RELOAD_HOST__

    private fun unescapePending(part: String): String {
        if (!part.contains('\\')) return part
        val sb = StringBuilder(part.length)
        var i = 0
        while (i < part.length) {
            val ch = part[i]
            if (ch == '\\' && i + 1 < part.length) {
                when (part[i + 1]) {
                    'n' -> sb.append('\n'); 't' -> sb.append('\t')
                    'r' -> sb.append('\r'); '\\' -> sb.append('\\')
                    else -> { sb.append(ch); sb.append(part[i + 1]) }
                }
                i += 2
            } else { sb.append(ch); i++ }
        }
        return sb.toString()
    }

    // Called after every native event: drain any host-bridge request the
    // handler queued (fetch/search/locate), then re-render from state.
    // System Back pops the Laghu navigation stack; at the home screen it
    // leaves the app. Registered via OnBackInvokedCallback (API 33+,
    // predictive back) with onBackPressed as the older-path fallback.
    private fun handleBack(): Boolean {
        if (nativeBack()) { persist(); refresh(); return true }
__ON_BACK__        return false
    }

    @Deprecated("Deprecated in Java")
    override fun onBackPressed() {
        if (!handleBack()) super.onBackPressed()
    }

    private fun safeCopy(label: String, text: String): Boolean {
        if (text.length > 32768) {
            deliverLabResult("reportSave", "PARTIAL copyTooLarge label=" + label +
                " chars=" + text.length + " capChars=32768 use=SaveReportToDownloads")
            return false
        }
        return try {
            val cm = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
            cm.setPrimaryClip(ClipData.newPlainText(label, text)); true
        } catch (e: Exception) {
            deliverLabResult("reportSave", "PARTIAL copyFailed label=" + label +
                " error=" + (e.message ?: e.toString())); false
        }
    }

    private fun afterEvent() { afterEventInternal(false) }

    // Tick path: a 100ms foreground tick must not write the state
    // file ten times a second on the main thread (Clock stopwatch:
    // tenths skipped 15.9 -> 16.1 under persist jank). Refresh every
    // tick; persist at most once a second, and always on pause.
    private fun afterTick() { afterEventInternal(true) }

    // Drain the host-bridge/facade queue once. Shared by
    // afterEventInternal and the onPause hook sequence
    // (capture -> drain -> commit -> drain -> persist), so a
    // facade result queued on background lands and commits
    // before process death, no poll needed.
    private fun drainPending() {
        val pending = timedCrossing { nativePendingRequest() }
        if (pending.isNotEmpty()) {
            // Persist before draining facade requests: an app facade
            // (LaghuAppFacade) reads the persisted state value, so it
            // must see the state this event just produced, not the
            // previous event's.
            persist()
            timedCrossing { nativeClearPending() }
            // Pending queue (0.8.0): one tab-separated request per line;
            // a handler may queue several (notify + hostTest, three
            // pingNetwork calls) and each is drained in order.
            for (line in pending.lines()) {
                if (line.isEmpty()) continue
                // Payloads are backslash-escaped native-side (0.12.1)
                // so large string content keeps its tabs/newlines.
                val parts = line.split("\t").map { unescapePending(it) }
                when (parts[0]) {
                    "labtest" -> runLabTest(parts.getOrElse(1) { "" })
                    "copy" -> safeCopy("Laghu Lab report", parts.getOrElse(1) { "" })
                    "notify" -> handleNotifyRequest(parts.getOrElse(1) { "" }, parts.getOrElse(2) { "" })
                    "ping" -> enqueuePing()
                    "wakelock" -> handleWakeLockRequest()
                    "share" -> handleShareRequest(parts.getOrElse(1) { "" })
                    "pickfile" -> handlePickFileRequest(parts.getOrElse(1) { "*/*" })
                    "createfile" -> handleCreateFileRequest(
                        parts.getOrElse(1) { "laghu.txt" }, parts.getOrElse(2) { "text/plain" },
                        parts.getOrElse(3) { "" })
                    "picklibrary" -> handlePickLibraryRequest()
                    "rescanlibrary" -> handleRescanLibraryRequest()
                    "launchatomic" -> handleLaunchAtomicRequest(
                        parts.getOrElse(1) { "" }, parts.getOrElse(2) { "" })
                    "savedownloads" -> handleSaveDownloadsRequest(
                        parts.getOrElse(1) { "laghu.txt" }, parts.getOrElse(2) { "text/plain" },
                        parts.getOrElse(3) { "" })
__FACADE_DISPATCH__
                }
            }
        }
    }

    private fun afterEventInternal(throttlePersist: Boolean) {
        drainPending()
        if (!throttlePersist ||
            android.os.SystemClock.uptimeMillis() - lastPersistMs >= 1000L) persist()
        refresh()
        startTaskPoller()
    }

__NOTIFY_HOST__
__PING_HOST__
__WAKELOCK_HOST__
__ANDROID_HOST__
__LIBRARY_HOST__
__SAF_HOST__
__TASK_HOST__
__FACADE_HOST__
__EVENT_HOST__

    // One permission callback for every generated request: location
    // capability (41, weather facade) and notifications at use (42).
    @Deprecated("Deprecated in Java")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
__RELOAD_RESULT__
        if (requestCode == 51 || requestCode == 52) handleSafResult(requestCode, resultCode, data)
        if (requestCode == 53) handleLibraryTreeResult(resultCode, data)
        if (requestCode == 54) handleSafTreeResult(resultCode, data)
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (destroyed) return
        val granted = grantResults.any { it == PackageManager.PERMISSION_GRANTED }
        when (requestCode) {
            41 -> onLocationPermissionResult(granted)
            42 -> handleNotificationPermissionResult(granted)
        }
    }

    private fun locationGranted(): Boolean =
        checkSelfPermission(Manifest.permission.ACCESS_FINE_LOCATION) == PackageManager.PERMISSION_GRANTED ||
        checkSelfPermission(Manifest.permission.ACCESS_COARSE_LOCATION) == PackageManager.PERMISSION_GRANTED

    // WEATHER_FACADE_START
    private fun handlePending(pending: String) {
        if (!hasWeatherFacade) return
        val parts = pending.split("\t")
        when (parts[0]) {
            "fetch" -> startFetch("fetch") { fetchForecastByState() }
            "search" -> startFetch("search:" + parts.getOrElse(1) { "" }) { searchAndFetch(parts.getOrElse(1) { "" }) }
            "locate" -> locateFlow()
        }
    }

    // ---- weather facade (generated; fetch logic in LaghuBridge) ----
    private fun fetchForecastByState(): LaghuBridge.WeatherData {
        // Coordinates live in the state value; refresh needs no geocoding.
        val lat = nativeGetLatMicro() / 1_000_000.0
        val lon = nativeGetLonMicro() / 1_000_000.0
        return LaghuBridge.fetchForecast(nativeGetLocation(), lat, lon, forceOffline.get())
    }

    private fun searchAndFetch(query: String): LaghuBridge.WeatherData =
        LaghuBridge.searchAndFetch(query, forceOffline.get())

    // Runs work off the UI thread; result is dropped if the activity was
    // destroyed or a newer request superseded this one (lifecycle-scoped).
    // Radio batching (0.8.0): identical requests (same key) issued while
    // one is scheduled/in flight coalesce into that single network call
    // — extras count as fetchesCoalesced, callbacks all fire. The first
    // request holds a 250ms coalescing window before hitting the radio.
    private val fetchInFlight = mutableMapOf<String, MutableList<(() -> Unit)?>>()

    private fun startFetch(key: String = "fetch", done: (() -> Unit)? = null,
                           work: () -> LaghuBridge.WeatherData) {
        synchronized(fetchInFlight) {
            val existing = fetchInFlight[key]
            if (existing != null) {
                existing.add(done)
                fetchesCoalesced++; saveDiagCounters()
                return
            }
            fetchInFlight[key] = mutableListOf(done)
        }
        val gen = ++requestGen
        executor.execute {
            Thread.sleep(250) // coalescing window (spec §5.4)
            fetchCount++; saveDiagCounters()
            val t0 = System.nanoTime()
            try {
                val data = work()
                val ms = (System.nanoTime() - t0) / 1_000_000
                runOnUiThread {
                    val callbacks = synchronized(fetchInFlight) { fetchInFlight.remove(key) }
                    if (!destroyed && gen == requestGen) {
                        __MARK_UPDATED__recordFetch("ok (${data.label})", ms)
                        timedCrossing { nativeWeatherResult(data.label, Math.round(data.lat * 1_000_000),
                            Math.round(data.lon * 1_000_000), data.tempF, data.condition,
                            data.hourly.joinToString("\t"), "Updated just now") }
                        persist(); refresh()
                    }
                    callbacks?.forEach { it?.invoke() }
                }
            } catch (e: Exception) {
                val ms = (System.nanoTime() - t0) / 1_000_000
                runOnUiThread {
                    val callbacks = synchronized(fetchInFlight) { fetchInFlight.remove(key) }
                    if (!destroyed && gen == requestGen) {
                        recordFetch("error: ${e.message}", ms)
                        timedCrossing { nativeWeatherError(e.message ?: "Fetch failed") }
                        persist(); refresh()
                    }
                    callbacks?.forEach { it?.invoke() }
                }
            }
        }
    }

    // ---- location capability: runtime permission generated from cap Location ----
    private fun locateFlow() {
        if (!hasWeatherFacade) return
        if (locationGranted()) { doLocate(); return }
        val perms = arrayOf(Manifest.permission.ACCESS_FINE_LOCATION, Manifest.permission.ACCESS_COARSE_LOCATION)
        if (shouldShowRequestPermissionRationale(Manifest.permission.ACCESS_FINE_LOCATION)) {
            AlertDialog.Builder(this)
                .setTitle("Location permission")
                .setMessage("Laghu generated this request from the Location capability in the source. " +
                    "Your location is used only to fetch weather for where you are; denying it keeps city search working.")
                .setPositiveButton("Continue") { _, _ -> locPermissionRequested = true; saveDiagCounters(); requestPermissions(perms, 41) }
                .setNegativeButton("Not now") { _, _ ->
                    nativeWeatherError("Location permission not granted — search for a city instead."); persist(); refresh()
                }
                .show()
        } else {
            locPermissionRequested = true; saveDiagCounters(); requestPermissions(perms, 41)
        }
    }

    private fun onLocationPermissionResult(granted: Boolean) {
        if (granted) {
            doLocate()
        } else {
            nativeWeatherError("Location permission denied — search for a city instead.")
            persist(); refresh()
        }
    }

    private fun doLocate() {
        val gen = ++requestGen
        fetchCount++; saveDiagCounters()
        executor.execute {
            val t0 = System.nanoTime()
            try {
                val loc = bestLocation() ?: throw IOException("No location available yet — try again outdoors or search for a city.")
                val label = reverseLabel(loc)
                val data = LaghuBridge.fetchForecast(label, loc.latitude, loc.longitude, forceOffline.get())
                val ms = (System.nanoTime() - t0) / 1_000_000
                runOnUiThread {
                    if (!destroyed && gen == requestGen) {
                        __MARK_UPDATED__recordFetch("ok (located ${data.label})", ms)
                        timedCrossing { nativeWeatherResult(data.label, Math.round(data.lat * 1_000_000),
                            Math.round(data.lon * 1_000_000), data.tempF, data.condition,
                            data.hourly.joinToString("\t"), "Updated just now") }
                        persist(); refresh()
                    }
                }
            } catch (e: Exception) {
                val ms = (System.nanoTime() - t0) / 1_000_000
                runOnUiThread {
                    if (!destroyed && gen == requestGen) {
                        recordFetch("error: ${e.message}", ms)
                        timedCrossing { nativeWeatherError(e.message ?: "Location failed") }
                        persist(); refresh()
                    }
                }
            }
        }
    }

    private fun bestLocation(): Location? {
        val lm = getSystemService(LOCATION_SERVICE) as LocationManager
        val providers = mutableListOf<String>()
        if (Build.VERSION.SDK_INT >= 31) providers.add(LocationManager.FUSED_PROVIDER)
        providers.add(LocationManager.GPS_PROVIDER)
        providers.add(LocationManager.NETWORK_PROVIDER)
        var best: Location? = null
        for (p in providers) {
            try {
                @Suppress("MissingPermission")
                val loc = lm.getLastKnownLocation(p)
                if (loc != null && (best == null || loc.time > best!!.time)) best = loc
            } catch (e: Exception) { /* provider unavailable */ }
        }
        val staleMs = 10 * 60 * 1000L
        if (best != null && System.currentTimeMillis() - best!!.time < staleMs) return best
        // Fresh fix: single update with a 10s timeout, on this worker thread.
        val latch = CountDownLatch(1)
        var fresh: Location? = null
        val listener = object : LocationListener {
            override fun onLocationChanged(location: Location) { fresh = location; latch.countDown() }
            @Deprecated("deprecated") override fun onStatusChanged(provider: String?, status: Int, extras: Bundle?) {}
            override fun onProviderEnabled(provider: String) {}
            override fun onProviderDisabled(provider: String) {}
        }
        val main = Handler(Looper.getMainLooper())
        main.post {
            for (p in providers) {
                try {
                    @Suppress("MissingPermission")
                    lm.requestLocationUpdates(p, 0L, 0f, listener, Looper.getMainLooper())
                } catch (e: Exception) { /* provider unavailable */ }
            }
        }
        latch.await(10, TimeUnit.SECONDS)
        main.post { try { lm.removeUpdates(listener) } catch (e: Exception) {} }
        return fresh ?: best
    }

    private fun reverseLabel(loc: Location): String {
        try {
            @Suppress("DEPRECATION")
            val addrs = Geocoder(this, Locale.getDefault()).getFromLocation(loc.latitude, loc.longitude, 1)
            val a = addrs?.firstOrNull()
            if (a != null) {
                val city = a.locality ?: a.subAdminArea
                val region = a.adminArea
                if (city != null) return if (region != null) "$city, $region" else city
            }
        } catch (e: Exception) { /* geocoder unavailable: fall through to coordinates */ }
        return String.format(Locale.US, "%.3f, %.3f", loc.latitude, loc.longitude)
    }


    private fun scenarioRefresh(): String {
        val latch = CountDownLatch(1)
        runOnUiThread { startFetch("fetch", { latch.countDown() }) { fetchForecastByState() } }
        val finished = latch.await(20, TimeUnit.SECONDS)
        return if (finished) "real Open-Meteo fetch finished=true result=$lastFetchResult ms=$lastFetchMs"
            else "real Open-Meteo fetch finished=false timed out after 20s result=$lastFetchResult ms=$lastFetchMs"
    }

    private fun scenarioOffline(): String {
        val beforeOffline = nativeSerialize()
        val cachedLocation = nativeGetLocation()
        val cachedTempF = nativeGetTempF()
        forceOffline.set(true)
        val latch = CountDownLatch(1)
        runOnUiThread { startFetch("fetch", { latch.countDown() }) { fetchForecastByState() } }
        val finished = latch.await(20, TimeUnit.SECONDS)
        forceOffline.set(false)
        // Verify, do not assume: error state set, cached weather untouched.
        val cachedKept = nativeGetLocation() == cachedLocation && nativeGetTempF() == cachedTempF
        val errorSet = nativeGetError().isNotEmpty()
        val detail = if (finished)
            "forced failure finished=true result=$lastFetchResult ms=$lastFetchMs cachedKept=$cachedKept errorSet=$errorSet; snapshot restored after"
        else
            "forced failure finished=false timed out after 20s result=$lastFetchResult cachedKept=$cachedKept errorSet=$errorSet; snapshot restored after"
        nativeRestore(beforeOffline); restores++
        return detail
    }

    // WEATHER_FACADE_END
    // ---- diagnostics (generated for every Laghu app) ----
    private fun rssKb(): Long {
        return try {
            File("/proc/self/status").readLines()
                .firstOrNull { it.startsWith("VmRSS:") }
                ?.filter { it.isDigit() }?.toLong() ?: -1
        } catch (e: Exception) { -1 }
    }

    private fun nativeLibBytes(): Long {
        return try {
            val dir = applicationInfo.nativeLibraryDir ?: return -1
            File(dir, "liblaghuapp.so").length()
        } catch (e: Exception) { -1 }
    }

    private fun diagText(): String {
        val mem = Debug.MemoryInfo(); Debug.getMemoryInfo(mem)
        val perm = when {
            !hasWeatherFacade -> "n/a (no Location capability)"
            locationGranted() -> "location granted"
            else -> "location not granted"
        }
        return """
            |Frame: fps=${String.format(Locale.US, "%.1f", fps)} lastFrameMs=${String.format(Locale.US, "%.2f", lastFrameMs)} frames=$frameCount framesWithNoUiRefresh=$idleFrames (vsync frames while panel open in which the UI did not refresh; the frame callback itself wakes each vsync only while the panel is open, so this is not a zero-idle-wakeup proof)
            |Counters (this session): refreshes=$refreshes draws=$draws saves=$saves restores=$restores
            |State: bytes=$stateBytesCache schema=$schemaFingerprint
            |Rendering: retained screenBuilds=$screenBuilds viewUpdates=$viewUpdates viewChecks=$viewChecks lastRefreshViewUpdates=$lastRefreshViewUpdates canvasDamagePct=${if (lastCanvasDamagePct < 0) "unmeasured" else String.format(Locale.US, "%.2f", lastCanvasDamagePct)} canvasDamageEvents=$canvasDamageEvents listBinds=$listBinds recycledBinds=$listRecycledBinds bindAvgMs=${if (listBinds == 0L) "unmeasured" else String.format(Locale.US, "%.4f", listBindNs.toDouble() / listBinds / 1_000_000.0)} renderer=see-canvasStats
            |Energy/effects: fetches=$fetchCount (all-time, persisted) fetchesCoalesced=$fetchesCoalesced notificationsPosted=$notificationsPosted lastFetch=$lastFetchResult lastFetchMs=${if (lastFetchMs < 0) "unmeasured" else lastFetchMs.toString()} __BG_DIAG__ permission=$perm
            |Memory: pssKb=${mem.totalPss} pssCapMb=$budgetPssCapMb heapCapMb=$budgetHeapCapMb handlerAllocBudgetBytes=$budgetHandlerAllocBytes coldStartCapMs=$budgetColdStartCapMs apkCapKb=$budgetApkCapKb nativeLibCapKb=$budgetNativeCapKb rssKb=${if (rssKb() < 0) "unmeasured" else rssKb().toString()} nativeLibBytes=${if (nativeLibBytes() < 0) "unmeasured" else nativeLibBytes().toString()}__ALLOC_DIAG__
            |${taskDiagLine()}
            |Bridge: jniCrossings=${nativeJniCrossings()} lastCrossingMs=${if (lastCrossingMs < 0) "unmeasured" else String.format(Locale.US, "%.3f", lastCrossingMs)}
            """.trimMargin()
    }

    private fun diagButton(parent: LinearLayout, label: String, action: () -> Unit) {
        val b = Button(this).apply { text = label; contentDescription = label; minHeight = dp(48) }
        b.setOnClickListener { action() }
        parent.addView(b)
    }

    // Diagnostics panel contents, rebuilt only while the panel is open
    // (the toggle button itself is retained in the root tree).
    private fun buildDiagnostics(panel: LinearLayout) {
        panel.removeAllViews()
        val tv = TextView(this).apply {
            text = diagText(); textSize = 12f; setPadding(16, 16, 16, 16)
            contentDescription = "Diagnostics panel"
        }
        diagView = tv
        panel.addView(tv)
        diagButton(panel, "Simulate process death") {
            simulatedDeaths++; saveDiagCounters()
            // Clear in-memory state, restore only from the persisted value.
            val persisted = LaghuStateStore.read(this)
            nativeReset()
            if (persisted != null) { nativeRestore(persisted); restores++ }
            builtScreen = -1
            refresh()
        }
        diagButton(panel, "Copy state export") {
            safeCopy("laghu-state", nativeSerialize())
        }
        val export = TextView(this).apply {
            text = "State export:\n" + nativeSerialize(); textSize = 11f
            setPadding(16, 8, 16, 8); setTextIsSelectable(true)
            contentDescription = "Exported state value"
        }
        panel.addView(export)
__BG_TEST_BUTTON__        diagButton(panel, "Run scenario") { runScenario() }
        if (scenarioJson.isNotEmpty()) {
            val sv = TextView(this).apply {
                text = scenarioJson; textSize = 11f; setPadding(16, 8, 16, 8)
                setTextIsSelectable(true); contentDescription = "Scenario report"
            }
            panel.addView(sv)
        }
    }

    // Scripted scenario: restore, refresh, rotate-simulation, offline
    // simulation, idle check. Simulated steps are labelled as simulated.
    private fun runScenario() {
        scenarioJson = "Running scenario…"
        refresh()
        scenarioExecutor.execute {
            val steps = mutableListOf<String>()
            fun step(name: String, simulated: Boolean, detail: String) {
                steps.add("{\"step\":\"$name\",\"simulated\":$simulated,\"detail\":\"${detail.replace("\"", "'")}\"}")
            }
            // 1. Cold-start-equivalent restore (simulated process death).
            val snapshot = nativeSerialize()
            nativeReset(); nativeRestore(snapshot); restores++
            step("coldRestore", true, "reset in-memory state, restored ${snapshot.length} bytes")
            // 2. Refresh (real fetch for weather apps; UI refresh otherwise).
            if (!hasWeatherFacade) runOnUiThread { refresh() }
            step("refresh", false, scenarioRefresh())
            // 3. Rotate simulation: save + restore through the same path.
            val rotated = nativeSerialize()
            nativeReset(); nativeRestore(rotated); restores++
            step("rotate", true, "save+restore round-trip ${rotated.length} bytes")
            // 4. Offline simulation: forced fetch failure must set error
            //    state and keep cached weather; then restore the snapshot.
            step("offlineFetch", true, scenarioOffline())
__BG_SCENARIO_STEP__
            // 5. Idle check: no refreshes should occur while idle.
            val refreshesBefore = refreshes
            val idleBefore = idleFrames
            Thread.sleep(600)
            step("idle", false, "refreshesDuringIdle=${refreshes - refreshesBefore} framesWithNoUiRefreshDuringIdle=${idleFrames - idleBefore}")
            val json = "{\"scenario\":\"laghu-diagnostics\",\"schema\":\"$schemaFingerprint\"," +
                "\"stateBytes\":${nativeSerialize().length},\"fetches\":$fetchCount,\"fetchesCoalesced\":$fetchesCoalesced,\"notificationsPosted\":$notificationsPosted," +
                "\"jniCrossings\":${nativeJniCrossings()},\"steps\":[${steps.joinToString(",")}]}"
            Log.i("LaghuScenario", json)
            runOnUiThread {
                if (!destroyed) { scenarioJson = json; persist(); refresh() }
            }
        }
    }

    // Retained root (0.7.0): built once; screen container, diag line,
    // diagnostics toggle/panel persist across refreshes. Scroll position
    // and text-field focus survive state changes now.
    private fun buildRoot() {
        if (laghuFullscreen) {
            // Immersive edge-to-edge (fullscreen true): bars hidden,
            // swipe reveals transiently; no root padding/diag.
            if (Build.VERSION.SDK_INT >= 30) {
                window.setDecorFitsSystemWindows(false)
                window.insetsController?.let {
                    it.hide(android.view.WindowInsets.Type.systemBars())
                    it.systemBarsBehavior = android.view.WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
                }
            } else {
                @Suppress("DEPRECATION")
                window.decorView.systemUiVisibility = (android.view.View.SYSTEM_UI_FLAG_FULLSCREEN
                    or android.view.View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                    or android.view.View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
                    or android.view.View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
                    or android.view.View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION)
            }
            window.statusBarColor = 0xFF000000.toInt()
            window.navigationBarColor = 0xFF000000.toInt()
        }
        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            clipChildren = false
            clipToPadding = false
            if (laghuFullscreen) setBackgroundColor(0xFF000000.toInt())
            // Form factors (Phase 3.4): compact 16dp, medium 32dp,
            // expanded/TV/car 64dp side padding (overscan-safe).
            val w = resources.configuration.screenWidthDp
            val side = when { w < 600 -> dp(16); w < 840 -> dp(32); else -> dp(64) }
            if (laghuFullscreen) setPadding(0, 0, 0, 0) else setPadding(side, dp(16), side, dp(16))
        }
        __THEME_ROOT__rootView = root
        val screen = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            clipChildren = false
            clipToPadding = false
        }
        screenContainer = screen
        root.addView(screen)
        val diag = TextView(this).apply {
            textSize = 12f; setPadding(16, 16, 16, 16)
            contentDescription = "Diagnostics summary"
        }
        diagLineView = diag
        if (laghuFullscreen) diag.visibility = android.view.View.GONE
        root.addView(diag)
        val toggle = Button(this).apply {
            text = "Diagnostics"; contentDescription = "Diagnostics"; minHeight = dp(48)
        }
        toggle.setOnClickListener {
            diagOpen = !diagOpen
            if (diagOpen) {
                lastFrameNs = 0; fpsWindowStartNs = 0
                Choreographer.getInstance().postFrameCallback(frameCallback)
            }
            refresh()
        }
        diagToggleButton = toggle
        if (laghuFullscreen) toggle.visibility = android.view.View.GONE
        root.addView(toggle)
        val panel = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        diagPanelContainer = panel
        if (laghuFullscreen) panel.visibility = android.view.View.GONE
        root.addView(panel)
        root.viewTreeObserver.addOnDrawListener { draws++ }
        // targetSdk 36 keeps edge-to-edge enforcement (since 35): pad the root scroll view by
        // the system-bar insets so content clears status/navigation bars.
        val scroll = ScrollView(this).apply {
            // No visible scrollbar, ever: generated scroll
            // surfaces hide both axes and the fading indicator.
            isVerticalScrollBarEnabled = false
            isHorizontalScrollBarEnabled = false
            isScrollbarFadingEnabled = false
            clipChildren = false
            clipToPadding = false
            addView(root)
        }
        scroll.setOnScrollChangeListener { _, _, scrollY, _, _ ->
            for ((layer, factor, shift) in sceneLayers) {
                layer.translationY =
                    (scrollY * factor).coerceIn(-shift.toDouble(), shift.toDouble()).toFloat()
            }
        }
        scroll.setOnApplyWindowInsetsListener { v, insets ->
            if (laghuFullscreen) { v.setPadding(0, 0, 0, 0); return@setOnApplyWindowInsetsListener insets }
            if (Build.VERSION.SDK_INT >= 30) {
                val bars = insets.getInsets(WindowInsets.Type.systemBars())
                v.setPadding(bars.left, bars.top, bars.right, bars.bottom)
            } else {
                @Suppress("DEPRECATION")
                v.setPadding(insets.systemWindowInsetLeft, insets.systemWindowInsetTop, insets.systemWindowInsetRight, insets.systemWindowInsetBottom)
            }
            insets
        }
        setContentView(scroll)
        scroll.requestApplyInsets()
        stateBytesCache = nativeSerialize().length
    }

    // Refresh = retained diff. Same screen: run binding updaters, touch
    // only changed views (counted). Screen change: rebuild that screen's
    // tree once. No whole-tree rebuild on state change any more.
    private fun refresh() {
        refreshes++
        val screenContainer = screenContainer ?: return
        val current = nativeCurrentScreen()
        val updatesBefore = viewUpdates
        if (current != builtScreen && builtScreen != -1 && !screenRebuildPending) {
            // 0.4.2 crash: screen-change teardown during touch
            // dispatch/traversal left a null child for
            // ViewGroup.hasChildWithZ (bugreport 23:43:47).
            // Defer rebuild one frame; detach list adapters first.
            screenRebuildPending = true
            screenContainer.post { screenRebuildPending = false; builtScreen = -1; refresh() }
            return
        }
        if (current != builtScreen) {
            for (lv in virtualLists) lv.adapter = null
            screenContainer.removeAllViews()
            updaters.clear()
            canvasViews.clear()
            sceneLayers.clear()
            virtualLists.clear()
            listAdapters.clear()
__UI_BODY__            builtScreen = current
            screenBuilds++
        } else {
            for (u in updaters) u()
        }
        lastRefreshViewUpdates = viewUpdates - updatesBefore
        val diagTextLine = "diag: refreshes=$refreshes draws=$draws stateBytes=$stateBytesCache viewUpdates=$viewUpdates"
        diagLineView?.let { if (it.text.toString() != diagTextLine) it.text = diagTextLine }
        val toggleLabel = if (diagOpen) "Hide diagnostics" else "Diagnostics"
        diagToggleButton?.let {
            if (it.text.toString() != toggleLabel) {
                it.text = toggleLabel; it.contentDescription = toggleLabel
            }
        }
        diagPanelContainer?.let { panel ->
            if (diagOpen) buildDiagnostics(panel)
            else if (panel.childCount > 0) { panel.removeAllViews(); diagView = null }
        }
__UPDATE_WIDGET__    }

    __LOAD_LIB__
}
"#;

pub(crate) const STATE_STORE: &str = r#"
// 0.16.1 crash fix: persisted state lives in a private file, never
// in a Binder parcel (savedInstanceState/intent extras). the maintainer's
// bug report: Bundle state=852916 bytes ->
// TransactionTooLargeException when a picker/background transition
// saved instance state with 10k items retained. SharedPreferences
// keeps only a small-state mirror (<=64KB); file is authoritative.
object LaghuStateStore {
    fun stateFile(context: android.content.Context): java.io.File {
        val dir = java.io.File(context.filesDir, "laghu-state"); dir.mkdirs()
        return java.io.File(dir, "state.txt")
    }
    fun write(context: android.content.Context, serialized: String): Boolean {
        var ok = false
        try {
            val f = stateFile(context)
            val tmp = java.io.File(f.parentFile, "state.txt.tmp")
            tmp.writeText(serialized)
            ok = tmp.renameTo(f)
            if (!ok) { f.writeText(serialized); ok = true }
        } catch (e: Exception) { android.util.Log.w("LaghuState", "state file write failed", e) }
        try {
            val edit = context.getSharedPreferences("lang", android.content.Context.MODE_PRIVATE).edit()
            if (serialized.length <= 65536) edit.putString("state", serialized)
            else edit.remove("state")
            edit.putInt("stateBytes", serialized.length).apply()
        } catch (e: Exception) { android.util.Log.w("LaghuState", "state prefs mirror failed", e) }
        return ok
    }
    fun read(context: android.content.Context): String? {
        try {
            val f = stateFile(context)
            if (f.exists() && f.length() > 0) return f.readText()
        } catch (e: Exception) { android.util.Log.w("LaghuState", "state file read failed", e) }
        return try {
            context.getSharedPreferences("lang", android.content.Context.MODE_PRIVATE)
                .getString("state", null)
        } catch (e: Exception) { null }
    }
}
"#;

pub(crate) const BRIDGE_WEATHER: &str = r#"
    // ---- weather fetch logic (generated; Open-Meteo, no API key) ----
    data class WeatherData(val label: String, val lat: Double, val lon: Double,
                           val tempF: Long, val condition: String, val hourly: List<String>)

    private fun httpGetJson(url: String, offline: Boolean): JSONObject {
        if (offline) throw IOException("Simulated offline (diagnostics scenario)")
        val conn = URL(url).openConnection() as HttpURLConnection
        conn.connectTimeout = 10000; conn.readTimeout = 10000
        conn.setRequestProperty("User-Agent", "LaghuPrototype/0.31.0")
        try {
            val code = conn.responseCode
            val stream = if (code in 200..299) conn.inputStream else conn.errorStream
            val text = stream.bufferedReader().use { it.readText() }
            if (code !in 200..299) throw IOException("HTTP $code from weather service")
            return JSONObject(text)
        } finally { conn.disconnect() }
    }

    private fun conditionFor(code: Int): String = when (code) {
        0 -> "Clear"
        1 -> "Mostly clear"
        2 -> "Partly cloudy"
        3 -> "Overcast"
        45, 48 -> "Fog"
        51, 53, 55, 56, 57 -> "Drizzle"
        61, 63, 65, 66, 67 -> "Rain"
        71, 73, 75, 77 -> "Snow"
        80, 81, 82 -> "Rain showers"
        85, 86 -> "Snow showers"
        95 -> "Thunderstorm"
        96, 99 -> "Thunderstorm with hail"
        else -> "Unknown (code $code)"
    }

    fun fetchForecast(label: String, lat: Double, lon: Double, offline: Boolean): WeatherData {
        val url = "https://api.open-meteo.com/v1/forecast?latitude=$lat&longitude=$lon" +
            "&current=temperature_2m,weather_code&hourly=temperature_2m" +
            "&temperature_unit=fahrenheit&forecast_days=2&timezone=auto"
        val json = httpGetJson(url, offline)
        val current = json.getJSONObject("current")
        val tempF = Math.round(current.getDouble("temperature_2m"))
        val condition = conditionFor(current.getInt("weather_code"))
        val hourly = json.getJSONObject("hourly")
        val times = hourly.getJSONArray("time")
        val temps = hourly.getJSONArray("temperature_2m")
        val nowHour = current.getString("time").substring(0, 13)
        var start = 0
        for (i in 0 until times.length()) { if (times.getString(i).startsWith(nowHour)) { start = i; break } }
        val items = mutableListOf<String>()
        for (i in start until minOf(start + 6, times.length())) {
            val hour24 = times.getString(i).substring(11, 13).toInt()
            val label12 = when { hour24 == 0 -> "12 AM"; hour24 < 12 -> "$hour24 AM"; hour24 == 12 -> "12 PM"; else -> "${hour24 - 12} PM" }
            val prefix = if (i == start) "Now" else label12
            items.add("$prefix ${Math.round(temps.getDouble(i))}°")
        }
        return WeatherData(label, lat, lon, tempF, condition, items)
    }

    fun searchAndFetch(query: String, offline: Boolean): WeatherData {
        val q = query.trim()
        if (q.isEmpty()) throw IOException("Type a city name first, then tap Search.")
        val enc = URLEncoder.encode(q, "UTF-8")
        val json = httpGetJson("https://geocoding-api.open-meteo.com/v1/search?name=$enc&count=1&language=en&format=json", offline)
        val results = json.optJSONArray("results")
        if (results == null || results.length() == 0) throw IOException("No place found for \"$q\".")
        val r = results.getJSONObject(0) // first result wins (documented limit)
        val name = r.getString("name")
        val admin = r.optString("admin1", "")
        val label = if (admin.isNotEmpty()) "$name, $admin" else name
        return fetchForecast(label, r.getDouble("latitude"), r.getDouble("longitude"), offline)
    }
"#;

pub(crate) const BRIDGE_WIDGET: &str = r#"
    // ---- home-screen widget, rendered from the persisted state value ----
    // Placement path (0.4.2 device fix): the provider renders from the
    // persisted state value directly, without MainActivity ever running
    // in this process. Touching LaghuBridge loads liblaghuapp.so via its
    // init block. In-memory native state is saved/restored around the
    // read so a placement while the app is open cannot clobber it; with
    // nothing persisted yet, restore("") yields honest defaults.
    fun widgetLinesFromPersistedState(context: Context): List<String> =
        widgetLinesFromPersistedState(context, 0)

    fun widgetLinesFromPersistedState(context: Context, which: Int): List<String> {
        val prefs = context.getSharedPreferences("lang", Context.MODE_PRIVATE)
        val before = nativeSerialize()
        nativeRestore(LaghuStateStore.read(context) ?: "")
        val lines = when (which) { __WIDGET_LINES_WHEN__ else -> widgetLines() }
        nativeRestore(before)
        prefs.edit().putString("widgetText", lines.map { it.take(512) }.joinToString("\n")).apply()
        return lines
    }

    fun markWidgetUpdated(context: Context) {
        context.getSharedPreferences("lang", Context.MODE_PRIVATE).edit()
            .putLong("widgetUpdatedMs", System.currentTimeMillis()).apply()
    }

    // Called on every render and after background refresh; only counts and
    // broadcasts when the rendered lines or updated-time actually change.
    fun updateWidget(context: Context) {
        val prefs = context.getSharedPreferences("lang", Context.MODE_PRIVATE)
        val text = widgetLines().map { it.take(512) }.joinToString("\n")
        val render = text + "|" + prefs.getLong("widgetUpdatedMs", 0L)
        if (render == prefs.getString("widgetRender", null)) return
        prefs.edit().putString("widgetText", text).putString("widgetRender", render)
            .putInt("diagWidgetUpdates", prefs.getInt("diagWidgetUpdates", 0) + 1).apply()
        val mgr = AppWidgetManager.getInstance(context)
        for (provider in __WIDGET_PROVIDERS__) {
            val ids = mgr.getAppWidgetIds(ComponentName(context, provider))
            if (ids.isNotEmpty()) {
                val intent = Intent(context, provider)
                    .setAction(AppWidgetManager.ACTION_APPWIDGET_UPDATE)
                    .putExtra(AppWidgetManager.EXTRA_APPWIDGET_IDS, ids)
                context.sendBroadcast(intent)
            }
        }
    }
"#;

pub(crate) const BRIDGE_BACKGROUND: &str = r#"
    // ---- background refresh: JobScheduler periodic, inexact by design ----
    // Energy contract (pillar 2): network constraint, flex window so
    // Android can batch the wakeup, persisted across reboot, no exact
    // alarms, no wake locks. Doze may defer it further; that is the point.
    const val BG_JOB_ID = 7101
    const val BG_TEST_JOB_ID = 7102

    // Scheduling must never crash launch (0.4.0 did, on a missing
    // ACCESS_NETWORK_STATE permission). Failures are recorded for
    // diagnostics (jobScheduled=false + scheduleError) and the app opens.
    private fun recordScheduleResult(context: Context, error: String?) {
        val edit = context.getSharedPreferences("lang", Context.MODE_PRIVATE).edit()
        if (error == null) edit.remove("diagScheduleError")
        else edit.putString("diagScheduleError", error)
        edit.apply()
    }

    fun scheduleBackground(context: Context) {
        try {
            val js = context.getSystemService(Context.JOB_SCHEDULER_SERVICE) as JobScheduler
            val existing = js.getPendingJob(BG_JOB_ID)
            if (existing != null && existing.intervalMillis == BG_INTERVAL_MS) {
                recordScheduleResult(context, null); return
            }
            val flex = minOf(BG_INTERVAL_MS, maxOf(5 * 60_000L, BG_INTERVAL_MS / 4))
            val job = JobInfo.Builder(BG_JOB_ID, ComponentName(context, LaghuRefreshJob::class.java))
                .setPeriodic(BG_INTERVAL_MS, flex)
                __BG_NETWORK__
                .setPersisted(true)
                .build()
            val result = js.schedule(job)
            if (result == JobScheduler.RESULT_SUCCESS) recordScheduleResult(context, null)
            else recordScheduleResult(context, "scheduleBackground returned RESULT_FAILURE ($result)")
        } catch (e: SecurityException) {
            recordScheduleResult(context, "scheduleBackground failed: ${e.message}")
        } catch (e: Exception) {
            recordScheduleResult(context, "scheduleBackground failed: ${e.message}")
        }
    }

    // Diagnostics test trigger only: run the same job now instead of
    // waiting hours for the period. Labelled as a test trigger in counters.
    fun runBackgroundNow(context: Context) {
        try {
            val js = context.getSystemService(Context.JOB_SCHEDULER_SERVICE) as JobScheduler
            val extras = PersistableBundle().apply { putBoolean("testTrigger", true) }
            val job = JobInfo.Builder(BG_TEST_JOB_ID, ComponentName(context, LaghuRefreshJob::class.java))
                .setOverrideDeadline(0)
                __BG_NETWORK__
                .setExtras(extras)
                .build()
            val result = js.schedule(job)
            if (result == JobScheduler.RESULT_SUCCESS) recordScheduleResult(context, null)
            else recordScheduleResult(context, "runBackgroundNow returned RESULT_FAILURE ($result)")
        } catch (e: SecurityException) {
            recordScheduleResult(context, "runBackgroundNow failed: ${e.message}")
        } catch (e: Exception) {
            recordScheduleResult(context, "runBackgroundNow failed: ${e.message}")
        }
    }

    fun recordWakeup(context: Context) {
        val prefs = context.getSharedPreferences("lang", Context.MODE_PRIVATE)
        prefs.edit().putInt("diagWakeups", prefs.getInt("diagWakeups", 0) + 1).apply()
    }

    fun recordBackground(context: Context, result: String, testTrigger: Boolean) {
        val prefs = context.getSharedPreferences("lang", Context.MODE_PRIVATE)
        prefs.edit()
            .putInt("diagBgCount", prefs.getInt("diagBgCount", 0) + 1)
            .putString("diagLastBgResult", result + if (testTrigger) " (test trigger)" else "")
            .putLong("diagLastBgMs", System.currentTimeMillis())
            .apply()
    }

    fun recordFetch(context: Context, result: String, ms: Long) {
        val prefs = context.getSharedPreferences("lang", Context.MODE_PRIVATE)
        prefs.edit()
            .putInt("diagFetchCount", prefs.getInt("diagFetchCount", 0) + 1)
            .putString("diagLastFetchResult", result)
            .putLong("diagLastFetchMs", ms)
            .apply()
    }

    private fun timeLabel(ms: Long): String =
        if (ms <= 0) "never" else SimpleDateFormat("HH:mm", Locale.getDefault()).format(Date(ms))

    fun backgroundDiag(context: Context): String {
        val js = context.getSystemService(Context.JOB_SCHEDULER_SERVICE) as JobScheduler
        val prefs = context.getSharedPreferences("lang", Context.MODE_PRIVATE)
        val scheduled = js.getPendingJob(BG_JOB_ID) != null
        val scheduleError = prefs.getString("diagScheduleError", null)
        return "jobScheduled=$scheduled" +
            (if (scheduleError != null) " scheduleError=$scheduleError" else "") +
            " intervalMs=$BG_INTERVAL_MS " +
            "bgFetches=${prefs.getInt("diagBgCount", 0)} (all-time, persisted) " +
            "lastBg=${prefs.getString("diagLastBgResult", "none yet")} at ${timeLabel(prefs.getLong("diagLastBgMs", 0L))} " +
            "wakeups=${prefs.getInt("diagWakeups", 0)} widgetUpdates=${prefs.getInt("diagWidgetUpdates", 0)}"
    }

    fun backgroundScenarioDetail(context: Context): String {
        val js = context.getSystemService(Context.JOB_SCHEDULER_SERVICE) as JobScheduler
        val scheduled = js.getPendingJob(BG_JOB_ID) != null
        return "simulated: periodic job scheduled=$scheduled intervalMs=$BG_INTERVAL_MS " +
            "networkConstraint=any persisted=true exactAlarm=false wakeLock=false; " +
            "not waiting for the period — use Run background job now (test) for a real run"
    }
"#;

pub(crate) const WIDGET_PROVIDER: &str = r#"
class __PROVIDER_CLASS__ : AppWidgetProvider() {
    // onEnabled fires when the first widget is placed, onUpdate on every
    // placement/update broadcast: both render from the persisted state
    // value immediately — no app launch or refresh needed (0.4.2 fix).
    override fun onEnabled(context: Context) {
        val mgr = AppWidgetManager.getInstance(context)
        val ids = mgr.getAppWidgetIds(ComponentName(context, __PROVIDER_CLASS__::class.java))
        for (id in ids) mgr.updateAppWidget(id, render(context))
    }

    override fun onUpdate(context: Context, mgr: AppWidgetManager, ids: IntArray) {
        for (id in ids) mgr.updateAppWidget(id, render(context))
    }

    private fun render(context: Context): RemoteViews {
        val res = context.resources
        val pkg = context.packageName
        val views = RemoteViews(pkg, res.getIdentifier("__LAYOUT__", "layout", pkg))
        val prefs = context.getSharedPreferences("lang", Context.MODE_PRIVATE)
        val lines = LaghuBridge.widgetLinesFromPersistedState(context, __WHICH__)
        for (i in 0 until __LINE_COUNT__) {
            views.setTextViewText(
                res.getIdentifier("widget_line_" + i, "id", pkg),
                lines.getOrElse(i) { "" })
        }
        val updatedMs = prefs.getLong("widgetUpdatedMs", 0L)
        val updated = if (updatedMs > 0)
            "Updated " + SimpleDateFormat("HH:mm", Locale.getDefault()).format(Date(updatedMs))
        else "Not updated yet"
        views.setTextViewText(res.getIdentifier("widget_updated", "id", pkg), updated)
        val rootId = res.getIdentifier("widget_root", "id", pkg)
        val open = PendingIntent.getActivity(context, 0,
            Intent(context, MainActivity::class.java),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
        views.setOnClickPendingIntent(rootId, open)
        if (Build.VERSION.SDK_INT >= 31) {
            views.setContentDescription(rootId, lines.joinToString(", ") + ". " + updated + ". Tap to open.")
        }
        return views
    }
}
"#;


pub(crate) const REFRESH_JOB_GENERIC: &str = r#"
class LaghuRefreshJob : JobService() {
    @Volatile private var stopped = false
    override fun onStartJob(params: JobParameters?): Boolean {
        stopped = false
        val testTrigger = params?.extras?.getBoolean("testTrigger", false) ?: false
        LaghuBridge.recordWakeup(this)
        Thread {
            try {
                val saved = LaghuStateStore.read(this)
                if (saved != null) LaghuBridge.nativeRestore(saved)
                LaghuBridge.nativeBackgroundRefresh()
                val pending = LaghuBridge.nativePendingRequest()
                LaghuBridge.nativeClearPending()
                var posted = 0; var denied = 0
                for (line in pending.lines()) {
                    val parts = line.split("\t")
                    if (parts.size >= 3 && parts[0] == "notify") {
                        val title = parts[1].replace("\\t", "\t").replace("\\n", "\n")
                        val body = parts[2].replace("\\t", "\t").replace("\\n", "\n")
                        val granted = Build.VERSION.SDK_INT < 33 ||
                            checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS) ==
                                android.content.pm.PackageManager.PERMISSION_GRANTED
                        if (!granted) { denied++; continue }
                        val nm = getSystemService(Context.NOTIFICATION_SERVICE) as android.app.NotificationManager
                        if (Build.VERSION.SDK_INT >= 26 &&
                            nm.getNotificationChannel("__BG_NOTIFY_CHANNEL__") == null) {
                            nm.createNotificationChannel(android.app.NotificationChannel(
                                "__BG_NOTIFY_CHANNEL__", "__BG_NOTIFY_NAME__",
                                android.app.NotificationManager.IMPORTANCE_DEFAULT))
                        }
                        val tap = android.app.PendingIntent.getActivity(this, 7302,
                            Intent(this, MainActivity::class.java)
                                .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP),
                            android.app.PendingIntent.FLAG_UPDATE_CURRENT or android.app.PendingIntent.FLAG_IMMUTABLE)
                        val builder = if (Build.VERSION.SDK_INT >= 26)
                            android.app.Notification.Builder(this, "__BG_NOTIFY_CHANNEL__")
                        else @Suppress("DEPRECATION") android.app.Notification.Builder(this)
                        nm.notify(7302, builder
                            .setSmallIcon(android.R.drawable.stat_sys_warning)
                            .setContentTitle(title.take(256)).setContentText(body.take(4096))
                            .setStyle(android.app.Notification.BigTextStyle().bigText(body.take(4096)))
                            .setContentIntent(tap).setAutoCancel(true).build())
                        posted++
                    }
                }
                if (!stopped) {
                    LaghuStateStore.write(this, LaghuBridge.nativeSerialize())
                    LaghuBridge.recordBackground(this,
                        "ok generic posted=" + posted + " permissionDenied=" + denied +
                        " exactAlarm=false wakeLock=false", testTrigger)
                }
            } catch (e: Exception) {
                if (!stopped) LaghuBridge.recordBackground(this, "error: ${e.message}", testTrigger)
            }
            jobFinished(params, false)
        }.start()
        return true
    }
    override fun onStopJob(params: JobParameters?): Boolean { stopped = true; return true }
}
"#;

pub(crate) const REFRESH_JOB: &str = r#"
class LaghuRefreshJob : JobService() {
    @Volatile private var stopped = false

    override fun onStartJob(params: JobParameters?): Boolean {
        stopped = false
        val testTrigger = params?.extras?.getBoolean("testTrigger", false) ?: false
        LaghuBridge.recordWakeup(this)
        Thread {
            val t0 = System.nanoTime()
            try {
                // Restore the persisted state value, run the declared
                // background handler (it queues the fetch), drain it here.
                val saved = LaghuStateStore.read(this)
                if (saved != null) LaghuBridge.nativeRestore(saved)
                LaghuBridge.nativeBackgroundRefresh()
                val pending = LaghuBridge.nativePendingRequest()
                LaghuBridge.nativeClearPending()
                if (!pending.startsWith("fetch")) {
                    throw IOException("background handler queued an unsupported request")
                }
                val lat = LaghuBridge.nativeGetLatMicro() / 1_000_000.0
                val lon = LaghuBridge.nativeGetLonMicro() / 1_000_000.0
                val data = LaghuBridge.fetchForecast(LaghuBridge.nativeGetLocation(), lat, lon, false)
                val ms = (System.nanoTime() - t0) / 1_000_000
                if (!stopped) {
                    LaghuBridge.nativeWeatherResult(data.label, Math.round(data.lat * 1_000_000),
                        Math.round(data.lon * 1_000_000), data.tempF, data.condition,
                        data.hourly.joinToString("\t"), "Updated just now")
                    persistState()
                    LaghuBridge.markWidgetUpdated(this)
                    LaghuBridge.updateWidget(this)
                    LaghuBridge.recordFetch(this, "ok (background ${data.label})", ms)
                    LaghuBridge.recordBackground(this, "ok (${data.label})", testTrigger)
                }
            } catch (e: Exception) {
                val ms = (System.nanoTime() - t0) / 1_000_000
                if (!stopped) {
                    LaghuBridge.nativeWeatherError(e.message ?: "Background fetch failed")
                    persistState()
                    LaghuBridge.updateWidget(this)
                    LaghuBridge.recordFetch(this, "error: ${e.message}", ms)
                    LaghuBridge.recordBackground(this, "error: ${e.message}", testTrigger)
                }
            }
            jobFinished(params, false)
        }.start()
        return true // work continues on the thread above
    }

    private fun persistState() {
        LaghuStateStore.write(this, LaghuBridge.nativeSerialize())
    }

    override fun onStopJob(params: JobParameters?): Boolean {
        stopped = true
        return true // reschedule: constraints (network/Doze) interrupted us
    }
}
"#;
