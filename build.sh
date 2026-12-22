#!/usr/bin/env bash
# Assemble an APK (or, with --aab, an Android App Bundle) from a
# .laghu file, manually (local Gradle cannot run here).
# Usage: ./build.sh [examples/weather.laghu] [out.apk]
#        ./build.sh --aab [examples/hello.laghu] [out.aab]
#        LAGHU_AAB=1 ./build.sh [examples/hello.laghu] [out.aab]
# An output name ending in .aab also selects bundle output. The
# bundle is assembled from aapt2 proto-format output plus a minimal
# BundleConfig.pb and signed with the debug key; uploading it to
# Play has not been tested, so treat Play acceptance as unverified
# until a real upload proves it.
# Subcommands (no SDK needed): --resolve-deps, --dep-extras,
# --check-signing; see the dispatch header below. Dependency
# lock modes: LAGHU_DEPS_LOCK=auto|generate|write|verify.
set -euo pipefail
cd "$(dirname "$0")"

# ------------------------------------------------------------------
# Build-slice subcommands (deps transitive resolution + lockfile,
# AAR jni/assets packaging, signing-identity proof). These run
# before any SDK/tool checks so they work on a bare checkout with
# only python3 (check-signing additionally uses aapt2/keytool when
# present, labelled when absent):
#
#   ./build.sh --resolve-deps <deps.txt> --cache <dir>
#       --list <out.txt> --lock-out <deps.lock>
#       [--verify-lock <deps.lock>] [--offline] [--no-transitive]
#     deps.txt lines stay the E3906 pin format
#     (group:artifact:version aar|jar <bytes> sha256=<hex>) and are
#     the explicit roots: an explicit pin always wins over a
#     transitive requirement for the same group:artifact. Transitive
#     compile/runtime dependencies are resolved from Maven POMs
#     (Google Maven, then Maven Central; LAGHU_DEPS_REPOS overrides
#     the comma-separated base list and may use file:// mirrors),
#     highest version wins on conflict, optional/test/provided/
#     system scopes and declared exclusions are honoured, and every
#     resolved artifact is fetched into the cache and pinned by
#     exact size+sha256 (plus its POM sha256) in deps.lock.
#     --verify-lock fails unless resolution reproduces the lock
#     exactly. Ceilings, labelled in output: POM model only (Gradle
#     .module variants/capabilities are not read), classifiers and
#     version ranges/SNAPSHOTS are refused unless explicitly
#     pinned, transitive kotlin-stdlib* is skipped (host stdlib is
#     merged by the main build), transitive listenablefuture is
#     skipped when guava is in the set (duplicate class), and a
#     transitive KMP umbrella (e.g. androidx.annotation:annotation)
#     is satisfied by an explicit <artifact>-jvm pin when present.
#
#   ./build.sh --dep-extras --list <aar-files.txt> --work <dir>
#       [--abis arm64-v8a] [--into-apk <unsigned.apk>]
#   ./build.sh --dep-extras --work <dir> --into-apk <unsigned.apk>
#     Extracts AAR jni/<abi>/*.so and assets/** into
#     <work>/dep-jni + <work>/dep-assets with sha256 manifests
#     (dep-jni.txt / dep-assets.txt), then optionally appends them
#     stored to an APK as lib/<abi>/*.so + assets/**. Only the
#     listed ABIs package (default arm64-v8a, the ABI liblaghuapp
#     is built for; LAGHU_DEP_ABIS overrides); other ABIs are
#     labelled skipped. A duplicate path with different bytes is a
#     hard error, identical bytes dedupe. Dep .so ELF LOAD
#     alignment is reported; under 16 KB is a labelled warning
#     (prebuilt library, cannot be relinked here).
#
#   ./build.sh --check-signing <apk|aab> [<apk|aab> ...]
#       [--expected-sha256 <hex>]...
#     Prints each file's signer certificate SHA-256 (APK v2/v3
#     signing block parsed directly; AAB via keytool) plus package
#     and versionCode when aapt2 is available. With two or more
#     files it asserts install-over identity: same signer set,
#     same package, non-decreasing versionCode (package/version
#     labelled unverified when aapt2 is absent). This proves the
#     signature half of install-over; it does not install anything.
#     v1-only APKs are refused (use apksigner for those).
LAGHU_SCRIPT="$(pwd)/$(basename "${BASH_SOURCE[0]}")"

