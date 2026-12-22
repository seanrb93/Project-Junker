"""Builds Snatcher.apk: the game as a native library for ARM64 phones and x86_64 emulators, packaged and signed with
the Android SDK's own tools (no Gradle).

usage: python build_apk.py [--abi arm64-v8a|x86_64]... [--version 1.2.3]

Both ABIs by default. --version takes the place of the manifest's.

Needs: Rust with the aarch64-linux-android and x86_64-linux-android targets (rustup target add ...), the Android SDK
with an NDK, build-tools and a platform (sdkmanager "ndk;<version>" "build-tools;<version>" "platforms;android-<n>"),
a JDK, and CMake and Ninja for SDL (on the PATH, or sdkmanager "cmake;<version>").
The SDK is found from ANDROID_HOME, ANDROID_SDK_ROOT, or the usual place for Android Studio's. The APK is signed with
the standard debug key (~/.android/debug.keystore), made with the JDK's keytool if it isn't there yet.
"""

import argparse
import json
import os
import platform
import shutil
import subprocess
import sys
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
MIN_SDK = 26  # AAudio, which the sound goes through
ABIS = {"arm64-v8a": "aarch64-linux-android", "x86_64": "x86_64-linux-android"}
LIB = "libsnatcher_android.so"
WINDOWS = platform.system() == "Windows"


def version_key(name):
    return [int(p) if p.isdigit() else -1 for p in name.replace("-", ".").split(".")]


def newest(folder, prefix=""):
    found = [p for p in folder.iterdir() if p.is_dir() and p.name.startswith(prefix)] if folder.is_dir() else []
    if not found:
        sys.exit(f"nothing in {folder}" + (f" starting {prefix}" if prefix else ""))
    return max(found, key=lambda p: version_key(p.name[len(prefix):]))


def find_sdk():
    for v in ("ANDROID_HOME", "ANDROID_SDK_ROOT"):
        if os.environ.get(v):
            return Path(os.environ[v])
    for p in (Path(os.environ.get("LOCALAPPDATA", "")) / "Android" / "Sdk", Path.home() / "Android" / "Sdk", Path.home() / "Library" / "Android" / "sdk"):
        if p.is_dir():
            return p
    sys.exit("Android SDK not found: set ANDROID_HOME")


def run(cmd, **kw):
    print(">", " ".join(str(c) for c in cmd))
    subprocess.run([str(c) for c in cmd], check=True, **kw)


def tool(build_tools, name):
    for ext in ((".exe", ".bat") if WINDOWS else ("",)):
        p = build_tools / (name + ext)
        if p.exists():
            return p
    sys.exit(f"{name} not in {build_tools}")


def crate_dirs(names):
    """Where cargo keeps these crates' sources, fetching them first if need be."""
    run(["cargo", "fetch"], cwd=HERE)
    out = subprocess.run(["cargo", "metadata", "--format-version", "1"], cwd=HERE, check=True, capture_output=True, text=True).stdout
    found = {p["name"]: Path(p["manifest_path"]).parent for p in json.loads(out)["packages"] if p["name"] in names}
    missing = set(names) - set(found)
    if missing:
        sys.exit(f"cargo metadata has no {', '.join(missing)}")
    return found


# winit marks every key and motion event handled, so Android never passes a controller's on to the activity's Java
# side, where SDL picks them up (java/.../SnatcherActivity.java). The build uses a copy that leaves those unhandled.
# A pad's buttons can come from a source that's only a keyboard, so the key codes for buttons count too:
# BUTTON_A to BUTTON_MODE and BUTTON_1 to BUTTON_16.
WINIT_FROM = """        let mut input_status = InputStatus::Handled;
"""
WINIT_TO = WINIT_FROM + """        // patched by snatcher-android/build_apk.py: controllers go to SDL, in the activity
        let (source, key): (u32, u32) = match event {
            InputEvent::MotionEvent(m) => (m.source().into(), 0),
            InputEvent::KeyEvent(k) => (k.source().into(), k.key_code().into()),
            _ => (0, 0),
        };
        if matches!(key, 96..=110 | 188..=203) || source & 0x401 == 0x401 || source & 0x0100_0010 == 0x0100_0010 {
            return InputStatus::Unhandled;
        }
"""

