#!/usr/bin/env python3
"""onvast: functions on machines rented at Vast.ai, written the way Modal's are. One file, nothing but the standard library.

  import onvast
  image = onvast.Image.from_registry("ubuntu:24.04", add_python="3.12").apt_install("ffmpeg")
  app = onvast.App("name", image=image)
  @app.function(cpu=(2, 8), memory=4096)
  def f(x): ...
  with app.run(): f.remote(1); list(f.map(range(9)))

  onvast.py run FILE.py[::name] [--word value...]   calls the entrypoint (or the function of that name)
  onvast.py deploy FILE.py    remembers where the app lives, so that Function.from_name finds it
  onvast.py ps                the rented machines, what they cost and how long they have been idle
  onvast.py stop              gives them all back now
  onvast.py volume ls|get|put|rm NAME PATH [LOCAL]

All functions without a GPU share one machine, a virtual one, and every call runs in a container of its own on it. The
first call rents it, which takes two to four minutes, and after IDLE seconds without work it is given back. Then
everything on it is gone. What a volume has to keep lies here, in ~/.local/share/onvast, and goes up again when needed.
A function with a GPU gets machines for its image alone, up to ONVAST_GPUS (3) for a map, and each does one call after the other.
It may also say disk= (GB), traffic= (GB it will download, so that dear lines are avoided), never= (countries) and usd= (most per hour).

The owner of a rented machine can read what is on it, and could change what it answers. So answers may only hold plain
values (numbers, text, bytes, lists, tuples, dicts, sets), and the key of the account never goes there.

Settings: VAST_API_KEY (or the file `vastai set api-key` writes), ONVAST_CORES (32, real ones), ONVAST_USD (the most per
hour, 1.6), ONVAST_IDLE (600 seconds), ONVAST_WHERE ("FR,DE", only these countries), ONVAST_QUIET=1."""
from __future__ import annotations

import collections
import contextlib
import fcntl
import hashlib
import importlib.util
import inspect
import io
import json
import os
import pickle
import queue
import re
import shutil
import signal
import socket
import struct
import subprocess
import sys
import tarfile
import threading
import time
import traceback
import urllib.error
import urllib.request
import uuid
from concurrent.futures import ThreadPoolExecutor, as_completed
from pathlib import Path

INSIDE = "ONVAST_TASK_ID" in os.environ  # in a container on the rented machine
CACHE = Path(os.environ.get("ONVAST_CACHE") or Path.home() / ".cache/onvast")
STORE = Path(os.environ.get("ONVAST_STORE") or Path.home() / ".local/share/onvast")
CORES, USD, IDLE = int(os.environ.get("ONVAST_CORES") or 32), float(os.environ.get("ONVAST_USD") or 1.6), int(os.environ.get("ONVAST_IDLE") or 600)
GPU_MACHINES = int(os.environ.get("ONVAST_GPUS") or 3)
LABEL, TOP, VM = "onvast", "/onvast", "docker.io/vastai/kvm:ubuntu_terminal"
MB = 1 << 20


def is_local() -> bool:
    return not INSIDE


def say(*a) -> None:
    if not os.environ.get("ONVAST_QUIET"):
        print("[vast]", *a, file=sys.stderr, flush=True)


class Error(RuntimeError):
    """A call that failed over there, or a machine that could not be had."""


# ---- the wire: a length, then a pickle ----

class Plain(pickle.Unpickler):
    """Reads values and never makes objects, because what comes from a rented machine is not to be trusted."""

    def find_class(self, module, name):
        raise pickle.UnpicklingError(f"only plain values may come back, and this is a {module}.{name}")


def plain(data: bytes):
    return Plain(io.BytesIO(data)).load()


def put(f, o) -> None:
    data = pickle.dumps(o, 5)
    f.write(struct.pack(">Q", len(data)))
    f.write(data)
    f.flush()


def get(f):
    head = f.read(8)
    if len(head) < 8:
        raise EOFError("the other side hung up")
    n = struct.unpack(">Q", head)[0]
    data = f.read(n)
    if len(data) < n:
        raise EOFError("the other side hung up")
    return plain(data)


class Chunks(io.RawIOBase):
    """A file to write into that sends what it gets in pieces."""

    def __init__(self, f):
        self.f, self.b = f, bytearray()

    def writable(self):
        return True

    def write(self, data):
        self.b += data
        if len(self.b) >= 4 * MB:
            put(self.f, bytes(self.b))
            self.b.clear()
        return len(data)

    def end(self):
        if self.b:
            put(self.f, bytes(self.b))
        put(self.f, None)


class Unchunk(io.RawIOBase):
    def __init__(self, f):
        self.f, self.b, self.over = f, b"", False

    def readable(self):
        return True

    def readinto(self, to):
        if not self.b and not self.over:
            self.b = get(self.f) or b""
            self.over = not self.b
        n = min(len(to), len(self.b))
        to[:n], self.b = self.b[:n], self.b[n:]
        return n

    def drain(self):
        while not self.over:
            self.over = not get(self.f)


# ---- images ----

def marks(root: Path, ignore=None) -> dict[str, Path]:
    out = {}
    for a, ds, fs in os.walk(root):
        ds.sort()
        for n in sorted(fs):
            p = Path(a, n)
            r = p.relative_to(root)
            if p.is_file() and not (ignore and ignore(r)):
                out[r.as_posix()] = p
    return out


class Blob:
    """Files from here for an image, named by what is in them."""
    seen: dict | None = None

    def __init__(self, files: dict[str, Path]):
        self.files, h = files, hashlib.sha256()
        note = CACHE / "sums.json"
        if Blob.seen is None:
            try:
                Blob.seen = json.loads(note.read_text())
            except (OSError, ValueError):
                Blob.seen = {}
        new = False
        for name, p in sorted(files.items()):
            s = p.stat()
            key = f"{p.resolve()} {s.st_size} {s.st_mtime_ns}"
            if key not in Blob.seen:
                Blob.seen[key], new = hashlib.sha256(p.read_bytes()).hexdigest(), True
            h.update(f"{name}\0{s.st_mode & 0o777}\0{Blob.seen[key]}\n".encode())
        if new:
            replace(note, json.dumps(Blob.seen).encode())
        self.id = h.hexdigest()[:24]

    def tar(self, to) -> None:
        with tarfile.open(fileobj=to, mode="w|", dereference=True) as t:
            for name, p in sorted(self.files.items()):
                i = t.gettarinfo(str(p), name)
                i.mtime, i.uid, i.gid, i.uname, i.gname = 0, 0, 0, "", ""
                with open(p, "rb") as f:
                    t.addfile(i, f)


def replace(p: Path, data: bytes) -> None:
    p.parent.mkdir(parents=True, exist_ok=True)
    part = p.with_name(f".{p.name}.{os.getpid()}.{threading.get_ident()}")
    part.write_bytes(data)
    part.replace(p)


class Image:
    def __init__(self, base: str, steps: tuple = (), python: str = "", sources: tuple = ()):
        self.base, self.steps, self.python, self.sources = base, steps, python, sources

    @staticmethod
    def from_registry(name: str, add_python: str | None = None, **_) -> "Image":
        return Image(name, python=add_python or "")

    @staticmethod
    def debian_slim(python_version: str = "3.12", **_) -> "Image":
        return Image(f"python:{python_version}-slim-bookworm")

    def _and(self, *step) -> "Image":
        return Image(self.base, self.steps + (step,), self.python, self.sources)

    def apt_install(self, *names, **_) -> "Image":
        return self._and("run", "apt-get update -q && DEBIAN_FRONTEND=noninteractive apt-get install -y -q " + " ".join(flat(names)) + " ")

    def pip_install(self, *names, extra_options: str = "", **_) -> "Image":
        import shlex
        return self._and("run", f"/usr/local/bin/python -m pip install --no-cache-dir --break-system-packages {extra_options} " + " ".join(shlex.quote(n) for n in flat(names)))

    def run_commands(self, *cmds, **_) -> "Image":
        im = self
        for c in flat(cmds):
            im = im._and("run", c)
        return im

    def env(self, d: dict) -> "Image":
        return self._and("env", tuple(sorted(d.items())))

    def workdir(self, d: str) -> "Image":
        return self._and("dir", d)

    def add_local_dir(self, src, dst: str, copy: bool = True, ignore=None) -> "Image":
        return self._and("add", str(src), dst, ignore)

    def add_local_file(self, src, dst: str, copy: bool = True) -> "Image":
        return self._and("add1", str(src), dst)

    def add_local_python_source(self, *names, **_) -> "Image":
        return Image(self.base, self.steps, self.python, self.sources + names)

    def plan(self) -> dict:
        """The steps as the machine gets them. Looks at the local files, so it is asked for once per process."""
        if not hasattr(self, "_plan"):
            todo, blobs = [], {}
            if self.python:
                todo += [["run", "apt-get update -q && DEBIAN_FRONTEND=noninteractive apt-get install -y -q curl ca-certificates "],
                         ["run", f"curl -LsSf https://astral.sh/uv/install.sh | env UV_INSTALL_DIR=/opt/uv INSTALLER_NO_MODIFY_PATH=1 sh && UV_PYTHON_INSTALL_DIR=/opt/python /opt/uv/uv python install {self.python} && "
                                 f"P=$(UV_PYTHON_INSTALL_DIR=/opt/python /opt/uv/uv python find --managed-python {self.python}) && for n in python python3; do ln -sf $P /usr/local/bin/$n; done && /usr/local/bin/python -m pip --version"]]
            for s in self.steps:
                if s[0] in ("add", "add1"):
                    src = Path(s[1])
                    if not src.exists():
                        raise FileNotFoundError(f"{src}, which the image needs")
                    b = Blob(marks(src, s[3]) if s[0] == "add" else {os.path.basename(s[2]): src})
                    blobs[b.id] = b
                    todo.append(["add", b.id, s[2] if s[0] == "add" else os.path.dirname(s[2]) or "/"])
                else:
                    todo.append(list(s))
            self._plan = {"id": hashlib.sha256(repr((self.base, todo)).encode()).hexdigest()[:24], "base": self.base, "steps": todo, "blobs": blobs}
        return self._plan