laghu_resolve_deps() {
python3 - "$@" <<'PYEOF_RESOLVE'
import hashlib, os, re, sys, time, urllib.error, urllib.request
import xml.etree.ElementTree as ET
from functools import cmp_to_key

def die(msg):
    sys.exit("error: " + msg)

args = sys.argv[1:]
deps_txt = None; cache = "build/deps-cache"; list_out = None
lock_out = None; verify_lock = None
offline = os.environ.get("LAGHU_DEPS_OFFLINE") == "1"
no_transitive = os.environ.get("LAGHU_DEPS_NO_TRANSITIVE") == "1"
i = 0
while i < len(args):
    a = args[i]
    if a == "--cache": i += 1; cache = args[i]
    elif a == "--list": i += 1; list_out = args[i]
    elif a == "--lock-out": i += 1; lock_out = args[i]
    elif a == "--verify-lock": i += 1; verify_lock = args[i]
    elif a == "--offline": offline = True
    elif a == "--no-transitive": no_transitive = True
    elif a.startswith("--"): die("unknown --resolve-deps option %s" % a)
    elif deps_txt is None: deps_txt = a
    else: die("unexpected argument %s" % a)
    i += 1
if not deps_txt:
    die("usage: build.sh --resolve-deps <deps.txt> --cache <dir> --list <out> --lock-out <deps.lock> [--verify-lock <deps.lock>]")
repos_env = os.environ.get("LAGHU_DEPS_REPOS", "")
bases = [b.rstrip("/") for b in repos_env.split(",") if b.strip()] or [
    "https://dl.google.com/dl/android/maven2",
    "https://repo1.maven.org/maven2",
    "https://repo.maven.apache.org/maven2"]
os.makedirs(cache, exist_ok=True)
os.makedirs(os.path.join(cache, "poms"), exist_ok=True)
notes = []
def note(msg):
    if msg not in notes: notes.append(msg)

# Explicit roots: the E3906 pin format, re-validated here so the
# subcommand is safe standalone (compiler already validated).
raw = open(deps_txt, "rb").read()
explicit = {}; root_order = []
for rawline in raw.decode("utf8", "replace").splitlines():
    line = rawline.strip()
    if not line or line.startswith("#"): continue
    fields = line.split()
    if len(fields) != 4:
        die("deps.txt line is not 'group:artifact:version aar|jar <bytes> sha256=<hex>': %r" % line)
    coord, ext, size_s, sha_s = fields
    parts = coord.split(":")
    if len(parts) != 3 or not all(re.fullmatch(r"[A-Za-z0-9._+-]+", p) for p in parts):
        die("deps.txt coordinate is not group:artifact:version: %r" % coord)
    g, a, v = parts
    if ext not in ("aar", "jar") or not size_s.isdigit() or int(size_s) <= 0 \
       or not re.fullmatch(r"sha256=[0-9a-fA-F]{64}", sha_s):
        die("deps.txt line has bad type/size/sha256: %r" % line)
    if (g, a) in explicit:
        die("deps.txt pins %s:%s twice" % (g, a))
    explicit[(g, a)] = dict(g=g, a=a, v=v, ext=ext, size=int(size_s),
                             sha=sha_s[7:].lower(), origin="root", via="-")
    root_order.append((g, a))
if not explicit:
    die("deps.txt pins no dependencies")
norm_roots = "\n".join(sorted(
    "%s:%s:%s %s %d sha256=%s" % (e["g"], e["a"], e["v"], e["ext"], e["size"], e["sha"])
    for e in explicit.values()))
roots_sha = hashlib.sha256(norm_roots.encode()).hexdigest()

def fetch(path):
    """Bytes, or None when every repo says not-found. Transient
    failures retry with backoff; a hard failure with no success
    is fatal (never silently treated as absent)."""
    if offline:
        return None
    errors = []; saw_notfound = False
    for b in bases:
        if b.startswith("file://"):
            p = os.path.join(b[7:], path)
            if os.path.isfile(p):
                return open(p, "rb").read()
            saw_notfound = True; errors.append("%s: not found" % b); continue
        for attempt, delay in enumerate([0, 5, 15, 30]):
            if delay: time.sleep(delay)
            try:
                req = urllib.request.Request(b + "/" + path,
                                             headers={"User-Agent": "laghu-build-deps"})
                return urllib.request.urlopen(req, timeout=120).read()
            except urllib.error.HTTPError as e:
                errors.append("%s: %s" % (b, e))
                if e.code == 404:
                    saw_notfound = True; break
                if e.code not in (408, 429, 500, 502, 503, 504): break
            except Exception as e:
                errors.append("%s: %s" % (b, e))
    if saw_notfound and all(("404" in e or "not found" in e) for e in errors):
        return None
    die("cannot fetch %s (tried %s)%s" % (path, "; ".join(errors),
        "; offline/cache-only mode" if offline else ""))

def maven_path(g, a, v, ext):
    return "%s/%s/%s/%s-%s.%s" % (g.replace(".", "/"), a, v, a, v, ext)

pom_cache = {}
def pom_bytes(g, a, v):
    key = (g, a, v)
    if key in pom_cache: return pom_cache[key]
    dest = os.path.join(cache, "poms", "%s_%s-%s.pom" % (g, a, v))
    if os.path.isfile(dest):
        data = open(dest, "rb").read()
    else:
        data = fetch(maven_path(g, a, v, "pom"))
        if data is None:
            die("cannot fetch POM for %s:%s:%s (transitive resolution needs it; "
                "check the coordinate, populate the cache, or use "
                "LAGHU_DEPS_NO_TRANSITIVE=1 for the legacy exact-list mode)" % (g, a, v))
        tmp = dest + ".tmp"; open(tmp, "wb").write(data); os.replace(tmp, dest)
    pom_cache[key] = data
    return data

def local(tag): return tag.rsplit("}", 1)[-1]
def child(el, name):
    for c in el:
        if local(c.tag) == name: return c
    return None
def child_text(el, name, default=None):
    c = child(el, name)
    if c is None or c.text is None: return default
    return c.text.strip()
def subst(value, props, depth=0):
    if value is None or depth > 10: return value
    def rep(m):
        return props.get(m.group(1), m.group(0))
    out = re.sub(r"\$\{([^}]+)\}", rep, value)
    return subst(out, props, depth + 1) if "${" in out and out != value else out

model_cache = {}
def pom_model(g, a, v, seen=()):
    """Effective POM: parent chain merged (properties,
    dependencyManagement, dependencies), BOM imports merged into
    dependencyManagement. POM model only (labelled ceiling)."""
    key = (g, a, v)
    if key in model_cache: return model_cache[key]
    if key in seen:
        die("POM parent/import cycle at %s:%s:%s" % key)
    root = ET.fromstring(pom_bytes(g, a, v))
    props = {}; dep_mgmt = {}; deps = {}; packaging = child_text(root, "packaging", "jar")
    parent = child(root, "parent")
    if parent is not None:
        pg = child_text(parent, "groupId"); pa = child_text(parent, "artifactId")
        pv = child_text(parent, "version")
        # Parent coordinates may use properties defined in this POM.
        own_props = {}
        pel = child(root, "properties")
        if pel is not None:
            for c in pel: own_props[local(c.tag)] = (c.text or "").strip()
        pg, pa, pv = subst(pg, own_props), subst(pa, own_props), subst(pv, own_props)
        pm = pom_model(pg, pa, pv, seen + (key,))
        props.update(pm["props"]); dep_mgmt.update(pm["dep_mgmt"]); deps.update(pm["deps"])
    pel = child(root, "properties")
    if pel is not None:
        for c in pel: props[local(c.tag)] = (c.text or "").strip()
    og = child_text(root, "groupId") or (child_text(parent, "groupId") if parent is not None else g)
    ov = child_text(root, "version") or (child_text(parent, "version") if parent is not None else v)
    props.setdefault("project.groupId", og); props.setdefault("pom.groupId", og)
    props.setdefault("project.artifactId", a); props.setdefault("pom.artifactId", a)
    props.setdefault("project.version", ov); props.setdefault("pom.version", ov)
    props.setdefault("project.parent.version",
                     child_text(parent, "version") if parent is not None else ov)
    def read_dep(d):
        dg = subst(child_text(d, "groupId"), props)
        da = subst(child_text(d, "artifactId"), props)
        if not dg or not da: return None
        excl = []
        eel = child(d, "exclusions")
        if eel is not None:
            for e in eel:
                excl.append((subst(child_text(e, "groupId", "*"), props),
                             subst(child_text(e, "artifactId", "*"), props)))
        return dict(g=dg, a=da,
                    v=subst(child_text(d, "version"), props),
                    type=subst(child_text(d, "type", "jar"), props),
                    scope=subst(child_text(d, "scope", "compile"), props),
                    optional=(child_text(d, "optional", "false") == "true"),
                    classifier=subst(child_text(d, "classifier"), props),
                    exclusions=excl)
    dm = child(root, "dependencyManagement")
    if dm is not None:
        dm_deps = child(dm, "dependencies")
        for d in (dm_deps if dm_deps is not None else []):
            rd = read_dep(d)
            if rd is None: continue
            if rd["scope"] == "import" and rd["type"] == "pom":
                if not rd["v"]: die("BOM import without version in %s:%s:%s" % key)
                bom = pom_model(rd["g"], rd["a"], rd["v"], seen + (key,))
                for k2, v2 in bom["dep_mgmt"].items():
                    dep_mgmt.setdefault(k2, v2)
            else:
                dep_mgmt[(rd["g"], rd["a"])] = rd
    del_el = child(root, "dependencies")
    if del_el is not None:
        for d in del_el:
            rd = read_dep(d)
            if rd is None: continue
            mgd = dep_mgmt.get((rd["g"], rd["a"]))
            if mgd:
                if not rd["v"]: rd["v"] = mgd["v"]
                if rd["type"] == "jar" and mgd["type"]: rd["type"] = mgd["type"]
                if rd["scope"] == "compile" and mgd["scope"]: rd["scope"] = mgd["scope"]
                if not rd["exclusions"]: rd["exclusions"] = mgd["exclusions"]
            deps[(rd["g"], rd["a"])] = rd
    model = dict(props=props, dep_mgmt=dep_mgmt, deps=deps, packaging=packaging)
    model_cache[key] = model
    return model

QUAL = {"alpha": 0, "a": 0, "beta": 1, "b": 1, "milestone": 2, "m": 2,
        "rc": 3, "cr": 3, "snapshot": 4, "": 5, "final": 5,
        "release": 5, "ga": 5, "sp": 6}
def vcmp(v1, v2):
    t1 = re.findall(r"\d+|[a-z]+", v1.lower())
    t2 = re.findall(r"\d+|[a-z]+", v2.lower())
    for x, y in zip(t1, t2):
        if x == y: continue
        if x.isdigit() and y.isdigit():
            return -1 if int(x) < int(y) else 1
        if x.isdigit(): return 1
        if y.isdigit(): return -1
        rx, ry = QUAL.get(x, 5), QUAL.get(y, 5)
        if rx != ry: return -1 if rx < ry else 1
        return -1 if x < y else 1
    if len(t1) == len(t2): return 0
    rest = t1[len(t2):] if len(t1) > len(t2) else t2[len(t1):]
    sign = 1 if len(t1) > len(t2) else -1
    for t in rest:
        if t.isdigit():
            if int(t) != 0: return sign
        elif QUAL.get(t, 5) < 5:
            return -sign
        elif QUAL.get(t, 5) > 5:
            return sign
    return 0

selected = dict(explicit)
banned = set()  # transitive GAs dropped by a labelled built-in rule
if no_transitive:
    note("transitive resolution disabled (LAGHU_DEPS_NO_TRANSITIVE=1): "
         "deps.txt is the exact merged set, legacy mode")
else:
    for _pass in range(12):
        requirements = {}  # GA -> {version: via, types:set}
        queue = [(explicit[ga], frozenset()) for ga in root_order]
        visited = set()
        while queue:
            node, excl = queue.pop(0)
            vkey3 = (node["g"], node["a"], node["v"], excl)
            if vkey3 in visited: continue
            visited.add(vkey3)
            model = pom_model(node["g"], node["a"], node["v"])
            for (dg, da), d in sorted(model["deps"].items()):
                if any((eg in ("*", dg) and ea in ("*", da)) for eg, ea in excl):
                    continue
                if d["scope"] not in ("compile", "runtime"):
                    note("skipped %s:%s scope=%s via %s:%s:%s (only compile/runtime merge)"
                         % (dg, da, d["scope"], node["g"], node["a"], node["v"]))
                    continue
                if d["optional"]:
                    note("skipped optional %s:%s via %s:%s:%s"
                         % (dg, da, node["g"], node["a"], node["v"]))
                    continue
                if (dg, da) in banned:
                    continue
                if (dg, da) not in explicit and dg == "org.jetbrains.kotlin" \
                   and da.startswith("kotlin-stdlib"):
                    note("skipped transitive %s:%s (host kotlin-stdlib already merged; "
                         "pin explicitly in deps.txt to override)" % (dg, da))
                    continue
                if (dg, da) not in explicit and (dg, da + "-jvm") in explicit:
                    note("transitive %s:%s satisfied by explicit %s:%s-jvm pin "
                         "(KMP umbrella variant)" % (dg, da, dg, da))
                    continue
                if d["classifier"]:
                    if (dg, da) in explicit:
                        note("classifier %s on %s:%s ignored: explicit pin wins "
                             "(labelled ceiling)" % (d["classifier"], dg, da))
                        continue
                    die("dependency %s:%s:%s uses classifier %r via %s:%s:%s; "
                        "classifiers are not resolved (labelled ceiling) — "
                        "pin the exact artifact in deps.txt"
                        % (dg, da, d["v"], d["classifier"], node["g"], node["a"], node["v"]))
                if not d["v"] or "${" in d["v"]:
                    die("dependency %s:%s via %s:%s:%s has no resolvable version %r"
                        % (dg, da, node["g"], node["a"], node["v"], d["v"]))
                if re.search(r"[\[\](),]", d["v"]) or d["v"].endswith("-SNAPSHOT") \
                   or d["v"] in ("LATEST", "RELEASE"):
                    if (dg, da) in explicit:
                        note("floating version %s for %s:%s ignored: explicit pin %s wins"
                             % (d["v"], dg, da, explicit[(dg, da)]["v"]))
                        continue
                    die("dependency %s:%s requires floating version %r via %s:%s:%s; "
                        "ranges/SNAPSHOTS are refused — pin an exact version in deps.txt"
                        % (dg, da, d["v"], node["g"], node["a"], node["v"]))
                req = requirements.setdefault((dg, da), {"versions": {}, "types": set()})
                req["versions"].setdefault(d["v"], "%s:%s:%s" % (node["g"], node["a"], node["v"]))
                if d["type"] in ("aar", "jar"): req["types"].add(d["type"])
                expand_v = selected[(dg, da)]["v"] if (dg, da) in selected else d["v"]
                queue.append((dict(g=dg, a=da, v=expand_v),
                              excl | frozenset(d["exclusions"])))
        new_selected = dict(explicit)
        for (dg, da), req in sorted(requirements.items()):
            versions = sorted(req["versions"], key=cmp_to_key(vcmp))
            if (dg, da) in explicit:
                pin = explicit[(dg, da)]["v"]
                for v in versions:
                    if v != pin:
                        note("explicit pin %s:%s:%s overrides transitive %s via %s"
                             % (dg, da, pin, v, req["versions"][v]))
                continue
            chosen = versions[-1]
            if len(versions) > 1:
                note("conflict %s:%s: chose highest %s over %s (highest-version "
                     "resolution, not Maven nearest-wins)"
                     % (dg, da, chosen, ", ".join(versions[:-1])))
            new_selected[(dg, da)] = dict(
                g=dg, a=da, v=chosen,
                ext="aar" if "aar" in req["types"] else "jar",
                origin="transitive", via=req["versions"][chosen])
        # listenablefuture duplicates guava's ListenableFuture class.
        lf = ("com.google.guava", "listenablefuture")
        if lf in new_selected and lf not in explicit \
           and ("com.google.guava", "guava") in new_selected:
            banned.add(lf)
            note("skipped transitive com.google.guava:listenablefuture "
                 "(guava in set already defines ListenableFuture; pin "
                 "explicitly in deps.txt to override)")
            continue
        if {k: e["v"] for k, e in new_selected.items()} == \
           {k: e["v"] for k, e in selected.items()}:
            selected = new_selected
            break
        selected = new_selected
    else:
        die("transitive resolution did not converge in 12 passes")

# Fetch/verify every selected artifact; roots against their pin.
files = []
for ga in root_order + sorted(k for k in selected if k not in explicit):
    e = selected[ga]
    pom_sha = "-"
    if not no_transitive:
        pom_sha = hashlib.sha256(pom_bytes(e["g"], e["a"], e["v"])).hexdigest()
        packaging = pom_model(e["g"], e["a"], e["v"])["packaging"]
        if e["origin"] == "transitive" and packaging in ("aar", "jar"):
            e["ext"] = packaging
    dest = os.path.join(cache, "%s_%s-%s.%s" % (e["g"], e["a"], e["v"], e["ext"]))
    def verified(p):
        return os.path.isfile(p) and os.path.getsize(p) == e["size"] and \
            hashlib.sha256(open(p, "rb").read()).hexdigest() == e["sha"]
    if e["origin"] == "root" and verified(dest):
        pass
    elif e["origin"] == "transitive" and os.path.isfile(dest):
        # Generate mode trusts the existing cache for transitives
        # (labelled); --verify-lock is the pinned check against it.
        data = open(dest, "rb").read()
        e["size"] = len(data); e["sha"] = hashlib.sha256(data).hexdigest()
    else:
        data = fetch(maven_path(e["g"], e["a"], e["v"], e["ext"]))
        if data is None and e["origin"] == "transitive":
            other = "jar" if e["ext"] == "aar" else "aar"
            data = fetch(maven_path(e["g"], e["a"], e["v"], other))
            if data is not None:
                note("%s:%s:%s packaged as %s, not %s (repository fallback)"
                     % (e["g"], e["a"], e["v"], other, e["ext"]))
                e["ext"] = other
                dest = os.path.join(cache, "%s_%s-%s.%s" % (e["g"], e["a"], e["v"], e["ext"]))
        if data is None:
            die("cannot fetch dependency %s:%s:%s (%s)%s"
                % (e["g"], e["a"], e["v"], e["ext"],
                   "; offline and not in cache " + cache if offline else ""))
        got_sha = hashlib.sha256(data).hexdigest()
        if e["origin"] == "root" and (len(data) != e["size"] or got_sha != e["sha"]):
            die("pinned dependency %s:%s:%s verification failed: got bytes=%d "
                "sha256=%s, pinned bytes=%d sha256=%s (refusing to use it)"
                % (e["g"], e["a"], e["v"], len(data), got_sha, e["size"], e["sha"]))
        e["size"] = len(data); e["sha"] = got_sha
        tmp = dest + ".tmp"; open(tmp, "wb").write(data); os.replace(tmp, dest)
    e["pom_sha"] = pom_sha; e["file"] = dest
    files.append(dest)

lock_lines = [
    "# laghu deps.lock v1 - generated by build.sh --resolve-deps; do not edit by hand.",
    "# Regenerate with LAGHU_DEPS_LOCK=write (or --lock-out); verify with",
    "# LAGHU_DEPS_LOCK=verify. Resolver: POM model only (Gradle .module",
    "# variants not read), compile/runtime scopes, highest version wins,",
    "# explicit deps.txt pin wins over any transitive requirement.",
    "# roots-sha256=" + roots_sha,
]
for ga in sorted(selected):
    e = selected[ga]
    lock_lines.append("%s:%s:%s %s %d sha256=%s pomSha256=%s origin=%s via=%s"
                      % (e["g"], e["a"], e["v"], e["ext"], e["size"], e["sha"],
                         e["pom_sha"], e["origin"], e["via"]))
lock_text = "\n".join(lock_lines) + "\n"

if verify_lock:
    if not os.path.isfile(verify_lock):
        die("deps.lock not found at %s (generate it with LAGHU_DEPS_LOCK=write "
            "and commit it beside deps.txt)" % verify_lock)
    locked = {}; locked_roots = None
    for rawline in open(verify_lock):
        line = rawline.strip()
        if line.startswith("# roots-sha256="):
            locked_roots = line.split("=", 1)[1].strip(); continue
        if not line or line.startswith("#"): continue
        f = line.split()
        if len(f) != 7:
            die("malformed deps.lock line (expected 7 fields): %r" % line)
        coord, ext, size_s, sha_s, pom_s, origin_s, via_s = f
        g, a, v = coord.split(":")
        locked[(g, a)] = (coord, ext, size_s, sha_s, pom_s, origin_s)
    problems = []
    if locked_roots != roots_sha:
        problems.append("deps.txt roots changed since the lock was generated "
                        "(roots-sha256 %s != locked %s)" % (roots_sha, locked_roots))
    current = {}
    for ga, e in selected.items():
        current[ga] = ("%s:%s:%s" % (e["g"], e["a"], e["v"]), e["ext"],
                       str(e["size"]), "sha256=" + e["sha"],
                       "pomSha256=" + e["pom_sha"], "origin=" + e["origin"])
    for ga in sorted(set(locked) | set(current)):
        if ga not in locked:
            problems.append("resolved but not locked: %s" % (current[ga][0],))
        elif ga not in current:
            problems.append("locked but no longer resolved: %s" % (locked[ga][0],))
        elif locked[ga] != current[ga]:
            problems.append("changed: locked %s vs resolved %s"
                            % (" ".join(locked[ga]), " ".join(current[ga])))
    if problems:
        for p in problems: print("deps.lock mismatch: " + p, file=sys.stderr)
        die("deps.lock verification failed against %s; if the change is "
            "intended, regenerate with LAGHU_DEPS_LOCK=write and review the diff"
            % verify_lock)
    print("deps.lock verified: %s (%d artifacts, exact size+sha256+pomSha256)"
          % (verify_lock, len(locked)))

if lock_out:
    parent = os.path.dirname(lock_out)
    if parent: os.makedirs(parent, exist_ok=True)
    tmp = lock_out + ".tmp"; open(tmp, "w").write(lock_text); os.replace(tmp, lock_out)
if list_out:
    parent = os.path.dirname(list_out)
    if parent: os.makedirs(parent, exist_ok=True)
    open(list_out, "w").write("\n".join(files) + "\n")
for n in notes:
    print("deps note: " + n)
print("deps resolved: roots=%d transitive=%d total=%d lock=%s cache=%s%s"
      % (len(explicit), len(selected) - len(explicit), len(selected),
         lock_out or "none", cache, " offline" if offline else ""))
PYEOF_RESOLVE
}

