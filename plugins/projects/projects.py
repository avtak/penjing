#!/usr/bin/env python3
"""penjing plugin: a read-only map of the projects under home and the environments they use, both ways
(contract: PLUGINS.md, "Care plugins").

  map   {"seconds", "projects": [{"path", "name", "modified", "remote", "envs": [{"kind", "label", "path", "bytes",
         "packages", "env"}]}], "environments": [{"id", "kind", "label", "path", "bytes", "modified", "used_by",
         "users", "default", "comes_back"}]}

  repos           {"repos": [{"path", "branch", "upstream", "ahead", "behind", "changed", "new", "conflicts", "remote", "host",
                   "web", "fetched", "error"}]}: the git state of each (repos.py)
  fetch [PATH...] {"fetched": [PATH], "failed": [{"path", "error"}]}: asks the servers what is new; all with a server
                   without a PATH. Changes no file, branch or commit of the user's

`map` reads files only (pyvenv.cfg, .nvmrc, rust-toolchain, environment.yml, compose files, kernel.json, shebang lines,
systemd units) and never runs, changes or deletes project code. The only programs it starts are `git` (newest commit,
remotes) and `du` under nice (sizes). Progress goes to stderr; a walk of the folders stops after WALK_SECONDS.

An environment with empty used_by and users means "no link found", NOT "unused": a link is left out when it cannot be
read from a file (a bare `python3` in a script, a conda venv, a shell alias), and projects deeper than 4 folders or in
hidden folders are not looked at. Only a map; nothing here may be taken as a reason to remove an environment.
PENJING_PROJECTS_ROOT points it at another home (tests).
"""
import glob, json, os, re, sys, time

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from care_common import run, emit, git  # noqa: E402
import repos  # noqa: E402  (beside this file)

HOME = os.path.realpath(os.environ.get("PENJING_PROJECTS_ROOT", os.path.expanduser("~")))
DEPTH = 4
WALK_SECONDS = 20
# As backup-check, plus caches that never hold a project of his own.
SKIP = {"node_modules", "target", ".cache", ".local", ".var", ".cargo", ".rustup", ".npm", ".mozilla", ".steam",
        ".git", "worktrees", "Trash", "__pycache__", "site-packages", "venv", ".venv", "snap"}
VENVS = (".venv", "venv", "env", ".env")
COMPOSE = ("docker-compose.yml", "docker-compose.yaml", "compose.yml", "compose.yaml")
TRIPLE = re.compile(r"-(x86_64|aarch64|i686|armv7)-.*$")


def log(msg):
    print(msg, file=sys.stderr, flush=True)


def read(path, limit=200_000):
    """Text of a file, or "" when it is missing or unreadable."""
    try:
        with open(path, encoding="utf-8", errors="replace") as f:
            return f.read(limit)
    except OSError:
        return ""


def real(path):
    return os.path.realpath(path)


def du(path):
    """Bytes under path (du under nice, links not followed, one file system), or None. A slow disk never blocks long."""
    r = run(["nice", "-n", "19", "du", "-sbx", "--", path], timeout=60)
    try:
        return int(r.stdout.split()[0])
    except (IndexError, ValueError):
        return None


def mtime(path):
    try:
        return int(os.stat(path).st_mtime)
    except OSError:
        return None


def minor(version):
    """'3.10.14' -> '3.10'; '18.20.4' -> '18'-style handled by callers."""
    m = re.match(r"(\d+)\.(\d+)", version or "")
    return f"{m.group(1)}.{m.group(2)}" if m else None


# ---- shared environments -------------------------------------------------------------------------------------