def flat(names) -> list[str]:
    return [y for x in names for y in (x if isinstance(x, (list, tuple)) else [x])]


# ---- the machine, seen from here ----

def key() -> str:
    for k in (os.environ.get("VAST_API_KEY"), *(p.read_text() for p in (Path(os.environ.get("XDG_CONFIG_HOME") or Path.home() / ".config") / "vastai/vast_api_key", Path.home() / ".vast_api_key") if p.is_file())):
        if k and k.strip():
            return k.strip()
    raise Error("no key for Vast.ai: run `vastai set api-key KEY` or set VAST_API_KEY (keys: https://cloud.vast.ai/manage-keys/)")


def api(method: str, path: str, body: dict | None = None, token: str = "") -> dict:
    for n in range(5):
        r = urllib.request.Request("https://console.vast.ai/api/" + ("" if path.startswith("/v1/") else "v0") + path.lstrip("/" if path.startswith("/v1/") else ""), method=method, data=None if body is None else json.dumps(body).encode(),
                                   headers={"Authorization": f"Bearer {token or key()}", "Content-Type": "application/json", "User-Agent": "onvast"})
        try:
            with urllib.request.urlopen(r, timeout=40) as f:
                return json.loads(f.read() or b"{}")
        except urllib.error.HTTPError as e:
            said = e.read()[:300].decode(errors="replace")
            if e.code not in (429, 500, 502, 503, 504) or n == 4:
                raise Error(f"Vast.ai said {e.code} to {method} {path.split('?')[0]}: {said}") from None
        except OSError as e:
            if n == 4:
                raise Error(f"Vast.ai does not answer: {e}") from None
        time.sleep(1.5 * (n + 1))
    return {}


def rented() -> list[dict]:
    return [i for i in api("GET", "/v1/instances/").get("instances", []) if (i.get("label") or "").startswith(LABEL)]


def give_back(id: int, why: str = "") -> None:
    say(f"machine {id} given back{': ' + why if why else ''}")
    for f in (f"up-{id}", f"known-{id}"):
        (CACHE / f).unlink(missing_ok=True)
    with contextlib.suppress(Error):
        api("DELETE", f"/instances/{id}/", {})


def ssh_key() -> Path:
    k = Path.home() / ".ssh/vast_ed25519"
    if not k.is_file():
        k.parent.mkdir(mode=0o700, exist_ok=True)
        subprocess.run(["ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-C", "vast", "-f", str(k)], check=True)
    pub = k.with_suffix(".pub").read_text().split()[1]
    have = api("GET", "/ssh/")
    if pub not in json.dumps(have):
        api("POST", "/ssh/", {"ssh_key": f"ssh-ed25519 {pub} vast"})
    return k


@contextlib.contextmanager
def locked(name: str, wait: bool = True):
    CACHE.mkdir(parents=True, exist_ok=True)
    with open(CACHE / f"{name}.lock", "w") as f:
        try:
            fcntl.flock(f, fcntl.LOCK_EX | (0 if wait else fcntl.LOCK_NB))
        except BlockingIOError:
            yield False
            return
        yield True


NEAR = ("FR", "BE", "NL", "DE", "LU", "CH", "GB", "ES", "IT", "AT", "CZ", "DK", "PL", "IE", "PT", "SI", "HU", "SK", "HR", "SE", "NO", "FI", "EE", "LV", "LT", "RO", "BG", "GR")
GPUS = {  # a name of Modal's, and what does the same work here
    "T4": ("Tesla T4", "RTX 3060", "RTX A4000"), "L4": ("RTX A5000", "RTX 3090", "RTX 4090", "RTX 3090 Ti"), "A10G": ("A10", "RTX 3090", "RTX A5000", "RTX 4090"),
    "A100": ("A100 PCIE", "A100 SXM4", "A100X"), "L40S": ("L40S", "RTX 6000Ada"), "H100": ("H100 SXM", "H100 PCIE", "H100 NVL"), "H200": ("H200", "H200 NVL"), "B200": ("B200",),
    "RTX-PRO-6000": ("RTX PRO 6000 WS", "RTX PRO 6000 S", "RTX PRO 6000", "RTX PRO 6000 Server", "RTX PRO 6000 MaxQ")}


def offers(kind: dict) -> list[dict]:
    """What is for rent, the best first: the price with a surcharge for a long way and for dear traffic."""
    q = {"verified": {"eq": True}, "external": {"eq": False}, "rentable": {"eq": True}, "rented": {"eq": False}, "type": "on-demand", "limit": 400, "allocated_storage": kind["disk"], "cpu_arch": {"eq": "amd64"},
         "disk_space": {"gte": kind["disk"]}, "reliability2": {"gte": 0.97}, "inet_down": {"gte": 400}, "inet_up": {"gte": 150}, "dph_total": {"lte": kind["usd"]}, "order": [["dph_total", "asc"]]}
    if kind.get("gpu"):
        q |= {"gpu_name": {"in": list(GPUS.get(kind["gpu"].upper(), (kind["gpu"].replace("_", " "),)))}, "num_gpus": {"eq": 1}, "cpu_ram": {"gte": kind["memory"]}, "cuda_max_good": {"gte": 12.6}}
    else:
        # A virtual machine gets the real cores, and the offers count threads.
        q |= {"vms_enabled": {"eq": True}, "cpu_cores_effective": {"gte": 2 * kind["cores"]}, "cpu_ram": {"gte": 1500 * kind["cores"]}}
    where = [x for x in (os.environ.get("ONVAST_WHERE") or "").split(",") if x] or kind.get("where")
    bad = json.loads((CACHE / "bad.json").read_text()) if (CACHE / "bad.json").is_file() else {}
    out = []
    for o in api("POST", "/bundles/", q).get("offers", []):
        land = (o.get("geolocation") or "").split(",")[-1].strip()
        if where and land not in where or land in kind.get("never", ()) or time.time() - bad.get(str(o["machine_id"]), 0) < 86400:
            continue
        far = 0 if land in NEAR else 0.7 if land in ("US", "CA") else 1.2  # USD an hour that the slower way is worth
        out.append((o["dph_total"] + far + kind["traffic"] * (o.get("inet_down_cost") or 0) + 2 * (o.get("inet_up_cost") or 0), o["id"], o))
    return [o for *_, o in sorted(out, key=lambda x: x[:2])]


class Machine:
    """One rented machine: tunnels to it, and what to ask its agent."""
    LINES = 6  # tunnels side by side, because one alone is slow over a long way

    def __init__(self, id: int, host: str, port: int):
        self.id, self.host, self.port, self.lines, self.turn, self.lock = id, host, port, [], 0, threading.Lock()
        self.ready: dict[str, threading.Lock] = collections.defaultdict(threading.Lock)
        self.done: set = set()
        self.usd, self.born, self.idle = 0.0, 0.0, IDLE  # born: when this process rented it

    def ssh(self, *more) -> list[str]:
        return ["ssh", "-i", str(Path.home() / ".ssh/vast_ed25519"), "-o", "IdentitiesOnly=yes", "-o", "StrictHostKeyChecking=accept-new", "-o", f"UserKnownHostsFile={CACHE}/known-{self.id}", "-o", "LogLevel=ERROR", "-o", "BatchMode=yes",
                "-o", "ConnectTimeout=8", "-o", "ServerAliveInterval=15", "-o", "ServerAliveCountMax=4", *more[:-1], "-p", str(self.port), f"root@{self.host}", *more[-1:]]

    def sh(self, cmd: str, stdin: bytes | None = None, timeout: float = 60) -> str:
        p = subprocess.run(self.ssh(cmd), input=stdin, stdin=subprocess.DEVNULL if stdin is None else None, capture_output=True, timeout=timeout)
        if p.returncode:
            raise Error(f"on the machine: {(p.stderr or p.stdout).decode(errors='replace')[-400:]}")
        return p.stdout.decode(errors="replace")

    def line(self) -> str:
        """The next tunnel, opened when it is first needed."""
        with self.lock:
            k = self.turn = (self.turn + 1) % self.LINES
            while len(self.lines) <= k:
                self.lines.append(None)
            if not self.lines[k] or self.lines[k][1].poll() is not None:
                CACHE.mkdir(parents=True, exist_ok=True)
                at = f"{CACHE}/{self.id}-{os.getpid()}-{k}.sock"
                Path(at).unlink(missing_ok=True)
                self.lines[k] = at, subprocess.Popen(self._tunnel(at), stdin=subprocess.DEVNULL, start_new_session=True)
                LINES.append(self.lines[k])
            at, p = self.lines[k]
        for _ in range(200):
            if os.path.exists(at):
                return at
            if p.poll() is not None:
                break
            time.sleep(0.1)
        raise Error(f"no way to machine {self.id}")

    def _tunnel(self, at: str) -> list[str]:
        cmd = self.ssh("x")[:-1]
        return cmd[:-1] + ["-N", "-o", "ExitOnForwardFailure=yes", "-L", f"{at}:{TOP}/agent.sock", cmd[-1]]

    @contextlib.contextmanager
    def ask(self, o: dict, calls: set | None = None):
        """A connection on which `o` has been said."""
        for n in range(4):
            s = socket.socket(socket.AF_UNIX)
            try:
                s.connect(self.line())
                break
            except OSError:
                s.close()
                if n == 3:
                    raise Error(f"machine {self.id} does not answer") from None
                time.sleep(0.5 * (n + 1))
        f = s.makefile("rwb", 1 << 16)
        if calls is not None:
            calls.add(s)
        try:
            put(f, o)
            yield f
        finally:
            if calls is not None:
                calls.discard(s)
            with contextlib.suppress(OSError):
                s.shutdown(socket.SHUT_RDWR)
            with contextlib.suppress(OSError):
                f.close()
            s.close()

    def one(self, **o):
        with self.ask(o) as f:
            r = get(f)
        if isinstance(r, dict) and r.get("error"):
            raise Error(r["error"])
        return r

    def once(self, what: str, do) -> None:
        with self.ready[what]:
            if what not in self.done:
                do()
                self.done.add(what)

    # what a call needs before it can start
    def send(self, id: str, write) -> None:
        with self.ask({"op": "blob", "id": id}) as f:
            c = Chunks(f)
            write(c)
            c.end()
            if get(f) != "ok":
                raise Error("a file did not arrive")

    def blobs(self, have: dict) -> None:
        """have: id -> a function that writes it."""
        todo = self.one(op="have", ids=[i for i in have if i not in self.done])
        with ThreadPoolExecutor(6) as pool:
            for r in [pool.submit(self.send, i, have[i]) for i in todo]:
                r.result()
        self.done.update(have)

    def image(self, im: Image, loud: bool = False) -> str:
        p = im.plan()

        def do():
            if self.one(op="has", image=p["id"]):
                return
            t = time.time()
            say("the image is being built")
            self.blobs({i: b.tar for i, b in p["blobs"].items()})
            with self.ask({"op": "image", **{k: p[k] for k in ("id", "base", "steps")}}) as f:
                while "log" in (m := get(f)):
                    if loud:
                        print(m["log"], file=sys.stderr, flush=True)
            if m.get("error"):
                raise Error("the image could not be built:\n" + m["error"])
            say(f"the image stands after {time.time() - t:.0f} s")
        self.once("image " + p["id"], do)
        return p["id"]