laghu_dep_extras() {
python3 - "$@" <<'PYEOF_EXTRAS'
import hashlib, os, shutil, struct, sys, zipfile

def die(msg):
    sys.exit("error: " + msg)

args = sys.argv[1:]
list_file = None; work = None; into_apk = None
abis = [a for a in os.environ.get("LAGHU_DEP_ABIS", "arm64-v8a").split(",") if a]
i = 0
while i < len(args):
    a = args[i]
    if a == "--list": i += 1; list_file = args[i]
    elif a == "--work": i += 1; work = args[i]
    elif a == "--into-apk": i += 1; into_apk = args[i]
    elif a == "--abis": i += 1; abis = [x for x in args[i].split(",") if x]
    else: die("unknown --dep-extras option %s" % a)
    i += 1
if not work:
    die("usage: build.sh --dep-extras --list <files> --work <dir> [--into-apk <apk>]")

def sha(data): return hashlib.sha256(data).hexdigest()

def elf_align(data):
    """Max PT_LOAD p_align, or None when not a parseable ELF."""
    try:
        if data[:4] != b"\x7fELF": return None
        is64 = data[4] == 2; le = data[5] == 1
        en = "<" if le else ">"
        if is64:
            phoff = struct.unpack_from(en + "Q", data, 32)[0]
            phentsize = struct.unpack_from(en + "H", data, 54)[0]
            phnum = struct.unpack_from(en + "H", data, 56)[0]
            align_off, align_fmt = 48, en + "Q"
        else:
            phoff = struct.unpack_from(en + "I", data, 28)[0]
            phentsize = struct.unpack_from(en + "H", data, 42)[0]
            phnum = struct.unpack_from(en + "H", data, 44)[0]
            align_off, align_fmt = 28, en + "I"
        best = None
        for n in range(phnum):
            off = phoff + n * phentsize
            if struct.unpack_from(en + "I", data, off)[0] != 1: continue
            al = struct.unpack_from(align_fmt, data, off + align_off)[0]
            best = al if best is None else max(best, al)
        return best
    except Exception:
        return None

jni_dir = os.path.join(work, "dep-jni")
assets_dir = os.path.join(work, "dep-assets")
jni_manifest = os.path.join(work, "dep-jni.txt")
assets_manifest = os.path.join(work, "dep-assets.txt")

if list_file:
    shutil.rmtree(jni_dir, ignore_errors=True)
    shutil.rmtree(assets_dir, ignore_errors=True)
    os.makedirs(jni_dir, exist_ok=True); os.makedirs(assets_dir, exist_ok=True)
    jni_entries = {}; asset_entries = {}; skipped = []
    def add(entries, arc, data, source, dest_root, rel):
        if arc in entries:
            if entries[arc]["sha"] != sha(data):
                die("dep extras conflict: %s from %s differs from %s already "
                    "packaged (sha256 %s vs %s); pin one provider explicitly"
                    % (arc, source, entries[arc]["source"], sha(data), entries[arc]["sha"]))
            print("dep extras note: %s identical in %s and %s; deduped"
                  % (arc, source, entries[arc]["source"]))
            return
        dest = os.path.join(dest_root, rel)
        os.makedirs(os.path.dirname(dest), exist_ok=True)
        open(dest, "wb").write(data)
        entries[arc] = dict(sha=sha(data), bytes=len(data), source=source, rel=rel)
    if not os.path.isfile(list_file):
        die("--dep-extras list file not found: %s" % list_file)
    files = [l.strip() for l in open(list_file) if l.strip()]
    for f in files:
        if not f.endswith(".aar"):
            continue
        source = os.path.basename(f)
        z = zipfile.ZipFile(f)
        for n in z.namelist():
            if n.endswith("/"): continue
            if n.startswith("jni/") and n.endswith(".so"):
                parts = n.split("/")
                if len(parts) < 3: continue
                abi, name = parts[1], parts[-1]
                if abi not in abis:
                    skipped.append("%s:%s" % (source, n)); continue
                add(jni_entries, "lib/%s/%s" % (abi, name), z.read(n),
                    source, jni_dir, os.path.join(abi, name))
            elif n.startswith("assets/") and len(n) > len("assets/"):
                rel = n[len("assets/"):]
                norm = os.path.normpath(rel)
                if norm.startswith("..") or os.path.isabs(norm):
                    die("dep asset path escapes assets/: %s in %s" % (n, source))
                add(asset_entries, "assets/" + norm.replace(os.sep, "/"),
                    z.read(n), source, assets_dir, norm)
    with open(jni_manifest, "w") as fh:
        for arc in sorted(jni_entries):
            e = jni_entries[arc]
            data = open(os.path.join(jni_dir, e["rel"]), "rb").read()
            al = elf_align(data)
            e["align"] = al
            fh.write("%s sha256=%s bytes=%d source=%s align=%s\n"
                     % (arc, e["sha"], e["bytes"], e["source"],
                        ("0x%x" % al) if al else "unknown"))
            if al is None:
                print("dep extras warning: %s from %s is not a parseable ELF; "
                      "alignment unverified (labelled)" % (arc, e["source"]))
            elif al < 16384:
                print("dep extras warning: %s from %s LOAD alignment 0x%x is "
                      "under 16 KB; may not load on 16 KB-page devices "
                      "(prebuilt, labelled)" % (arc, e["source"], al))
    with open(assets_manifest, "w") as fh:
        for arc in sorted(asset_entries):
            e = asset_entries[arc]
            fh.write("%s sha256=%s bytes=%d source=%s\n"
                     % (arc, e["sha"], e["bytes"], e["source"]))
    print("dep extras: jni=%d (%s) assets=%d skippedOtherAbi=%d%s"
          % (len(jni_entries), ",".join(abis), len(asset_entries), len(skipped),
             (" e.g. " + ", ".join(sorted(set(skipped))[:4])) if skipped else ""))

if into_apk:
    planned = []  # (arcname, path on disk)
    for manifest, root in ((jni_manifest, jni_dir), (assets_manifest, assets_dir)):
        if not os.path.isfile(manifest): continue
        for line in open(manifest):
            arc = line.split()[0]
            rel = arc.split("/", 1)[1] if arc.startswith("lib/") else arc[len("assets/"):]
            if arc.startswith("lib/"):
                rel = arc[len("lib/"):]
            planned.append((arc, os.path.join(root, rel)))
    if not planned:
        print("dep extras: nothing to package into %s" % into_apk)
    else:
        existing = {}
        with zipfile.ZipFile(into_apk) as zin:
            for n in zin.namelist():
                if n in dict(planned):
                    existing[n] = sha(zin.read(n))
        added = 0
        with zipfile.ZipFile(into_apk, "a", zipfile.ZIP_STORED) as zout:
            for arc, path in planned:
                data = open(path, "rb").read()
                if arc in existing:
                    if existing[arc] != sha(data):
                        die("dep extras conflict: %s already in %s with different "
                            "bytes (app/engine entry wins nothing automatically); "
                            "resolve the duplicate explicitly" % (arc, into_apk))
                    print("dep extras note: %s identical to existing APK entry; skipped" % arc)
                    continue
                info = zipfile.ZipInfo(arc, date_time=(1980, 1, 1, 0, 0, 0))
                info.compress_type = zipfile.ZIP_STORED
                info.external_attr = 0o644 << 16
                zout.writestr(info, data)
                added += 1
        print("dep extras packaged: %d stored entries into %s "
              "(lib/<abi>/*.so + assets/**, mmap-able)" % (added, into_apk))
PYEOF_EXTRAS
}

