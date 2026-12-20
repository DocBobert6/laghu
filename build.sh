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
set -euo pipefail
cd "$(dirname "$0")"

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
    -o "$WORK/lib/arm64-v8a/liblaghuapp.so" "${NATIVE_SRCS[@]}" -ldl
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
#    after E3906 validation. Each artifact is fetched from Google
#    Maven (dl.google.com/dl/android/maven2), Maven Central
#    fallback, and verified against its pinned exact size+sha256
#    before use; a mismatch fails the build loudly. Verified
#    artifacts cache in build/deps-cache across builds (re-verified
#    every build). AAR classes.jar/libs/res/manifest/proguard.txt
#    merge through the same path as the engine deps; AAR jni/ and
#    assets/ are not packaged (labelled ceiling).
GECKO_DIR="$HOME/workspace/tools/geckoview/x"
GECKO_DEPS="$HOME/workspace/tools/geckoview/deps"
GECKO_CP=""
APP_DEP_CP=""
DEP_JARS=()
DEP_PKGS=""
HAVE_ENGINE=0; [ -f "$GEN/engine.txt" ] && HAVE_ENGINE=1
HAVE_DEPS=0; [ -f "$GEN/deps.txt" ] && HAVE_DEPS=1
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
        python3 - "$GEN/deps.txt" "build/deps-cache" "$APP_DEP_LIST" <<'PYEOF'
import hashlib,os,sys,time,urllib.error,urllib.request
deps_txt,cache,out_list=sys.argv[1],sys.argv[2],sys.argv[3]
os.makedirs(cache,exist_ok=True)
bases=["https://dl.google.com/dl/android/maven2","https://repo1.maven.org/maven2","https://repo.maven.apache.org/maven2"]
files=[]
for raw in open(deps_txt):
    line=raw.strip()
    if not line or line.startswith("#"): continue
    coord,ext,size_s,sha_s=line.split()
    g,a,v=coord.split(":"); size=int(size_s); sha=sha_s[len("sha256="):].lower()
    path="%s/%s/%s/%s-%s.%s"%(g.replace(".","/"),a,v,a,v,ext)
    dest=os.path.join(cache,"%s_%s-%s.%s"%(g,a,v,ext))
    def verified(p):
        return os.path.exists(p) and os.path.getsize(p)==size and \
            hashlib.sha256(open(p,"rb").read()).hexdigest()==sha
    if not verified(dest):
        data=None; errors=[]
        for b in bases:
            # 404 = not on this repo, move on; 429/5xx/network are
            # transient (Maven Central rate-limits CI runners):
            # retry with backoff before giving up on the base.
            for attempt,delay in enumerate([0,5,15,30]):
                if delay: time.sleep(delay)
                try:
                    req=urllib.request.Request(b+"/"+path,headers={"User-Agent":"laghu-build-deps"})
                    data=urllib.request.urlopen(req,timeout=120).read(); break
                except urllib.error.HTTPError as e:
                    errors.append("%s: %s"%(b,e))
                    if e.code not in (408,429,500,502,503,504): break
                except Exception as e:
                    errors.append("%s: %s"%(b,e))
            if data is not None: break
        if data is None:
            sys.exit("error: cannot fetch pinned dependency %s (%s); tried %s"%(coord,path,"; ".join(errors)))
        got_sha=hashlib.sha256(data).hexdigest()
        if len(data)!=size or got_sha!=sha:
            sys.exit("error: pinned dependency %s verification failed: got bytes=%d sha256=%s, pinned bytes=%d sha256=%s (refusing to use it)"%(coord,len(data),got_sha,size,sha))
        tmp=dest+".tmp"; open(tmp,"wb").write(data); os.replace(tmp,dest)
    files.append(dest)
open(out_list,"w").write("\n".join(files)+"\n")
print("pinned app deps: %d fetched/verified exact size+sha256 (cache %s)"%(len(files),cache))
PYEOF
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
pkgs=[]; jars=[]; engine_jars=[]; app_jars=[]; res=[]; ignored=[]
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
    for n in names:
        if (n.startswith("jni/") or n.startswith("assets/")) and not n.endswith("/"):
            ignored.append(base+":"+n)
open(os.path.join(work,"dep-jars.txt"),"w").write("\n".join(jars)+"\n")
open(os.path.join(work,"engine-dep-jars.txt"),"w").write("\n".join(engine_jars)+"\n" if engine_jars else "")
open(os.path.join(work,"app-dep-jars.txt"),"w").write("\n".join(app_jars)+"\n" if app_jars else "")
open(os.path.join(work,"dep-res.txt"),"w").write("\n".join(res)+"\n" if res else "")
open(os.path.join(work,"dep-pkgs.txt"),"w").write(":".join(pkgs))
print("deps merged: jars=%d (engine=%d app=%d) resDirs=%d pkgs=%d"%(len(jars),len(engine_jars),len(app_jars),len(res),len(pkgs)))
if ignored:
    print("deps ceiling: AAR jni/assets not packaged (labelled): %s"%(", ".join(sorted(set(ignored))[:8])))
PYEOF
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
    elif grep -q '^androidx\.startup:' "$GEN/deps.txt"; then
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
    if grep -q 'media3-exoplayer' "$GEN/deps.txt" \
       && ! grep -q "Class descriptor.*'Landroidx/media3/exoplayer/ExoPlayer;'" "$WORK/dexdump.txt"; then
        echo "error: R8 shrink dropped pinned dependency androidx/media3/exoplayer/ExoPlayer" >&2
        exit 1
    fi
    echo "pinned deps guard: $(grep -cvE '^#|^$' "$GEN/deps.txt") pinned dependencies merged$(grep -q 'media3-exoplayer' "$GEN/deps.txt" && echo ', ExoPlayer defined in dex')"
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
# diagnosable from the log alone.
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
echo "signing: source=$SIGN_SOURCE keystore=$([ "$SIGN_SOURCE" = "env-b64-secret" ] && echo '(secret, not printed)' || echo "$SIGN_KS") alias=$SIGN_ALIAS certSha256=${SIGN_FP:-unreadable}"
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
echo "size: format=$([ "$AAB" = "1" ] && echo aab || echo apk) apkBytes=$(stat -c%s "$OUT") dexBytes=$(cat "$WORK"/dex/classes*.dex | wc -c) nativeLibBytes=$(stat -c%s "$WORK/lib/arm64-v8a/liblaghuapp.so") manifestResBytes=$manifest_res_bytes signingBytes=$signing_bytes hostClasses=$host_classes kotlinClassesRetained=$kotlin_classes protoClasses=$proto_classes kotlinStdlibJarBytes=$(stat -c%s "$KOTLIN_STDLIB") kotlinStdlibClasses=$stdlib_classes hostShrink=r8(no-obfuscation,keep=$PKG.**+native,minApi=29,source=$R8_SOURCE)"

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