LINES: list = []


def hang_up() -> None:
    for at, p in filter(None, LINES):
        with contextlib.suppress(OSError):
            p.kill()
            p.wait(5)
        Path(at).unlink(missing_ok=True)


import atexit  # noqa: E402

if not INSIDE:
    atexit.register(hang_up)

MINE = hashlib.sha256(Path(__file__).read_bytes()).hexdigest()[:12]
HAVE: dict[str, Machine] = {}
HAVE_LOCK = threading.Lock()
KIND_LOCKS: dict = collections.defaultdict(threading.Lock)


def kind_of(gpu: str | None = None, im: Image | None = None, o: dict | None = None, nr: int = 0) -> dict:
    if not gpu:
        return {"label": LABEL, "cores": CORES, "disk": 150, "usd": USD, "image": VM, "idle": IDLE, "traffic": 8}
    mem = o.get("memory") or 1024
    return {"label": f"{LABEL} {gpu} {im.plan()['id'][:10]} {nr}", "gpu": gpu, "disk": o.get("disk") or 60, "memory": mem[0] if isinstance(mem, tuple) else mem, "never": tuple(o.get("never") or ()), "usd": o.get("usd") or 6.0,
            "image": im.base, "idle": min(IDLE, 300), "traffic": o.get("traffic") or 10}


def machine(kind: dict, rent: bool = True) -> Machine | None:
    """The machine of this kind: the one that is there, or a new one."""
    with HAVE_LOCK:
        one = KIND_LOCKS[kind["label"]]
    with one:
        m = HAVE.get(kind["label"])
        if m:
            return m
        with locked("rent-" + hashlib.sha1(kind["label"].encode()).hexdigest()[:8]):
            for i in rented():
                if i["label"] == kind["label"] and i.get("actual_status") not in ("exited", "offline"):
                    try:
                        m = arrive(i, kind, 60)
                    except (Error, subprocess.TimeoutExpired):
                        m = None
                    if m:
                        m.usd = i.get("dph_total") or 0.0
                        break
                    if rent:
                        give_back(i["id"], "it does not answer")
            if not m and rent:
                m = hire(kind)
        if m:
            HAVE[kind["label"]] = m
            watchdog()
        return m


def up() -> bool:
    """Whether the machine for functions without a GPU is there. Rents nothing."""
    return bool(machine(kind_of(), rent=False))


def rent() -> None:
    machine(kind_of())


def rate() -> float:
    """What the machines of this process cost, USD a second."""
    return sum(m.usd for m in HAVE.values()) / 3600


def spent(since: float) -> float:
    """About what the work since then cost. A machine rented for it counts from its start, and until it is given back."""
    return round(sum((time.time() - (m.born or since) + (m.idle if m.born else 0)) * m.usd / 3600 for m in HAVE.values()), 4)


WHO = hashlib.sha1(os.uname().nodename.encode()).hexdigest()[:6] if hasattr(os, "uname") else ""


def hire(kind: dict) -> Machine:
    """Rents two at once, because one in three never comes up, and keeps the first that is ready."""
    ssh_key()
    some, news, out, lock, won = iter(offers(kind)), queue.Queue(), 0, threading.Lock(), []

    def one(o: dict, id: int) -> None:
        t, m = time.time(), None
        try:
            m, why = arrive({"id": id}, kind, 480, lambda: bool(won)), "it did not start"
        except (Error, OSError, subprocess.TimeoutExpired) as e:
            why = str(e)[:200]
        with lock:
            if m and not won:
                won.append(m)
                m.usd, m.born, m.idle = o["dph_total"], t, kind["idle"]
                say(f"machine {id} is ready after {time.time() - t:.0f} s")
                return news.put(m)
        give_back(id, "the other one was first" if won else why)
        if not won:
            with lock:
                note = CACHE / "bad.json"
                replace(note, json.dumps({**(json.loads(note.read_text()) if note.is_file() else {}), str(o["machine_id"]): time.time()}).encode())
        news.put(None)
    ids, tried = [], 0
    try:
        while True:
            while out < (1 if kind.get("gpu") else 2) and tried < 6 and (o := next(some, None)):
                try:
                    id = api("PUT", f"/asks/{o['id']}/", {"client_id": "me", "image": kind["image"], "env": {}, "disk": kind["disk"], "label": f"{kind['label']} new {os.getpid()}@{WHO}", "runtype": "ssh_direc ssh_proxy", "onstart": "touch /root/.no_auto_tmux", "cancel_unavail": True, "force": False})["new_contract"]
                except Error as e:
                    if "no_such_ask" in str(e) or "not available" in str(e):
                        continue
                    raise
                ids.append(id)
                out, tried = out + 1, tried + 1
                watchdog()
                say(f"machine {id} rented: {o.get('gpu_name')}, {o.get('cpu_name')}, {o.get('geolocation')}, {o['dph_total']:.2f} USD an hour")
                threading.Thread(target=one, args=(o, id)).start()
            if not out:
                raise Error("no machine came up" if tried else f"nobody rents out such a machine for up to {kind['usd']} USD an hour right now. ONVAST_USD and ONVAST_CORES say what is looked for")
            if m := news.get():
                api("PUT", f"/instances/{m.id}/", {"label": kind["label"]})
                say(f"it is given back after {kind['idle']} s without work")
                return m
            out -= 1
    except BaseException:
        won.append(None)
        for id in ids:
            give_back(id, "nobody waits for it any more")
        raise


def arrive(i: dict, kind: dict, patience: float, late=lambda: False) -> Machine | None:
    """Waits for the machine and puts the agent on it. None when it does not come."""
    end = time.time() + patience
    while time.time() < end and not late():
        n = api("GET", f"/instances/{i['id']}/?owner=me").get("instances") or {}
        port = ((n.get("ports") or {}).get("22/tcp") or [{}])[0].get("HostPort")
        ways = [(n["public_ipaddr"].strip(), int(port))] if port and n.get("public_ipaddr") else []
        for h, p in ways + ([(n["ssh_host"], int(n["ssh_port"]))] if n.get("ssh_host") and n.get("ssh_port") else []):
            m = Machine(i["id"], h, p)
            try:  # before a virtual machine is up, something else answers at the same address, with another key
                if not (CACHE / f"up-{i['id']}").exists():
                    Path(f"{CACHE}/known-{i['id']}").unlink(missing_ok=True)
                m.sh("true" if kind.get("gpu") else '[ ! -e /.dockerenv ] && [ "$(cat /proc/1/comm)" = systemd ] && command -v docker', timeout=12)
                (CACHE / f"up-{i['id']}").touch()
            except (Error, subprocess.TimeoutExpired):
                continue
            start(m, kind)
            return m
        time.sleep(3)
    return None


