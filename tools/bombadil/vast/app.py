"""Vast.ai fan-out app for the Troupe Rune UI parity audit.

Fans Bombadil exploration cells out over containers on a machine rented at
Vast.ai (see onvast.py), using two volumes:
  - `troupe-audit-inputs`: `<sha>/troupe-server` and `<sha>/troupe-web/`
  - `troupe-audit-runs`: `<run-id>/<cell-id>/{trace.bin,trace.jsonl,states.jsonl,server.log}`

Each cell calls `tools/bombadil/run.ts` unchanged so local and rented runs
share one code path. The image holds no `gh`, no tokens and no secrets.
"""

from __future__ import annotations

import http.server
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path
from typing import Any

import onvast

APP_NAME = "troupe-ui-audit"
INPUTS_VOLUME_NAME = "troupe-audit-inputs"
RUNS_VOLUME_NAME = "troupe-audit-runs"
INPUTS_MOUNT = "/mnt/inputs"
RUNS_MOUNT = "/mnt/runs"
DEFAULT_REPO = "gnoviawan/troupe"
REPO_DIR = "/opt/troupe"
BOMBADIL_VERSION = "0.8.0"
CELL_CPU_CORES = 8
CELL_MEMORY_MIB = 8192
CELL_TIMEOUT_SECONDS = 1800
MAX_CELL_MINUTES = 25

CLIENTS = ("react", "rune")
PROFILES: tuple[dict[str, Any], ...] = (
    {"name": "desktop", "width": 1280, "height": 800, "zoom": 1.0},
    {"name": "desktop-zoom", "width": 1024, "height": 768, "zoom": 1.1},
    {"name": "phone", "width": 390, "height": 844, "zoom": 1.0},
)

SHA_PATTERN = re.compile(r"^[0-9a-fA-F]{7,40}$")
REPO_PATTERN = re.compile(r"^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$")
SAFE_SEGMENT_PATTERN = re.compile(r"^[A-Za-z0-9._-]+$")


def _resolve_image_repo() -> str:
    repo = os.environ.get("TROUPE_AUDIT_REPO", "").strip() or DEFAULT_REPO
    if not REPO_PATTERN.fullmatch(repo):
        raise ValueError(f"Invalid repository (expected owner/name): {repo!r}")
    return repo


def _resolve_image_sha() -> str:
    env_sha = os.environ.get("TROUPE_AUDIT_SHA", "").strip()
    if env_sha:
        return env_sha

    argv = sys.argv[1:]
    for idx, arg in enumerate(argv):
        if arg == "--sha" and idx + 1 < len(argv):
            return argv[idx + 1].strip()
        if arg.startswith("--sha="):
            return arg.split("=", 1)[1].strip()

    return "dev"


def _validate_sha(sha: str, *, allow_dev: bool = False) -> str:
    if allow_dev and sha == "dev":
        return sha
    if not SHA_PATTERN.fullmatch(sha):
        raise ValueError(f"Invalid commit SHA (expected 7-40 hex chars): {sha!r}")
    return sha


def _validate_segment(label: str, value: str) -> str:
    if not value or value in {".", ".."} or not SAFE_SEGMENT_PATTERN.fullmatch(value):
        raise ValueError(f"Invalid {label}: {value!r}")
    return value