class Envs:
    """Every shared environment found, and how to find one from a version, a name or an executable."""

    def __init__(self):
        self.items = []          # env dicts, each with private keys _prefixes, _name, _version
        self.seen = set()

    def add(self, kind, source, name, version, path, comes_back, default=False, prefixes=None, label=None):
        key = real(path)
        if key in self.seen:
            return None
        self.seen.add(key)
        title = {"python": "Python", "node": "Node", "rust": "Rust", "conda": "Conda env"}[kind]
        env = {"id": f"{kind}:{source}:{name}", "kind": kind,
               "label": label or f"{title} {name} ({source})", "path": path, "bytes": None, "modified": mtime(path),
               "used_by": [], "users": [], "default": default, "comes_back": comes_back,
               "_prefixes": sorted({path, key, *(prefixes or [])}), "_name": name, "_version": version, "_source": source}
        self.items.append(env)
        return env

    def of_kind(self, kind):
        return [e for e in self.items if e["kind"] == kind]

    def by_prefix(self, exe):
        """The environment whose folder holds exe (the path as written, or resolved)."""
        for cand in {os.path.abspath(exe), real(exe)}:
            for e in self.items:
                if any(cand == p or cand.startswith(p.rstrip("/") + "/") for p in e["_prefixes"] if p not in ("/usr", "/")):
                    return e
        return None

    def python_by_version(self, want):
        """A .python-version value to an installed Python. Exact name first, then 3.11 -> highest 3.11.x; the order of
        the tools is pyenv, uv, system."""
        pys = self.of_kind("python")
        for e in pys:
            if e["_source"] == "pyenv" and e["_name"] == want:
                return e
        for source in ("pyenv", "uv", "system"):
            hits = [e for e in pys if e["_source"] == source and version_match(e["_version"], want)]
            if hits:
                return max(hits, key=lambda e: vkey(e["_version"]))
        return None

    def system_python(self, mm):
        return next((e for e in self.of_kind("python") if e["_source"] == "system" and minor(e["_version"]) == mm), None)

    def node_by_version(self, want):
        hits = [e for e in self.of_kind("node") if version_match(e["_version"], want)]
        return max(hits, key=lambda e: vkey(e["_version"])) if hits else None

    def rust_by_channel(self, channel):
        return next((e for e in self.of_kind("rust") if e["_name"] == channel), None)

    def conda_by_name(self, name):
        return next((e for e in self.of_kind("conda") if e["_name"] == name), None)


def vkey(v):
    return tuple(int(x) for x in re.findall(r"\d+", v or ""))


def version_match(have, want):
    """18 matches 18.20.4; 3.11 matches 3.11.9; 3.11.9 matches only itself."""
    want = (want or "").strip().lstrip("v")
    if not re.fullmatch(r"\d+(\.\d+)*", want):
        return False
    return have == want or have.startswith(want + ".")


def find_envs():
    envs = Envs()
    home = HOME
    pyenv_default = read(f"{home}/.pyenv/version").split()[:1]
    for p in sorted(glob.glob(f"{home}/.local/share/uv/python/*/")):
        p = p.rstrip("/")
        m = re.match(r"cpython-(\d+\.\d+\.\d+)", os.path.basename(real(p)))
        if m:
            envs.add("python", "uv", m.group(1), m.group(1), real(p), f"uv python install {m.group(1)}", prefixes=[p])
    for p in sorted(glob.glob(f"{home}/.pyenv/versions/*/")):
        p = p.rstrip("/")
        name = os.path.basename(p)
        is_v = bool(re.fullmatch(r"\d+(\.\d+)+", name))
        envs.add("python", "pyenv", name, name if is_v else "", p, f"pyenv install {name}" if is_v else None,
                 default=bool(pyenv_default) and pyenv_default[0] == name,
                 label=None if is_v else f"Python env {name} (pyenv)")
    default_py = real("/usr/bin/python3")
    for p in sorted(glob.glob("/usr/bin/python3.[0-9]*")):
        m = re.fullmatch(r"python(3\.\d+)", os.path.basename(p))
        if m:
            envs.add("python", "system", m.group(1), m.group(1), p, None, default=real(p) == default_py, prefixes=[real(p)])
    nvm_default = nvm_alias("default", home)
    for p in sorted(glob.glob(f"{home}/.nvm/versions/node/v*/")):
        p = p.rstrip("/")
        v = os.path.basename(p)[1:]
        envs.add("node", "nvm", v, v, p, f"nvm install {v}", default=bool(nvm_default) and version_match(v, nvm_default)
                 and v == max((os.path.basename(x)[1:] for x in glob.glob(f"{home}/.nvm/versions/node/v*")
                               if version_match(os.path.basename(x)[1:], nvm_default)), key=vkey))
    settings = read(f"{home}/.rustup/settings.toml")
    m = re.search(r'^default_toolchain\s*=\s*"([^"]+)"', settings, re.M)
    rust_default = TRIPLE.sub("", m.group(1)) if m else None
    for p in sorted(glob.glob(f"{home}/.rustup/toolchains/*/")):
        p = p.rstrip("/")
        name = TRIPLE.sub("", os.path.basename(p))
        envs.add("rust", "rustup", name, name, p, f"rustup toolchain install {name}", default=name == rust_default)
    conda = glob.glob(f"{home}/miniconda3/envs/*/") + glob.glob(f"{home}/anaconda3/envs/*/") + glob.glob(f"{home}/.conda/envs/*/")
    for line in read(f"{home}/.conda/environments.txt").splitlines():
        if line.strip().startswith("/") and os.path.isdir(line.strip()) and "/envs/" in line:
            conda.append(line.strip())
    for p in sorted(conda):
        p = p.rstrip("/")
        envs.add("conda", "conda", os.path.basename(p), "", p, None)
    return envs


