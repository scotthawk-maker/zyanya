#!/usr/bin/env python3
"""
Zyanya Reproducible Release Pipeline (Daemon, CLI Wallet, CPU Miner)

Builds `zyanyad`, `zyanya-wallet`, and `zyanya-miner` with deterministic compiler
and linker settings, produces bit-for-bit reproducible archives, writes
`BUILD-INFO.txt` and `SHA256SUMS`, optionally verifies reproducibility via a
second isolated build (`--verify-repro`), and supports detached GPG signing
(`--sign-key`) via native `gpg` or WSL `gpg`.
"""

import argparse
import datetime
import gzip
import hashlib
import io
import os
import platform
import shutil
import subprocess
import sys
import tarfile
import time
import zipfile
from pathlib import Path


# The installers create the wallet address with zyanya-tui-wallet, so the bundle must hold it.
NODE_BINS = ["zyanyad", "zyanya-wallet", "zyanya-tui-wallet", "zyanya-query", "zyanya-explorer"]


def run(cmd, cwd=None, env=None, capture=False):
    if capture:
        res = subprocess.run(cmd, cwd=cwd, env=env, text=True, capture_output=True)
        if res.returncode != 0:
            raise RuntimeError(
                f"Command failed ({res.returncode}): {' '.join(cmd)}\n"
                f"STDOUT:\n{res.stdout}\nSTDERR:\n{res.stderr}"
            )
        return res.stdout.strip()
    res = subprocess.run(cmd, cwd=cwd, env=env)
    if res.returncode != 0:
        raise RuntimeError(f"Command failed ({res.returncode}): {' '.join(cmd)}")
    return ""


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as f:
        while chunk := f.read(1024 * 1024):
            h.update(chunk)
    return h.hexdigest()


def git_info(repo: Path, allow_dirty: bool) -> dict:
    commit = run(["git", "-C", str(repo), "rev-parse", "HEAD"], capture=True)
    short = run(["git", "-C", str(repo), "rev-parse", "--short=12", "HEAD"], capture=True)
    branch = run(["git", "-C", str(repo), "rev-parse", "--abbrev-ref", "HEAD"], capture=True)
    ts = int(run(["git", "-C", str(repo), "log", "-1", "--format=%ct", "HEAD"], capture=True))
    status = run(["git", "-C", str(repo), "status", "--porcelain"], capture=True)
    dirty = bool(status.strip())
    if dirty and not allow_dirty:
        raise RuntimeError(
            f"Repository {repo} has uncommitted changes. Commit or pass --allow-dirty.\n{status}"
        )
    return {
        "path": repo,
        "commit": commit,
        "short": short,
        "branch": branch,
        "timestamp": ts,
        "dirty": dirty,
    }


def detect_host_triple() -> str:
    rustc_vv = run(["rustc", "-vV"], capture=True)
    for line in rustc_vv.splitlines():
        if line.startswith("host:"):
            return line.split(":", 1)[1].strip()
    raise RuntimeError(f"Could not detect rustc host triple from:\n{rustc_vv}")


def build_deterministic_env(
    zyanya_dir: Path,
    miner_dir: Path,
    zyanya_target: Path,
    miner_target: Path,
    source_epoch: int,
    host: str,
) -> tuple[dict, str]:
    env = os.environ.copy()
    env["CARGO_INCREMENTAL"] = "0"
    env["SOURCE_DATE_EPOCH"] = str(source_epoch)
    env["TZ"] = "UTC"
    env["LC_ALL"] = "C"

    cargo_home = Path(env.get("CARGO_HOME", Path.home() / ".cargo"))
    sysroot = Path(run(["rustc", "--print", "sysroot"], capture=True))

    flags = [
        f"--remap-path-prefix={zyanya_dir}=/src/zyanya",
        f"--remap-path-prefix={miner_dir}=/src/zyanya-miner",
        f"--remap-path-prefix={zyanya_target}=/target/zyanya",
        f"--remap-path-prefix={miner_target}=/target/miner",
        f"--remap-path-prefix={cargo_home}=/cargo",
        f"--remap-path-prefix={sysroot}=/rustc",
        "-C",
        "codegen-units=1",
    ]

    if "windows-msvc" in host:
        flags.extend(["-C", "link-arg=/Brepro"])
        env["CFLAGS"] = (env.get("CFLAGS", "") + " /Brepro").strip()
        env["CXXFLAGS"] = (env.get("CXXFLAGS", "") + " /Brepro").strip()
        llvm_bin = Path(r"C:\Program Files\LLVM\bin")
        if "LIBCLANG_PATH" not in env and (llvm_bin / "libclang.dll").is_file():
            env["LIBCLANG_PATH"] = str(llvm_bin)
    elif "linux" in host:
        flags.extend(["-C", "link-arg=-Wl,--build-id=none"])
        c_remap = f"-ffile-prefix-map={zyanya_dir}=/src/zyanya -ffile-prefix-map={miner_dir}=/src/zyanya-miner -ffile-prefix-map={zyanya_target}=/target/zyanya -ffile-prefix-map={miner_target}=/target/miner -ffile-prefix-map={cargo_home}=/cargo"
        env["CFLAGS"] = (env.get("CFLAGS", "") + " " + c_remap).strip()
        env["CXXFLAGS"] = (env.get("CXXFLAGS", "") + " " + c_remap).strip()

    existing_rustflags = env.get("RUSTFLAGS", "").strip()
    combined_flags = " ".join(([existing_rustflags] if existing_rustflags else []) + flags)
    env["RUSTFLAGS"] = combined_flags
    return env, combined_flags