def _build_image(audit_sha: str, audit_repo: str) -> onvast.Image:
    sha = _validate_sha(audit_sha, allow_dev=True)
    if not REPO_PATTERN.fullmatch(audit_repo):
        raise ValueError(f"Invalid repository (expected owner/name): {audit_repo!r}")
    repo_url = f"https://github.com/{audit_repo}.git"
    clone_and_install = (
        f"rm -rf {REPO_DIR} && "
        f"git init {REPO_DIR} && "
        f"git -C {REPO_DIR} remote add origin {repo_url} && "
        f"(git -C {REPO_DIR} fetch --depth 1 origin {sha} && "
        f"git -C {REPO_DIR} checkout FETCH_HEAD || "
        f"(git -C {REPO_DIR} fetch origin && git -C {REPO_DIR} checkout {sha})) && "
        f"cd {REPO_DIR} && HK=0 bun install --frozen-lockfile"
    )
    return (
        onvast.Image.debian_slim(python_version="3.12")
        .apt_install(
            "ca-certificates",
            "chromium",
            "curl",
            "fonts-liberation",
            "fonts-noto-color-emoji",
            "git",
            "libatk-bridge2.0-0",
            "libatk1.0-0",
            "libatspi2.0-0",
            "libcairo2",
            "libcups2",
            "libdbus-1-3",
            "libdrm2",
            "libgbm1",
            "libnspr4",
            "libnss3",
            "libpango-1.0-0",
            "libxcomposite1",
            "libxdamage1",
            "libxfixes3",
            "libxkbcommon0",
            "libxrandr2",
            "nodejs",
            "unzip",
            "xz-utils",
        )
        .run_commands("curl -fsSL https://bun.sh/install | bash")
        .env(
            {
                "PATH": "/root/.bun/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin",
                "PYTHONUNBUFFERED": "1",
            }
        )
        .run_commands(f"bun add -g @antithesishq/bombadil@{BOMBADIL_VERSION}")
        .run_commands(clone_and_install)
    )


def build_cells(
    *,
    sha: str,
    run_id: str,
    runs: int,
    minutes: float,
    clients: tuple[str, ...] = CLIENTS,
    profile_names: tuple[str, ...] | None = None,
) -> list[dict[str, Any]]:
    _validate_sha(sha)
    _validate_segment("run_id", run_id)
    if runs < 1:
        raise ValueError(f"runs must be >= 1, got {runs}")
    if minutes <= 0 or minutes > MAX_CELL_MINUTES:
        raise ValueError(
            f"minutes must be in (0, {MAX_CELL_MINUTES}] to fit within the {CELL_TIMEOUT_SECONDS}s timeout, got {minutes}"
        )

    selected_profiles = [
        p for p in PROFILES if profile_names is None or p["name"] in profile_names
    ]
    if not selected_profiles:
        raise ValueError("At least one profile must be selected")

    cells: list[dict[str, Any]] = []
    for client in clients:
        if client not in CLIENTS:
            raise ValueError(f"Unknown client: {client!r}")
        for profile in selected_profiles:
            for run_index in range(runs):
                cell_id = f"{client}-{profile['name']}-r{run_index + 1:02d}"
                cells.append(
                    {
                        "sha": sha,
                        "run_id": run_id,
                        "cell_id": cell_id,
                        "client": client,
                        "profile": profile["name"],
                        "width": profile["width"],
                        "height": profile["height"],
                        "zoom": profile["zoom"],
                        "minutes": minutes,
                        "run_index": run_index,
                    }
                )
    return cells


def _clean_env(server_bin: Path, rune_web_dir: Path, gh_config_dir: Path) -> dict[str, str]:
    env = {
        key: value
        for key, value in os.environ.items()
        if "token" not in key.lower()
    }
    env["TROUPE_SERVER_BIN"] = str(server_bin)
    env["TROUPE_RUNE_TROUPE_WEB"] = str(rune_web_dir)
    env["GH_CONFIG_DIR"] = str(gh_config_dir)
    return env


def _link_default_inputs(repo_dir: Path, server_bin: Path, rune_web_dir: Path) -> None:
    default_server = repo_dir / "src-tauri" / "target" / "release" / "troupe-server"
    default_server.parent.mkdir(parents=True, exist_ok=True)
    if default_server.is_symlink() or default_server.exists():
        default_server.unlink()
    default_server.symlink_to(server_bin)

    default_rune_web = repo_dir / "apps" / "rune" / "target" / "web-troupe"
    default_rune_web.parent.mkdir(parents=True, exist_ok=True)
    if default_rune_web.is_symlink():
        default_rune_web.unlink()
    elif default_rune_web.exists():
        shutil.rmtree(default_rune_web)
    default_rune_web.symlink_to(rune_web_dir)