laghu_check_signing() {
python3 - "$@" <<'PYEOF_SIGN'
import glob, hashlib, os, re, shutil, struct, subprocess, sys

def die(msg):
    sys.exit("error: " + msg)

files = []; expected = []
args = sys.argv[1:]; i = 0
while i < len(args):
    a = args[i]
    if a == "--expected-sha256":
        i += 1
        norm = re.sub(r"[^0-9a-fA-F]", "", args[i]).lower()
        if len(norm) != 64:
            die("--expected-sha256 is not a SHA-256 hex digest: %r" % args[i])
        if norm not in expected: expected.append(norm)
    elif a.startswith("--"):
        die("unknown --check-signing option %s" % a)
    else:
        files.append(a)
    i += 1
if not files:
    die("usage: build.sh --check-signing <apk|aab> [<apk|aab> ...] "
        "[--expected-sha256 <hex>]...")

def seq_items(buf):
    out = []; off = 0
    while off < len(buf):
        if off + 4 > len(buf): die("truncated signing block sequence")
        (ln,) = struct.unpack_from("<I", buf, off); off += 4
        out.append(buf[off:off + ln]); off += ln
    return out

def apk_certs(path):
    data = open(path, "rb").read()
    eocd = data.rfind(b"PK\x05\x06", max(0, len(data) - 65557))
    if eocd < 0: die("%s is not a zip/APK (no end of central directory)" % path)
    (cd_off,) = struct.unpack_from("<I", data, eocd + 16)
    magic = b"APK Sig Block 42"
    if cd_off < 32 or data[cd_off - 16:cd_off] != magic:
        die("%s has no APK v2/v3 signing block (v1-only or unsigned; "
            "labelled ceiling - use apksigner for v1-only APKs)" % path)
    (size,) = struct.unpack_from("<Q", data, cd_off - 24)
    start = cd_off - size - 8
    if start < 0 or struct.unpack_from("<Q", data, start)[0] != size:
        die("%s signing block size fields disagree" % path)
    certs = []
    off = start + 8; end = cd_off - 24
    while off < end:
        (ln,) = struct.unpack_from("<Q", data, off); off += 8
        (bid,) = struct.unpack_from("<I", data, off)
        value = data[off + 4:off + ln]; off += ln
        if bid not in (0x7109871a, 0xf05368c0, 0x1b93ad61):
            continue
        for signer in seq_items(value):
            # Each signer entry wraps a length-prefixed signer body:
            # signed data, signatures, public key (v3 inserts SDK
            # range fields after signed data, which does not move
            # the certificate sequence inside signed data).
            body = seq_items(signer)
            signed_data = seq_items(body[0] if len(body) == 1 else signer)[0]
            fields = seq_items(signed_data)
            if len(fields) < 2: die("%s signer has no certificate sequence" % path)
            for cert in seq_items(fields[1]):
                certs.append(hashlib.sha256(cert).hexdigest())
        if certs:
            break
    if not certs:
        die("%s signing block carries no v2/v3 signer certificate" % path)
    return sorted(set(certs))

def aab_certs(path):
    keytool = shutil.which("keytool")
    if not keytool:
        die("keytool not on PATH; cannot read AAB signer for %s "
            "(labelled: install a JDK or check with jarsigner)" % path)
    out = subprocess.run([keytool, "-printcert", "-jarfile", path],
                         capture_output=True, text=True)
    fps = [re.sub(r"[^0-9a-fA-F]", "", m).lower()
           for m in re.findall(r"SHA256:\s*([0-9A-Fa-f: ]+)", out.stdout)]
    fps = [f for f in fps if len(f) == 64]
    if not fps:
        die("keytool found no SHA256 certificate fingerprint in %s" % path)
    return sorted(set(fps))

def find_aapt2():
    cands = []
    if os.environ.get("AAPT2"): cands.append(os.environ["AAPT2"])
    if shutil.which("aapt2"): cands.append(shutil.which("aapt2"))
    for root in (os.environ.get("ANDROID_HOME"), os.environ.get("ANDROID_SDK_ROOT"),
                 os.path.expanduser("~/workspace/tools/android-sdk")):
        if root:
            cands += sorted(glob.glob(os.path.join(root, "build-tools", "*", "aapt2")))
    for c in reversed(cands):
        if c and os.path.isfile(c) and os.access(c, os.X_OK):
            return c
    return None

aapt2 = find_aapt2()
infos = []
for path in files:
    if not os.path.isfile(path):
        die("signing check file not found: %s" % path)
    certs = aab_certs(path) if path.endswith(".aab") else apk_certs(path)
    package = None; version_code = None
    if aapt2 and not path.endswith(".aab"):
        out = subprocess.run([aapt2, "dump", "badging", path],
                             capture_output=True, text=True)
        m = re.search(r"package: name='([^']+)' versionCode='(\d+)'", out.stdout)
        if m:
            package, version_code = m.group(1), int(m.group(2))
    infos.append(dict(path=path, certs=certs, package=package,
                      version_code=version_code))
    print("signingCheck: file=%s package=%s versionCode=%s certSha256=%s"
          % (path, package or ("unverified(aab)" if path.endswith(".aab")
                                else "unverified(no aapt2)"),
             version_code if version_code is not None else "unverified",
             "+".join(certs)))
    for exp in expected:
        if exp not in certs:
            die("signing identity mismatch: %s certSha256=%s does not include "
                "expected %s (install-over would be refused; wrong keystore?)"
                % (path, "+".join(certs), exp))
if expected:
    print("signingCheck: expected certSha256 present in every file (%s)"
          % "+".join(expected))
if len(infos) > 1:
    first = infos[0]
    for other in infos[1:]:
        if other["certs"] != first["certs"]:
            die("install-over identity FAIL: signer differs between %s (%s) "
                "and %s (%s)" % (first["path"], "+".join(first["certs"]),
                                 other["path"], "+".join(other["certs"])))
        if first["package"] and other["package"] \
           and other["package"] != first["package"]:
            die("install-over identity FAIL: package differs (%s vs %s)"
                % (first["package"], other["package"]))
        if first["version_code"] is not None and other["version_code"] is not None \
           and other["version_code"] < first["version_code"]:
            die("install-over identity FAIL: versionCode goes backwards (%d -> %d)"
                % (first["version_code"], other["version_code"]))
    labelled = "" if (first["package"] and first["version_code"] is not None) \
        else " (cert-only; package/versionCode unverified, no aapt2)"
    print("installOverIdentity=PASS files=%d certSha256=%s package=%s%s"
          % (len(infos), "+".join(first["certs"]),
             first["package"] or "unverified", labelled))
PYEOF_SIGN
}

case "${1:-}" in
    --resolve-deps) shift; laghu_resolve_deps "$@"; exit 0 ;;
    --dep-extras) shift; laghu_dep_extras "$@"; exit 0 ;;
    --check-signing) shift; laghu_check_signing "$@"; exit 0 ;;
esac


AAB=0; [ "${LAGHU_AAB:-}" = "1" ] && AAB=1
ARGS=()
for a in "$@"; do
    if [ "$a" = "--aab" ]; then AAB=1; else ARGS+=("$a"); fi
done
SRC="${ARGS[0]:-examples/weather.laghu}"
NAME="$(basename "$SRC" .laghu)"
if [ "$AAB" = "1" ]; then OUT="${ARGS[1]:-build/${NAME}.aab}"; else OUT="${ARGS[1]:-build/${NAME}.apk}"; fi
case "$OUT" in *.aab) AAB=1 ;; esac
GEN="build/${NAME}-gen"
WORK="build/${NAME}-work"

# Tool paths: environment overrides win, then a local tools/ tree,
# then PATH. A fresh clone on a normal machine sets ANDROID_HOME
# (or ANDROID_SDK_ROOT) and has kotlinc/java on PATH.
export PATH="$HOME/.cargo/bin:$PATH"
SDK="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$HOME/workspace/tools/android-sdk}}"
BT="$(ls -d "$SDK"/build-tools/*/ 2>/dev/null | sort -V | tail -1)"
BT="${BT%/}"
NDK="$(ls -d "$SDK"/ndk/*/ 2>/dev/null | sort -V | tail -1)"
NDK="${NDK%/}"
# targetSdk is 36; compile against android-36 when present.
ANDROID_JAR="$SDK/platforms/android-36/android.jar"
[ -f "$ANDROID_JAR" ] || ANDROID_JAR="$(ls "$SDK"/platforms/android-*/android.jar 2>/dev/null | sort -V | tail -1)"
KOTLINC="${KOTLINC:-$(command -v kotlinc || echo "$HOME/workspace/tools/kotlinc/bin/kotlinc")}"
KOTLIN_STDLIB="${KOTLIN_STDLIB:-$(dirname "$(dirname "$KOTLINC")")/lib/kotlin-stdlib.jar}"
if [ -z "$BT" ] || [ -z "$NDK" ] || [ -z "$ANDROID_JAR" ]; then
    echo "error: Android SDK incomplete under $SDK" >&2
    echo "       need build-tools, ndk, and a platforms/android-*/android.jar;" >&2
    echo "       set ANDROID_HOME to your SDK root." >&2
    exit 1
fi
CLANG="$NDK/toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android29-clang"
STRIP="$NDK/toolchains/llvm/prebuilt/linux-x86_64/bin/llvm-strip"
# Phase 1.4 host size diet: R8 tree-shakes/optimizes the generated
# Kotlin host + kotlin-stdlib instead of d8 packaging the full
# stdlib (hello dex was 2,366,524B, ~1,012 kotlin classes, for a
# 48KB host jar). No obfuscation; keep rules below pin every name
# reached by manifest, JNI, or reflection. The r8.jar manifest
# main class is absent in this copy, so invoke the R8 class
# directly. Deterministic fallback: the build-tools d8.jar also
# carries com.android.tools.r8.R8 (labelled in the size report);
# if neither jar exists the build fails rather than silently
# shipping an unshrunk host.
R8_JAR="${LAGHU_R8_JAR:-$HOME/workspace/tools/r8/r8.jar}"
R8_SOURCE="tools/r8/r8.jar"
if [ ! -f "$R8_JAR" ] && [ -f "$BT/lib/d8.jar" ]; then
    R8_JAR="$BT/lib/d8.jar"
    R8_SOURCE="build-tools/lib/d8.jar(R8-class,fallback)"
fi
if [ ! -f "$R8_JAR" ]; then
    echo "error: R8 jar not found (looked at $R8_JAR and $BT/lib/d8.jar);" >&2
    echo "       host shrink is required (Phase 1.4) — set LAGHU_R8_JAR." >&2
    exit 1
fi

echo "== laghu"
cargo build --release --quiet
# Stash a verify-lock that lives inside $GEN before deleting it
# (the lock generated by the previous build is the usual case).
DEPS_LOCK_STASH=""
if [ -n "${LAGHU_DEPS_LOCK_FILE:-}" ] && [ -f "$LAGHU_DEPS_LOCK_FILE" ]; then
    DEPS_LOCK_STASH="$(mktemp)"
    cp "$LAGHU_DEPS_LOCK_FILE" "$DEPS_LOCK_STASH"
fi
rm -rf "$GEN"
DEV_FLAG=""; [ "${LAGHU_DEV:-}" = "1" ] && DEV_FLAG="--dev"
# Vendored budget cap (0.24.0): the compiler prints the vendored
# verdict (PASS/FAIL/none-declared, bytes vs vendoredCapKb) and
# refuses the build with E2404 when over cap; capture and re-print
# it with the size report so the verdict is never buried.
LAGHU_BUILD_LOG="$(mktemp)"
./target/release/laghu build $DEV_FLAG "$SRC" -o "$GEN" | tee "$LAGHU_BUILD_LOG"
VENDORED_LINE="$(grep -E '^ *vendored:' "$LAGHU_BUILD_LOG" | sed 's/^ *//' | head -1 || true)"
rm -f "$LAGHU_BUILD_LOG"
if [ -z "$VENDORED_LINE" ]; then VENDORED_LINE="vendored: verdict=FAIL vendoredBytes=unknown vendoredCapKb=unknown (compiler printed no vendored verdict)"; fi
echo "$VENDORED_LINE"

rm -rf "$WORK"
mkdir -p "$WORK/lib/arm64-v8a" "$WORK/dex"

