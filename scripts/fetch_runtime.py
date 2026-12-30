#!/usr/bin/env python3
"""Download and stage VouchLens' bundled runtime tools (llama-server, ffmpeg, ffprobe).

Usage:
    python3 scripts/fetch_runtime.py --dest <runtime/bin>
    python3 scripts/fetch_runtime.py --platform macos-arm64 --dest build/VouchLens.app/Contents/Resources/runtime/bin

Downloads are cached under .runtime-cache/ (gitignored) and verified against pinned SHA-256.
Supported targets: macos-arm64, windows-x64, linux-x64.
"""
import argparse
import hashlib
import os
import pathlib
import platform
import shutil
import stat
import sys
import tarfile
import tempfile
import urllib.request
import zipfile

# Windows runners default to a legacy code page (cp1252 on windows-latest); force UTF-8
# so the status lines below (and any SystemExit message) never raise UnicodeEncodeError.
for _stream in (sys.stdout, sys.stderr):
    if hasattr(_stream, "reconfigure"):
        _stream.reconfigure(encoding="utf-8", errors="replace")

ROOT = pathlib.Path(__file__).resolve().parent.parent
LLAMA_TAG = "b13810"
FF_TAG = "v7.0.2"
LLAMA_BASE = f"https://github.com/ggml-org/llama.cpp/releases/download/{LLAMA_TAG}"
FF_BASE = f"https://github.com/mallory-scotton/ff-static-binaries/releases/download/{FF_TAG}"

PLATFORMS = {
    "macos-arm64": {
        "llama": ("llama-b13810-bin-macos-arm64.tar.gz", "cd053a6d0989273f9527c96f09f9de423dabf3940d7a9f6f1572f6f0f812c192"),
        "ffmpeg": ("ffmpeg-darwin-arm64", "ad526918630df90c6c53ca6e07d18036e46e76910438ed38fd1473612f8a804b", "tar"),
        "ffprobe": ("ffprobe-darwin-arm64", "ae77d6751f4db81098a11dcc966a8d098925411430169475c8f8a7bfad76188b", "raw"),
        "exe": "",
        "lib_glob": lambda n: n.endswith(".dylib"),
    },
    "windows-x64": {
        "llama": ("llama-b13810-bin-win-cpu-x64.zip", "569042e4175c4c478a426aed1d6493c658fe41ae4217b60791125d998faa8e88"),
        "ffmpeg": ("ffmpeg-win32-x64.exe", "33cf0d2a42486a59f74f3b3741d8ff71bed82169db7125e91804cf264b365a4a", "raw"),
        "ffprobe": ("ffprobe-win32-x64.exe", "af3c38d4a25acf3bf0f16c3e36b7f0700bbf8fc1159057186a6f3f1fe7cd1611", "raw"),
        "exe": ".exe",
        "lib_glob": lambda n: n.lower().endswith(".dll"),
    },
    "linux-x64": {
        "llama": ("llama-b13810-bin-ubuntu-x64.tar.gz", "b706b790b13ab9320bcfe9e1c6ea9c7d0bd67b9f29d6859cb7fa708b3fa6438d"),
        "ffmpeg": ("ffmpeg-linux-amd64", "e7e7fb30477f717e6f55f9180a70386c62677ef8a4d4d1a5d948f4098aa3eb99", "raw"),
        "ffprobe": ("ffprobe-linux-amd64", "4f231a1960d83e403d08f7971e271707bec278a9ae18e21b8b5b03186668450d", "raw"),
        "exe": "",
        "lib_glob": lambda n: ".so" in n,
    },
}


def detect_platform() -> str:
    sysname = platform.system().lower()
    machine = platform.machine().lower()
    if sysname == "darwin" and machine in ("arm64", "aarch64"):
        return "macos-arm64"
    if sysname == "windows" and machine in ("amd64", "x86_64"):
        return "windows-x64"
    if sysname == "linux" and machine in ("x86_64", "amd64"):
        return "linux-x64"
    raise SystemExit(f"暂不支持自动内置当前平台（{platform.system()} {platform.machine()}）；"
                     "可用 VOUCHLENS_NO_BUNDLE_RUNTIME=1 跳过，或使用系统已装的运行时。")