def patched_winit(src):
    dst = HERE / "target" / "winit-patched"
    rel = Path("src") / "platform_impl" / "android" / "mod.rs"
    text = (src / rel).read_text(encoding="utf8")
    if text.count(WINIT_FROM) != 1:
        sys.exit(f"{src / rel}: the code to patch has changed; see WINIT_FROM in build_apk.py")
    text = text.replace(WINIT_FROM, WINIT_TO)
    # copied fresh only when it differs, so cargo doesn't rebuild winit and everything above it every time
    if not (dst / "Cargo.toml").exists() or (dst / rel).read_text(encoding="utf8") != text or \
            (dst / "Cargo.toml").read_bytes() != (src / "Cargo.toml").read_bytes():
        shutil.rmtree(dst, ignore_errors=True)
        shutil.copytree(src, dst)
        (dst / rel).write_text(text, encoding="utf8")
    return dst


def find_build_tool(sdk, name):
    """CMake or Ninja: on the PATH, or in the SDK's own CMake."""
    p = shutil.which(name)
    if p:
        return Path(p)
    if (sdk / "cmake").is_dir():
        p = newest(sdk / "cmake") / "bin" / (name + (".exe" if WINDOWS else ""))
        if p.exists():
            return p
    sys.exit(f"{name} not found: put it on the PATH, or sdkmanager \"cmake;<version>\"")


def cargo_target_dir():
    """SDL's build script can't link from a folder whose path has a space, so build elsewhere if this one does."""
    t = Path(os.environ.get("CARGO_TARGET_DIR") or HERE / "target")
    if " " in str(t):
        t = Path.home() / ".snatcher-android-target"
    if " " in str(t):
        sys.exit("the build folder's path has a space, which SDL's build can't handle: set CARGO_TARGET_DIR to one without")
    return t


def build_library(sdk, ndk, abi, triple, winit):
    host = {"Windows": "windows-x86_64", "Linux": "linux-x86_64", "Darwin": "darwin-x86_64"}[platform.system()]
    bin_dir = ndk / "toolchains" / "llvm" / "prebuilt" / host / "bin"
    clang = bin_dir / (f"{triple}{MIN_SDK}-clang" + (".cmd" if WINDOWS else ""))
    env = dict(os.environ)
    # SDL is built by CMake, with the NDK's toolchain file and Ninja
    tools = {find_build_tool(sdk, "cmake").parent, find_build_tool(sdk, "ninja").parent}
    env["PATH"] = os.pathsep.join([str(t) for t in tools] + [env.get("PATH", "")])
    env["CMAKE_GENERATOR"] = "Ninja"
    env[f"CMAKE_TOOLCHAIN_FILE_{triple.replace('-', '_')}"] = str(ndk / "build" / "cmake" / "android.toolchain.cmake")
    key = triple.upper().replace("-", "_")
    env[f"CARGO_TARGET_{key}_LINKER"] = str(clang)
    # part of SDL is C++; the NDK's C++ runtime goes into the library, as Android has none to share
    env[f"CARGO_TARGET_{key}_RUSTFLAGS"] = "-C link-arg=-lc++_static -C link-arg=-lc++abi"
    env[f"CC_{triple.replace('-', '_')}"] = str(clang)
    env[f"CXX_{triple.replace('-', '_')}"] = str(bin_dir / (f"{triple}{MIN_SDK}-clang++" + (".cmd" if WINDOWS else "")))
    env[f"AR_{triple.replace('-', '_')}"] = str(bin_dir / ("llvm-ar" + (".exe" if WINDOWS else "")))
    target_dir = cargo_target_dir()
    env["CARGO_TARGET_DIR"] = str(target_dir)
    run(["cargo", "build", "--release", "--target", triple, "--config", f"patch.crates-io.winit.path='{winit.as_posix()}'"], cwd=HERE, env=env)
    lib = target_dir / triple / "release" / LIB
    # the linker keeps debugging symbols; the APK doesn't need them
    stripped = HERE / "target" / "apk" / "lib" / abi / LIB
    stripped.parent.mkdir(parents=True, exist_ok=True)
    run([bin_dir / ("llvm-strip" + (".exe" if WINDOWS else "")), "--strip-unneeded", "-o", stripped, lib])
    return stripped


