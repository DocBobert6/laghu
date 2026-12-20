// cli — part of the laghu compiler (module map in main.rs).
use crate::*;

// ---------- CLI ----------

pub(crate) fn print_diags(diags: &[Diag], file: &str, json: bool) {
    if json {
        let items: Vec<String> = diags.iter().map(|d| d.json(file)).collect();
        println!("[{}]", items.join(","));
    } else {
        for d in diags { eprintln!("{}", d.human(file)); }
    }
}

// Extern bundled-source existence (E1903): sources live beside the
// .laghu file; check/build verify and build copies them into the
// output dir for the native link (C compiled, Rust staticlib).
pub(crate) fn extern_source_diags(prog: &Program, laghu_file: &str) -> Vec<Diag> {
    let dir = std::path::Path::new(laghu_file).parent()
        .map(|d| d.to_path_buf()).unwrap_or_default();
    let mut diags = Vec::new();
    for d in &prog.decls {
        if let Decl::Extern { name, source: Some(src), line, col, .. } = d {
            if !dir.join(src).exists() {
                diags.push(Diag::new("E1903",
                    format!("extern '{}' source \"{}\" does not exist beside {} — the FFI declaration would fail to link", name, src, laghu_file),
                    *line, *col, format!("add the bundled {} file beside the .laghu source", src)));
            }
        }
    }
    diags
}