def execute_build(
    zyanya_dir: Path,
    miner_dir: Path,
    zyanya_target: Path,
    miner_target: Path,
    stage_dir: Path,
    env: dict,
    host: str,
) -> list[Path]:
    ext = ".exe" if "windows" in host else ""
    stage_dir.mkdir(parents=True, exist_ok=True)

    run(
        [
            "cargo",
            "build",
            "--release",
            "--locked",
            "--target-dir",
            str(zyanya_target),
            *[arg for b in NODE_BINS for arg in ("-p", b, "--bin", b)],
        ],
        cwd=zyanya_dir,
        env=env,
    )

    run(
        [
            "cargo",
            "build",
            "--release",
            "--locked",
            "--target-dir",
            str(miner_target),
            "--bin",
            "zyanya-miner",
        ],
        cwd=miner_dir,
        env=env,
    )

    bins = [
        *[(b + ext, zyanya_target / "release" / (b + ext)) for b in NODE_BINS],
        ("zyanya-miner" + ext, miner_target / "release" / ("zyanya-miner" + ext)),
    ]

    copied = []
    for name, src in bins:
        if not src.is_file():
            raise FileNotFoundError(f"Expected binary missing after build: {src}")
        dst = stage_dir / name
        shutil.copy2(src, dst)
        if not ext:
            dst.chmod(0o755)
        copied.append(dst)
    return copied