echo "== native (ARM64)"
# Bundled FFI sources (0.11.0): laghu build copies extern sources
# beside native.c. C sources compile in; Rust sources become an
# ARM64 staticlib (dead-stripped at link) via the C ABI.
NATIVE_SRCS=("$GEN/native.c")
for extra in "$GEN"/*.c; do
    [ -e "$extra" ] || continue
    [ "$extra" = "$GEN/native.c" ] && continue
    NATIVE_SRCS+=("$extra")
done
for rs in "$GEN"/*.rs; do
    [ -e "$rs" ] || continue
    base="$(basename "$rs" .rs)"
    echo "== rust FFI staticlib: $rs"
    rustc --edition=2021 --target aarch64-linux-android -O \
        -C panic=abort -C strip=symbols --crate-type staticlib \
        "$rs" -o "$WORK/lib${base}.a"
    NATIVE_SRCS+=("$WORK/lib${base}.a")
done
# 16 KB page-size readiness: LOAD segments aligned to 16 KB so the
# library loads on 16 KB-page devices (Play requirement for
# targetSdk 35+ native code). Rust FFI staticlibs link through this
# same command, so they inherit the alignment. Prebuilt engine
# libraries (GeckoView) are Mozilla's and are not covered here.
"$CLANG" -shared -fPIC -O2 -Wl,-z,max-page-size=16384 -Wl,-z,common-page-size=16384 \
    -o "$WORK/lib/arm64-v8a/liblaghuapp.so" "${NATIVE_SRCS[@]}" -lm -ldl
# libm guarantee (0.30.2): pow() lives in libm; a foreign-host
# build that omitted -lm crashed on device with "cannot locate
# symbol pow". DT_NEEDED must carry libm, checked here.
# Per-seam size accounting: symbol sizes from the unstripped lib,
# grouped in the size report below. Stripping first would erase
# the evidence, so capture it here.
NM="$(dirname "$CLANG")/llvm-nm"
if [ -x "$NM" ]; then
    "$NM" --print-size --size-sort --defined-only \
        "$WORK/lib/arm64-v8a/liblaghuapp.so" > "$WORK/native-symbols.txt" 2>/dev/null || true
fi
"$STRIP" "$WORK/lib/arm64-v8a/liblaghuapp.so"
READELF="$(dirname "$CLANG")/llvm-readelf"
if [ -x "$READELF" ]; then
    align_line="$("$READELF" -lW "$WORK/lib/arm64-v8a/liblaghuapp.so" | awk '$1=="LOAD" {print $NF}' | sort -u | tr '\n' ' ')"
    echo "elfAlign: liblaghuapp.so LOAD alignments: ${align_line}(need >= 0x4000)"
    for a in $align_line; do
        if [ $((a)) -lt 16384 ]; then
            echo "error: liblaghuapp.so LOAD segment alignment $a is under 16 KB" >&2; exit 1
        fi
    done
else
    echo "elfAlign: llvm-readelf not found beside clang; alignment unverified" >&2
fi
if [ -x "$READELF" ]; then
    needed="$("$READELF" -dW "$WORK/lib/arm64-v8a/liblaghuapp.so" | grep NEEDED || true)"
    echo "dtNeeded: $needed"
    case "$needed" in
        *libm.so*) ;;
        *) echo "error: liblaghuapp.so DT_NEEDED lacks libm.so (pow would not locate on device)" >&2; exit 1 ;;
    esac
fi

# Dependency merging, two pinned sources sharing one path:
#  - GeckoView facade host (0.23.0 spike, 0.23.1 deps fix): pinned
#    Mozilla AAR + its full runtime dependency set (see
#    geckoview-deps.txt), merged only when the compiler emitted
#    engine.txt (browser facades). 0.23.0 shipped GeckoView
#    classes without AndroidX and crashed on launch
#    (ClassNotFoundException
#    androidx.core.view.OnApplyWindowInsetsListener).
#  - Pinned app dependencies (seam 0.2): gen/deps.txt, copied by
#    laghu build from android/deps.txt beside the .laghu source
#    after E3906 validation. deps.txt lines are explicit roots
#    (pin wins); transitive compile/runtime deps resolve from
#    Maven POMs (Google Maven, Maven Central fallback, highest
#    version wins) and every resolved artifact is pinned by
#    exact size+sha256+pomSha256 in deps.lock, generated or
#    verified per LAGHU_DEPS_LOCK (see the deps block below;
#    ceilings in the --resolve-deps header). Artifacts cache in
#    build/deps-cache and roots re-verify against their pin
#    every build; a mismatch fails loudly. AAR classes.jar/
#    libs/res/manifest/proguard.txt merge through the same path
#    as the engine deps; AAR jni/<abi>/*.so and assets/** now
#    package too (arm64-v8a by default, stored, conflict = hard
#    error; other ABIs labelled skipped).
GECKO_DIR="$HOME/workspace/tools/geckoview/x"
GECKO_DEPS="$HOME/workspace/tools/geckoview/deps"
GECKO_CP=""
APP_DEP_CP=""
DEP_JARS=()
DEP_PKGS=""
HAVE_ENGINE=0; [ -f "$GEN/engine.txt" ] && HAVE_ENGINE=1
HAVE_DEPS=0; [ -f "$GEN/deps.txt" ] && HAVE_DEPS=1
DEPS_GREP_FILE="$GEN/deps.txt"
APP_DEP_LIST=""
if [ "$HAVE_ENGINE" = "1" ] || [ "$HAVE_DEPS" = "1" ]; then
    mkdir -p "$WORK/deps" "$WORK/dep-res"
    ENGINE_MANIFEST=""
    ENGINE_DEP_DIR=""
    APP_DEP_LIST=""
    if [ "$HAVE_ENGINE" = "1" ]; then
        echo "== geckoview engine: $(cat "$GEN/engine.txt")"
        if [ ! -f "$GECKO_DIR/classes.jar" ]; then
            echo "error: GeckoView AAR not extracted at $GECKO_DIR (pinned 162.0.20261214154921)" >&2; exit 1
        fi
        if [ ! -f "$GECKO_DEPS/core-1.19.1.aar" ]; then
            echo "error: GeckoView runtime deps not fetched at $GECKO_DEPS (see geckoview-deps.txt)" >&2; exit 1
        fi
        GECKO_CP=":$GECKO_DIR/classes.jar"
        ENGINE_MANIFEST="$GECKO_DIR/AndroidManifest.xml"
        ENGINE_DEP_DIR="$GECKO_DEPS"
    fi
    if [ "$HAVE_DEPS" = "1" ]; then
        echo "== pinned app dependencies: $GEN/deps.txt"
        APP_DEP_LIST="$WORK/app-dep-files.txt"
        # Transitive resolution + pinned lockfile. deps.txt lines
        # are explicit roots (pin wins); POM transitives resolve
        # highest-version and every artifact lands in deps.lock by
        # exact size+sha256+pomSha256 (see --resolve-deps header
        # for ceilings). Lock modes (LAGHU_DEPS_LOCK):
        #   auto (default) verify android/deps.lock beside the
        #     source when present, else generate $GEN/deps.lock
        #     and say how to pin it;
        #   generate  always (re)generate $GEN/deps.lock;
        #   write     generate and copy to android/deps.lock beside
        #     the source (the committable pin; review the diff);
        #   verify    require a lock (LAGHU_DEPS_LOCK_FILE, else
        #     android/deps.lock) and fail on any mismatch.
        # LAGHU_DEPS_LOCK_FILE overrides the lock path in auto/
        # verify. LAGHU_DEPS_OFFLINE=1 resolves from cache only.
        # LAGHU_DEPS_NO_TRANSITIVE=1 is the legacy exact-list mode.
        DEPS_LOCK_MODE="${LAGHU_DEPS_LOCK:-auto}"
        SRC_ANDROID_DIR="$(dirname "$SRC")/android"
        DEPS_LOCK_SRC="${LAGHU_DEPS_LOCK_FILE:-$SRC_ANDROID_DIR/deps.lock}"
        # A lock path inside $GEN would be deleted by the next
        # build's rm -rf before resolution; it was stashed to a
        # temp copy before that deletion (see DEPS_LOCK_STASH).
        [ -n "${DEPS_LOCK_STASH:-}" ] && DEPS_LOCK_SRC="$DEPS_LOCK_STASH"
        RESOLVE_ARGS=(--cache "build/deps-cache" --list "$APP_DEP_LIST"
                      --lock-out "$GEN/deps.lock")
        case "$DEPS_LOCK_MODE" in
            auto)
                if [ -f "$DEPS_LOCK_SRC" ]; then
                    RESOLVE_ARGS+=(--verify-lock "$DEPS_LOCK_SRC")
                    echo "deps.lock: verifying against $DEPS_LOCK_SRC (LAGHU_DEPS_LOCK=write to regenerate)"
                else
                    echo "deps.lock: none at $DEPS_LOCK_SRC; generating $GEN/deps.lock (LAGHU_DEPS_LOCK=write to pin it beside deps.txt)"
                fi
                ;;
            generate)
                echo "deps.lock: generating $GEN/deps.lock (not verifying any committed lock)"
                ;;
            write)
                echo "deps.lock: generating and writing $SRC_ANDROID_DIR/deps.lock"
                ;;
            verify)
                RESOLVE_ARGS+=(--verify-lock "$DEPS_LOCK_SRC")
                echo "deps.lock: verifying against $DEPS_LOCK_SRC"
                ;;
            *)
                echo "error: LAGHU_DEPS_LOCK=$DEPS_LOCK_MODE is not auto|generate|write|verify" >&2
                exit 1
                ;;
        esac
        "$LAGHU_SCRIPT" --resolve-deps "$GEN/deps.txt" "${RESOLVE_ARGS[@]}"
        DEPS_GREP_FILE="$GEN/deps.lock"
        [ -n "${DEPS_LOCK_STASH:-}" ] && rm -f "$DEPS_LOCK_STASH"
        if [ "$DEPS_LOCK_MODE" = "write" ]; then
            mkdir -p "$SRC_ANDROID_DIR"
            cp "$GEN/deps.lock" "$SRC_ANDROID_DIR/deps.lock"
            echo "deps.lock: wrote $SRC_ANDROID_DIR/deps.lock - review and commit it beside deps.txt"
        fi
    fi
    # Extract dep AARs (engine + app): classes.jar -> dep jar,
    # libs/*.jar -> dep jars, res/ -> aapt2 input, manifest ->
    # merge list, proguard.txt -> consumer keep rules.
    python3 - "$ENGINE_DEP_DIR" "$APP_DEP_LIST" "$WORK" <<'PYEOF'
import zipfile,glob,os,sys,re
engine_dir,app_list,work=sys.argv[1],sys.argv[2],sys.argv[3]
inputs=[]
if engine_dir:
    inputs+=[(f,"engine") for f in sorted(glob.glob(engine_dir+"/*.aar")+glob.glob(engine_dir+"/*.jar"))]
if app_list:
    inputs+=[(f.strip(),"app") for f in open(app_list) if f.strip()]
pkgs=[]; jars=[]; engine_jars=[]; app_jars=[]; res=[]
for f,label in inputs:
    base=os.path.basename(f)
    stem=base.rsplit(".",1)[0]
    def add_jar(j,label=label):
        jars.append(j)
        (engine_jars if label=="engine" else app_jars).append(j)
    if f.endswith(".jar"):
        add_jar(f); continue
    z=zipfile.ZipFile(f); names=z.namelist()
    if "classes.jar" in names:
        out=os.path.join(work,"deps",stem+".jar")
        open(out,"wb").write(z.read("classes.jar")); add_jar(out)
    for n in names:
        if n.startswith("libs/") and n.endswith(".jar"):
            out=os.path.join(work,"deps",stem+"-"+os.path.basename(n))
            open(out,"wb").write(z.read(n)); add_jar(out)
    resnames=[n for n in names if n.startswith("res/") and not n.endswith("/")]
    if resnames:
        rd=os.path.join(work,"dep-res",stem)
        for n in resnames:
            p=os.path.join(rd,n[4:]); os.makedirs(os.path.dirname(p),exist_ok=True)
            open(p,"wb").write(z.read(n))
        res.append(rd)
    man=z.read("AndroidManifest.xml").decode("utf8","replace")
    m=re.search(r'package="([^"]+)"',man)
    if m and m.group(1) not in pkgs: pkgs.append(m.group(1))
    open(os.path.join(work,"deps",stem+".manifest.xml"),"w").write(man)
    if "proguard.txt" in names:
        open(os.path.join(work,"deps",stem+".pro"),"wb").write(z.read("proguard.txt"))
open(os.path.join(work,"dep-jars.txt"),"w").write("\n".join(jars)+"\n")
open(os.path.join(work,"engine-dep-jars.txt"),"w").write("\n".join(engine_jars)+"\n" if engine_jars else "")
open(os.path.join(work,"app-dep-jars.txt"),"w").write("\n".join(app_jars)+"\n" if app_jars else "")
open(os.path.join(work,"dep-res.txt"),"w").write("\n".join(res)+"\n" if res else "")
open(os.path.join(work,"dep-pkgs.txt"),"w").write(":".join(pkgs))
print("deps merged: jars=%d (engine=%d app=%d) resDirs=%d pkgs=%d"%(len(jars),len(engine_jars),len(app_jars),len(res),len(pkgs)))
PYEOF
    # AAR jni/assets for engine + app deps: extract with sha256
    # manifests now; packaged into the APK/AAB below, after app
    # assets and engine libs, so duplicate-path conflicts with
    # those entries are hard errors rather than silent overwrites.
    : > "$WORK/all-dep-files.txt"
    if [ -n "$ENGINE_DEP_DIR" ]; then
        ls "$ENGINE_DEP_DIR"/*.aar "$ENGINE_DEP_DIR"/*.jar >> "$WORK/all-dep-files.txt" 2>/dev/null || true
    fi
    [ -n "$APP_DEP_LIST" ] && cat "$APP_DEP_LIST" >> "$WORK/all-dep-files.txt"
    "$LAGHU_SCRIPT" --dep-extras --list "$WORK/all-dep-files.txt" --work "$WORK"
    while IFS= read -r j; do [ -n "$j" ] && DEP_JARS+=("$j"); done < "$WORK/dep-jars.txt"
    if [ "$HAVE_ENGINE" = "1" ]; then
        # kotlinc classpath: only engine deps GeckoView's public
        # signatures expose (core/annotation/collection/lifecycle).
        # Full engine dep set on the kotlinc classpath breaks it
        # (FIDO kotlin_module metadata 2.3.0 vs kotlinc 2.0); R8
        # gets every dep jar below. App deps all go on the
        # classpath: app glue compiles against them.
        while IFS= read -r j; do
            case "$(basename "$j")" in
                core-1.19.1.jar|annotation-jvm-*.jar|collection-jvm-*.jar|lifecycle-common-jvm-*.jar)
                    GECKO_CP="$GECKO_CP:$j" ;;
            esac
        done < "$WORK/engine-dep-jars.txt"
    fi
    while IFS= read -r j; do [ -n "$j" ] && APP_DEP_CP="$APP_DEP_CP:$j"; done < "$WORK/app-dep-jars.txt"
    DEP_PKGS="$(cat "$WORK/dep-pkgs.txt")"
    # Merge engine + dep AAR manifests into generated manifest:
    # application children (services, providers, meta-data),
    # uses-permission/permission deduped, ${applicationId}
    # substituted with the app package, tools: attrs stripped,
    # duplicate providers merged by name (androidx-startup).
    python3 - "$GEN/AndroidManifest.xml" "$ENGINE_MANIFEST" "$WORK/deps" <<'PYEOF'
import re,sys,glob,os
gen_path=sys.argv[1]; gen=open(gen_path).read()
m=re.search(r'package="([^"]+)"',gen)
app_id=m.group(1) if m else "app.laghu.proto"
def children(man):
    m=re.search(r'<application[^>]*>(.*)</application>',man,re.S)
    return m.group(1) if m else ""
def top(man,tag):
    return re.findall(r'<%s\b[^>]*(?:/>|>.*?</%s>)'%(tag,tag),man,re.S)
merged_app=""; seen_comp=set(); providers={}
def add_app(fragment):
    global merged_app
    for m in re.finditer(r'<(activity|service|receiver|provider|meta-data|activity-alias)\b[^>]*(?:/>|>.*?</\1>)',fragment,re.S):
        el=m.group(0); tag=m.group(1)
        name=re.search(r'android:name="([^"]+)"',el)
        key=(tag,name.group(1) if name else el[:60])
        if tag=="provider" and key in providers:
            metas=re.findall(r'<meta-data\b[^>]*/>',el)
            idx=providers[key]
            for meta in metas:
                if meta not in merged_app:
                    merged_app=merged_app[:idx]+meta+merged_app[idx:]
            continue
        if key in seen_comp: continue
        seen_comp.add(key)
        if tag=="provider" and not el.rstrip().endswith("/>"):
            providers[key]=len(merged_app)+len(el)-len("</provider>")
        merged_app+=el+"\n"