def start(m: Machine, kind: dict) -> None:
    now = m.sh(f"cat {TOP}/version 2>/dev/null; test -S {TOP}/agent.sock && echo up; true")
    if now.split() == [MINE, "up"]:
        return
    if "up" in now.split():  # another copy of this file runs it. They talk the same way, so it is left alone while it works
        with contextlib.suppress(Error):
            if m.one(op="hello")["busy"]:
                return
    if "up" not in now.split():
        some = os.urandom(6 * MB)
        with ThreadPoolExecutor(4) as pool:  # a machine says how long the bytes took to come in
            took = [float(r.result()) for r in [pool.submit(m.sh, "head -c 1 > /dev/null; a=$(date +%s%N); cat > /dev/null; b=$(date +%s%N); echo $(( (b - a) / 1000000 ))", some, 60) for _ in range(4)]]
        speed = 24 / max(0.001, max(took) / 1000)
        say(f"the way to machine {m.id}: {speed:.0f} MB a second")
        if speed < (2 if kind.get("gpu") else 6):
            raise Error(f"the way to it is slow, {speed:.1f} MB a second")
    m.sh(f"mkdir -p {TOP}/blobs {TOP}/src /vol && cat > {TOP}/new.py && mv {TOP}/new.py {TOP}/onvast.py", Path(__file__).read_bytes())
    mode = "bare" if kind.get("gpu") else "vm"
    m.sh(f"kill $(cat {TOP}/pid 2>/dev/null) 2>/dev/null; sleep 0.3; rm -f {TOP}/agent.sock; [ {mode} = bare ] || for i in $(seq 60); do docker info > /dev/null 2>&1 && break; sleep 1; done; set -a; . /etc/environment 2>/dev/null; set +a; "
         f"P=$(command -v python3 || echo /usr/local/bin/python3); setsid nohup $P {TOP}/onvast.py agent {mode} {kind['idle']} > {TOP}/agent.log 2>&1 < /dev/null & for i in $(seq 100); do test -S {TOP}/agent.sock && break; sleep 0.1; done; echo {MINE} > {TOP}/version; test -S {TOP}/agent.sock || {{ tail -5 {TOP}/agent.log >&2; exit 1; }}", timeout=90)


def watchdog() -> None:
    """A process of its own that gives machines back when their agent cannot."""
    subprocess.Popen([sys.executable, str(Path(__file__).resolve()), "watch"], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True, cwd="/")


def watch() -> None:
    with locked("watch", wait=False) as mine:
        if not mine:
            return
        well: dict[int, float] = {}
        none = 0
        while none < 3:
            time.sleep(60)
            try:
                now = rented()
            except Error:
                continue
            none = 0 if now else none + 1
            for i in now:
                pid, _, who = (i.get("label") or "").rpartition(" new ")[2].partition("@")
                if who == WHO and pid.isdigit() and not Path("/proc", pid).exists() and Path("/proc/self").exists():
                    give_back(i["id"])  # rented by a process that was broken off before the machine was up
                    continue
                well.setdefault(i["id"], time.time())
                idle = None
                with contextlib.suppress(Exception):
                    p = i["ports"]["22/tcp"][0]["HostPort"]
                    out = Machine(i["id"], i["public_ipaddr"].strip(), int(p)).sh(f"python3 {TOP}/onvast.py idle || /usr/local/bin/python3 {TOP}/onvast.py idle", timeout=25)
                    idle, most = map(float, out.split())
                    well[i["id"]] = time.time()
                    if idle > most + 90:
                        give_back(i["id"])
                if idle is None and time.time() - well[i["id"]] > 900:
                    give_back(i["id"])


# ---- volumes ----

class Entry:
    def __init__(self, path: str, size: int, mtime: int, folder: bool = False):
        self.path, self.size, self.mtime, self.folder = path, size, mtime, folder

    def is_dir(self) -> bool:
        return self.folder


class Volume:
    """A folder that functions share. It lives here in STORE/<name>, goes to the machine when a function needs it, and what
    functions write below one of the `back` folders comes home when the call is over. With keep=False it lives on the machine only."""

    def __init__(self, name: str, keep: bool = True, back: tuple = (), pick: tuple = ()):
        self.name, self.keep, self.back, self.pick = name, keep, tuple(back), tuple(pick)

    @staticmethod
    def from_name(name: str, create_if_missing: bool = False, keep: bool = True, back: tuple = (), **_) -> "Volume":
        return Volume(name, keep, back)

    def only(self, *folders) -> "Volume":
        """The same volume for a function that needs no more of it than these."""
        return Volume(self.name, self.keep, self.back, folders)

    @property
    def home(self) -> Path:
        return STORE / self.name

    def commit(self) -> None: ...

    def reload(self) -> None: ...

    def _here(self, pick: tuple = ()) -> dict[str, tuple[int, int]]:
        out = {}
        for top in ([self.home / p for p in pick] if pick else [self.home]):
            if top.is_file():
                s = top.stat()
                out[top.relative_to(self.home).as_posix()] = (s.st_size, int(s.st_mtime))
            for a, _, fs in os.walk(top):
                for n in fs:
                    p = os.path.join(a, n)
                    with contextlib.suppress(OSError):
                        s = os.stat(p)
                        out[os.path.relpath(p, self.home)] = (s.st_size, int(s.st_mtime))
        return out

    def _up(self, m: Machine) -> None:
        have = self._here(self.pick) if self.keep else {}
        need = m.one(op="vol", do="diff", name=self.name, files=have)
        if not need:
            return
        t, size, packs, now = time.time(), sum(have[n][0] for n in need), [], []
        for n in sorted(need):
            now.append(n)
            if sum(have[x][0] for x in now[-200:]) > 24 * MB or len(now) >= 200:
                packs.append(now)
                now = []
        packs += [now] if now else []

        def send(names):
            with m.ask({"op": "vol", "do": "put", "name": self.name}) as f:
                c = Chunks(f)
                with tarfile.open(fileobj=c, mode="w|", dereference=True) as t:
                    for n in names:
                        with contextlib.suppress(FileNotFoundError):
                            t.add(self.home / n, n, recursive=False)
                c.end()
                if get(f) != "ok":
                    raise Error("files of a volume did not arrive")
        if size > 20 * MB:
            say(f"{len(need)} files of {self.name} go up, {size / 1e6:.0f} MB")
        with ThreadPoolExecutor(12) as pool:
            list(pool.map(send, packs))
        if size > 20 * MB:
            say(f"{size / 1e6 / (time.time() - t):.0f} MB a second")

    def _down(self, m: Machine) -> None:
        if not (self.keep and self.back):
            return
        with locked("vol-" + self.name):
            here, there = self._here(self.back), m.one(op="vol", do="list", name=self.name, pick=self.back)
            for n, (size, mtime) in there.items():
                if here.get(n) != (size, mtime) and clean(n):
                    p = self.home / n
                    p.parent.mkdir(parents=True, exist_ok=True)
                    part = p.with_name(f".{p.name}.part")
                    with open(part, "wb") as f:
                        for b in self._read(m, n):
                            f.write(b)
                    os.utime(part, (mtime, mtime))
                    part.replace(p)

    def _read(self, m: Machine, path: str):
        with m.ask({"op": "vol", "do": "get", "name": self.name, "path": path}) as f:
            while (b := get(f)) is not None:
                if isinstance(b, dict):
                    raise FileNotFoundError(path)
                yield b

    # from outside a function
    def _live(self, rent: bool = False) -> Machine | None:
        return machine(kind_of(), rent=rent)

    def listdir(self, path: str = "/", recursive: bool = False) -> list[Entry]:
        at, out = path.strip("/"), {}
        files = dict(self._here((at,) if at else ()))
        if m := self._live():
            files |= m.one(op="vol", do="list", name=self.name, pick=(at,) if at else ())
        for n, (size, mtime) in files.items():
            rest = n[len(at) + 1:] if at else n
            if recursive or "/" not in rest:
                out[n] = Entry(n, size, mtime)
            else:
                d = (at + "/" if at else "") + rest.split("/")[0]
                out[d] = Entry(d, 0, max(mtime, out[d].mtime if d in out else 0), True)
        return [out[k] for k in sorted(out)]

    def iterdir(self, path: str = "/", recursive: bool = True):
        yield from self.listdir(path, recursive)

    def read_file(self, path: str):
        path = path.strip("/")
        p = self.home / path
        if self.keep and p.is_file():
            with open(p, "rb") as f:
                while b := f.read(4 * MB):
                    yield b
            return
        m = self._live()
        if not m:
            raise FileNotFoundError(path)
        yield from self._read(m, path)

    def remove_file(self, path: str, recursive: bool = False) -> None:
        path = path.strip("/")
        if not clean(path):
            raise ValueError(path)
        p = self.home / path
        if p.is_symlink() or p.is_file():
            p.unlink()
        elif p.is_dir() and recursive:
            shutil.rmtree(p)
        if m := self._live():
            m.one(op="vol", do="rm", name=self.name, path=path)

    @contextlib.contextmanager
    def batch_upload(self, force: bool = False, link: bool = False):
        """link=True: big files that stay where they are get a link here instead of a copy."""
        b = Batch(self, link)
        yield b
        b.go()


def clean(path: str) -> bool:
    return bool(path) and not path.startswith("/") and ".." not in path.split("/")