def create_repro_archive(files: list[Path], out_archive: Path, root_name: str, epoch: int, is_windows: bool) -> Path:
    dt = datetime.datetime.fromtimestamp(max(epoch, 315532800), tz=datetime.timezone.utc)
    zip_dt = (dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.second & ~1)

    sorted_files = sorted(files, key=lambda p: p.name)
    if is_windows:
        with zipfile.ZipFile(out_archive, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as zf:
            for fp in sorted_files:
                zi = zipfile.ZipInfo(filename=f"{root_name}/{fp.name}", date_time=zip_dt)
                zi.compress_type = zipfile.ZIP_DEFLATED
                zi.create_system = 3
                zi.external_attr = (0o100755 if fp.name.endswith(".exe") else 0o100644) << 16
                zf.writestr(zi, fp.read_bytes())
    else:
        buf = io.BytesIO()
        with tarfile.open(fileobj=buf, mode="w") as tf:
            for fp in sorted_files:
                ti = tf.gettarinfo(str(fp), arcname=f"{root_name}/{fp.name}")
                ti.uid = 0
                ti.gid = 0
                ti.uname = "root"
                ti.gname = "root"
                ti.mtime = epoch
                ti.mode = 0o755 if fp.suffix == "" and fp.name != "BUILD-INFO.txt" else 0o644
                with open(fp, "rb") as fh:
                    tf.addfile(ti, fh)
        with open(out_archive, "wb") as raw_out:
            with gzip.GzipFile(filename="", mode="wb", compresslevel=9, fileobj=raw_out, mtime=0) as gz:
                gz.write(buf.getvalue())
    return out_archive


def sanitize_rustflags(
    rustflags: str,
    zyanya_dir: Path,
    miner_dir: Path,
    zyanya_target: Path,
    miner_target: Path,
) -> str:
    cargo_home = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
    sysroot = Path(run(["rustc", "--print", "sysroot"], capture=True))
    out = rustflags
    for real, tag in [
        (str(zyanya_dir), "<ZYANYA_DIR>"),
        (str(miner_dir), "<MINER_DIR>"),
        (str(zyanya_target), "<TARGET_ZYANYA>"),
        (str(miner_target), "<TARGET_MINER>"),
        (str(cargo_home), "<CARGO_HOME>"),
        (str(sysroot), "<RUSTC_SYSROOT>"),
    ]:
        out = out.replace(real, tag)
    return out


def write_build_info(
    out_path: Path,
    version: str,
    host: str,
    epoch: int,
    z_info: dict,
    m_info: dict,
    rustflags: str,
    binaries: list[Path],
    repro_verified: bool,
) -> None:
    rustc_vv = run(["rustc", "-vV"], capture=True).replace("\r\n", "\n")
    cargo_v = run(["cargo", "--version"], capture=True)
    lines = [
        f"Zyanya Reproducible Build Manifest ({version})",
        f"platform_target={host}",
        f"source_date_epoch={epoch}",
        f"zyanya_commit={z_info['commit']}",
        f"zyanya_branch={z_info['branch']}",
        f"zyanya_dirty={str(z_info['dirty']).lower()}",
        f"zyanya_miner_commit={m_info['commit']}",
        f"zyanya_miner_branch={m_info['branch']}",
        f"zyanya_miner_dirty={str(m_info['dirty']).lower()}",
        f"cargo_version={cargo_v}",
        f"reproducibility_verified={str(repro_verified).lower()}",
        f"rustflags={rustflags}",
        "build_commands:",
        "  cargo build --release --locked " + " ".join(f"-p {b} --bin {b}" for b in NODE_BINS),
        "  cargo build --release --locked --bin zyanya-miner",
        "rustc_vV:",
        *[f"  {ln}" for ln in rustc_vv.splitlines()],
        "binaries_sha256:",
    ]
    for bp in sorted(binaries, key=lambda p: p.name):
        lines.append(f"  {sha256_file(bp)}  {bp.name}  ({bp.stat().st_size} bytes)")
    out_path.write_bytes(("\n".join(lines) + "\n").encode("utf-8"))


def find_gpg_runner(prefer_wsl: bool) -> list[str] | None:
    if not prefer_wsl and shutil.which("gpg"):
        return ["gpg"]
    if platform.system() == "Windows" and shutil.which("wsl"):
        chk = subprocess.run(["wsl", "-e", "bash", "-lc", "which gpg"], capture_output=True, text=True)
        if chk.returncode == 0 and chk.stdout.strip():
            return ["wsl", "-e", "gpg"]
    if shutil.which("gpg"):
        return ["gpg"]
    return None


def sign_checksums(sums_path: Path, pubkey_out: Path, key_id: str, prefer_wsl: bool) -> Path:
    gpg_cmd = find_gpg_runner(prefer_wsl=prefer_wsl)
    if not gpg_cmd:
        raise RuntimeError("No gpg binary found (checked native PATH and WSL2).")
    asc_path = sums_path.with_name(sums_path.name + ".asc")
    if asc_path.exists():
        asc_path.unlink()

    if gpg_cmd[0] == "wsl":
        sums_arg = run(["wsl", "-e", "wslpath", "-u", str(sums_path)], capture=True)
        asc_arg = run(["wsl", "-e", "wslpath", "-u", str(asc_path)], capture=True)
        pub_arg = run(["wsl", "-e", "wslpath", "-u", str(pubkey_out)], capture=True)
    else:
        sums_arg = str(sums_path)
        asc_arg = str(asc_path)
        pub_arg = str(pubkey_out)

    run([*gpg_cmd, "--batch", "--yes", "--armor", "--local-user", key_id, "--detach-sign", "--output", asc_arg, sums_arg])
    run([*gpg_cmd, "--batch", "--yes", "--armor", "--export", "--output", pub_arg, key_id])
    verify_out = run([*gpg_cmd, "--verify", asc_arg, sums_arg], capture=True)
    print(f"GPG verify output:\n{verify_out}")
    return asc_path


def main() -> int:
    repo_root = Path(__file__).resolve().parent.parent
    ap = argparse.ArgumentParser(description="Zyanya Reproducible Release Pipeline")
    ap.add_argument("--version", required=True, help="Release tag (e.g. v0.5.0-testnet)")
    ap.add_argument("--zyanya-dir", type=Path, default=repo_root)
    ap.add_argument("--miner-dir", type=Path, default=repo_root.parent / "zyanya-miner")
    ap.add_argument("--out-dir", type=Path, default=Path(r"C:\Users\Shawn\kaos-data\zyanya-release-rc") if os.name == "nt" else repo_root.parent / "zyanya-release-rc")
    ap.add_argument("--target-dir-a", type=Path, default=None, help="Override primary cargo target dir")
    ap.add_argument("--target-dir-b", type=Path, default=None, help="Override secondary verify target dir")
    ap.add_argument("--allow-dirty", action="store_true", help="Allow uncommitted changes in repos")
    ap.add_argument("--verify-repro", action="store_true", help="Run a second isolated build and assert identical SHA-256")
    ap.add_argument("--sign-key", default=None, help="GPG key ID / fingerprint to detach-sign SHA256SUMS")
    ap.add_argument("--wsl-gpg", action="store_true", help="Prefer WSL2 gpg binary on Windows")
    args = ap.parse_args()

    zyanya_dir = args.zyanya_dir.resolve()
    miner_dir = args.miner_dir.resolve()
    host = detect_host_triple()
    is_windows = "windows" in host
    z_info = git_info(zyanya_dir, allow_dirty=args.allow_dirty)
    m_info = git_info(miner_dir, allow_dirty=args.allow_dirty)
    epoch = max(z_info["timestamp"], m_info["timestamp"])
    out_dir = args.out_dir.resolve()
    out_dir.mkdir(parents=True, exist_ok=True)
    stage_a = out_dir / "stage-a"
    if stage_a.exists():
        shutil.rmtree(stage_a)

    t_a_zyn = (args.target_dir_a or (zyanya_dir / "target-repro-1")) / "zyanya"
    t_a_min = (args.target_dir_a or (zyanya_dir / "target-repro-1")) / "miner"
    env_a, rustflags = build_deterministic_env(zyanya_dir, miner_dir, t_a_zyn, t_a_min, epoch, host)

    print(f"[Build A] zyanya={z_info['short']} zyanya-miner={m_info['short']} host={host} epoch={epoch}")
    bins_a = execute_build(zyanya_dir, miner_dir, t_a_zyn, t_a_min, stage_a, env_a, host)

    repro_ok = False
    if args.verify_repro:
        time.sleep(2.1)
        stage_b = out_dir / "stage-b"
        if stage_b.exists():
            shutil.rmtree(stage_b)
        t_b_zyn = (args.target_dir_b or (zyanya_dir / "target-repro-2")) / "zyanya"
        t_b_min = (args.target_dir_b or (zyanya_dir / "target-repro-2")) / "miner"
        env_b, _ = build_deterministic_env(zyanya_dir, miner_dir, t_b_zyn, t_b_min, epoch, host)
        print("[Build B] Clean second target dir for bit-for-bit verification...")
        bins_b = execute_build(zyanya_dir, miner_dir, t_b_zyn, t_b_min, stage_b, env_b, host)
        mismatches = []
        for fa, fb in zip(sorted(bins_a, key=lambda p: p.name), sorted(bins_b, key=lambda p: p.name)):
            ha, hb = sha256_file(fa), sha256_file(fb)
            print(f"  Verify {fa.name}: A={ha} B={hb} -> {'MATCH' if ha == hb else 'MISMATCH'}")
            if ha != hb:
                mismatches.append((fa.name, ha, hb))
        if mismatches:
            raise RuntimeError(f"Reproducibility check FAILED: {mismatches}")
        shutil.rmtree(stage_b)
        repro_ok = True

    final_bins = []
    for bp in bins_a:
        dst = out_dir / bp.name
        shutil.copy2(bp, dst)
        final_bins.append(dst)
    shutil.rmtree(stage_a)

    build_info_path = out_dir / "BUILD-INFO.txt"
    clean_flags = sanitize_rustflags(rustflags, zyanya_dir, miner_dir, t_a_zyn, t_a_min)
    write_build_info(build_info_path, args.version, host, epoch, z_info, m_info, clean_flags, final_bins, repro_ok)

    # install.sh and install.ps1 download these exact names.
    bundle_stem = f"zyanya-{args.version}-" + ("windows-x64" if is_windows else "linux-" + host.split("-")[0])
    archive_ext = ".zip" if is_windows else ".tar.gz"
    archive_path = create_repro_archive([*final_bins, build_info_path], out_dir / f"{bundle_stem}{archive_ext}", bundle_stem, epoch, is_windows)

    archive_sha = archive_path.with_name(archive_path.name + ".sha256")
    archive_sha.write_bytes(f"{sha256_file(archive_path)}  {archive_path.name}\n".encode())

    all_artifacts = sorted([*final_bins, build_info_path, archive_path, archive_sha], key=lambda p: p.name)
    sums_path = out_dir / "SHA256SUMS"
    sums_lines = [f"{sha256_file(p)}  {p.name}" for p in all_artifacts]
    sums_path.write_bytes(("\n".join(sums_lines) + "\n").encode("utf-8"))

    print("\n=== RELEASE ARTIFACTS ===")
    for ln in sums_lines:
        print(" ", ln)

    if args.sign_key:
        sign_checksums(sums_path, out_dir / "zyanya-release.asc", args.sign_key, prefer_wsl=args.wsl_gpg)
    else:
        print("\nNOTE: --sign-key omitted; SHA256SUMS.asc not generated yet (requires Shawn's GPG key approval).")

    return 0


if __name__ == "__main__":
    sys.exit(main())