def _copy_cell_outputs(local_out: Path, volume_out: Path) -> list[str]:
    if volume_out.exists():
        shutil.rmtree(volume_out)
    volume_out.mkdir(parents=True, exist_ok=True)
    written: list[str] = []
    for entry in sorted(local_out.iterdir()):
        dest = volume_out / entry.name
        if entry.is_dir():
            shutil.copytree(entry, dest)
        elif entry.is_file():
            shutil.copy2(entry, dest)
        written.append(entry.name)
    return written


AUDIT_SHA = _resolve_image_sha()
AUDIT_REPO = _resolve_image_repo()
image = _build_image(AUDIT_SHA, AUDIT_REPO)

inputs_volume = onvast.Volume.from_name(
    INPUTS_VOLUME_NAME,
    create_if_missing=True,
)
runs_volume = onvast.Volume.from_name(
    RUNS_VOLUME_NAME,
    create_if_missing=True,
    back=("",),  # everything the cells write comes home when they are done
)

app = onvast.App(APP_NAME)


@app.function(
    image=image,
    cpu=CELL_CPU_CORES,
    memory=CELL_MEMORY_MIB,
    timeout=CELL_TIMEOUT_SECONDS,
    volumes={
        INPUTS_MOUNT: inputs_volume,
        RUNS_MOUNT: runs_volume,
    },
)
def explore_cell(cell: dict[str, Any]) -> dict[str, Any]:
    """Run one Bombadil exploration cell via tools/bombadil/run.ts."""
    sha = _validate_sha(str(cell["sha"]))
    run_id = _validate_segment("run_id", str(cell["run_id"]))
    cell_id = _validate_segment("cell_id", str(cell["cell_id"]))
    client = str(cell["client"])
    if client not in CLIENTS:
        raise ValueError(f"Unsupported client: {client!r}")

    width = int(cell["width"])
    height = int(cell["height"])
    zoom = float(cell["zoom"])
    minutes = float(cell["minutes"])
    if minutes <= 0 or minutes > MAX_CELL_MINUTES:
        raise ValueError(
            f"minutes must be in (0, {MAX_CELL_MINUTES}] to fit within the {CELL_TIMEOUT_SECONDS}s timeout, got {minutes}"
        )
    minutes_arg = str(int(minutes)) if minutes.is_integer() else str(minutes)
    run_index = int(cell["run_index"])
    port = 8190 + (run_index % 10)

    runs_volume.reload()
    volume_out = Path(RUNS_MOUNT) / run_id / cell_id
    if volume_out.exists():
        shutil.rmtree(volume_out)
        runs_volume.commit()

    inputs_volume.reload()
    inputs_dir = Path(INPUTS_MOUNT) / sha
    server_src = inputs_dir / "troupe-server"
    rune_web_dir = inputs_dir / "troupe-web"

    if not server_src.is_file():
        raise FileNotFoundError(
            f"Missing troupe-server in volume {INPUTS_VOLUME_NAME} for sha {sha[:12]}"
        )
    if not (rune_web_dir / "app_bg.wasm").is_file():
        raise FileNotFoundError(
            f"Missing troupe-web/app_bg.wasm in volume {INPUTS_VOLUME_NAME} for sha {sha[:12]}"
        )

    started = time.monotonic()
    repo_dir = Path(REPO_DIR)

    with tempfile.TemporaryDirectory(prefix=f"cell-{cell_id}-") as tmp_raw:
        tmp_dir = Path(tmp_raw)
        server_bin = tmp_dir / "troupe-server"
        shutil.copy2(server_src, server_bin)
        server_bin.chmod(0o755)

        gh_config_dir = tmp_dir / "gh-empty"
        gh_config_dir.mkdir(parents=True, exist_ok=True)

        local_out = tmp_dir / "out"
        local_out.mkdir(parents=True, exist_ok=True)

        _link_default_inputs(repo_dir, server_bin, rune_web_dir)

        cmd = [
            "bun",
            "tools/bombadil/run.ts",
            "--client",
            client,
            "--minutes",
            minutes_arg,
            "--port",
            str(port),
            "--zoom",
            str(zoom),
            "--width",
            str(width),
            "--height",
            str(height),
            "--out",
            str(local_out),
        ]

        print(
            f"[vast] starting cell {cell_id}: client={client} "
            f"viewport={width}x{height} zoom={zoom} minutes={minutes} port={port}",
            flush=True,
        )

        proc = subprocess.run(
            cmd,
            cwd=str(repo_dir),
            env=_clean_env(server_bin, rune_web_dir, gh_config_dir),
            capture_output=True,
            text=True,
            check=False,
        )

        combined_lines = [
            line.strip()
            for line in (proc.stdout + "\n" + proc.stderr).splitlines()
            if line.strip()
        ]
        summary = combined_lines[-1] if combined_lines else ""

        volume_out = Path(RUNS_MOUNT) / run_id / cell_id
        written = _copy_cell_outputs(local_out, volume_out)
        runs_volume.commit()

        elapsed = round(time.monotonic() - started, 2)
        print(
            f"[vast] finished cell {cell_id}: exit={proc.returncode} "
            f"duration={elapsed}s files={','.join(written)}",
            flush=True,
        )

        return {
            "cell_id": cell_id,
            "client": client,
            "profile": str(cell.get("profile", "")),
            "width": width,
            "height": height,
            "zoom": zoom,
            "minutes": minutes,
            "run_index": run_index,
            "exit_code": proc.returncode,
            "duration_s": elapsed,
            "files": written,
            "summary": summary,
        }


