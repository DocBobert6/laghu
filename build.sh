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

# GeckoView facade host (0.23.0 spike, 0.23.1 deps fix): pinned
# Mozilla AAR + its full runtime dependency set (AndroidX core/
# annotation/collection/lifecycle/media3, Play Services FIDO,
# SnakeYAML, Guava, coroutines — see geckoview-deps.txt), merged
# only when the compiler emitted engine.txt (browser facades).
# 0.23.0 shipped GeckoView classes without AndroidX and crashed
# on launch (ClassNotFoundException
# androidx.core.view.OnApplyWindowInsetsListener).
GECKO_DIR="$HOME/workspace/tools/geckoview/x"
GECKO_DEPS="$HOME/workspace/tools/geckoview/deps"
GECKO_CP=""
DEP_JARS=()
DEP_RES=()
DEP_PKGS=""
if [ -f "$GEN/engine.txt" ]; then
    echo "== geckoview engine: $(cat "$GEN/engine.txt")"
    if [ ! -f "$GECKO_DIR/classes.jar" ]; then
        echo "error: GeckoView AAR not extracted at $GECKO_DIR (pinned 162.0.20261214154921)" >&2; exit 1
    fi
    if [ ! -f "$GECKO_DEPS/core-1.19.1.aar" ]; then
        echo "error: GeckoView runtime deps not fetched at $GECKO_DEPS (see geckoview-deps.txt)" >&2; exit 1
    fi
    GECKO_CP=":$GECKO_DIR/classes.jar"
    mkdir -p "$WORK/deps" "$WORK/dep-res"
    # Extract dep AARs: classes.jar -> dep jar, res/ -> aapt2 input,
    # manifest -> merge list, proguard.txt -> consumer keep rules.
    python3 - "$GECKO_DEPS" "$WORK" <<'PYEOF'
import zipfile,glob,os,sys,re
deps,work=sys.argv[1],sys.argv[2]
pkgs=[]; jars=[]; res=[]
for f in sorted(glob.glob(deps+"/*.aar")+glob.glob(deps+"/*.jar")):
    base=os.path.basename(f)
    if f.endswith(".jar"):
        jars.append(f); continue
    z=zipfile.ZipFile(f); names=z.namelist()
    if "classes.jar" in names:
        out=os.path.join(work,"deps",base[:-4]+".jar")
        open(out,"wb").write(z.read("classes.jar")); jars.append(out)
    for n in names:
        if n.startswith("libs/") and n.endswith(".jar"):
            out=os.path.join(work,"deps",base[:-4]+"-"+os.path.basename(n))
            open(out,"wb").write(z.read(n)); jars.append(out)
    resnames=[n for n in names if n.startswith("res/") and not n.endswith("/")]
    if resnames:
        rd=os.path.join(work,"dep-res",base[:-4])
        for n in resnames:
            p=os.path.join(rd,n[4:]); os.makedirs(os.path.dirname(p),exist_ok=True)
            open(p,"wb").write(z.read(n))
        res.append(rd)
    man=z.read("AndroidManifest.xml").decode("utf8","replace")
    m=re.search(r'package="([^"]+)"',man)
    if m: pkgs.append(m.group(1))
    open(os.path.join(work,"deps",base[:-4]+".manifest.xml"),"w").write(man)
    if "proguard.txt" in names:
        open(os.path.join(work,"deps",base[:-4]+".pro"),"wb").write(z.read("proguard.txt"))
open(os.path.join(work,"dep-jars.txt"),"w").write("\n".join(jars)+"\n")
open(os.path.join(work,"dep-res.txt"),"w").write("\n".join(res)+"\n" if res else "")
open(os.path.join(work,"dep-pkgs.txt"),"w").write(":".join(pkgs))
print(f"gecko deps: jars={len(jars)} resDirs={len(res)} pkgs={len(pkgs)}")
PYEOF
    while IFS= read -r j; do [ -n "$j" ] && DEP_JARS+=("$j"); done < "$WORK/dep-jars.txt"
    # kotlinc classpath: only deps GeckoView's public signatures
    # expose (core/annotation/collection/lifecycle). Full dep set
    # on the kotlinc classpath breaks it (FIDO kotlin_module
    # metadata 2.3.0 vs kotlinc 2.0); R8 gets every dep jar below.
    for j in "${DEP_JARS[@]}"; do
        case "$(basename "$j")" in
            core-1.19.1.jar|annotation-jvm-*.jar|collection-jvm-*.jar|lifecycle-common-jvm-*.jar)
                GECKO_CP="$GECKO_CP:$j" ;;
        esac
    done
    DEP_PKGS="$(cat "$WORK/dep-pkgs.txt")"
    # Merge GeckoView + dep AAR manifests into generated manifest:
    # application children (child-process services, providers,
    # meta-data), uses-permission/permission deduped,
    # ${applicationId} substituted, tools: attrs stripped,
    # duplicate providers merged by name (androidx-startup).
    python3 - "$GEN/AndroidManifest.xml" "$GECKO_DIR/AndroidManifest.xml" "$WORK/deps" <<'PYEOF'