perms=set(re.findall(r'<uses-permission android:name="([^"]+)"',gen))
extra_top=""
paths=[sys.argv[2]] if sys.argv[2] else []
paths+=sorted(glob.glob(sys.argv[3]+"/*.manifest.xml"))
for path in paths:
    man=open(path).read().replace("${applicationId}",app_id)
    man=re.sub(r'\s+tools:[a-zA-Z]+="[^"]*"','',man)
    add_app(children(man))
    for el in top(man,"uses-permission")+top(man,"permission"):
        name=re.search(r'android:name="([^"]+)"',el)
        if name and name.group(1) not in perms:
            perms.add(name.group(1)); extra_top+=el+"\n"
    fac=re.search(r'android:appComponentFactory="([^"]+)"',man)
    if fac and "appComponentFactory" not in gen:
        gen=gen.replace("<application ",'<application android:appComponentFactory="%s" '%fac.group(1),1)
gen=gen.replace("</application>",merged_app+"</application>",1)
if extra_top:
    gen=gen.replace("<application",extra_top+"<application",1)
open(gen_path,"w").write(gen)
print("manifest merge: components=%d permissions=%d appId=%s"%(len(seen_comp),len(perms),app_id))
PYEOF
fi
echo "== kotlin host"
# Custom host sources (0.29.0): android/*.kt copied by laghu build
# compile with the generated host in the app package.
KT_SOURCES=("$GEN/MainActivity.kt")
for kt in "$GEN"/android/*.kt; do [ -e "$kt" ] && KT_SOURCES+=("$kt"); done
echo "kotlin sources: ${#KT_SOURCES[@]}"
"$KOTLINC" -classpath "$ANDROID_JAR$GECKO_CP$APP_DEP_CP" -d "$WORK/classes.jar" "${KT_SOURCES[@]}"

echo "== package"
# Generated resources (widget layout/metadata) when the app declares them.
RES_ARGS=()
if [ -d "$GEN/res" ]; then
    "$BT/aapt2" compile --dir "$GEN/res" -o "$WORK/res.zip"
    RES_ARGS=("$WORK/res.zip")
fi
AAPT_EXTRA=()
if [ "$HAVE_ENGINE" = "1" ] || [ "$HAVE_DEPS" = "1" ]; then
    if [ "$HAVE_ENGINE" = "1" ]; then
        "$BT/aapt2" compile --dir "$GECKO_DIR/res" -o "$WORK/gecko-res.zip"
        RES_ARGS+=("$WORK/gecko-res.zip")
    fi
    i=0
    while IFS= read -r rd; do
        [ -n "$rd" ] || continue
        i=$((i+1))
        "$BT/aapt2" compile --dir "$rd" -o "$WORK/dep-res-$i.zip"
        RES_ARGS+=("$WORK/dep-res-$i.zip")
    done < "$WORK/dep-res.txt"
    # R classes for dep packages (androidx.core.R etc.) referenced
    # by dep bytecode; generated, compiled, fed to R8 below.
    if [ -n "$DEP_PKGS" ]; then
        mkdir -p "$WORK/rgen"
        AAPT_EXTRA=(--extra-packages "$DEP_PKGS" --java "$WORK/rgen")
    fi
fi
"$BT/aapt2" link -o "$WORK/base.apk" -I "$ANDROID_JAR" --manifest "$GEN/AndroidManifest.xml" "${AAPT_EXTRA[@]}" "${RES_ARGS[@]}"
R_JAR=""
if [ -d "$WORK/rgen" ] && [ -n "$(find "$WORK/rgen" -name '*.java' -print -quit)" ]; then
    find "$WORK/rgen" -name '*.java' > "$WORK/rgen.txt"
    mkdir -p "$WORK/rclasses"
    javac -source 8 -target 8 -nowarn -d "$WORK/rclasses" @"$WORK/rgen.txt"
    (cd "$WORK/rclasses" && jar cf ../r.jar .)
    R_JAR="$WORK/r.jar"
    echo "dep R classes: $(find "$WORK/rgen" -name 'R.java' | wc -l) packages"
fi
# R8 shrink (Phase 1.4). Keep rules are deliberately conservative:
# every generated class/member stays under its real name because
# the manifest names MainActivity/LaghuWidgetProvider/
# LaghuRefreshJob, JNI binds Java_app_laghu_proto_MainActivity_*
# by name, and the host reaches native getters/setters (incl.
# nativeLabJniWork) by reflection (javaClass.getMethod). Only the
# Kotlin stdlib bulk is tree-shaken/optimized away. Data resources
# (kotlin_module etc.) were never packaged by the old d8 step
# either — only classes.dex enters the APK — so excluding them
# changes nothing shipped. Usage (removed classes/members) is
# kept at $WORK/r8-usage.txt for inspection.
PKG="$(sed -n 's/.*package="\([^"]*\)".*/\1/p' "$GEN/AndroidManifest.xml" | head -1)"
[ -n "$PKG" ] || PKG="app.laghu.proto"
cat > "$WORK/r8-keep.pro" <<EOF
-dontobfuscate
-keep class $PKG.** { *; }
-keep class $PKG.MainActivity { *; }
-keepclassmembers class * { native <methods>; }
-keep class kotlin.Metadata { *; }
-keepattributes Signature,*Annotation*,InnerClasses,EnclosingMethod
-dontwarn kotlin.**
-dontwarn org.jetbrains.annotations.**
-printusage r8-usage.txt
EOF
# Manifest components beyond MainActivity, when declared (kept
# explicit so a future narrowing of the proto.** rule cannot
# silently drop the widget provider / job service).
for comp in LaghuWidgetProvider LaghuRefreshJob ReloadActivity; do
    if grep -q "android:name=\".$comp\"" "$GEN/AndroidManifest.xml"; then
        echo "-keep class $PKG.$comp { *; }" >> "$WORK/r8-keep.pro"
    fi