def nvm_alias(name, home, hops=3):
    """What an nvm alias points to (18, v18.20.4), following alias names; None when it is not a version (lts/*, node)."""
    val = read(f"{home}/.nvm/alias/{name}").strip()
    while val and hops and not re.fullmatch(r"v?\d+(\.\d+)*", val):
        val = read(f"{home}/.nvm/alias/{val}").strip()
        hops -= 1
    return val.lstrip("v") if re.fullmatch(r"v?\d+(\.\d+)*", val) else None


# ---- venvs -----------------------------------------------------------------------------------------------------

def parse_cfg(path):
    """pyvenv.cfg as a dict (key = value lines)."""
    cfg = {}
    for line in read(path).splitlines():
        k, sep, v = line.partition("=")
        if sep:
            cfg[k.strip()] = v.strip()
    return cfg


def venv_base(envs, venv_dir):
    """The shared Python a venv was built from, by the `home` it names, or by version for the system Python. The venv's
    own python is a link to it. None when that cannot be read (a conda base, a Python no longer there)."""
    cfg = parse_cfg(os.path.join(venv_dir, "pyvenv.cfg"))
    home = cfg.get("home")
    if not home:
        return None, cfg
    hit = envs.by_prefix(os.path.join(home, "python"))
    if hit and hit["kind"] == "python":
        return hit, cfg
    if real(home) in ("/usr/bin", "/bin"):
        mm = minor(cfg.get("version_info") or cfg.get("version"))
        return (envs.system_python(mm) if mm else None), cfg
    return None, cfg


def count_dist_info(venv_dir):
    n = 0
    for sp in glob.glob(os.path.join(venv_dir, "lib", "python*", "site-packages")):
        try:
            n += sum(1 for e in os.listdir(sp) if e.endswith(".dist-info"))
        except OSError:
            pass
    return n


def count_node_modules(path):
    """Top-level packages in node_modules (scoped ones counted inside their @scope)."""
    n = 0
    try:
        for e in os.listdir(path):
            if e.startswith("."):
                continue
            if e.startswith("@"):
                n += len(os.listdir(os.path.join(path, e)))
            else:
                n += 1
    except OSError:
        return None
    return n


# ---- projects --------------------------------------------------------------------------------------------------

def find_projects(deadline):
    """Git checkouts (a .git folder) under home, DEPTH folders deep, hidden folders and links not followed."""
    found = []
    for root, dirs, _ in os.walk(HOME):
        if time.time() > deadline:
            log(f"Stopped looking for projects after {WALK_SECONDS} s; the list may be incomplete.")
            break
        depth = root[len(HOME):].count(os.sep)
        if ".git" in dirs:
            found.append(root)
        dirs[:] = [d for d in dirs if not d.startswith(".") and d not in SKIP and depth < DEPTH
                   and not os.path.islink(os.path.join(root, d))]
    return sorted(found)


def project_times(repo):
    """(newest commit time or folder mtime, has a remote). An empty repository has no commit; use the folder."""
    r = git(repo, "log", "-1", "--format=%ct", timeout=10)
    t = int(r.stdout.strip()) if r.returncode == 0 and r.stdout.strip().isdigit() else (mtime(repo) or 0)
    remote = bool(git(repo, "remote", timeout=10).stdout.strip())
    return t, remote


def entry(kind, label, path=None, bytes_=None, packages=None, env=None):
    return {"kind": kind, "label": label, "path": path, "bytes": bytes_, "packages": packages, "env": env["id"] if env else None}


def first_line(text):
    return next((ln.strip() for ln in text.splitlines() if ln.strip() and not ln.lstrip().startswith("#")), "")


def tool_versions(repo):
    """.tool-versions (asdf/mise): {tool: first version}."""
    out = {}
    for ln in read(os.path.join(repo, ".tool-versions")).splitlines():
        parts = ln.split("#")[0].split()
        if len(parts) >= 2:
            out[parts[0]] = parts[1]
    return out