@app.function(
    image=image,
    cpu=2,
    memory=4096,
    timeout=300,
)
def smoke_check(seconds: int = 30) -> dict[str, Any]:
    """Verify Chromium, Bombadil 0.8.0, and credential isolation inside the image."""
    if seconds < 5 or seconds > 120:
        raise ValueError(f"seconds must be in [5, 120], got {seconds}")

    started = time.monotonic()
    chromium_version = subprocess.run(
        ["chromium", "--version"],
        capture_output=True,
        text=True,
        check=True,
    ).stdout.strip()
    bombadil_version = subprocess.run(
        ["bombadil", "--version"],
        capture_output=True,
        text=True,
        check=True,
    ).stdout.strip()
    gh_path = shutil.which("gh") or ""
    token_env_keys = sorted(k for k in os.environ if "token" in k.lower())

    print(f"[smoke] chromium: {chromium_version}", flush=True)
    print(f"[smoke] bombadil: {bombadil_version}", flush=True)
    print(f"[smoke] which gh: {gh_path!r}", flush=True)
    print(f"[smoke] token env keys: {token_env_keys}", flush=True)

    with tempfile.TemporaryDirectory(prefix="bombadil-smoke-") as tmp_raw:
        tmp_dir = Path(tmp_raw)
        site_dir = tmp_dir / "site"
        site_dir.mkdir(parents=True, exist_ok=True)
        (site_dir / "index.html").write_text(
            """<!doctype html>
<html lang="en">
<head><meta charset="utf-8"><title>Bombadil Smoke</title></head>
<body>
  <h1 id="heading">Bombadil Smoke</h1>
  <button id="inc" type="button">Increment</button>
  <button id="toggle" type="button">Toggle Panel</button>
  <p id="count">0</p>
  <div id="panel" hidden>Panel Open</div>
  <script>
    let n = 0;
    document.getElementById('inc').addEventListener('click', () => {
      n += 1;
      document.getElementById('count').textContent = String(n);
    });
    document.getElementById('toggle').addEventListener('click', () => {
      const el = document.getElementById('panel');
      el.hidden = !el.hidden;
    });
  </script>
</body>
</html>
""",
            encoding="utf-8",
        )

        class _QuietServer(http.server.ThreadingHTTPServer):
            allow_reuse_address = True

        class _QuietHandler(http.server.SimpleHTTPRequestHandler):
            def __init__(self, *args: Any, **kwargs: Any) -> None:
                super().__init__(*args, directory=str(site_dir), **kwargs)

            def log_message(self, format: str, *args: Any) -> None:
                return

        server = _QuietServer(("127.0.0.1", 0), _QuietHandler)
        port = server.server_address[1]
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()

        trace_bin = tmp_dir / "smoke.bin"
        try:
            test_proc = subprocess.run(
                [
                    "bombadil",
                    "browser",
                    "test",
                    "--headless",
                    "--no-sandbox",
                    "--time-limit",
                    f"{seconds}s",
                    "--output-path",
                    str(trace_bin),
                    "--output-path-overwrite",
                    f"http://127.0.0.1:{port}/",
                ],
                capture_output=True,
                text=True,
                check=False,
            )
        finally:
            server.shutdown()
            server.server_close()

        state_count = 0
        if trace_bin.is_file():
            trace_proc = subprocess.run(
                ["bombadil", "trace", "--json", str(trace_bin)],
                capture_output=True,
                text=True,
                check=False,
            )
            if trace_proc.returncode == 0:
                state_count = sum(1 for line in trace_proc.stdout.splitlines() if line.strip())

        elapsed = round(time.monotonic() - started, 2)
        print(
            f"[smoke] exit={test_proc.returncode} states={state_count} duration={elapsed}s",
            flush=True,
        )
        if test_proc.returncode != 0:
            stderr_tail = "\n".join(test_proc.stderr.splitlines()[-10:])
            print(f"[smoke] stderr tail:\n{stderr_tail}", flush=True)

        return {
            "chromium_version": chromium_version,
            "bombadil_version": bombadil_version,
            "gh_path": gh_path,
            "token_env_keys": token_env_keys,
            "exit_code": test_proc.returncode,
            "state_count": state_count,
            "duration_s": elapsed,
        }