done
if [ "$HAVE_ENGINE" = "1" ] || [ "$HAVE_DEPS" = "1" ]; then
    if [ "$HAVE_ENGINE" = "1" ]; then
        cat "$GECKO_DIR/proguard.txt" >> "$WORK/r8-keep.pro" || true
    fi
    for pro in "$WORK"/deps/*.pro; do [ -e "$pro" ] && cat "$pro" >> "$WORK/r8-keep.pro"; done
    # Manifest-named dep components (providers/services/receivers
    # merged from dep AAR manifests) are reached by name, not by
    # bytecode reachability: keep each fully-qualified component
    # class outside the app package.
    python3 - "$GEN/AndroidManifest.xml" "$PKG" >> "$WORK/r8-keep.pro" <<'PYEOF'
import re,sys
man=open(sys.argv[1]).read(); pkg=sys.argv[2]
seen=set()
for m in re.finditer(r'<(activity|service|receiver|provider|activity-alias)\b[^>]*android:name="([^"]+)"',man):
    name=m.group(2)
    if "." in name and not name.startswith(pkg+".") and name not in seen:
        seen.add(name)
        print("-keep class %s { *; }"%(name,))
PYEOF
    cat >> "$WORK/r8-keep.pro" <<'PROEOF'
-dontwarn androidx.**
-dontwarn com.google.**
-dontwarn kotlinx.**
-dontwarn org.jspecify.**
-dontwarn org.checkerframework.**
-dontwarn com.google.errorprone.**
-dontwarn javax.annotation.**
PROEOF
    if [ "$HAVE_ENGINE" = "1" ]; then
        cat >> "$WORK/r8-keep.pro" <<'PROEOF'
-keep class org.mozilla.** { *; }
-keep class * extends androidx.startup.Initializer { *; }
-dontwarn org.mozilla.**
-dontwarn org.yaml.**
-dontwarn org.webrtc.**
PROEOF
    elif grep -q '^androidx\.startup:' "$DEPS_GREP_FILE"; then
        echo '-keep class * extends androidx.startup.Initializer { *; }' >> "$WORK/r8-keep.pro"
    fi
fi
echo "== r8 shrink host (no obfuscation, keep $PKG.** + native, min-api 29, $R8_SOURCE)"
java -cp "$R8_JAR" com.android.tools.r8.R8 --release --min-api 29 \
    --lib "$ANDROID_JAR" --pg-conf "$WORK/r8-keep.pro" \
    --no-data-resources --output "$WORK/dex" \
    "$WORK/classes.jar" "$KOTLIN_STDLIB" ${GECKO_CP:+$GECKO_DIR/classes.jar} "${DEP_JARS[@]}" ${R_JAR:+$R_JAR}
# Guard: manifest components + JNI surface must survive the shrink.
: > "$WORK/dexdump.txt"
for d in "$WORK"/dex/classes*.dex; do "$BT/dexdump" "$d" >> "$WORK/dexdump.txt" 2>/dev/null; done
for comp in MainActivity LaghuWidgetProvider LaghuRefreshJob ReloadActivity; do
    if grep -q "android:name=\".$comp\"" "$GEN/AndroidManifest.xml" \
       && ! grep -q "Class descriptor.*'L$(echo "$PKG" | tr . /)/$comp;'" "$WORK/dexdump.txt"; then
        echo "error: R8 shrink dropped manifest component $comp" >&2
        exit 1
    fi
done
if ! grep -q "(PUBLIC.*NATIVE)" "$WORK/dexdump.txt"; then
    echo "error: R8 shrink dropped all native (JNI) methods" >&2
    exit 1
fi
if [ -f "$GEN/engine.txt" ]; then
    # 0.23.1 regression guard: the exact class whose absence
    # crashed Browser 0.23.0 on launch, plus core/lifecycle/media3
    # representatives, must be defined in the shipped dex.
    for cls in 'Landroidx/core/view/OnApplyWindowInsetsListener;' \
               'Landroidx/core/view/WindowInsetsCompat;' \
               'Landroidx/startup/InitializationProvider;' \
               'Landroidx/collection/ArrayMap;' \
               'Landroidx/lifecycle/LifecycleOwner;' \
               'Landroidx/media3/exoplayer/ExoPlayer;' \
               'Lcom/google/android/gms/fido/fido2/api/common/PublicKeyCredential;' \
               'Lorg/yaml/snakeyaml/Yaml;'; do
        if ! grep -q "Class descriptor.*'$cls'" "$WORK/dexdump.txt"; then
            echo "error: R8 shrink dropped engine dependency $cls" >&2
            exit 1
        fi
    done
    echo "engine deps guard: androidx/core+lifecycle+media3, fido, snakeyaml defined in dex"
fi
if [ "$HAVE_DEPS" = "1" ]; then
    if grep -q 'media3-exoplayer' "$DEPS_GREP_FILE" \
       && ! grep -q "Class descriptor.*'Landroidx/media3/exoplayer/ExoPlayer;'" "$WORK/dexdump.txt"; then
        echo "error: R8 shrink dropped pinned dependency androidx/media3/exoplayer/ExoPlayer" >&2
        exit 1
    fi
    echo "pinned deps guard: $(grep -cvE '^#|^$' "$GEN/deps.txt") roots, $(wc -l < "$APP_DEP_LIST") resolved dependencies merged (deps.lock in $GEN/deps.lock)$(grep -q 'media3-exoplayer' "$DEPS_GREP_FILE" && echo ', ExoPlayer defined in dex')"
fi
# App-glue classes are reached reflectively by name (ExtFrameGlue
# seam 0.1, LaghuAppFacade seam 0.2): if the app ships one, it must
# survive the shrink under its real name.
for glue in ExtFrameGlue LaghuAppFacade; do
    if [ -d "$GEN/android" ] && grep -rEq "(class|object) $glue" "$GEN/android" \
       && ! grep -q "Class descriptor.*'L$(echo "$PKG" | tr . /)/$glue;'" "$WORK/dexdump.txt"; then
        echo "error: R8 shrink dropped app glue class $glue" >&2
        exit 1
    fi
done
if [ "$AAB" = "1" ]; then
    # Proto-format resources for the bundle: same manifest and res
    # inputs as base.apk, emitted as protobuf for bundletool/Play.
    "$BT/aapt2" link --proto-format -o "$WORK/base-proto.apk" -I "$ANDROID_JAR" --manifest "$GEN/AndroidManifest.xml" "${AAPT_EXTRA[@]}" "${RES_ARGS[@]}"
fi
cp "$WORK/base.apk" "$WORK/unsigned.apk"
(cd "$WORK" && zip -q unsigned.apk -j dex/classes*.dex && zip -q unsigned.apk lib/arm64-v8a/liblaghuapp.so)
# App assets (seam 0.1): gen/assets flat files enter the APK under
# assets/, stored uncompressed so AssetFileDescriptor can mmap
# media in place. No recursion (labelled ceiling in laghu build).
if [ -d "$GEN/assets" ]; then
    asset_count="$(find "$GEN/assets" -maxdepth 1 -type f | wc -l)"
    if [ "$asset_count" -gt 0 ]; then
        (cd "$GEN" && zip -q -0 "$OLDPWD/$WORK/unsigned.apk" assets/*)
        echo "assets: $asset_count flat file(s) packaged under assets/ (stored)"
    fi
fi
if [ -f "$GEN/engine.txt" ]; then
    # Engine native libs + omni.ja asset, stored uncompressed for
    # direct mmap/load (labelled size cost of the engine).
    (cd "$GECKO_DIR" && zip -q -0 "$OLDPWD/$WORK/unsigned.apk" jni/arm64-v8a/*.so assets/omni.ja)
    # zip paths must be lib/arm64-v8a/... in APK: re-zip correctly
    python3 - "$WORK/unsigned.apk" "$GECKO_DIR" <<'PYEOF'
import zipfile,sys,os,glob
apk,gecko=sys.argv[1],sys.argv[2]
zin=zipfile.ZipFile(apk); names=zin.namelist()
tmp=apk+".tmp"; zout=zipfile.ZipFile(tmp,"w",zipfile.ZIP_DEFLATED)
for n in names:
    if n.startswith("jni/") or n=="assets/omni.ja": continue
    zout.writestr(zin.getinfo(n),zin.read(n))
for so in sorted(glob.glob(gecko+"/jni/arm64-v8a/*.so")):
    zout.write(so,"lib/arm64-v8a/"+os.path.basename(so),zipfile.ZIP_STORED)
zout.write(gecko+"/assets/omni.ja","assets/omni.ja",zipfile.ZIP_STORED)
zout.close(); zin.close(); os.replace(tmp,apk)
PYEOF
    echo "engine: geckoview-arm64-v8a 162.0.20261214154921 aarBytes=94069353 (pinned, Mozilla Maven)"
fi
# Dep AAR jni/assets, stored for mmap/direct load; a path that
# already exists in the APK (app asset, engine lib, liblaghuapp)
# with different bytes is a hard error inside --dep-extras.
if [ -f "$WORK/dep-jni.txt" ] || [ -f "$WORK/dep-assets.txt" ]; then
    "$LAGHU_SCRIPT" --dep-extras --work "$WORK" --into-apk "$WORK/unsigned.apk"
fi
"$BT/zipalign" -f -P 16 16 "$WORK/unsigned.apk" "$WORK/aligned.apk"

# Signing identity (stable debug, no keystore in the repo).
# A fresh key per clone/CI run makes Android refuse install-over
# (signature mismatch) and resets app state, so the debug key
# lives outside the tree and is reused:
#   1. LAGHU_KEYSTORE=<path> (+ LAGHU_KEYSTORE_PASS,
#      LAGHU_KEY_ALIAS, LAGHU_KEY_PASS) - explicit; a missing
#      file is an error, never a silent fresh key.
#   2. LAGHU_DEBUG_KEYSTORE_B64 - base64 keystore from a CI
#      secret; decoded to a private temp file, removed after
#      signing. This is the CI route.
#   3. $HOME/.android/debug.keystore - the standard Android
#      debug location, shared across clones and Android Studio.
#      A legacy build/debug.keystore is adopted (copied there)
#      on first use so existing installs keep updating; only a
#      machine with neither generates a new key, once.
# Debug signing is for device iteration only, never a release.
# The signer fingerprint prints every build so a mismatch is
# diagnosable from the log alone. After signing, --check-signing
# re-reads the shipped file and asserts its signer equals this
# keystore (and LAGHU_EXPECTED_CERT_SHA256 when set - the
# cross-machine/cross-run identity pin). No keystore is ever
# committed: .gitignore covers *.keystore/*.jks and CI asserts
# no keystore is tracked.
SIGN_KS=""; SIGN_SOURCE=""; SIGN_TMP=""
SIGN_PASS="${LAGHU_KEYSTORE_PASS:-android}"
SIGN_ALIAS="${LAGHU_KEY_ALIAS:-androiddebugkey}"
SIGN_KEY_PASS="${LAGHU_KEY_PASS:-$SIGN_PASS}"
if [ -n "${LAGHU_KEYSTORE:-}" ]; then
    if [ ! -f "$LAGHU_KEYSTORE" ]; then
        echo "error: LAGHU_KEYSTORE=$LAGHU_KEYSTORE does not exist; refusing to generate a different signing identity" >&2
        exit 1
    fi
    SIGN_KS="$LAGHU_KEYSTORE"; SIGN_SOURCE="env-path"
elif [ -n "${LAGHU_DEBUG_KEYSTORE_B64:-}" ]; then
    SIGN_TMP="$(mktemp)"
    chmod 600 "$SIGN_TMP"
    printf '%s' "$LAGHU_DEBUG_KEYSTORE_B64" | base64 -d > "$SIGN_TMP" || {
        echo "error: LAGHU_DEBUG_KEYSTORE_B64 is not valid base64" >&2; exit 1; }
    SIGN_KS="$SIGN_TMP"; SIGN_SOURCE="env-b64-secret"
else
    SIGN_KS="$HOME/.android/debug.keystore"
    if [ -f "$SIGN_KS" ]; then
        SIGN_SOURCE="persistent-home"
    elif [ -f build/debug.keystore ]; then
        mkdir -p "$HOME/.android"
        cp build/debug.keystore "$SIGN_KS"; chmod 600 "$SIGN_KS"
        SIGN_SOURCE="adopted-legacy-build-keystore"
    else
        mkdir -p "$HOME/.android"
        keytool -genkeypair -keystore "$SIGN_KS" -storepass android -keypass android \
            -alias androiddebugkey -keyalg RSA -keysize 2048 -validity 10000 \
            -dname "CN=Android Debug,O=Android,C=US" >/dev/null 2>&1
        chmod 600 "$SIGN_KS"
        SIGN_SOURCE="generated-once-persistent-home"
    fi
fi
SIGN_FP="$(keytool -list -v -keystore "$SIGN_KS" -storepass "$SIGN_PASS" -alias "$SIGN_ALIAS" 2>/dev/null | grep -m1 'SHA256:' | sed 's/.*SHA256: *//' || true)"
echo "signing: source=$SIGN_SOURCE keystore=$([ "$SIGN_SOURCE" = "env-b64-secret" ] && echo '(secret, not printed)' || echo "$SIGN_KS") alias=$SIGN_ALIAS certSha256=${SIGN_FP:-unreadable} expectedCertSha256=${LAGHU_EXPECTED_CERT_SHA256:-unpinned}"
if [ "$AAB" = "1" ]; then
    # Assemble the bundle by hand (no bundletool in this toolchain):
    # base module from the proto-format link, dex, native libs, and
    # a minimal BundleConfig.pb naming the bundletool version field.
    # Signed with jarsigner and the debug key. Play upload is not
    # tested; that ceiling is stated in the build output too.
    python3 - "$WORK" "$GEN" <<'PYEOF'
import zipfile, sys, os, glob
work, gen = sys.argv[1], sys.argv[2]
proto = zipfile.ZipFile(os.path.join(work, "base-proto.apk"))
out = zipfile.ZipFile(os.path.join(work, "unsigned.aab"), "w", zipfile.ZIP_DEFLATED)
for n in proto.namelist():
    if n == "AndroidManifest.xml":
        out.writestr("base/manifest/AndroidManifest.xml", proto.read(n))
    elif n == "resources.pb":
        out.writestr("base/resources.pb", proto.read(n))
    elif n.startswith("res/"):
        out.writestr("base/" + n, proto.read(n))
    elif n.startswith("assets/"):
        out.writestr("base/" + n, proto.read(n))
for dex in sorted(glob.glob(os.path.join(work, "dex", "classes*.dex"))):
    out.write(dex, "base/dex/" + os.path.basename(dex))
