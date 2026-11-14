"""Builds Snatcher.apk: the game as a native library for ARM64 phones and x86_64 emulators, packaged and signed with
the Android SDK's own tools (no Gradle).

usage: python build_apk.py [--abi arm64-v8a|x86_64]...   (both by default)

Needs: Rust with the aarch64-linux-android and x86_64-linux-android targets (rustup target add ...), and the Android
SDK with an NDK, build-tools and a platform (sdkmanager "ndk;<version>" "build-tools;<version>" "platforms;android-<n>").
The SDK is found from ANDROID_HOME, ANDROID_SDK_ROOT, or the usual place for Android Studio's. The APK is signed with
the standard debug key (~/.android/debug.keystore), made with the JDK's keytool if it isn't there yet.
"""

import argparse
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


def build_library(ndk, abi, triple):
    host = {"Windows": "windows-x86_64", "Linux": "linux-x86_64", "Darwin": "darwin-x86_64"}[platform.system()]
    bin_dir = ndk / "toolchains" / "llvm" / "prebuilt" / host / "bin"
    clang = bin_dir / (f"{triple}{MIN_SDK}-clang" + (".cmd" if WINDOWS else ""))
    env = dict(os.environ)
    key = triple.upper().replace("-", "_")
    env[f"CARGO_TARGET_{key}_LINKER"] = str(clang)
    env[f"CC_{triple.replace('-', '_')}"] = str(clang)
    env[f"AR_{triple.replace('-', '_')}"] = str(bin_dir / ("llvm-ar" + (".exe" if WINDOWS else "")))
    run(["cargo", "build", "--release", "--target", triple], cwd=HERE, env=env)
    lib = HERE / "target" / triple / "release" / LIB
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
    args = ap.parse_args()
    abis = args.abi or list(ABIS)

    sdk = find_sdk()
    ndk = newest(sdk / "ndk")
    build_tools = newest(sdk / "build-tools")
    platform_dir = newest(sdk / "platforms", "android-")
    target_sdk = platform_dir.name.split("-")[1]
    print(f"SDK {sdk}\nNDK {ndk.name}, build-tools {build_tools.name}, platform {platform_dir.name}")

    libs = {abi: build_library(ndk, abi, ABIS[abi]) for abi in abis}

    work = HERE / "target" / "apk"
    res_flat = work / "res.zip"
    icon_dir = work / "res" / "mipmap"
    icon_dir.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(HERE.parent / "snatcher-rs" / "assets" / "snatcher_icon.png", icon_dir / "ic_launcher.png")
    run([tool(build_tools, "aapt2"), "compile", "--dir", work / "res", "-o", res_flat])
    base = work / "base.apk"
    run([tool(build_tools, "aapt2"), "link", "-o", base, "--manifest", HERE / "AndroidManifest.xml", "-I", platform_dir / "android.jar",
         "--min-sdk-version", MIN_SDK, "--target-sdk-version", target_sdk, res_flat])

    unaligned = work / "unaligned.apk"
    shutil.copyfile(base, unaligned)
    with zipfile.ZipFile(unaligned, "a") as z:
        for abi, lib in libs.items():
            z.write(lib, f"lib/{abi}/{LIB}", compress_type=zipfile.ZIP_DEFLATED)

    aligned = work / "aligned.apk"
    run([tool(build_tools, "zipalign"), "-p", "-f", "4", unaligned, aligned])
    out = HERE / "Snatcher.apk"
    run([tool(build_tools, "apksigner"), "sign", "--ks", debug_key(), "--ks-pass", "pass:android", "--key-pass", "pass:android",
         "--out", out, aligned])
    print(f"\n{out}  ({out.stat().st_size // 1024} KB, {', '.join(abis)})")


if __name__ == "__main__":
    main()