def python_entries(repo, envs, tv):
    out = []
    for name in VENVS:
        d = os.path.join(repo, name)
        if os.path.isfile(os.path.join(d, "pyvenv.cfg")):
            base, cfg = venv_base(envs, d)
            v = minor(cfg.get("version_info") or cfg.get("version") or (base or {}).get("_version", ""))
            title = f"Python {v} venv ({name})" if v else f"Python venv ({name})"
            out.append((entry("venv", title, d, du(d), count_dist_info(d), base), base))
    want, src = first_line(read(os.path.join(repo, ".python-version"))), ".python-version"
    if not want and tv.get("python"):
        want, src = tv["python"], ".tool-versions"
    if want:
        hit = envs.python_by_version(want)
        out.append((entry("python", f"Python {want} ({src})", env=hit), hit))
    elif not out:
        m = re.search(r'^requires-python\s*=\s*["\']([^"\']+)', read(os.path.join(repo, "pyproject.toml")), re.M)
        if m:
            out.append((entry("python", f"Python {m.group(1)} (pyproject.toml, hint)"), None))
    return out


def node_entries(repo, envs, tv):
    want, src = None, None
    for f in (".nvmrc", ".node-version"):
        t = first_line(read(os.path.join(repo, f)))
        if t:
            want, src = t.lstrip("v"), f
            break
    if not want and tv.get("nodejs"):
        want, src = tv["nodejs"].lstrip("v"), ".tool-versions"
    nm = os.path.join(repo, "node_modules")
    has_nm = os.path.isdir(nm)
    if not want and not has_nm:
        return []
    hit = envs.node_by_version(want) if want else None
    label = f"Node {want} ({src})" if want else "Node packages (node_modules)"
    return [(entry("node", label, nm if has_nm else None, du(nm) if has_nm else None,
                   count_node_modules(nm) if has_nm else None, hit), hit)]


def rust_entries(repo, envs, tv):
    channel, src = None, None
    for f in ("rust-toolchain.toml", "rust-toolchain"):
        text = read(os.path.join(repo, f))
        if text:
            m = re.search(r'^\s*channel\s*=\s*["\']([^"\']+)', text, re.M)
            channel, src = (m.group(1) if m else first_line(text).strip("\"'")), f
            break
    if not channel and tv.get("rust"):
        channel, src = tv["rust"], ".tool-versions"
    tgt = os.path.join(repo, "target")
    has_t = os.path.isdir(tgt) and os.path.isfile(os.path.join(repo, "Cargo.toml"))
    if not channel and not has_t:
        return []
    hit = envs.rust_by_channel(TRIPLE.sub("", channel)) if channel else None
    label = f"Rust {channel} ({src})" if channel else "Rust build output (target)"
    return [(entry("rust", label, tgt if has_t else None, du(tgt) if has_t else None, None, hit), hit)]


def conda_entries(repo, envs):
    for f in ("environment.yml", "environment.yaml"):
        m = re.search(r"^name:\s*['\"]?([^\s'\"#]+)", read(os.path.join(repo, f)), re.M)
        if m:
            hit = envs.conda_by_name(m.group(1))
            return [(entry("conda", f"Conda env {m.group(1)} ({f})", env=hit), hit)]
    return []


def compose_entries(repo):
    for f in COMPOSE:
        text = read(os.path.join(repo, f))
        if text:
            images = []
            for m in re.finditer(r"^\s*image:\s*[\"']?([^\s\"'#]+)", text, re.M):
                if m.group(1) not in images:
                    images.append(m.group(1))
            if images:
                return [(entry("compose", "Images: " + ", ".join(images)), None)]
    return []


def java_entries(repo, tv):
    out = []
    m = re.search(r"gradle-([\d.]+)", read(os.path.join(repo, "gradle/wrapper/gradle-wrapper.properties")))
    if m:
        out.append((entry("gradle", f"Gradle {m.group(1)} (gradle-wrapper.properties)"), None))
    v, src = first_line(read(os.path.join(repo, ".java-version"))), ".java-version"
    if not v:
        m = re.search(r"^java=(\S+)", read(os.path.join(repo, ".sdkmanrc")), re.M)
        v, src = (m.group(1), ".sdkmanrc") if m else (tv.get("java"), ".tool-versions")
    if v:
        out.append((entry("java", f"Java {v} ({src})"), None))
    return out