class Batch:
    def __init__(self, vol: Volume, link: bool = False):
        self.vol, self.files, self.link = vol, [], link

    def put_file(self, src, dst: str) -> None:
        self.files.append((src if isinstance(src, (str, Path)) else src.read(), dst.strip("/")))

    def put_directory(self, src, dst: str) -> None:
        for n, p in marks(Path(src)).items():
            self.put_file(p, f"{dst.strip('/')}/{n}")

    def go(self) -> None:
        if self.vol.keep:  # they go up when a function needs them
            for src, dst in self.files:
                to = self.vol.home / dst
                if isinstance(src, bytes):
                    if to.is_symlink():
                        to.unlink()
                    replace(to, src)
                elif not self.link:
                    to.parent.mkdir(parents=True, exist_ok=True)
                    part = to.with_name(f".{to.name}.part")
                    shutil.copy2(src, part)
                    part.replace(to)
                elif not (to.is_symlink() and os.path.realpath(to) == os.path.realpath(src)):
                    to.parent.mkdir(parents=True, exist_ok=True)
                    with contextlib.suppress(FileNotFoundError):
                        to.unlink()
                    to.symlink_to(os.path.realpath(src))
            for m in list(HAVE.values()) if self.files else ():
                m.done = {d for d in m.done if not d.startswith(f"vol ('{self.vol.name}'")}
            return
        m = self.vol._live(rent=True)
        with m.ask({"op": "vol", "do": "put", "name": self.vol.name}) as f:
            c = Chunks(f)
            with tarfile.open(fileobj=c, mode="w|", dereference=True) as t:
                for src, dst in self.files:
                    if isinstance(src, bytes):
                        i = tarfile.TarInfo(dst)
                        i.size, i.mtime = len(src), int(time.time())
                        t.addfile(i, io.BytesIO(src))
                    else:
                        t.add(src, dst)
            c.end()
            if get(f) != "ok":
                raise Error("files of a volume did not arrive")


# ---- what functions and callers share while they run ----

def agent_ask(**o):
    """From here through the tunnel, from a container through the socket that is mounted in it."""
    if INSIDE:
        s = socket.socket(socket.AF_UNIX)
        s.connect(f"{TOP}/run/agent.sock")
        with s, s.makefile("rwb") as f:
            put(f, o)
            return get(f)
    return machine(kind_of()).one(**o)


class Queue:
    """Values are plain ones. A queue forgets everything when the machine goes."""

    def __init__(self, id: str):
        self.id = id

    def __reduce__(self):
        return Queue, (self.id,)

    @staticmethod
    @contextlib.contextmanager
    def ephemeral():
        yield Queue(uuid.uuid4().hex)

    @staticmethod
    def from_name(name: str, **_) -> "Queue":
        return Queue("name " + name)

    def put(self, v, partition: str = "") -> None:
        self.put_many([v], partition)

    def put_many(self, vs, partition: str = "") -> None:
        agent_ask(op="queue", do="put", id=self.id, part=partition or "", vs=[pickle.dumps(v, 5) for v in vs])

    def get(self, block: bool = True, timeout: float | None = None, partition: str = ""):
        end = None if timeout is None else time.time() + timeout
        while True:
            wait = 0 if not block else 20 if end is None else max(0, min(20, end - time.time()))
            r = agent_ask(op="queue", do="get", id=self.id, part=partition or "", wait=wait)
            if r:
                return plain(r[0])
            if not block:
                return None
            if end is not None and time.time() >= end:
                raise queue.Empty

    def len(self, partition: str = "") -> int:
        return agent_ask(op="queue", do="len", id=self.id, part=partition or "")


class Dict:
    def __init__(self, id: str):
        self.id = id

    def __reduce__(self):
        return Dict, (self.id,)

    @staticmethod
    def from_name(name: str, **_) -> "Dict":
        return Dict("name " + name)

    def put(self, k, v) -> None:
        agent_ask(op="dict", do="put", id=self.id, k=k, v=pickle.dumps(v, 5))

    __setitem__ = put

    def get(self, k, default=None):
        r = agent_ask(op="dict", do="get", id=self.id, k=k)
        return plain(r[0]) if r else default

    def __contains__(self, k) -> bool:
        return bool(agent_ask(op="dict", do="has", id=self.id, k=k))

    def pop(self, k, default=None):
        r = agent_ask(op="dict", do="pop", id=self.id, k=k)
        return plain(r[0]) if r else default


class Secret:
    def __init__(self, d: dict):
        self.d = d

    @staticmethod
    def from_dict(d: dict) -> "Secret":
        return Secret({k: str(v) for k, v in d.items()})


# ---- apps and functions ----

class Args(pickle.Pickler):
    """Big pieces of the arguments go up once, however many calls they are for."""

    def __init__(self, f, big: dict):
        super().__init__(f, 5)
        self.big = big

    def persistent_id(self, o):
        if type(o) is bytes and len(o) > 256 * 1024:
            id = "a" + hashlib.sha256(o).hexdigest()[:23]
            self.big[id] = lambda c, o=o: c.write(o)
            return id
        return None


class ArgsIn(pickle.Unpickler):
    def persistent_load(self, id):
        return Path(f"{TOP}/blobs/{id}").read_bytes()


class Function:
    def __init__(self, app: "App", raw, name: str, o: dict, owner: "Cls | None" = None):
        self.app, self.raw, self.name, self.o, self.owner = app, raw, name, o, owner
        self.__name__, self.__doc__ = getattr(raw, "__name__", name), getattr(raw, "__doc__", None)

    @staticmethod
    def from_name(app: str, name: str, **_) -> "Function":
        return find(app).registered[name]

    def local(self, *a, **k):
        return self.raw(*a, **k)

    __call__ = local

    def with_options(self, **o) -> "Function":
        return Function(self.app, self.raw, self.name, {**self.o, **o}, self.owner)

    def _spec(self) -> dict:
        o, im = self.o, self._image()
        cpu, mem = o.get("cpu") or 0.125, o.get("memory") or 1024
        low, high = cpu if isinstance(cpu, tuple) else (cpu, cpu + 16)
        memory = mem if isinstance(mem, tuple) else (mem, 0)
        file = Path(inspect.getfile(self.owner.raw if self.owner else self.raw)).resolve()
        src = {file.name: file.read_bytes()}
        for n in im.sources:
            f = importlib.util.find_spec(n).origin
            src[os.path.basename(f)] = Path(f).read_bytes()
        env = {k: v for s in o.get("secrets") or () for k, v in s.d.items()}
        spec = {"image": im.plan()["id"], "file": file.name, "src": src, "call": self.name, "env": env, "cpu": [float(low), float(high)], "own": isinstance(cpu, tuple) and low == high, "memory": list(memory),
                "volumes": {at: v.name for at, v in (o.get("volumes") or {}).items()}, "timeout": o.get("timeout") or 300, "stay": o.get("scaledown_window", 60), "most": o.get("max_containers") or 10**6}
        spec["key"] = hashlib.sha256(repr(sorted((k, v) for k, v in spec.items() if k != "src")).encode() + b"".join(src[k] for k in sorted(src))).hexdigest()[:20]
        return spec

    def _image(self) -> Image:
        return self.o.get("image") or self.app.image or Image.debian_slim()

    def _ready(self, nr: int = 0) -> tuple[Machine, dict]:
        o = self.o
        kind = kind_of(o.get("gpu"), self._image(), o, nr)
        m = machine(kind)
        with ThreadPoolExecutor(4) as pool:
            jobs = [pool.submit(m.image, self._image(), self.app.loud)]
            for v in {v.name: v for v in (o.get("volumes") or {}).values()}.values():
                jobs.append(pool.submit(m.once, "vol " + repr((v.name, v.pick)), lambda v=v: v._up(m)))
            for j in jobs:
                j.result()
        return m, self._spec()

    def _stream(self, a: tuple, k: dict, nr: int = 0):
        """Yields what a generator yields, then ("ret", value)."""
        if INSIDE:
            raise Error("a function cannot call another one from over there; use .local")
        m, spec = self._ready(nr)
        big: dict = {}
        b = io.BytesIO()
        Args(b, big).dump((a, k))
        if big:
            m.blobs(big)
        with m.ask({"op": "call", **spec, "args": b.getvalue()}, self.app.calls) as f:
            while True:
                try:
                    r = get(f)
                except (EOFError, OSError, ValueError):
                    raise Error(f"{self.name}: the connection broke off") from None
                if "log" in r:
                    if self.app.loud:
                        print(r["log"], end="", flush=True)
                elif "yield" in r:
                    yield "yield", plain(r["yield"])
                elif "ret" in r:
                    yield "ret", plain(r["ret"])
                    return
                else:
                    raise Error(f"{self.name}: {r['error']}")

    def _home(self) -> None:
        for v in (self.o.get("volumes") or {}).values():
            if v.back and (m := HAVE.get(LABEL)):
                v._down(m)

    def _call(self, a: tuple, k: dict, home: bool = True, nr: int = 0):
        for n in range(1 + int(self.o.get("retries") or 0)):
            try:
                for what, v in self._stream(a, k, nr):
                    if what == "ret":
                        if home:
                            self._home()
                        return v
            except Error:
                if n == int(self.o.get("retries") or 0):
                    raise

    def remote(self, *a, **k):
        return self._call(a, k)

    def remote_gen(self, *a, **k):
        for what, v in self._stream(a, k):
            if what == "yield":
                yield v
        self._home()

    def spawn(self, *a, **k) -> "FunctionCall":
        return FunctionCall(self, a, k)

    def starmap(self, args, kwargs: dict | None = None, order_outputs: bool = True, return_exceptions: bool = False):
        args = [tuple(a) for a in args]
        if not args:
            return
        if self.o.get("gpu"):  # a machine for each of the first few, and the others take their turns there
            n, own, count, lock = min(len(args), GPU_MACHINES, self.o.get("max_containers") or GPU_MACHINES), threading.local(), [0], threading.Lock()
        else:
            n = min(len(args), 256)
            self._ready()  # once, before many ask for it

        def do(a):
            if not self.o.get("gpu"):
                return self._call(a, kwargs or {}, False)
            if not hasattr(own, "nr"):
                with lock:
                    own.nr, count[0] = count[0], count[0] + 1
            return self._call(a, kwargs or {}, False, own.nr)
        pool = ThreadPoolExecutor(n)
        jobs = [pool.submit(do, a) for a in args]
        try:
            for j in jobs if order_outputs else as_completed(jobs):
                e = j.exception()
                if e and not return_exceptions:
                    raise e
                yield e or j.result()
        finally:
            pool.shutdown(wait=False, cancel_futures=True)
            self._home()

    def map(self, *its, kwargs: dict | None = None, order_outputs: bool = True, return_exceptions: bool = False):
        return self.starmap(zip(*its), kwargs, order_outputs, return_exceptions)

    def for_each(self, *its, **k) -> None:
        for _ in self.map(*its, **k):
            pass