def debug_key():
    ks = Path.home() / ".android" / "debug.keystore"
    if not ks.exists():
        ks.parent.mkdir(parents=True, exist_ok=True)
        java_home = os.environ.get("JAVA_HOME")
        keytool = Path(java_home) / "bin" / ("keytool.exe" if WINDOWS else "keytool") if java_home else "keytool"
        run([keytool, "-genkeypair", "-keystore", ks, "-storepass", "android", "-keypass", "android", "-alias", "androiddebugkey",
             "-dname", "CN=Android Debug,O=Android,C=US", "-keyalg", "RSA", "-keysize", "2048", "-validity", "10000"])
    return ks


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--abi", action="append", choices=list(ABIS))
    ap.add_argument("--version")
    args = ap.parse_args()
    version = []
    if args.version:
        # Android goes by the code, which has to go up with every version
        major, minor, patch = map(int, args.version.split("."))
        version = ["--replace-version", "--version-name", args.version, "--version-code", major * 1000000 + minor * 1000 + patch]
    abis = args.abi or list(ABIS)

    sdk = find_sdk()
    ndk = newest(sdk / "ndk")
    build_tools = newest(sdk / "build-tools")
    platform_dir = newest(sdk / "platforms", "android-")
    target_sdk = platform_dir.name.split("-")[1]
    print(f"SDK {sdk}\nNDK {ndk.name}, build-tools {build_tools.name}, platform {platform_dir.name}")

    crates = crate_dirs(["winit", "sdl3-src"])
    winit = patched_winit(crates["winit"])
    # building with the patched winit rewrites Cargo.lock's entry for it; put the file back afterwards
    lock = (HERE / "Cargo.lock").read_bytes()
    try:
        libs = {abi: build_library(sdk, ndk, abi, ABIS[abi], winit) for abi in abis}
    finally:
        (HERE / "Cargo.lock").write_bytes(lock)

    work = HERE / "target" / "apk"
    res_flat = work / "res.zip"
    icon_dir = work / "res" / "mipmap"
    icon_dir.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(HERE.parent / "snatcher-rs" / "assets" / "snatcher_icon.png", icon_dir / "ic_launcher.png")
    run([tool(build_tools, "aapt2"), "compile", "--dir", work / "res", "-o", res_flat])
    base = work / "base.apk"
    run([tool(build_tools, "aapt2"), "link", "-o", base, "--manifest", HERE / "AndroidManifest.xml", "-I", platform_dir / "android.jar",
         "--min-sdk-version", MIN_SDK, "--target-sdk-version", target_sdk, *version, res_flat])

    unaligned = work / "unaligned.apk"
    shutil.copyfile(base, unaligned)
    with zipfile.ZipFile(unaligned, "a") as z:
        for abi, lib in libs.items():
            z.write(lib, f"lib/{abi}/{LIB}", compress_type=zipfile.ZIP_DEFLATED)

    # the activity and SDL's Java side, compiled for Android
    java_home = os.environ.get("JAVA_HOME")
    jdk_tool = lambda n: Path(java_home) / "bin" / (n + (".exe" if WINDOWS else "")) if java_home else n
    sdl_java = crates["sdl3-src"] / "SDL" / "android-project" / "app" / "src" / "main" / "java"
    sources = sorted((HERE / "java").rglob("*.java")) + sorted(sdl_java.rglob("*.java"))
    classes = work / "classes"
    shutil.rmtree(classes, ignore_errors=True)
    run([jdk_tool("javac"), "-source", "8", "-target", "8", "-Xlint:-options", "-nowarn", "-bootclasspath", platform_dir / "android.jar",
         "-d", classes, *sources])
    # handed to d8 as one jar: the class files' paths together are too long for Windows' command line
    jar = work / "classes.jar"
    with zipfile.ZipFile(jar, "w") as z:
        for c in sorted(classes.rglob("*.class")):
            z.write(c, c.relative_to(classes).as_posix())
    dex = work / "dex"
    shutil.rmtree(dex, ignore_errors=True)
    dex.mkdir(parents=True)
    run([tool(build_tools, "d8"), "--release", "--min-api", MIN_SDK, "--lib", platform_dir / "android.jar", "--output", dex, jar])
    with zipfile.ZipFile(unaligned, "a") as z:
        z.write(dex / "classes.dex", "classes.dex", compress_type=zipfile.ZIP_DEFLATED)

    aligned = work / "aligned.apk"
    run([tool(build_tools, "zipalign"), "-p", "-f", "4", unaligned, aligned])
    out = HERE / "Snatcher.apk"
    run([tool(build_tools, "apksigner"), "sign", "--ks", debug_key(), "--ks-pass", "pass:android", "--key-pass", "pass:android",
         "--out", out, aligned])
    print(f"\n{out}  ({out.stat().st_size // 1024} KB, {', '.join(abis)})")


if __name__ == "__main__":
    main()