@app.local_entrypoint()
def audit(
    sha: str,
    run_id: str,
    runs: int = 16,
    minutes: float = 10.0,
    clients: str = "react,rune",
    profiles: str = "desktop,desktop-zoom,phone",
    cells_json: str = "",
) -> None:
    """Fan the audit cell matrix out over containers on the rented machine."""
    _validate_sha(sha)
    _validate_segment("run_id", run_id)
    if AUDIT_SHA.lower() != sha.lower():
        raise ValueError(
            f"Image SHA ({AUDIT_SHA}) does not match requested --sha ({sha}); "
            "set TROUPE_AUDIT_SHA to the same commit or unset it"
        )

    if cells_json:
        raw_cells = json.loads(cells_json)
        cells = [
            {
                "sha": sha,
                "run_id": run_id,
                "cell_id": item["cellId"],
                "client": item["client"],
                "profile": item["profile"],
                "width": item["width"],
                "height": item["height"],
                "zoom": item["zoom"],
                "minutes": item["minutes"],
                "run_index": item["runIndex"],
            }
            for item in raw_cells
        ]
    else:
        client_tuple = tuple(c.strip() for c in clients.split(",") if c.strip())
        profile_tuple = tuple(p.strip() for p in profiles.split(",") if p.strip())
        cells = build_cells(
            sha=sha,
            run_id=run_id,
            runs=runs,
            minutes=minutes,
            clients=client_tuple,
            profile_names=profile_tuple,
        )

    failures = 0
    for idx, outcome in enumerate(explore_cell.map(cells, return_exceptions=True)):
        cell_id = cells[idx]["cell_id"]
        if isinstance(outcome, BaseException):
            failures += 1
            print(f"{cell_id}: error {type(outcome).__name__}: {outcome}", flush=True)
            continue

        exit_code = outcome["exit_code"]
        if exit_code != 0:
            failures += 1
        summary = outcome["summary"]
        suffix = f" ({summary})" if summary else ""
        print(
            f"{outcome['cell_id']}: exit={exit_code} duration={outcome['duration_s']}s "
            f"files={','.join(outcome['files'])}{suffix}",
            flush=True,
        )

    if failures > 0:
        raise SystemExit(f"{failures} of {len(cells)} audit cells failed")