class FunctionCall:
    def __init__(self, f: Function, a: tuple, k: dict):
        self.box: queue.Queue = queue.Queue()
        self.got = None

        def go():
            try:
                self.box.put((f._call(a, k), None))
            except BaseException as e:  # noqa: BLE001
                self.box.put((None, e))
        threading.Thread(target=go, daemon=True).start()

    def get(self, timeout: float | None = None):
        if not self.got:
            try:
                self.got = self.box.get(timeout=timeout)
            except queue.Empty:
                raise TimeoutError from None
        if self.got[1]:
            raise self.got[1]
        return self.got[0]


def method(**_):
    def mark(f):
        f.onvast = "method"
        return f
    return mark


def enter(**_):
    def mark(f):
        f.onvast = "enter"
        return f
    return mark


class Cls:
    """A class whose object lives as long as its container."""

    def __init__(self, app: "App", raw, o: dict):
        self.app, self.raw, self.o, self.methods = app, raw, o, {}
        for n, f in vars(raw).items():
            if getattr(f, "onvast", "") == "method":
                self.methods[n] = Function(app, f, f"{raw.__name__}.{n}", o, self)

    @staticmethod
    def from_name(app: str, name: str, **_) -> "Cls":
        return find(app).registered[name]

    def with_options(self, **o) -> "Cls":
        return Cls(self.app, self.raw, {**self.o, **o})

    def __call__(self) -> "Cls":
        return self

    def __getattr__(self, n):
        try:
            return self.__dict__["methods"][n]
        except KeyError:
            raise AttributeError(n) from None


class App:
    def __init__(self, name: str = "", image: Image | None = None, **_):
        self.name, self.image, self.registered, self.entry, self.calls, self.loud = name, image, {}, None, set(), False
        f = sys._getframe(1).f_globals.get("__file__")
        self.file = str(Path(f).resolve()) if f else ""

    def function(self, **o):
        def wrap(f):
            self.registered[f.__name__] = w = Function(self, f, f.__name__, o)
            return w
        return wrap

    def cls(self, **o):
        def wrap(c):
            self.registered[c.__name__] = w = Cls(self, c, o)
            return w
        return wrap

    def local_entrypoint(self, **_):
        def wrap(f):
            self.entry = f
            return f
        return wrap

    @contextlib.contextmanager
    def run(self, **_):
        """When it ends, calls that still run are ended too."""
        self.loud = LOUD[0]
        warm = []
        for w in self.registered.values():
            if w.o.get("min_containers"):
                f = next(iter(w.methods.values())) if isinstance(w, Cls) else w
                m, spec = f._ready()
                warm.append(c := m.ask({"op": "warm", **spec, "n": w.o["min_containers"]}))
                c.__enter__()
        try:
            yield self
        finally:
            for c in warm:
                with contextlib.suppress(Exception):
                    c.__exit__(None, None, None)
            for s in list(self.calls):
                with contextlib.suppress(OSError):
                    s.shutdown(socket.SHUT_RDWR)

    def deploy(self, **_) -> None:
        note = CACHE / "apps.json"
        with locked("apps"):
            replace(note, json.dumps({**(json.loads(note.read_text()) if note.is_file() else {}), self.name: self.file}, indent=1).encode())
        say(f"{self.name} is {self.file}")


LOUD = [False]


@contextlib.contextmanager
def enable_output(**_):
    LOUD[0] = True
    try:
        yield
    finally:
        LOUD[0] = False


FOUND: dict[str, App] = {}


def find(name: str) -> App:
    if name not in FOUND:
        for m in list(sys.modules.values()):  # the program that asks may be the app itself
            for v in list(getattr(m, "__dict__", {}).values()):
                if type(v) is App and v.name == name:
                    FOUND[name] = v
                    return v
        note = CACHE / "apps.json"
        file = (json.loads(note.read_text()) if note.is_file() else {}).get(name)
        if not file or not os.path.isfile(file):
            raise Error(f"no app called {name}: onvast.py deploy FILE.py says where it is")
        load(file, name)
    return FOUND[name]


def load(file: str, name: str = "") -> App:
    stem = Path(file).stem
    sys.path.insert(0, os.path.dirname(os.path.abspath(file)))
    sys.modules.setdefault("onvast", sys.modules[__name__])
    spec = importlib.util.spec_from_file_location(stem, file)
    mod = importlib.util.module_from_spec(spec)
    sys.modules[stem] = mod
    spec.loader.exec_module(mod)
    apps = [v for v in vars(mod).values() if type(v) is App]
    if not apps:
        raise Error(f"{file} has no app")
    for a in apps:
        FOUND[a.name] = a
    if name and name not in FOUND:
        raise Error(f"{file} has no app called {name}")
    return FOUND[name] if name else apps[0]


# ---- in the container: takes calls one after the other ----

def runner() -> None:
    out, inp = os.fdopen(os.dup(1), "wb"), os.fdopen(os.dup(0), "rb")
    os.dup2(2, 1)
    os.dup2(os.open(os.devnull, os.O_RDONLY), 0)
    sys.modules["onvast"] = sys.modules["__main__"]
    first = get(inp)
    here = f"{TOP}/src/{first['key']}"
    sys.path[0] = here
    try:
        stem = Path(first["file"]).stem
        spec = importlib.util.spec_from_file_location(stem, f"{here}/{first['file']}")
        mod = importlib.util.module_from_spec(spec)
        sys.modules[stem] = mod
        spec.loader.exec_module(mod)
        top, _, meth = first["call"].partition(".")
        w = getattr(mod, top)
        if meth:
            it = w.raw()
            for n, f in vars(w.raw).items():
                if getattr(f, "onvast", "") == "enter":
                    getattr(it, n)()
        f = getattr(it, meth) if meth else w.raw
    except BaseException:  # noqa: BLE001
        put(out, {"error": traceback.format_exc()[-3000:]})
        return
    put(out, {"ready": 1})
    while True:
        try:
            m = get(inp)
        except EOFError:
            return
        try:
            a, k = ArgsIn(io.BytesIO(m["args"])).load()
            r = f(*a, **k)
            if inspect.isgenerator(r):
                for y in r:
                    put(out, {"yield": check(y)})
                r = None
            put(out, {"ret": check(r)})
        except BaseException as e:  # noqa: BLE001
            put(out, {"error": f"{type(e).__name__}: {e}\n{traceback.format_exc()[-2500:]}"})
        sys.stdout.flush()
        sys.stderr.flush()


def check(v) -> bytes:
    data = pickle.dumps(v, 5)
    plain(data)
    return data


# ---- the agent on the rented machine ----

class Gone(Exception):
    pass


class Slot:
    def __init__(self, a: "Agent", spec: dict, cores: list[int]):
        self.a, self.spec, self.cores, self.name = a, spec, cores, "onv-" + uuid.uuid4().hex[:12]
        self.tail, self.log, self.since, self.p, self.ready = collections.deque(maxlen=60), None, time.time(), None, False

    def start(self) -> None:
        s, src = self.spec, Path(f"{TOP}/src/{self.spec['key']}")
        for n, data in s["src"].items():
            if not (src / n).is_file():
                replace(src / n, data)
        env = {**s["env"], "ONVAST_TASK_ID": self.name}
        for at, v in s["volumes"].items():
            os.makedirs(f"/vol/{v}", exist_ok=True)
            if self.a.bare and not os.path.lexists(at):
                os.makedirs(os.path.dirname(at), exist_ok=True)
                os.symlink(f"/vol/{v}", at)
        if self.a.bare:
            cmd = ["/usr/local/bin/python", "-u", f"{TOP}/onvast.py", "runner"]
            env = {**os.environ, **self.a.env, **env, "PYTHONUNBUFFERED": "1"}
            env.pop("CONTAINER_API_KEY", None)
        else:
            cmd = ["docker", "run", "--rm", "-i", "--init", "--name", self.name, "--cpuset-cpus", ",".join(map(str, self.cores)), "--cpu-shares", str(max(64, int(1024 * s["cpu"][0]))), "--shm-size", "16g", "--ulimit", "nofile=1048576:1048576",
                   "--security-opt", "seccomp=unconfined", "-v", f"{TOP}/onvast.py:{TOP}/onvast.py:ro", "-v", f"{TOP}/src:{TOP}/src:ro", "-v", f"{TOP}/blobs:{TOP}/blobs:ro", "-v", f"{TOP}/run:{TOP}/run", "-e", "PYTHONUNBUFFERED=1"]
            if s["memory"][1]:
                cmd += ["--memory", f"{s['memory'][1]}m", "--memory-swap", f"{s['memory'][1]}m"]
            for k in env:
                cmd += ["-e", k]
            for at, v in s["volumes"].items():
                cmd += ["-v", f"/vol/{v}:{at}"]
            cmd += [f"onvast:{s['image']}", "/usr/local/bin/python", f"{TOP}/onvast.py", "runner"]
            env = {**os.environ, **env}
        self.p = subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=env, start_new_session=True)
        threading.Thread(target=self.listen, daemon=True).start()
        put(self.p.stdin, {k: s[k] for k in ("key", "file", "call")})
        r = self.read()
        if "ready" not in r:
            raise RuntimeError(r.get("error") or "it did not start")
        self.ready = True

    def listen(self) -> None:
        for l in self.p.stderr:
            t = l.decode(errors="replace")
            self.tail.append(t)
            if self.log:
                with contextlib.suppress(Exception):
                    self.log(t)

    def read(self) -> dict:
        try:
            return get(self.p.stdout)
        except EOFError:
            self.p.wait()
            time.sleep(0.1)
            return {"error": f"the container ended ({self.p.returncode}{', out of memory or killed' if self.p.returncode in (137, -9) else ''})\n" + "".join(self.tail)[-2500:], "dead": 1}

    def kill(self) -> None:
        if not self.a.bare:
            subprocess.run(["docker", "kill", self.name], capture_output=True)
        with contextlib.suppress(Exception):
            os.killpg(self.p.pid, signal.SIGKILL)
        with contextlib.suppress(Exception):
            self.p.wait(10)