import re,sys,glob,os
gen_path=sys.argv[1]; gen=open(gen_path).read()
app_id="$(sed -n 's/.*package="\([^"]*\)".*/\1/p' "$GEN/AndroidManifest.xml" | head -1)"
[ -n "$app_id" ] || app_id="app.laghu.proto"
def children(man):
    m=re.search(r'<application[^>]*>(.*)</application>',man,re.S)
    return m.group(1) if m else ""
def top(man,tag):
    return re.findall(r'<%s\b[^>]*(?:/>|>.*?</%s>)'%(tag,tag),man,re.S)
merged_app=""; seen_comp=set(); providers={}
def add_app(fragment):
    global merged_app
    # split top-level elements crudely by known component tags
    parts=re.findall(r'<(activity|service|receiver|provider|meta-data|activity-alias)\b.*?(?:/>|</\1>)',fragment,re.S)
    # re-find with full text
    for m in re.finditer(r'<(activity|service|receiver|provider|meta-data|activity-alias)\b[^>]*(?:/>|>.*?</\1>)',fragment,re.S):
        el=m.group(0); tag=m.group(1)
        name=re.search(r'android:name="([^"]+)"',el)
        key=(tag,name.group(1) if name else el[:60])
        if tag=="provider" and key in providers:
            # merge meta-data children into existing provider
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
for path in [sys.argv[2]]+sorted(glob.glob(sys.argv[3]+"/*.manifest.xml")):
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
print("manifest merge: components=%d permissions=%d"%(len(seen_comp),len(perms)))
PYEOF
fi
echo "== kotlin host"
# Custom host sources (0.29.0): android/*.kt copied by laghu build
# compile with the generated host in the app package.
KT_SOURCES=("$GEN/MainActivity.kt")
for kt in "$GEN"/android/*.kt; do [ -e "$kt" ] && KT_SOURCES+=("$kt"); done
echo "kotlin sources: ${#KT_SOURCES[@]}"
"$KOTLINC" -classpath "$ANDROID_JAR$GECKO_CP" -d "$WORK/classes.jar" "${KT_SOURCES[@]}"

echo "== package"
# Generated resources (widget layout/metadata) when the app declares them.
RES_ARGS=()
if [ -d "$GEN/res" ]; then
    "$BT/aapt2" compile --dir "$GEN/res" -o "$WORK/res.zip"
    RES_ARGS=("$WORK/res.zip")
fi
AAPT_EXTRA=()
if [ -f "$GEN/engine.txt" ]; then
    "$BT/aapt2" compile --dir "$GECKO_DIR/res" -o "$WORK/gecko-res.zip"
    RES_ARGS+=("$WORK/gecko-res.zip")
    i=0
    while IFS= read -r rd; do
        [ -n "$rd" ] || continue
        i=$((i+1))
        "$BT/aapt2" compile --dir "$rd" -o "$WORK/dep-res-$i.zip"
        RES_ARGS+=("$WORK/dep-res-$i.zip")
    done < "$WORK/dep-res.txt"
    # R classes for dep packages (androidx.core.R etc.) referenced
    # by dep bytecode; generated, compiled, fed to R8 below.
    mkdir -p "$WORK/rgen"
    AAPT_EXTRA=(--extra-packages "$DEP_PKGS" --java "$WORK/rgen")
fi
"$BT/aapt2" link -o "$WORK/base.apk" -I "$ANDROID_JAR" --manifest "$GEN/AndroidManifest.xml" "${AAPT_EXTRA[@]}" "${RES_ARGS[@]}"
R_JAR=""
if [ -f "$GEN/engine.txt" ]; then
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
if [ -f "$GEN/engine.txt" ]; then
    cat "$GECKO_DIR/proguard.txt" >> "$WORK/r8-keep.pro" || true
    for pro in "$WORK"/deps/*.pro; do [ -e "$pro" ] && cat "$pro" >> "$WORK/r8-keep.pro"; done
    cat >> "$WORK/r8-keep.pro" <<'PROEOF'
-keep class org.mozilla.** { *; }
# Manifest-named dep components + startup/profileinstaller entry
# points reached by name; everything else AndroidX/Play/media3 is
# retained by reachability from the kept Mozilla classes.
-keep class androidx.startup.InitializationProvider { *; }
-keep class androidx.profileinstaller.ProfileInstallReceiver { *; }
-keep class androidx.core.app.CoreComponentFactory { *; }
-keep class com.google.android.gms.common.api.GoogleApiActivity { *; }
-keep class * extends androidx.startup.Initializer { *; }
-dontwarn org.mozilla.**
-dontwarn androidx.**
-dontwarn com.google.**
-dontwarn org.yaml.**
-dontwarn org.webrtc.**
-dontwarn kotlinx.**
-dontwarn org.jspecify.**
-dontwarn org.checkerframework.**
-dontwarn com.google.errorprone.**
-dontwarn javax.annotation.**
PROEOF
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

if [ ! -f build/debug.keystore ]; then
    keytool -genkeypair -keystore build/debug.keystore -storepass android -keypass android \
        -alias androiddebugkey -keyalg RSA -keysize 2048 -validity 10000 \
        -dname "CN=Android Debug,O=Android,C=US" >/dev/null 2>&1
fi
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
    jarsigner -keystore build/debug.keystore -storepass android -keypass android \
        -sigalg SHA256withRSA -digestalg SHA-256 \
        -signedjar "$OUT" "$WORK/unsigned.aab" androiddebugkey >/dev/null
    echo "aab: signed with debug key; Play upload not tested (unverified ceiling)"
else
    mkdir -p "$(dirname "$OUT")"
    "$BT/apksigner" sign --ks build/debug.keystore --ks-pass pass:android --key-pass pass:android \
        --out "$OUT" "$WORK/aligned.apk"
fi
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