for so in sorted(glob.glob(os.path.join(work, "lib", "arm64-v8a", "*.so"))):
    out.write(so, "base/lib/arm64-v8a/" + os.path.basename(so), zipfile.ZIP_STORED)
assets_dir = os.path.join(gen, "assets")
if os.path.isdir(assets_dir):
    for name in sorted(os.listdir(assets_dir)):
        path = os.path.join(assets_dir, name)
        if os.path.isfile(path):
            out.write(path, "base/assets/" + name, zipfile.ZIP_STORED)
if os.path.exists(os.path.join(gen, "engine.txt")):
    gecko = os.path.expanduser("~/workspace/tools/geckoview/x")
    for so in sorted(glob.glob(gecko + "/jni/arm64-v8a/*.so")):
        out.write(so, "base/lib/arm64-v8a/" + os.path.basename(so), zipfile.ZIP_STORED)
    out.write(gecko + "/assets/omni.ja", "base/assets/omni.ja", zipfile.ZIP_STORED)
# Dep AAR jni/assets (same manifests the APK path packages):
# duplicate bundle paths with different bytes are a hard error,
# identical bytes dedupe. Stored, like the APK entries.
import hashlib
def _file_sha(p):
    return hashlib.sha256(open(p, "rb").read()).hexdigest()
planned = {"base/lib/arm64-v8a/liblaghuapp.so":
           _file_sha(os.path.join(work, "lib", "arm64-v8a", "liblaghuapp.so"))}
if os.path.isdir(assets_dir):
    for name in sorted(os.listdir(assets_dir)):
        path = os.path.join(assets_dir, name)
        if os.path.isfile(path):
            planned["base/assets/" + name] = _file_sha(path)
if os.path.exists(os.path.join(gen, "engine.txt")):
    for so in sorted(glob.glob(gecko + "/jni/arm64-v8a/*.so")):
        planned["base/lib/arm64-v8a/" + os.path.basename(so)] = _file_sha(so)
    planned["base/assets/omni.ja"] = _file_sha(gecko + "/assets/omni.ja")
dep_extra_count = 0
for manifest, root in (("dep-jni.txt", "dep-jni"), ("dep-assets.txt", "dep-assets")):
    mpath = os.path.join(work, manifest)
    if not os.path.exists(mpath):
        continue
    for line in open(mpath):
        fields = line.split()
        arc = fields[0]
        sha = [f[7:] for f in fields if f.startswith("sha256=")][0]
        rel = arc[len("lib/"):] if arc.startswith("lib/") else arc[len("assets/"):]
        bundle_arc = "base/" + arc
        if bundle_arc in planned:
            if planned[bundle_arc] != sha:
                sys.exit("error: dep extras conflict in bundle: %s differs "
                         "from the app/engine entry already planned" % bundle_arc)
            print("dep extras note: %s identical to planned bundle entry; skipped" % bundle_arc)
            continue
        out.write(os.path.join(work, root, rel), bundle_arc, zipfile.ZIP_STORED)
        planned[bundle_arc] = sha
        dep_extra_count += 1
print("dep extras packaged: %d stored entries into bundle base module" % dep_extra_count)
# BundleConfig.pb: field 1 (bundletool) { field 1 (version) = "1.18.0" }
ver = b"1.18.0"
inner = bytes([0x0A, len(ver)]) + ver
out.writestr("BundleConfig.pb", bytes([0x0A, len(inner)]) + inner)
out.close()
print("bundle: base module assembled (proto manifest/resources, dex, lib/arm64-v8a)")
PYEOF
    mkdir -p "$(dirname "$OUT")"
    jarsigner -keystore "$SIGN_KS" -storepass "$SIGN_PASS" -keypass "$SIGN_KEY_PASS" \
        -sigalg SHA256withRSA -digestalg SHA-256 \
        -signedjar "$OUT" "$WORK/unsigned.aab" "$SIGN_ALIAS" >/dev/null
    echo "aab: signed with debug key; Play upload not tested (unverified ceiling)"
else
    mkdir -p "$(dirname "$OUT")"
    "$BT/apksigner" sign --ks "$SIGN_KS" --ks-pass "pass:$SIGN_PASS" --key-pass "pass:$SIGN_KEY_PASS" \
        --out "$OUT" "$WORK/aligned.apk"
fi
[ -n "$SIGN_TMP" ] && rm -f "$SIGN_TMP"
# Signing proof: the shipped file itself must carry this
# keystore's certificate (and the pinned expected fingerprint
# when set), or the build fails here rather than on a phone
# refusing install-over. Two-file install-over assertion is
# ./build.sh --check-signing <old.apk> <new.apk> (CI runs it
# across two consecutive builds).
SIGN_CHECK_ARGS=()
[ -n "$SIGN_FP" ] && SIGN_CHECK_ARGS+=(--expected-sha256 "$SIGN_FP")
[ -n "${LAGHU_EXPECTED_CERT_SHA256:-}" ] && SIGN_CHECK_ARGS+=(--expected-sha256 "$LAGHU_EXPECTED_CERT_SHA256")
"$LAGHU_SCRIPT" --check-signing "$OUT" "${SIGN_CHECK_ARGS[@]}"
echo "built $OUT ($(stat -c%s "$OUT") bytes)"
sha256sum "$OUT"

# Size report (Phase 1.4): largest contributors first, then one
# machine-readable line. Entry sizes are uncompressed (unzip -l);
# apkBytes is the signed file on disk. Retained-class counts come
# from dexdump of the shipped dex, so kotlinClassesRetained is
# what actually survived the shrink, not an estimate.
echo "== size report"
unzip -l "$OUT" | awk '$1 ~ /^[0-9]+$/ && $4 != "" && $4 != "Name" {
    printf "  %10d  %s\n", $1, $4 }' | sort -rn | head -n 5 \
    | sed 's/^/  largest:/'
read -r manifest_res_bytes signing_bytes <<EOF
$(unzip -l "$OUT" | awk '$1 ~ /^[0-9]+$/ && $4 != "" {
    if ($4 ~ /^META-INF\//) sig += $1
    else if ($4 != "classes.dex" && $4 !~ /^lib\//) res += $1 }
    END { print res + 0, sig + 0 }')
EOF
host_classes="$(grep -c 'Class descriptor' "$WORK/dexdump.txt" || true)"
kotlin_classes="$(grep -c "Class descriptor.*'Lkotlin/" "$WORK/dexdump.txt" || true)"
proto_classes="$(grep -c "Class descriptor.*'L$(echo "$PKG" | tr . /)/" "$WORK/dexdump.txt" || true)"
stdlib_classes="$(unzip -l "$KOTLIN_STDLIB" | grep -c '\.class' || true)"
dep_jni_bytes=0; dep_asset_bytes=0; deps_resolved=0
[ -f "$WORK/dep-jni.txt" ] && dep_jni_bytes="$(awk '{for(i=1;i<=NF;i++) if($i~/^bytes=/){sub("bytes=","",$i);s+=$i}} END{print s+0}' "$WORK/dep-jni.txt")"
[ -f "$WORK/dep-assets.txt" ] && dep_asset_bytes="$(awk '{for(i=1;i<=NF;i++) if($i~/^bytes=/){sub("bytes=","",$i);s+=$i}} END{print s+0}' "$WORK/dep-assets.txt")"
[ -n "$APP_DEP_LIST" ] && [ -f "$APP_DEP_LIST" ] && deps_resolved="$(wc -l < "$APP_DEP_LIST")"
echo "size: format=$([ "$AAB" = "1" ] && echo aab || echo apk) apkBytes=$(stat -c%s "$OUT") dexBytes=$(cat "$WORK"/dex/classes*.dex | wc -c) nativeLibBytes=$(stat -c%s "$WORK/lib/arm64-v8a/liblaghuapp.so") manifestResBytes=$manifest_res_bytes signingBytes=$signing_bytes hostClasses=$host_classes kotlinClassesRetained=$kotlin_classes protoClasses=$proto_classes kotlinStdlibJarBytes=$(stat -c%s "$KOTLIN_STDLIB") kotlinStdlibClasses=$stdlib_classes hostShrink=r8(no-obfuscation,keep=$PKG.**+native,minApi=29,source=$R8_SOURCE) depsResolved=$deps_resolved depJniBytes=$dep_jni_bytes depAssetBytes=$dep_asset_bytes"

# Per-seam accounting: where the bytes went, by seam, so a cap
# move names its cause. Native groups are unstripped symbol sizes
# (text+rodata symbols; section padding/eh_frame/dynsym sit
# outside them, so groups sum below nativeLibBytes - labelled).
# Generated-source bytes show which host/native seams this app
# actually carries; marker counts are presence, not linked size.
python3 - "$WORK/native-symbols.txt" "$GEN/MainActivity.kt" "$GEN/native.c" <<'PYEOF'
import os, re, sys
groups = [("extframe", r"extframe|ExtFrame|ext_|Ext[A-Z]"),
          ("facade", r"facade|Facade"),
          ("task", r"task|channel|Channel"), ("lab", r"lab|Lab"),
          ("jni", r"^Java_"), ("state", r"serial|restore|state|migration|nav|persist"),
          ("collections", r"pv_|node_|_map|Map|_set|Set|_list|List|_vec|Vec"),
          ("canvas", r"canvas|Canvas|crt|Crt|gpu|Gpu"),
          ("laghuOther", r"laghu"), ("other", r".")]
tot = {g: 0 for g, _ in groups}; total = 0
try:
    for line in open(sys.argv[1]):
        parts = line.split()
        if len(parts) < 4: continue
        # File-backed symbols only: B/b are BSS (zero-filled at
        # load, no APK bytes - g_state alone is 210KB of it).
        if parts[2] not in "TtRrDdWw": continue
        try: size = int(parts[1], 16)
        except ValueError: continue
        name = parts[3]; total += size
        for g, pat in groups:
            if re.search(pat, name): tot[g] += size; break
except OSError:
    pass
def read(p):
    try: return open(p, errors="replace").read()
    except OSError: return ""
host, native = read(sys.argv[2]), read(sys.argv[3])
def markers(text, pat): return len(re.findall(pat, text))
print("seamNativeBytes: " + " ".join(f"{g}={tot[g]}" for g, _ in groups)
      + f" symbolTotal={total} (file-backed unstripped symbols; BSS/padding/eh_frame/dynsym excluded)")
print(f"seamGenBytes: hostKt={len(host.encode())} nativeC={len(native.encode())} "
      f"extFrameMarkers={markers(host, 'extFrame|ExtFrame')} "
      f"sliderMarkers={markers(host, 'SeekBar|slider')} "
      f"facadeMarkers={markers(host + native, 'facade|Facade')} "
      f"depsTxt={'present' if os.path.exists(os.path.join(os.path.dirname(sys.argv[2]), 'deps.txt')) else 'absent'}")
PYEOF

# Phase 1.7 size budgets: declared apkCapKb/nativeLibCapKb in source
# checked against signed APK + native lib, labelled pass/fail/none.
apk_kb=$(( $(stat -c%s "$OUT") / 1024 )); native_kb=$(( $(stat -c%s "$WORK/lib/arm64-v8a/liblaghuapp.so") / 1024 ))
apk_cap=$(grep -oE 'apkCapKb[[:space:]]*=[[:space:]]*[0-9]+' "$SRC" | grep -oE '[0-9]+' | head -1 || true)
native_cap=$(grep -oE 'nativeLibCapKb[[:space:]]*=[[:space:]]*[0-9]+' "$SRC" | grep -oE '[0-9]+' | head -1 || true)
cap_verdict=none-declared
if [ -n "$apk_cap" ] || [ -n "$native_cap" ]; then
  cap_verdict=PASS
  [ -n "$apk_cap" ] && [ "$apk_kb" -gt "$apk_cap" ] && cap_verdict=FAIL
  [ -n "$native_cap" ] && [ "$native_kb" -gt "$native_cap" ] && cap_verdict=FAIL
fi
echo "budgetCaps: verdict=$cap_verdict apkKb=$apk_kb apkCapKb=${apk_cap:-none} nativeLibKb=$native_kb nativeLibCapKb=${native_cap:-none}"
echo "$VENDORED_LINE"