def sha256_file(path: pathlib.Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def download(url: str, dest: pathlib.Path, expected: str) -> pathlib.Path:
    if dest.exists() and dest.stat().st_size > 0:
        if sha256_file(dest) == expected:
            return dest
        dest.unlink()
    dest.parent.mkdir(parents=True, exist_ok=True)
    tmp = dest.with_suffix(dest.suffix + ".part")
    print(f"  ↓ {url}")
    with urllib.request.urlopen(url, timeout=120) as resp, tmp.open("wb") as out:
        shutil.copyfileobj(resp, out, length=1024 * 1024)
    got = sha256_file(tmp)
    if got != expected:
        tmp.unlink()
        raise SystemExit(f"SHA-256 不匹配：{url}\n  期望 {expected}\n  实际 {got}")
    tmp.replace(dest)
    return dest


def extract_llama(archive: pathlib.Path, dest: pathlib.Path, exe_suffix: str, lib_glob) -> None:
    with tempfile.TemporaryDirectory() as td:
        td_path = pathlib.Path(td)
        if archive.name.endswith(".zip"):
            with zipfile.ZipFile(archive) as z:
                z.extractall(td_path)
        else:
            with tarfile.open(archive) as t:
                t.extractall(td_path)
        server = None
        for p in td_path.rglob("llama-server" + exe_suffix):
            if p.is_file():
                server = p
                break
        if server is None:
            raise SystemExit(f"归档中找不到 llama-server{exe_suffix}：{archive}")
        root = server.parent
        copied = 0
        for p in root.iterdir():
            if not p.is_file():
                continue
            if p.name == "llama-server" + exe_suffix or lib_glob(p.name):
                shutil.copy2(p, dest / p.name, follow_symlinks=True)
                copied += 1
        if not (dest / ("llama-server" + exe_suffix)).is_file():
            raise SystemExit("llama-server 复制失败")
        print(f"  llama-server + {copied - 1} 个库")


def stage_ffmpeg(src: pathlib.Path, dest: pathlib.Path, kind: str, name: str) -> None:
    if kind == "tar":
        with tempfile.TemporaryDirectory() as td:
            with tarfile.open(src) as t:
                member = None
                for m in t.getmembers():
                    if m.isfile() and pathlib.Path(m.name).name == "ffmpeg":
                        member = m
                        break
                if member is None:
                    raise SystemExit(f"归档中找不到 ffmpeg：{src}")
                t.extract(member, td)
                shutil.copy2(pathlib.Path(td) / member.name, dest / name)
    else:
        shutil.copy2(src, dest / name)


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--platform", default="", help="macos-arm64 / windows-x64 / linux-x64")
    ap.add_argument("--dest", required=True, help="staging directory, e.g. dist/runtime/bin")
    ap.add_argument("--cache", default=str(ROOT / ".runtime-cache"))
    args = ap.parse_args()

    plat_name = args.platform or detect_platform()
    if plat_name not in PLATFORMS:
        raise SystemExit(f"不支持的平台：{plat_name}")
    spec = PLATFORMS[plat_name]
    dest = pathlib.Path(args.dest)
    cache = pathlib.Path(args.cache)
    dest.mkdir(parents=True, exist_ok=True)
    exe = spec["exe"]

    print(f"▸ 准备内置运行时（{plat_name}）")
    llama_name, llama_sha = spec["llama"]
    llama_archive = download(f"{LLAMA_BASE}/{llama_name}", cache / llama_name, llama_sha)
    extract_llama(llama_archive, dest, exe, spec["lib_glob"])

    for tool in ("ffmpeg", "ffprobe"):
        asset, sha, kind = spec[tool]
        src = download(f"{FF_BASE}/{asset}", cache / asset, sha)
        stage_ffmpeg(src, dest, kind, tool + exe)

    if not exe:
        for p in dest.iterdir():
            if p.is_file() and not p.name.endswith(".md"):
                p.chmod(p.stat().st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)

    required = ["llama-server" + exe, "ffmpeg" + exe, "ffprobe" + exe]
    missing = [n for n in required if not (dest / n).is_file()]
    if missing:
        raise SystemExit("内置运行时缺少文件：" + ", ".join(missing))
    total = sum(p.stat().st_size for p in dest.iterdir() if p.is_file())
    print(f"  已写入 {dest}（{total / 1024 / 1024:.1f} MB）")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