def map_project(repo, envs):
    tv = tool_versions(repo)
    pairs = (python_entries(repo, envs, tv) + node_entries(repo, envs, tv) + rust_entries(repo, envs, tv)
             + conda_entries(repo, envs) + compose_entries(repo) + java_entries(repo, tv))
    for _, hit in pairs:
        if hit and repo not in hit["used_by"]:
            hit["used_by"].append(repo)
    modified, remote = project_times(repo)
    return {"path": repo, "name": os.path.basename(repo), "modified": modified, "remote": remote,
            "envs": [e for e, _ in pairs]}


# ---- users that are not projects ---------------------------------------------------------------------------------

def env_for_exe(envs, exe):
    """The shared environment an interpreter belongs to: it lies inside one, or it is a venv's python (read its base from
    pyvenv.cfg). A bare name (python3) is left out: which one it is depends on a PATH that is not known here."""
    if not exe.startswith("/"):
        return None
    hit = envs.by_prefix(exe)
    if hit:
        return hit
    for cand in {os.path.abspath(exe), real(exe)}:
        folder = os.path.dirname(os.path.dirname(cand))
        if os.path.isfile(os.path.join(folder, "pyvenv.cfg")):
            return venv_base(envs, folder)[0]
    if re.fullmatch(r"/usr/bin/python3(\.\d+)?", exe) or re.fullmatch(r"/usr/bin/python3(\.\d+)?", real(exe)):
        return envs.system_python(minor(os.path.basename(real(exe)).replace("python", "")))
    return None


def add_user(env, text):
    if env and text not in env["users"]:
        env["users"].append(text)


def jupyter_users(envs):
    for k in sorted(glob.glob(f"{HOME}/.local/share/jupyter/kernels/*/kernel.json")):
        try:
            argv = json.loads(read(k)).get("argv") or []
        except ValueError:
            continue
        if argv:
            add_user(env_for_exe(envs, argv[0]), f"Jupyter kernel {os.path.basename(os.path.dirname(k))}")


def script_users(envs):
    for p in sorted(glob.glob(f"{HOME}/.local/bin/*")):
        if not os.path.isfile(p):
            continue
        try:
            with open(p, "rb") as f:
                head = f.readline(300)
        except OSError:
            continue
        line = head.decode("utf-8", "replace").strip()
        if line.startswith("#!"):
            parts = line[2:].split()
            if parts and parts[0] != "/usr/bin/env":
                add_user(env_for_exe(envs, parts[0]), "~" + p[len(HOME):])


def unit_users(envs):
    for u in sorted(glob.glob(f"{HOME}/.config/systemd/user/*.service")):
        m = re.search(r"^ExecStart=[-@+!:]*(\S+)", read(u), re.M)
        if m:
            add_user(env_for_exe(envs, m.group(1)), f"systemd user unit {os.path.basename(u)[:-8]}")


# ---- main ------------------------------------------------------------------------------------------------------

def map_all():
    start = time.time()
    envs = find_envs()
    log(f"{len(envs.items)} shared environments found")
    repos = find_projects(start + WALK_SECONDS)
    log(f"{len(repos)} projects found")
    projects = []
    for i, repo in enumerate(repos, 1):
        projects.append(map_project(repo, envs))
        if i % 10 == 0:
            log(f"{i} of {len(repos)} projects read")
    jupyter_users(envs)
    script_users(envs)
    unit_users(envs)
    for e in envs.items:
        e["bytes"] = du(e["path"]) if e["_source"] != "system" else None
    out_envs = [{k: v for k, v in e.items() if not k.startswith("_")} for e in envs.items]
    projects.sort(key=lambda p: -p["modified"])
    emit({"seconds": round(time.time() - start, 1), "projects": projects, "environments": out_envs})


if __name__ == "__main__":
    sub = sys.argv[1] if len(sys.argv) > 1 else ""
    if sub == "map":
        map_all()
    elif sub == "repos":
        emit(repos.look_all(find_projects(time.time() + WALK_SECONDS)))
    elif sub == "fetch":
        known = find_projects(time.time() + WALK_SECONDS)
        asked = [real(p) for p in sys.argv[2:]]
        strange = [p for p in asked if p not in known]
        if strange:
            print(f"projects plugin: not a project of yours: {strange[0]}", file=sys.stderr)
            sys.exit(2)
        emit(repos.fetch_all(asked or [p for p in known if git(p, "remote", timeout=10).stdout.strip()]))
    else:
        print(f"projects plugin: unknown subcommand {sub}", file=sys.stderr)
        sys.exit(2)