pub(crate) fn run(args: &[String]) -> u8 {
    let json = args.iter().any(|a| a == "--json");
    let show_effects = args.iter().any(|a| a == "--effects");
    let show_layout = args.iter().any(|a| a == "--layout" || a == "--explain-layout");
    let show_security = args.iter().any(|a| a == "--security");
    let positional: Vec<&String> = args.iter().filter(|a| !a.starts_with("--")).collect();
    match positional.first().map(|s| s.as_str()) {
        Some("check") => {
            let file = match positional.get(1) { Some(f) => *f, None => { eprintln!("usage: laghu check [--json] [--effects] [--layout] [--security] <file.laghu>"); return 2; } };
            let src = match std::fs::read_to_string(file) {
                Ok(s) => s,
                Err(e) => { eprintln!("error[E0000] cannot read {}: {}", file, e); return 2; }
            };
            // Incremental cache (0.12.0): plain check of an unchanged
            // source that checked clean before is a content-hash hit;
            // extern source existence is re-verified on the hit.
            if !json && !show_effects && !show_layout && !show_security && !src.contains("import \"") {
                let t0 = std::time::Instant::now();
                if cache_lookup(&src, file) {
                    println!("ok: {} checks clean", file);
                    println!("  checkMs={:.3} cache=hit hash={} (content-hash; extern sources re-verified)",
                        t0.elapsed().as_secs_f64() * 1000.0, content_hash(&src));
                    return 0;
                }
            }
            let check_t0 = std::time::Instant::now();
            match load_program_file(file).map(|(_, p)| p) {
                Ok(prog) => {
                    let src_diags = extern_source_diags(&prog, file);
                    if !src_diags.is_empty() { print_diags(&src_diags, file, json); return 1; }
                    cache_store(&prog, &src);
                    if json && show_effects && show_layout {
                        println!("{{\"diagnostics\":[],\"effects\":{},\"layout\":{}}}", effect_table_json(&prog), layout_report_json(&prog));
                    } else if json && show_effects {
                        println!("{{\"diagnostics\":[],\"effects\":{}}}", effect_table_json(&prog));
                    } else if json && show_layout {
                        println!("{{\"diagnostics\":[],{}}}", &layout_report_json(&prog)[1..layout_report_json(&prog).len()-1]);
                    } else if json { println!("[]"); }
                    else {
                        println!("ok: {} checks clean", file);
                        if show_layout {
                            for line in layout_lines(&prog) { println!("  {}", line); }
                        }
                        if show_effects {
                            // Full inferred table: every function, screen
                            // draw/handler, background, widget, notification.
                            for row in effect_rows(&prog) {
                                println!("  {} {} [{}]", row.kind, row.name,
                                    row.effects.iter().cloned().collect::<Vec<_>>().join(", "));
                            }
                        } else {
                            for (name, eff) in &prog.effects {
                                if !eff.is_empty() {
                                    println!("  effects {}: [{}]", name, eff.iter().cloned().collect::<Vec<_>>().join(", "));
                                }
                            }
                        }
                        for m in &prog.modules { println!("  {}", m); }
                        println!("  {}", vendored_verdict(&prog));
                        println!("  {}", security_report(&prog));
                        println!("  checkMs={:.3} cache=miss hash={} targetMs=250",
                            check_t0.elapsed().as_secs_f64() * 1000.0, content_hash(&src));
                    }
                    0
                }
                Err(diags) => { print_diags(&diags, file, json); 1 }
            }
        }
        Some("build") => {
            let file = match positional.get(1) { Some(f) => *f, None => { eprintln!("usage: laghu build [--dev] <file.laghu> -o <outdir>"); return 2; } };
            let outdir = args.windows(2).find(|w| w[0] == "-o").map(|w| w[1].clone())
                .unwrap_or_else(|| "build".into());
            let src = match std::fs::read_to_string(file) {
                Ok(s) => s,
                Err(e) => { eprintln!("error[E0000] cannot read {}: {}", file, e); return 2; }
            };
            let cold_t0 = std::time::Instant::now();
            let prog = match load_program_file(file).map(|(_, p)| p) {
                Ok(p) => p,
                Err(diags) => { print_diags(&diags, file, json); return 1; }
            };
            let check_cold_ms = cold_t0.elapsed().as_secs_f64() * 1000.0;
            let src_diags = extern_source_diags(&prog, file);
            if !src_diags.is_empty() { print_diags(&src_diags, file, json); return 1; }
            cache_store(&prog, &src);
            let warm_t0 = std::time::Instant::now();
            let warm_hit = cache_lookup(&src, file);
            let check_warm_ms = warm_t0.elapsed().as_secs_f64() * 1000.0;
            let dev_reload = args.iter().any(|a| a == "--dev");
            let (c, kt, manifest) = match generate_dev(&prog, dev_reload) {
                Ok(g) => g,
                Err(d) => { print_diags(&[d], file, json); return 1; }
            };
            if let Err(e) = std::fs::create_dir_all(&outdir) {
                eprintln!("error[E0000] cannot create {}: {}", outdir, e); return 2;
            }
            // Custom host sources (0.29.0): android/*.kt beside the
            // .laghu source compile with the generated host;
            // android/manifest-permissions.xml and
            // android/manifest-components.xml splice into the
            // generated manifest. Absent android/ = unchanged build.
            let (manifest, android_files) = {
                let dir = std::path::Path::new(file).parent()
                    .map(|d| d.to_path_buf()).unwrap_or_default();
                let adir = dir.join("android");
                let mut extra: Vec<(String, String)> = Vec::new();
                let mut manifest = manifest;
                if adir.is_dir() {
                    let read_frag = |name: &str| std::fs::read_to_string(adir.join(name)).unwrap_or_default();
                    manifest = apply_manifest_fragments(&manifest,
                        &read_frag("manifest-permissions.xml"),
                        &read_frag("manifest-components.xml"));
                    let mut names: Vec<String> = std::fs::read_dir(&adir)
                        .map(|rd| rd.filter_map(|e| e.ok())
                            .map(|e| e.file_name().to_string_lossy().to_string())
                            .filter(|n| n.ends_with(".kt")).collect())
                        .unwrap_or_default();
                    names.sort();
                    for n in names {
                        match std::fs::read_to_string(adir.join(&n)) {
                            Ok(content) => extra.push((format!("android/{}", n), content)),
                            Err(e) => { eprintln!("error[E0000] cannot read android/{}: {}", n, e); return 2; }
                        }
                    }
                    if !extra.is_empty() {
                        println!("custom host sources: {} android/*.kt", extra.len());
                    }
                }
                (manifest, extra)
            };
            let mut files = vec![("native.c".to_string(), c), ("MainActivity.kt".to_string(), kt),
                                 ("AndroidManifest.xml".to_string(), manifest)];
            files.extend(android_files);
                if prog.decls.iter().any(|d| matches!(d, Decl::Facade { name, .. } if name.starts_with("browser"))) {
                    files.push(("engine.txt".to_string(), "gecko org.mozilla.geckoview:geckoview-arm64-v8a:162.0.20261214154921\n".to_string()));
                }
            files.extend(gen_resources(&prog));
            // Bundled FFI sources (0.11.0): copied beside native.c so
            // build.sh links them (C objects; Rust via staticlib).
            {
                let dir = std::path::Path::new(file).parent()
                    .map(|d| d.to_path_buf()).unwrap_or_default();
                let mut seen: Vec<String> = Vec::new();
                for d in &prog.decls {
                    if let Decl::Extern { source: Some(src), .. } = d {
                        if !seen.contains(src) {
                            seen.push(src.clone());
                            match std::fs::read_to_string(dir.join(src)) {
                                Ok(content) => files.push((src.clone(), content)),
                                Err(e) => { eprintln!("error[E1903] cannot read bundled source {}: {}", src, e); return 2; }
                            }
                        }
                    }
                }
            }
            // App assets (seam 0.1): sibling assets/ flat files are
            // copied to <outdir>/assets/ and packaged by build.sh
            // into the APK assets/ (AAB base/assets/). Flat only:
            // subdirectories are a labelled ceiling, counted and
            // skipped, never silently recursed.
            {
                let dir = std::path::Path::new(file).parent()
                    .map(|d| d.to_path_buf()).unwrap_or_default();
                let adir = dir.join("assets");
                if adir.is_dir() {
                    let mut names: Vec<String> = Vec::new();
                    let mut skipped_dirs = 0usize;
                    if let Ok(rd) = std::fs::read_dir(&adir) {
                        for e in rd.filter_map(|e| e.ok()) {
                            match e.file_type() {
                                Ok(t) if t.is_file() => names.push(
                                    e.file_name().to_string_lossy().to_string()),
                                Ok(t) if t.is_dir() => skipped_dirs += 1,
                                _ => {}
                            }
                        }
                    }
                    names.sort();
                    let mut total_bytes = 0u64;
                    for n in &names {
                        match std::fs::read(adir.join(n)) {
                            Ok(bytes) => {
                                total_bytes += bytes.len() as u64;
                                let dest = format!("{}/assets/{}", outdir, n);
                                if let Some(parent) = std::path::Path::new(&dest).parent() {
                                    if let Err(e) = std::fs::create_dir_all(parent) {
                                        eprintln!("error[E0000] cannot create {}: {}", parent.display(), e); return 2;
                                    }
                                }
                                if let Err(e) = std::fs::write(&dest, &bytes) {
                                    eprintln!("error[E0000] cannot write {}: {}", dest, e); return 2;
                                }
                                println!("generated {}", dest);
                            }
                            Err(e) => { eprintln!("error[E0000] cannot read assets/{}: {}", n, e); return 2; }
                        }
                    }
                    println!("assets: {} flat file(s), {} bytes copied to {}/assets (flat only; {} subdirector{} skipped, labelled ceiling)",
                        names.len(), total_bytes, outdir, skipped_dirs,
                        if skipped_dirs == 1 { "y" } else { "ies" });
                } else {
                    println!("assets: none (no sibling assets/ directory; flat files only when present)");
                }
            }
            for (name, content) in files {
                let path = format!("{}/{}", outdir, name);
                if let Some(parent) = std::path::Path::new(&path).parent() {
                    if let Err(e) = std::fs::create_dir_all(parent) {
                        eprintln!("error[E0000] cannot create {}: {}", parent.display(), e); return 2;
                    }
                }
                if let Err(e) = std::fs::write(&path, content) {
                    eprintln!("error[E0000] cannot write {}: {}", path, e); return 2;
                }
                println!("generated {}", path);
            }
            // Build report: layout + inferred effect table, every build.
            println!("layout:");
            for line in layout_lines(&prog) { println!("  {}", line); }
            println!("effects:");
            for row in effect_rows(&prog) {
                println!("  {} {} [{}]", row.kind, row.name,
                    row.effects.iter().cloned().collect::<Vec<_>>().join(", "));
            }
            // Toolchain report (0.12.0): incremental check cold vs
            // content-hash warm, context size vs source size.
            let context = context_dump(&prog, None);
            println!("toolchain: checkColdMs={:.3} checkWarmMs={:.3} cache={} hash={} contextBytes={} sourceBytes={} contextRatioPct={} galleryCodes={}",
                check_cold_ms, check_warm_ms, if warm_hit { "hit" } else { "miss" },
                content_hash(&src), context.len(), src.len(),
                if src.is_empty() { 0 } else { context.len() * 100 / src.len() },
                ERROR_CODE_FIXES.len());
            // Host size diet (Phase 1.4): build.sh R8-tree-shakes
            // the Kotlin stdlib out of the generated host; final
            // dex/apk bytes + largest contributors are measured
            // there, after packaging, not estimated here.
            for m in &prog.modules { println!("{}", m); }
            println!("{}", vendored_verdict(&prog));
            println!("{}", security_report(&prog));
            println!("devReload={} (dev-only :reload process + picked native bundle; absent in release builds)", dev_reload);
            println!("host: hostShrink=r8(no-obfuscation,keep=app.laghu.proto.**+native,minApi=29) sizeReport=build.sh(largest contributors + dex/apkBytes)");
            0
        }
        Some("fix") => {
            let file = match positional.get(1) { Some(f) => *f, None => { eprintln!("usage: laghu fix [--dry-run] <file.laghu>"); return 2; } };
            let dry = args.iter().any(|a| a == "--dry-run");
            let src = match std::fs::read_to_string(file) {
                Ok(s) => s,
                Err(e) => { eprintln!("error[E0000] cannot read {}: {}", file, e); return 2; }
            };
            match check_source(&src) {
                Ok(_) => { println!("fix: {} already checks clean, nothing applied", file); 0 }
                Err(diags) => {
                    let (fixed, applied, skipped) = apply_fixes(&src, &diags);
                    for a in &applied { println!("applied: {}", a); }
                    for sk in &skipped { println!("skipped: {}", sk); }
                    if !applied.is_empty() && !dry {
                        if let Err(e) = std::fs::write(file, &fixed) {
                            eprintln!("error[E0000] cannot write {}: {}", file, e); return 2;
                        }
                        println!("fix: wrote {} ({} applied, {} skipped)", file, applied.len(), skipped.len());
                    } else {
                        println!("fix: {} applied, {} skipped{}", applied.len(), skipped.len(),
                            if dry { " (dry run, file unchanged)" } else { "" });
                    }
                    match check_source(&fixed) {
                        Ok(_) => { println!("fix: {} now checks clean", file); 0 }
                        Err(rest) => {
                            println!("fix: {} diagnostic(s) remain: {}", rest.len(),
                                rest.iter().map(|d| d.code).collect::<Vec<_>>().join(","));
                            print_diags(&rest, file, json);
                            1
                        }
                    }
                }
            }
        }
        Some("context") => {
            let file = match positional.get(1) { Some(f) => *f, None => { eprintln!("usage: laghu context <file.laghu> [target]"); return 2; } };
            let target = positional.get(2).map(|s| s.as_str());
            let src = match std::fs::read_to_string(file) {
                Ok(s) => s,
                Err(e) => { eprintln!("error[E0000] cannot read {}: {}", file, e); return 2; }
            };
            match load_program_file(file).map(|(_, p)| p) {
                Ok(prog) => {
                    let dump = context_dump(&prog, target);
                    print!("{}", dump);
                    println!("contextBytes={} sourceBytes={} contextRatioPct={} approxTokens={} (chars/4 estimate, labelled)",
                        dump.len(), src.len(),
                        if src.is_empty() { 0 } else { dump.len() * 100 / src.len() }, dump.len() / 4);
                    0
                }
                Err(diags) => { print_diags(&diags, file, json); 1 }
            }
        }
        Some("preview") => {
            let file = match positional.get(1) { Some(f) => *f, None => { eprintln!("usage: laghu preview [--png[=out.png]] <file.laghu>"); return 2; } };
            let _src = match std::fs::read_to_string(file) {
                Ok(s) => s,
                Err(e) => { eprintln!("error[E0000] cannot read {}: {}", file, e); return 2; }
            };
            match load_program_file(file).map(|(_, p)| p) {
                Ok(prog) => {
                    print!("{}", preview_dump(&prog));
                    if args.iter().any(|a| a == "--png" || a.starts_with("--png=")) {
                        let out = args.iter().find_map(|a| a.strip_prefix("--png=")).unwrap_or("preview.png");
                        let png = preview_png(&prog);
                        match std::fs::write(out, &png) {
                            Ok(_) => println!("previewImage={} bytes={} format=PNG 720x1280 host-raster(first-screen-boxes;state-unevaluated,labelled)", out, png.len()),
                            Err(e) => { eprintln!("error[E0000] cannot write {}: {}", out, e); return 2; }
                        }
                    }
                    0
                }
                Err(diags) => { print_diags(&diags, file, json); 1 }
            }
        }
        Some("fmt") => {
            let file = match positional.get(1) { Some(f) => *f, None => { eprintln!("usage: laghu fmt [--check] [--stdout] <file.laghu>"); return 2; } };
            let src = match std::fs::read_to_string(file) {
                Ok(s) => s,
                Err(e) => { eprintln!("error[E0000] cannot read {}: {}", file, e); return 2; }
            };
            let formatted = format_source(&src);
            if args.iter().any(|a| a == "--stdout") { print!("{}", formatted); 0 }
            else if args.iter().any(|a| a == "--check") {
                if formatted == src { println!("fmt: {} is canonical", file); 0 }
                else { println!("fmt: {} is not canonical (run laghu fmt {})", file, file); 1 }
            } else if formatted == src { println!("fmt: {} already canonical", file); 0 }
            else {
                match std::fs::write(file, &formatted) {
                    Ok(_) => { println!("fmt: reformatted {} ({} -> {} bytes)", file, src.len(), formatted.len()); 0 }
                    Err(e) => { eprintln!("error[E0000] cannot write {}: {}", file, e); 2 }
                }
            }
        }
        Some("replay") => {
            let file = match positional.get(1) { Some(f) => *f, None => { eprintln!("usage: laghu replay <laghu-history.txt>"); return 2; } };
            let text = match std::fs::read_to_string(file) {
                Ok(s) => s, Err(e) => { eprintln!("error[E0000] cannot read {}: {}", file, e); return 2; }
            };
            match replay_history(&text) {
                Ok(report) => { print!("{}", report); 0 }
                Err(msg) => { eprintln!("replay FAIL {}", msg); 1 }
            }
        }
        Some("docs") => {
            let outdir = args.windows(2).find(|w| w[0] == "-o").map(|w| w[1].clone())
                .unwrap_or_else(|| "docs".into());
            match generate_docs(&outdir) {
                Ok(files) => { for f in files { println!("generated {}/{}", outdir, f); } 0 }
                Err(e) => { eprintln!("error[E0000] docs: {}", e); 2 }
            }
        }
        Some("reload-sim") => {
            let (f1, f2) = match (positional.get(1), positional.get(2)) {
                (Some(a), Some(b)) => (*a, *b),
                _ => { eprintln!("usage: laghu reload-sim <v1.laghu> <v2.laghu>"); return 2; }
            };
            let read = |f: &str| std::fs::read_to_string(f);
            match (read(f1), read(f2)) {
                (Ok(s1), Ok(s2)) => match hot_reload_sim(&s1, &s2) {
                    Ok(report) => { println!("{}", report); 0 }
                    Err(diags) => { print_diags(&diags, f2, json); 1 }
                },
                (Err(e), _) | (_, Err(e)) => { eprintln!("error[E0000] cannot read: {}", e); 2 }
            }
        }
        _ => {
            eprintln!("laghu — prototype compiler\nusage:\n  laghu check [--json] [--effects] [--layout] [--security] <file.laghu>\n  laghu build [--dev] <file.laghu> -o <outdir>\n  laghu fix [--dry-run] <file.laghu>\n  laghu context <file.laghu> [target]\n  laghu preview [--png[=out.png]] <file.laghu>\n  laghu replay <laghu-history.txt>\n  laghu docs [-o outdir]\n  laghu fmt [--check] [--stdout] <file.laghu>\n  laghu reload-sim <v1.laghu> <v2.laghu>");
            2
        }
    }
}