class Agent:
    def __init__(self, bare: bool, idle: float):
        self.bare, self.most, self.last, self.busy, self.env = bare, idle, time.time(), 0, {}
        self.c, self.free, self.all, self.line = threading.Condition(), [], [], []
        self.cores = os.cpu_count() or 1
        self.load, self.owned = [0.0] * self.cores, [False] * self.cores
        self.ram = os.sysconf("SC_PAGE_SIZE") * os.sysconf("SC_PHYS_PAGES") / MB - 3000
        self.queues, self.dicts, self.qc = collections.defaultdict(collections.deque), collections.defaultdict(dict), threading.Condition()
        self.images, self.built = collections.defaultdict(threading.Lock), set()

    # room
    def pick(self, s: dict) -> list[int] | None:
        """Cores for a container, or None when there is no room now."""
        low, high = min(s["cpu"][0], self.cores), min(max(1, round(s["cpu"][1])), self.cores)
        if s["memory"][0] + sum(x.spec["memory"][0] for x in self.all) > self.ram and self.all:
            return None
        if self.bare:
            return [] if not self.all else None
        order = sorted((i for i in range(self.cores) if not self.owned[i]), key=lambda i: self.load[i])
        if s["own"]:
            order = [i for i in order if self.load[i] < 1e-6]
            return order[:high] if len(order) >= high else None
        if sum(self.load) + low > self.cores + 1e-6 or len(order) < max(1, low):
            return None
        return order[:high]

    def hold(self, x: Slot, sign: int) -> None:
        for i in x.cores:
            self.load[i] = max(0.0, self.load[i] + sign * min(x.spec["cpu"][0], self.cores) / len(x.cores))
            if x.spec["own"]:
                self.owned[i] = sign > 0

    def drop(self, x: Slot) -> None:
        """With the lock held. The container ends on its own time."""
        if x in self.all:
            self.all.remove(x)
            self.hold(x, -1)
            self.c.notify_all()
        threading.Thread(target=x.kill, daemon=True).start()

    def take(self, s: dict, alive) -> Slot:
        me = {"stuck": False}
        with self.c:
            self.line.append(me)
            try:
                while True:
                    x = next((x for x in self.free if x.spec["key"] == s["key"]), None)
                    if x:
                        self.free.remove(x)
                        return x
                    before = self.line[:self.line.index(me)]
                    me["stuck"] = False
                    if sum(x.spec["key"] == s["key"] for x in self.all) < s["most"]:
                        cores = None if any(b["stuck"] for b in before) else self.pick(s)
                        if cores is not None:
                            x = Slot(self, s, cores)
                            self.all.append(x)
                            self.hold(x, 1)
                            break
                        me["stuck"] = True
                        if self.free and not any(b["stuck"] for b in before):  # one that only waits makes room
                            self.drop(self.free.pop(0))
                            continue
                    self.c.wait(1)
                    if not alive():
                        raise Gone
            finally:
                self.line.remove(me)
                self.c.notify_all()
        try:
            x.start()
        except BaseException:
            with self.c:
                self.drop(x)
            raise
        return x

    def back(self, x: Slot, well: bool) -> None:
        with self.c:
            if well:
                x.since, x.log = time.time(), None
                self.free.append(x)
                self.c.notify_all()
            else:
                self.drop(x)

    # what can be asked
    def call(self, m: dict, f, s) -> None:
        lock, alive = threading.Lock(), lambda: here(s)

        def tell(o):
            with lock:
                put(f, o)
        try:
            x = self.take(m, alive)
        except Gone:
            return
        except Exception as e:  # noqa: BLE001
            return tell({"error": str(e)})
        end, why = time.time() + m["timeout"], []
        x.log = lambda t: tell({"log": t})
        over = threading.Event()

        def guard():
            while not over.wait(0.5):
                if time.time() > end or not alive():
                    why.append(f"took more than {m['timeout']} s" if time.time() > end else "nobody listens")
                    x.kill()
                    return
        threading.Thread(target=guard, daemon=True).start()
        well = False
        try:
            put(x.p.stdin, {"args": m["args"]})
            while "yield" in (r := x.read()):
                tell(r)
            well = "dead" not in r and not why
            over.set()
            x.log = None
            tell({"error": why[0]} if why else {k: v for k, v in r.items() if k != "dead"})
        except (OSError, ValueError):
            well = False
        finally:
            over.set()
            self.back(x, well and not why)

    def warm(self, m: dict, f, s) -> None:
        def one(_):
            with contextlib.suppress(Exception):
                x = self.take(m, lambda: here(s))
                got.append(x)
        got: list = []
        m["stay"] = max(m["stay"], 120)
        with ThreadPoolExecutor(32) as pool:
            list(pool.map(one, range(int(m["n"]))))
        for x in got:
            self.back(x, True)
        while here(s):
            time.sleep(1)

    def image(self, m: dict, f) -> None:
        with self.images[m["id"]]:
            if self.has(m["id"]):
                return put(f, {"ok": 1})
            d = Path(f"{TOP}/build/{m['id']}")
            d.mkdir(parents=True, exist_ok=True)
            text = [f"FROM {m['base']}", "WORKDIR /root"]
            sh = []
            for k, s in enumerate(m["steps"]):
                if s[0] == "run":
                    (d / f"step{k}.sh").write_text("set -e\n" + s[1] + "\n")  # a file, because the machines have no buildx, which text in a RUN needs
                    text += [f"COPY step{k}.sh /tmp/onvast-step.sh", 'RUN ["/bin/sh", "-c", "/bin/sh /tmp/onvast-step.sh && rm -f /tmp/onvast-step.sh"]']
                    sh.append("set -e\n" + s[1])
                elif s[0] == "env":
                    text += ["ENV " + " ".join(f"{a}={json.dumps(str(b))}" for a, b in s[1])]
                    sh.append(dict(s[1]))
                elif s[0] == "dir":
                    text += [f"WORKDIR {s[1]}"]
                else:
                    with contextlib.suppress(FileExistsError):
                        os.link(f"{TOP}/blobs/{s[1]}", d / f"{s[1]}.tar")
                    text += [f"ADD {s[1]}.tar {s[2].rstrip('/')}/"]
                    sh.append(f"mkdir -p {s[2]!r} && tar xf {TOP}/blobs/{s[1]} -C {s[2]!r}")
            tail: collections.deque = collections.deque(maxlen=60)

            def go(cmd, **k) -> int:
                p = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace", **k)
                for l in p.stdout:
                    tail.append(l)
                    put(f, {"log": l.rstrip()[:400]})
                return p.wait()
            if self.bare:
                bad = 0
                for s in sh:
                    if isinstance(s, dict):
                        self.env |= {a: str(b) for a, b in s.items()}
                    elif not bad:
                        bad = go(["bash", "-c", s], env={**os.environ, **self.env}, cwd="/root")
                if not bad:
                    replace(Path(f"{TOP}/bare.json"), json.dumps({"id": m["id"], "env": self.env}).encode())
            else:
                (d / "Dockerfile").write_text("\n".join(text) + "\n")
                bad = go(["docker", "build", "-t", f"onvast:{m['id']}", str(d)], env={**os.environ, "DOCKER_BUILDKIT": "0"})
            if bad:
                return put(f, {"error": "".join(tail)[-3000:]})
            self.built.add(m["id"])
            put(f, {"ok": 1})

    def has(self, id: str) -> bool:
        if id not in self.built:
            if self.bare:
                note = Path(f"{TOP}/bare.json")
                if note.is_file() and (o := json.loads(note.read_text()))["id"] == id:
                    self.env = o["env"]
                    self.built.add(id)
            elif not subprocess.run(["docker", "image", "inspect", f"onvast:{id}"], capture_output=True).returncode:
                self.built.add(id)
        return id in self.built

    def vol(self, m: dict, f):
        root = Path("/vol", m["name"])
        root.mkdir(parents=True, exist_ok=True)
        if m["do"] in ("list", "diff"):
            out = {}
            for top in ([root / p for p in m.get("pick") or ()] or [root]) if m["do"] == "list" else []:
                if top.is_file():
                    s = top.stat()
                    out[str(top.relative_to(root))] = (s.st_size, int(s.st_mtime))
                for a, _, fs in os.walk(top):
                    for n in fs:
                        p = os.path.join(a, n)
                        with contextlib.suppress(OSError):
                            s = os.stat(p)
                            out[os.path.relpath(p, root)] = (s.st_size, int(s.st_mtime))
            for n, was in (m.get("files") or {}).items():
                try:
                    s = os.stat(root / n)
                    if (s.st_size, int(s.st_mtime)) != tuple(was):
                        out[n] = was
                except OSError:
                    out[n] = was
            return put(f, out if m["do"] == "list" else list(out))
        if m["do"] == "put":
            u = Unchunk(f)
            with tarfile.open(fileobj=io.BufferedReader(u, MB), mode="r|") as t:
                for i in t:
                    i.uid = i.gid = 0
                    i.uname = i.gname = ""
                    t.extract(i, root)
            u.drain()
            return put(f, "ok")
        if m["do"] == "get":
            try:
                with open(root / m["path"], "rb") as g:
                    while b := g.read(4 * MB):
                        put(f, b)
            except OSError:
                return put(f, {"error": "no such file"})
            return put(f, None)
        if m["do"] == "rm":
            p = root / m["path"]
            shutil.rmtree(p, ignore_errors=True) if p.is_dir() else p.unlink(missing_ok=True)
        return put(f, "ok")

    def queue(self, m: dict, s):
        k = m["id"], m["part"]
        with self.qc:
            if m["do"] == "put":
                self.queues[k].extend(m["vs"])
                self.qc.notify_all()
                return "ok"
            if m["do"] == "len":
                return len(self.queues[k])
            end = time.time() + m["wait"]
            while not self.queues[k] and (left := end - time.time()) > 0:
                self.qc.wait(min(left, 1))
                if not here(s):
                    return []
            return [self.queues[k].popleft()] if self.queues[k] else []

    def dict(self, m: dict):
        d = self.dicts[m["id"]]
        if m["do"] == "put":
            d[m["k"]] = m["v"]
            return "ok"
        if m["do"] == "has":
            return m["k"] in d
        v = d.pop(m["k"], None) if m["do"] == "pop" else d.get(m["k"])
        return [] if v is None else [v]

    def serve(self, s) -> None:
        f, counted = s.makefile("rwb", 1 << 16), False
        try:
            m = get(f)
            op = m.pop("op")
            if op == "hello":
                return put(f, {"idle": 0.0 if self.busy else time.time() - self.last, "busy": self.busy, "most": self.most, "cores": self.cores, "ram": self.ram, "containers": len(self.all), "waiting": len(self.line)})
            with self.c:
                self.busy, counted = self.busy + 1, True
            if op == "call":
                self.call(m, f, s)
            elif op == "warm":
                self.warm(m, f, s)
            elif op == "have":
                put(f, [i for i in m["ids"] if not os.path.exists(f"{TOP}/blobs/{i}")])
            elif op == "blob":
                part = f"{TOP}/blobs/.{uuid.uuid4().hex}"
                with open(part, "wb") as g:
                    while (b := get(f)) is not None:
                        g.write(b)
                os.replace(part, f"{TOP}/blobs/{os.path.basename(m['id'])}")
                put(f, "ok")
            elif op == "has":
                put(f, self.has(m["image"]))
            elif op == "image":
                self.image(m, f)
            elif op == "vol":
                self.vol(m, f)
            elif op == "queue":
                put(f, self.queue(m, s))
            elif op == "dict":
                put(f, self.dict(m))
        except (EOFError, OSError, ValueError):
            pass
        except Exception as e:  # noqa: BLE001
            traceback.print_exc()
            with contextlib.suppress(Exception):
                put(f, {"error": f"{type(e).__name__}: {e}"})
        finally:
            if counted:
                with self.c:
                    self.busy, self.last = self.busy - 1, time.time()
            with contextlib.suppress(OSError):
                f.close()
            s.close()

    def tidy(self) -> None:
        while True:
            time.sleep(1)
            with self.c:
                for x in [x for x in self.free if time.time() - x.since > max(1, x.spec["stay"])]:
                    self.free.remove(x)
                    self.drop(x)
            if not self.busy and time.time() - self.last > self.most:
                with contextlib.suppress(Exception):
                    api("DELETE", f"/instances/{os.environ['CONTAINER_ID']}/", {}, os.environ["CONTAINER_API_KEY"])
                time.sleep(30)


def here(s) -> bool:
    """Whether somebody still listens at the other end."""
    try:
        return s.recv(1, socket.MSG_PEEK | socket.MSG_DONTWAIT) != b""
    except BlockingIOError:
        return True
    except OSError:
        return False


def agent(mode: str, idle: str) -> None:
    os.umask(0o022)
    Path(f"{TOP}/pid").write_text(str(os.getpid()))
    a = Agent(mode == "bare", float(idle))
    os.makedirs(f"{TOP}/run", exist_ok=True)
    s = socket.socket(socket.AF_UNIX)
    for p in (f"{TOP}/run/agent.sock", f"{TOP}/agent.sock"):
        Path(p).unlink(missing_ok=True)
    s.bind(f"{TOP}/run/agent.sock")
    s.listen(1024)
    os.symlink(f"{TOP}/run/agent.sock", f"{TOP}/agent.sock")
    threading.Thread(target=a.tidy, daemon=True).start()
    while True:
        c, _ = s.accept()
        threading.Thread(target=a.serve, args=(c,), daemon=True).start()


# ---- the command line ----

def run_file(what: str, words: list[str]) -> None:
    file, _, name = what.partition("::")
    app = load(file)
    f = app.registered[name] if name else app.entry or next(iter(app.registered.values()))
    raw = f.raw if isinstance(f, Function) else f
    hints, args, k = {n: p for n, p in inspect.signature(raw).parameters.items()}, {}, 0
    while k < len(words):
        n, eq, v = words[k].removeprefix("--").partition("=")
        n = n.replace("-", "_")
        kind = str(hints[n].annotation) if n in hints else ""
        if n.startswith("no_") and n[3:] in hints:
            args[n[3:]] = False
        elif n not in hints:
            sys.exit(f"{raw.__name__} has no --{n}. It takes: " + " ".join("--" + x.replace("_", "-") for x in hints))
        elif "bool" in kind or isinstance(hints[n].default, bool):
            args[n] = v.lower() not in ("0", "false", "no") if eq else True
        else:
            if not eq:
                k += 1
                v = words[k]
            args[n] = int(v) if "int" in kind else float(v) if "float" in kind else v
        k += 1
    with enable_output(), app.run():
        r = f.remote(**args) if isinstance(f, Function) else f(**args)
    if isinstance(f, Function) and r is not None:
        print(r)


def main(a: list[str]) -> None:
    if a[:1] == ["agent"]:
        agent(a[1], a[2])
    elif a[:1] == ["runner"]:
        runner()
    elif a[:1] == ["watch"]:
        watch()
    elif a[:1] == ["idle"]:
        s = socket.socket(socket.AF_UNIX)
        s.connect(f"{TOP}/agent.sock")
        f = s.makefile("rwb")
        put(f, {"op": "hello"})
        r = get(f)
        print(r["idle"], r["most"])
    elif a[:1] == ["run"] and len(a) > 1:
        run_file(a[1], a[2:])
    elif a[:1] == ["deploy"] and len(a) > 1:
        load(a[1]).deploy()
    elif a[:1] == ["ps"]:
        print(f"credit {api('GET', '/users/current/').get('credit', 0):.2f} USD")
        for i in rented():
            line = f"{i['id']}  {i['label']}  {i.get('actual_status')}  {i['dph_total']:.2f} USD an hour  {(time.time() - i['start_date']) / 60 if i.get('start_date') else 0:.0f} min  {i.get('geolocation')}"
            with contextlib.suppress(Exception):
                h = Machine(i["id"], i["public_ipaddr"].strip(), int(i["ports"]["22/tcp"][0]["HostPort"])).one(op="hello")
                line += f"  {h['cores']} cores, {h['containers']} containers, {h['waiting']} calls wait, " + ("at work" if h["busy"] else f"idle for {h['idle']:.0f} of {h['most']:.0f} s")
            print(line)
    elif a[:1] == ["stop"]:
        for i in rented():
            give_back(i["id"])
    elif a[:1] == ["volume"] and len(a) > 3:
        v, p = Volume.from_name(a[2]), a[3]
        if a[1] == "ls":
            for e in v.listdir(p):
                print(f"{e.path}/" if e.folder else f"{e.path}  {e.size}")
        elif a[1] == "get":
            some = [e for e in v.listdir(p, recursive=True) if not e.folder]
            for e in some:  # a folder goes into LOCAL under its own name
                to = Path(a[4]) if [e.path] == [p.strip("/")] and not os.path.isdir(a[4]) else Path(a[4], os.path.relpath(e.path, os.path.dirname(p.strip("/")) or "."))
                to.parent.mkdir(parents=True, exist_ok=True)
                with open(to, "wb") as f:
                    f.writelines(v.read_file(e.path))
            if not some:
                sys.exit(f"nothing at {p}")
        elif a[1] == "rm":
            v.remove_file(p, recursive=True)
        elif a[1] == "put":
            with v.batch_upload() as b:
                (b.put_directory if os.path.isdir(a[4]) else b.put_file)(a[4], p)
    else:
        print(__doc__)


if __name__ == "__main__":
    sys.modules["onvast"] = sys.modules["__main__"]
    main(sys.argv[1:])
