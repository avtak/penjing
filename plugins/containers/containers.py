#!/usr/bin/env python3
"""Containers and images that take space: rootless podman, and docker when this user may use a local daemon (the
same logic for both; podman-docker, the `docker` that is podman, is not counted twice). A tool that talks to another
machine (podman's remote service, a docker context or DOCKER_HOST that is not a local socket) is not looked at.
Docker's daemon is shared by every user of the computer, so none of its items is ticked.

Items:
- untagged images that once had a name: older versions a newer build or pull of the same name replaced (podman
  keeps each image's name history), with the unnamed build steps only they use. One item per tool, ticked (podman),
  when a registry can give them again (a name that is not localhost/, and a digest from a pull). Replaced images
  built here cannot be had again: their own item, unticked, marked for good.
- untagged images that never had a name: build steps, or the result of `commit`, `load` or `import` without a name,
  which may be the only copy of a container's state. One item per tool, unticked, marked for good.
  Both remove exactly the images listed, by ID, leaves first (`rmi`, never --force, never `image prune`, which would
  also take images that turned untagged after the list): the unnamed parents whose every child goes too are part of
  the list; an image a container uses (running or stopped, podman's build containers too) never is.
- stopped containers (exited, created, dead), one item each. `rm` is for good: whatever was written inside goes with
  it. So an item is ticked only when nothing was written inside (the size is known and 0), its image can be pulled
  again (a registry name and a digest from a pull, not built here), it has no volume (an anonymous volume, as
  databases have, is left with nothing pointing to it) and no systemd unit, compose project, devcontainer or kind
  label says it is part of something. Any written byte, an unknown size, or an image that cannot be pulled again:
  unticked and marked for good. Containers of a pod, toolbox and distrobox containers (someone's working environment), and
  anything running or paused are not listed. `rm` without --force (a container that runs by then is refused) and
  without --volumes. The item id changes when the container moves between ticked and unticked, so a container that
  wrote data after the list is refused rather than removed.
- tagged images no container refers to and no image is built on, one item each, unticked: "can be pulled again from
  <registry>", or, built here (localhost/), "rebuilding may be slow" and marked for good. `rmi` by name, each name
  checked to still point at the image, never --force.
  Those that free nothing alone (every layer shared with another image) are one item, "images that share their
  layers", sized by what removing them all frees; cleaning it measures again and removes each as above.
Never volumes, never `system prune`. `clean` judges everything again right before acting (without the slow sizes),
and checks afterwards with `image exists` / `container exists`: an item counts as cleaned only when what it named is
gone; a tool that cannot say is a failure, not a success.

Sizes: images share layers, so an image's own size counts layers other images use too. What an item frees is the
size of the layers only its images use: for podman's overlay storage from the layer sizes podman records
(overlay-layers/layers.json, read only) and the layers `image inspect` names; otherwise `system df -v`'s UNIQUE SIZE.
The detail says "up to" the full size, which more goes once the other images on the same layers go too.

clean --dry-run   {"items": [...]}       clean [ID...]   {"cleaned": [...], "failed": [...]}"""
import datetime, hashlib, json, os, re, shutil, subprocess, sys

STOPPED = {"exited", "created", "configured", "stopped", "dead"}
ENV = dict(os.environ, LC_ALL="C")


def human(n):
    if n is None:
        return "?"
    for unit in ("B", "KB", "MB", "GB", "TB"):  # as the engine shows sizes: steps of 1024 from 1000 on
        if n < 1000 or unit == "TB":
            return f"{n:.0f} {unit}" if unit == "B" else f"{n:.1f} {unit}"
        n /= 1024


def when_unix(stamp):
    """Unix seconds from an RFC 3339 time as podman and docker print it; None when it cannot be read."""
    m = re.match(r"(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d)(?:\.\d+)?(Z|[+-]\d\d:\d\d)?", stamp or "")
    if not m or stamp.startswith("0001-"):
        return None
    try:
        return int(datetime.datetime.fromisoformat(m.group(1) + (m.group(2) or "Z").replace("Z", "+00:00")).timestamp())
    except ValueError:
        return None


def ago(stamp):
    """'3 days ago' from an RFC 3339 time as podman and docker print it; None when it cannot be read."""
    if not stamp or stamp.startswith("0001-"):
        return None
    m = re.match(r"(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d)(?:\.\d+)?(Z|[+-]\d\d:\d\d)?", stamp)
    if not m:
        return None
    t = datetime.datetime.fromisoformat(m.group(1) + (m.group(2) or "Z").replace("Z", "+00:00"))
    age = datetime.datetime.now(datetime.timezone.utc) - t
    days = age.days
    if days < 1:
        hours = age.seconds // 3600
        return "within the hour" if hours < 1 else f"{hours} hour{'s' if hours != 1 else ''} ago"
    if days < 60:
        return f"{days} day{'s' if days != 1 else ''} ago"
    return f"{days // 30} months ago"


def short(i):
    return i.removeprefix("sha256:")[:12]


def full(i):
    return i.removeprefix("sha256:")


class Tool:
    def __init__(self, cmd, shared=False):
        self.cmd = cmd
        self.shared = shared  # docker: one daemon for every user of the computer

    def run(self, *args, timeout=120):
        try:
            return subprocess.run([self.cmd, *args], capture_output=True, text=True, stdin=subprocess.DEVNULL,
                                  timeout=timeout, env=ENV)
        except (subprocess.TimeoutExpired, OSError) as e:
            return subprocess.CompletedProcess(args, 124, "", f"{self.cmd} {args[0]} did not answer: {e}")

    def json(self, *args):
        r = self.run(*args)
        if r.returncode != 0:
            raise RuntimeError(r.stderr.strip() or f"{self.cmd} {' '.join(args)} failed")
        return json.loads(r.stdout or "[]") or []

    def exists(self, kind, ref):
        """True, False, or None when the tool cannot say (locked, broken, timed out)."""
        if self.cmd == "podman":
            r = self.run(kind, "exists", ref)
            return {0: True, 1: False}.get(r.returncode)
        r = self.run(kind, "inspect", "--format", "{{.Id}}", ref)
        if r.returncode == 0:
            return True
        return False if "no such" in r.stderr.lower() else None

    def image_id(self, ref):
        """(exists: True/False/None, full id)."""
        r = self.run("image", "inspect", "--format", "{{.Id}}", ref)
        if r.returncode == 0:
            return True, full(r.stdout.strip())
        return self.exists("image", ref), ""

    def inspect(self, kind, ids, *extra):
        """inspect in batches; one that vanished meanwhile is left out, a tool that fails otherwise raises."""
        out = []
        ids = list(dict.fromkeys(ids))
        for k in range(0, len(ids), 100):
            batch = ids[k:k + 100]
            try:
                out += self.json(kind, "inspect", *extra, *batch)
            except (RuntimeError, ValueError):
                for i in batch:
                    try:
                        out += self.json(kind, "inspect", *extra, i)
                    except (RuntimeError, ValueError):
                        if self.exists(kind, i) is not False:
                            raise
        return out


def local_docker(t):
    """True when docker talks to a daemon on this computer through a unix socket."""
    host = os.environ.get("DOCKER_HOST", "")
    if host and not host.startswith("unix://"):
        return False
    if not host:
        r = t.run("context", "inspect", "--format", "{{.Endpoints.docker.Host}}", timeout=20)
        if r.returncode != 0 or not r.stdout.strip().startswith("unix://"):
            return False
    return True


def tools():
    found = []
    if shutil.which("podman"):
        t = Tool("podman")
        r = t.run("info", "--format", "{{.Host.ServiceIsRemote}}", timeout=60)
        if r.returncode == 0 and r.stdout.strip() == "false":
            found.append(t)
        else:
            print("containers: podman talks to another machine or did not answer: not looked at", file=sys.stderr)
    if shutil.which("docker"):
        t = Tool("docker", shared=True)
        v = t.run("--version", timeout=20)
        # podman-docker's docker is podman under another name: its images are podman's, listed once.
        if v.returncode == 0 and "podman" not in v.stdout.lower():
            if not local_docker(t):
                print("containers: docker talks to another machine: not looked at", file=sys.stderr)
            elif t.run("version", "--format", "{{.Server.Version}}", timeout=20).returncode == 0:
                found.append(t)
            else:
                print("containers: docker is installed but this user cannot reach its daemon: not looked at", file=sys.stderr)
    return found


UNITS = {"B": 1, "KB": 1e3, "MB": 1e6, "GB": 1e9, "TB": 1e12, "KIB": 1024, "MIB": 1024**2, "GIB": 1024**3, "TIB": 1024**4}


def parse_size(text):
    m = re.fullmatch(r"([\d.]+)\s*([kKMGT]?i?B)", text.strip())
    return int(float(m.group(1)) * UNITS[m.group(2).upper()]) if m else None


def unique_sizes(tool):
    """{short id: bytes only this image holds} from `system df -v`'s image table, by its header's columns."""
    r = tool.run("system", "df", "-v", timeout=300)
    if r.returncode != 0:
        return {}
    out, cols = {}, None
    for line in r.stdout.splitlines():
        if line.startswith("REPOSITORY") and "UNIQUE SIZE" in line:
            cols = {h: line.index(h) for h in ("IMAGE ID", "SHARED SIZE", "UNIQUE SIZE", "CONTAINERS")}
            continue
        if cols is None:
            continue
        if not line.strip() or line.endswith("space usage:"):
            break
        iid = line[cols["IMAGE ID"]:].split()[0] if len(line) > cols["IMAGE ID"] else ""
        size = parse_size(line[cols["UNIQUE SIZE"]:cols["CONTAINERS"]])
        if re.fullmatch(r"[0-9a-f]{12}", iid) and size is not None:
            out[iid] = size
    return out


def layer_sizes(tool):
    """{layer id: bytes} from podman's overlay storage, or None (docker, another storage driver, unreadable)."""
    if tool.cmd != "podman":
        return None
    r = tool.run("info", "--format", "{{.Store.GraphRoot}}|{{.Store.GraphDriverName}}")
    root, _, driver = r.stdout.strip().partition("|")
    if r.returncode != 0 or driver != "overlay" or not root:
        return None
    sizes = {}
    for name in ("layers.json", "volatile-layers.json"):
        try:
            with open(os.path.join(root, "overlay-layers", name)) as f:
                for layer in json.load(f):
                    if isinstance(layer.get("diff-size"), int):
                        sizes[layer["id"]] = layer["diff-size"]
        except FileNotFoundError:
            continue
        except (OSError, ValueError, TypeError, AttributeError, KeyError):
            return None
    return sizes


def image_layers(img):
    """The overlay layer ids an image is made of, from `image inspect`'s UpperDir and LowerDir."""
    data = (img.get("GraphDriver") or {}).get("Data") or {}
    text = f"{data.get('UpperDir') or ''}:{data.get('LowerDir') or ''}"
    return set(re.findall(r"/overlay/([0-9a-f]{64})/diff", text))


def registry(tag, tool):
    """The registry a name pulls from: its first part when that is a host, else Docker Hub."""
    first = tag.split("/", 1)[0]
    if "/" in tag and ("." in first or ":" in first or first == "localhost"):
        return first
    return "docker.io"


def real_names(img):
    """The names an image once had, without the temporary <64 hex>-tmp names podman gives build steps and commits."""
    return [n for n in img.get("NamesHistory") or [] if not re.search(r"(^|/)[0-9a-f]{64}-tmp(:[^/]*)?$", n)]


HOME = os.path.expanduser("~")


def tilde(p):
    return "~" + p[len(HOME):] if p == HOME or p.startswith(HOME + "/") else p


def base_names(tags):
    """Image names as a person says them: localhost/uniagent:6961fae and :f9685e9 are both "uniagent"."""
    n = list(dict.fromkeys(x.rsplit("/", 1)[-1].split(":", 1)[0] for x in tags))
    return ", ".join(n[:3]) + (f" and {len(n) - 3} more" if len(n) > 3 else "")


def own_folders(c, labels):
    """The folders under home a container was made from or could reach: the nearest Penjing gets to "your project"."""
    made = labels.get("com.docker.compose.project.working_dir") or labels.get("devcontainer.local_folder")
    paths = [made] if made else [m.get("Source") or "" for m in c.get("Mounts") or [] if (m.get("Type") or "").lower() == "bind"]
    return list(dict.fromkeys(tilde(p) for p in paths if p.startswith(HOME + "/")))


_projects = None


def project_of(tags):
    """A git project under home (3 folders deep) with the same name as an image: a guess, and said as one."""
    global _projects
    if _projects is None:
        _projects = {}
        for root, dirs, _files in os.walk(HOME):
            if os.path.exists(os.path.join(root, ".git")) and root != HOME:
                _projects.setdefault(os.path.basename(root).lower(), root)
                dirs[:] = []
            elif root[len(HOME):].count(os.sep) >= 2:
                dirs[:] = []
            else:
                dirs[:] = [d for d in dirs if not d.startswith(".") and d != "node_modules"]
    for x in tags:
        hit = _projects.get(x.rsplit("/", 1)[-1].split(":", 1)[0].lower())
        if hit:
            return tilde(hit)
    return None


_scripts = None


def commands():
    """[(name to show, text)] of the user's own small files that may start an image: scripts in ~/.local/bin and ~/bin,
    the shell's start files, systemd user units and podman's Quadlet files. Read only, and only those that name podman,
    docker or an Image=."""
    global _scripts
    if _scripts is None:
        _scripts = []
        paths = [os.path.join(HOME, f) for f in (".bashrc", ".bash_aliases", ".bash_profile", ".profile", ".zshrc", ".config/fish/config.fish")]
        for d in (".local/bin", "bin", ".bashrc.d", ".config/systemd/user", ".config/containers/systemd"):
            try:
                paths += sorted(e.path for e in os.scandir(os.path.join(HOME, d)))
            except OSError:
                pass
        for p in paths:
            try:
                if not os.path.isfile(p) or os.path.getsize(p) > 256 * 1024:
                    continue
                with open(p, "rb") as f:
                    b = f.read()
            except OSError:
                continue
            if b"\0" not in b and re.search(rb"podman|docker|^Image=", b, re.M):
                _scripts.append((tilde(p), b.decode("utf-8", "replace")))
    return _scripts


def started_by(tags):
    """The files of commands() that name one of these tags: with its tag, or without one when it is "latest". No
    container is there between two runs of `podman run --rm`, so only the command tells that the image is in use
    (localhost/divan-tex, which ~/.local/bin/lualatex runs, was shown as "nothing uses it now", 19.12.2026)."""
    out = []
    for tag in tags:
        name, _, ver = tag.rpartition(":")
        if not name or "/" in ver:
            name, ver = tag, "latest"
        for pre in ("localhost/", "docker.io/library/", "docker.io/"):
            if name.startswith(pre):
                name, opt = name[len(pre):], f"(?:{re.escape(pre)})?"
                break
        else:
            opt = ""
        end = f":{re.escape(ver)}" + (r"|(?!:)" if ver == "latest" else "")
        rx = re.compile(rf"(?<![\w./-]){opt}{re.escape(name)}(?:{end})(?![\w/-]|\.\w)")
        out += [p for p, text in commands() if p not in out and rx.search(text)]
    return out


def tags_of(img):
    return [x for x in img.get("RepoTags") or [] if not x.endswith("<none>:<none>") and x != "<none>"]


def built_here(img):
    """True when a registry cannot give the image again: no registry name (a name that is not localhost/ and one it
    had, or has), or no digest from a pull. Rebuilding, or never having it, is then the only way back."""
    if img is None:
        return True
    names = tags_of(img) + real_names(img)
    # podman and buildah label what they build, and give it one digest under its name, pushed or not. A pulled image
    # has two (the list's and its own). One that cannot be told apart counts as built here: nothing lost by that.
    labels = img.get("Labels") or (img.get("Config") or {}).get("Labels") or {}
    if "io.buildah.version" in labels and len(img.get("RepoDigests") or []) < 2:
        return True
    return not names or any(x.startswith("localhost/") for x in names) or not img.get("RepoDigests")


def survey(tool, sizes=True):
    """{item id: item, with the private keys "_kind" and what acting needs}. Raises when the tool does not answer.
    sizes=False (for clean) skips `system df -v` and the layer sizes, the slow part."""
    items = {}
    t = tool.cmd
    T = t.capitalize()
    ids = tool.run("ps", "-a", "-q", "--no-trunc")
    if ids.returncode != 0:
        raise RuntimeError(ids.stderr.strip() or f"{t} ps failed")
    containers = tool.inspect("container", ids.stdout.split(), "--size")
    used = {full(c.get("Image") or "") for c in containers}
    if t == "podman":
        # Build containers (buildah, podman build) are not in `ps -a`, and hold their image as much as any other.
        used |= {full(c.get("ImageID") or "") for c in tool.json("ps", "-a", "--external", "--format", "json")}
    r = tool.run("images", "-a", "-q", "--no-trunc")
    if r.returncode != 0:
        raise RuntimeError(r.stderr.strip() or f"{t} images failed")
    images = {full(i["Id"]): i for i in tool.inspect("image", r.stdout.split())}
    children = {}
    for i, img in images.items():
        if img.get("Parent"):
            children.setdefault(full(img["Parent"]), set()).add(i)
    r = tool.run("images", "-a", "-q", "--no-trunc", "--filter", "dangling=true")
    if r.returncode != 0:
        raise RuntimeError(r.stderr.strip() or f"{t} images failed")
    dangling = {full(x) for x in r.stdout.split()}
    unique = unique_sizes(tool) if sizes else {}
    lsizes = layer_sizes(tool) if sizes else None
    layers = {i: image_layers(img) for i, img in images.items()} if lsizes is not None else {}

    def frees(group):
        """Bytes removing all of group frees: the layers no other image uses. None when unknown."""
        group = set(group)
        if lsizes is not None and all(layers.get(i) for i in group):
            mine = set().union(*(layers[i] for i in group))
            others = set().union(*(l for i, l in layers.items() if i not in group))
            if all(l in lsizes for l in mine - others):
                return sum(lsizes[l] for l in mine - others)
        if len(group) == 1:
            return unique.get(next(iter(group))[:12])
        found = [unique.get(i[:12]) for i in group]
        return None if None in found else sum(found)  # a lower bound: layers shared only among them are left out

    # Untagged images no container uses, and their unnamed parents whose every child goes too: what removing them
    # by ID, leaves first, takes. Split by whether the leaf once had a name.
    untagged = {i for i, img in images.items() if not tags_of(img)} - used
    gone = {i for i in dangling if i in untagged}
    # "old": replaced, and a registry can give it again. "local": replaced, built here: gone for good. "unnamed".
    group = {i: (("local" if built_here(images[i]) else "old") if real_names(images[i]) else "unnamed") for i in gone}
    grew = True
    while grew:
        grew = False
        for i in sorted(untagged - gone):
            kids = children.get(i, set())
            if kids and kids <= gone:
                gone.add(i)
                kinds = {group[k] for k in kids}
                group[i] = "old" if kinds == {"old"} else "local" if kinds <= {"old", "local"} else "unnamed"
                grew = True
    for kind in ("old", "local", "unnamed"):
        ids_ = sorted(i for i in gone if group[i] == kind)
        if not ids_:
            continue
        known = frees(ids_)
        full_size = max(images[i].get("Size") or 0 for i in ids_)
        n = len(ids_)
        # The ID names the members too: a set that changed since the list was shown gets a new ID, so a clean by the old
        # one refuses instead of removing images the user never saw.
        stem = {"old": "untagged", "local": "replaced-local", "unnamed": "unnamed"}[kind]
        bid = f"{t}-{stem}-" + hashlib.sha256("\0".join(ids_).encode()).hexdigest()[:12]
        names = sorted({real_names(images[i])[0] for i in ids_ if real_names(images[i])})
        size = (f"Frees about {human(known)}; layers they share with other images stay. " if known is not None
                else f"Up to {human(full_size)} or more; layers they share with other images stay. ")
        how = (f"`{t} rmi` removes exactly these, by ID, never one a container uses; a later build that needs one "
               f"makes it again, slower once. Tagged images and volumes stay.")
        made = [t_ for t_ in (when_unix(images[i].get("Created")) for i in ids_) if t_]
        mod = {"modified": max(made)} if made else {}
        if kind == "old":
            shown = ", ".join(names[:3]) + (f" and {len(names) - 3} more" if len(names) > 3 else "")
            items[bid] = {
                "id": bid, "name": f"Old {t} images ({n})", "bytes": known,
                "detail": (f"{n} image{'s' if n > 1 else ''} without a name any more: older versions of {shown} that a "
                           f"newer build or pull of the same name replaced, and the unnamed build steps only they use. "
                           f"No container uses them. {size}{how}"),
                "root": False, "permanent": False, "default": not tool.shared,
                "summary": "Older versions of images that a newer build replaced", **mod,
                "advice": "Clean it. Nothing uses them.", "from": f"Older versions of {base_names(names)}.",
                "lose": "Only old versions that nothing uses.", "back": "Download them again, if they are still offered.",
                "_kind": "untagged", "_group": "old"}
        elif kind == "local":
            shown = ", ".join(names[:3]) + (f" and {len(names) - 3} more" if len(names) > 3 else "")
            items[bid] = {
                "id": bid, "name": f"Replaced {t} images built here ({n})",
                "bytes": known,
                "detail": (f"{n} image{'s' if n > 1 else ''} built on this computer, or never pulled from a registry, "
                           f"that a newer build of the same name replaced: older versions of {shown}, and the unnamed "
                           f"build steps only they use. No container uses them. No registry can give them again, and "
                           f"rebuilding the old version may not be possible. {size}{how}"),
                "root": False, "permanent": True, "default": False,
                "summary": "Older versions of images, most built on this computer", **mod,
                "advice": "Fine to remove, unless you need an old version again (for a paper, for example).",
                "from": f"Older versions of {base_names(names)}, built here or downloaded long ago.",
                "lose": "Only the old versions. The newer ones and your project folders stay.", "back": "Maybe by building the old code again.",
                "_kind": "untagged", "_group": "local"}
        else:
            items[bid] = {
                "id": bid, "name": f"Unnamed {t} images ({n})", "bytes": known,
                "detail": (f"{n} image{'s' if n > 1 else ''} that never had a name: build steps, or what `{t} commit`, "
                           f"`load` or `import` made without a name, which may be the only copy of a container's "
                           f"state. No container uses them. {size}{how}"),
                "root": False, "permanent": True, "default": False,
                "summary": "Images that never had a name, such as build steps", **mod,
                "advice": "Leave it, unless you know what they are.", "from": "Built or loaded on this computer. Penjing can't tell by which project.",
                "lose": "Penjing can't tell. Often only build steps, but one may be a saved container.", "back": "Maybe not possible.",
                "_kind": "untagged", "_group": "unnamed"}
        items[bid]["_ids"] = ids_

    # Stopped containers, one item each.
    for c in containers:
        state = (c.get("State") or {}).get("Status", "").lower()
        labels = (c.get("Config") or {}).get("Labels") or {}
        if state not in STOPPED or c.get("Pod") or c.get("IsInfra"):
            continue
        if labels.get("com.github.containers.toolbox") == "true" or labels.get("manager") == "distrobox":
            continue  # someone's working environment, with its own tool to remove it
        cid = full(c["Id"])
        name = (c.get("Name") or cid[:12]).lstrip("/")
        image = (c.get("Config") or {}).get("Image") or c.get("ImageName") or short(c.get("Image", ""))
        rw = c.get("SizeRw")
        when = ago((c.get("State") or {}).get("FinishedAt"))
        what = "Created, never started" if state in ("created", "configured") else f"Stopped {when or 'some time ago'}"
        # `rm` is for good: what was written inside goes with the container, and an image no registry can give
        # again goes with nothing. Only a container with nothing written and a pullable image is ticked.
        untouched = isinstance(rw, int) and rw == 0
        pullable = not built_here(images.get(full(c.get("Image") or "")))
        volumes = [m for m in c.get("Mounts") or [] if (m.get("Type") or "").lower() == "volume"]
        unit = labels.get("PODMAN_SYSTEMD_UNIT")
        compose = labels.get("com.docker.compose.project") or labels.get("io.podman.compose.project")
        part = ("a devcontainer" if any(k.startswith("devcontainer.") for k in labels) else
                "a kind cluster node" if any(k.startswith("io.x-k8s.kind") for k in labels) else None)
        written = ("Nothing was written inside it." if untouched else
                   f"{human(rw)} written inside it (installed packages, changed files) go with it, for good."
                   if isinstance(rw, int) else "How much was written inside it is unknown; that goes with it, for good.")
        extra = "" if pullable else " Its image cannot be pulled again (built here, or never pulled from a registry)."
        if volumes:
            shown = "; ".join(f"{(v.get('Name') or '?')[:20]} at {v.get('Destination') or '?'}" for v in volumes[:3])
            extra += (f" Its volume{'s' if len(volumes) > 1 else ''} ({shown}) stay{'' if len(volumes) > 1 else 's'}, "
                      f"but an unnamed one is then left with nothing pointing to it (`{t} volume ls` still shows it).")
        if unit:
            extra += f" The systemd unit {unit} runs it: that unit fails until it makes a new one."
        if compose:
            extra += f" Part of the compose project {compose}: `compose up` makes it again, without what was written."
        if part:
            extra += f" It is {part}: remove it with that tool instead."
        mine_ = own_folders(c, labels)
        where_ = ", ".join(mine_[:2]) + (" and more" if len(mine_) > 2 else "")
        tick = untouched and pullable and not volumes and not unit and not compose and not part and not tool.shared
        iid = f"{t}-container-{cid[:12]}" + ("" if tick else "-chosen")
        items[iid] = {
            "id": iid,
            "name": f"{'Unstarted' if state in ('created', 'configured') else 'Stopped'} {t} container {name}",
            "bytes": rw if isinstance(rw, int) else None,
            "detail": (f"{what}, from {image}. {written}{extra} Its image stays. "
                       f"`{t} rm` removes it for good, and refuses if it runs by then."),
            "root": False, "permanent": not (untouched and pullable), "default": tick,
            "summary": ("A small Linux system that was never started" if state in ("created", "configured")
                        else "A small Linux system for running or testing software, now stopped"),
            "advice": (f"Keep it, or remove it with the tool that made it: it is {part}." if part else
                       f"Keep it: the service {unit} uses it." if unit else
                       "Clean it. Nothing was saved inside." if tick else
                       "Fine to remove if you have finished with that work." if mine_ or compose else
                       "Leave it, unless you know what it was for."),
            "from": (f"It worked with your folder {where_}." if mine_ else f"The compose project {compose}." if compose else
                     f"The image {image}. Penjing can't tell which project made it."),
            "lose": ("Nothing: nothing was saved inside it." if untouched else
                     "What was installed or saved inside it" + (f" ({human(rw)})." if isinstance(rw, int) else "."))
                    + (f" Your files in {where_} stay." if mine_ else ""),
            "back": ("Start a new one from its image, which stays." +
                     ("" if untouched else " What was saved inside does not come back.")),
            **({"modified": ts} if (ts := when_unix((c.get("State") or {}).get("FinishedAt")) or when_unix(c.get("Created"))) else {}),
            "_kind": "container", "_cid": cid}

    # Tagged images no container refers to, one item each, never ticked.
    for iid, img in sorted(images.items(), key=lambda kv: -(kv[1].get("Size") or 0)):
        tags = tags_of(img)
        if not tags or iid in used or children.get(iid):
            continue
        built = built_here(img)
        by = started_by(tags)
        cmd = ", ".join(by[:2]) + (f" and {len(by) - 2} more" if len(by) > 2 else "")
        regs = sorted({registry(x, t) for x in tags if not x.startswith("localhost/")})
        size, mine = img.get("Size"), (frees([iid]) if sizes else None)
        when = ago(img.get("Created"))
        names = ", ".join(tags[:3]) + (f" and {len(tags) - 3} more names" if len(tags) > 3 else "")
        if built:
            where = ("Built on this computer: rebuilding it may be slow, and it may hold changes no Containerfile has."
                     + (f" Also named for {', '.join(regs)}, which may have a copy." if regs else ""))
        else:
            where = f"Can be pulled again from {', '.join(regs)}, if the registry still has this version."
        freed = ((f"Frees {human(mine)}" + (f", up to {human(size)} once the other images built on the same layers go too."
                                             if size and size > mine * 1.05 else "."))
                 if mine is not None else f"Up to {human(size)}; layers other images share stay.")
        items[f"{t}-image-{iid[:12]}"] = {
            "id": f"{t}-image-{iid[:12]}", "name": f"{T} image {tags[0]}" + (f" (+{len(tags) - 1})" if len(tags) > 1 else ""),
            "bytes": mine if mine is not None else size,
            "detail": (f"{names}, made {when or 'at an unknown time'}. No container uses it{f' now, but {cmd} names it' if by else ''}. {where} {freed} "
                       f"`{t} rmi` removes each name; the image goes with the last."),
            "root": False, "permanent": built, "default": False,
            "summary": (("Built on this computer" if built else "Downloaded") + ("; a command of yours uses it" if by else "; nothing uses it now")),
            "advice": (f"Keep it: {cmd} uses it." if by else
                       "Keep it if the project is not finished, or a paper depends on it." if built else
                       "Fine to remove. The next use downloads it again." if all(x.startswith("docker.io/library/") for x in tags) else
                       "Fine to remove, unless you built it yourself and never uploaded it."),
            "from": ((f"Probably your project {guess} (it has the same name)." if (guess := project_of(tags)) else
                      "Built on this computer. Penjing can't tell by which project.") if built else f"Downloaded from {', '.join(regs)}."),
            "lose": ((f"What {cmd} does stops working until the image is there again. " if by else "") +
                     ("A ready-made system, and anything changed only inside it. Your project folder stays." if built else "Only the download.")),
            "back": (("Build it again from the project, which may give a newer result." +
                      (f" {', '.join(regs)} may have a copy." if regs else "")) if built else
                     "Download it again, if this version is still offered."),
            **({"modified": ts} if (ts := when_unix(img.get("Created"))) else {}),
            "_kind": "image", "_iid": iid, "_tags": tags, "_mine": mine, "_by": by, "_built": built, "_created": img.get("Created")}

    # Images that free nothing on their own (every layer is shared with another image) are one row, not dozens of 0 B
    # rows: removed together they free the layers only they share.
    alone = [k for k, it in items.items() if it["_kind"] == "image" and it["_mine"] == 0 and not it["_by"]]
    if len(alone) > 1:
        members = [items.pop(k) for k in alone]
        together = frees([m["_iid"] for m in members])
        built = any(m["_built"] for m in members)
        names = [m["_tags"][0] for m in members]
        shown = ", ".join(names[:4]) + (f" and {len(names) - 4} more" if len(names) > 4 else "")
        newest = max((ts for m in members if (ts := when_unix(m["_created"]))), default=None)
        frees_text = (f"Removed together they free about {human(together)}." if together
                      else "Removed together they free little: other images still use their layers.")
        bid = f"{t}-shared-images-" + hashlib.sha256("\0".join(sorted(m["_iid"] for m in members)).encode()).hexdigest()[:12]
        items[bid] = {
            "id": bid, "name": f"{T} images that share their layers ({len(members)})",
            "bytes": together,
            "detail": (f"{shown}. No container uses them, and each frees nothing alone: its layers are shared with other "
                       f"images. {frees_text} "
                       + ("Some were built on this computer: no registry can give them back. " if built else "")
                       + f"`{t} rmi` removes each name; an image goes with its last."),
            "root": False, "permanent": built, "default": False,
            "summary": "Unused images that free nothing one by one",
            "advice": "Leave them." if not together else "Keep them if a project or paper still needs them.",
            "from": base_names([x for m in members for x in m["_tags"]]) + ".",
            "lose": f"{len(members)} ready-made systems, and anything changed only inside them. Your project folders stay.",
            "back": "Some were built here and may not come back the same." if built else "Download them again, if they are still offered.",
            **({"modified": newest} if newest else {}),
            "_kind": "shared", "_members": members}
    for it in items.values():
        it["_children"] = children
    return items


def everything(sizes=True):
    out = []
    for tool in tools():
        try:
            out.append((tool, survey(tool, sizes)))
        except (RuntimeError, ValueError, OSError, TypeError, KeyError, AttributeError) as e:
            print(f"containers: {tool.cmd} did not answer: {e}", file=sys.stderr)
    return out


def public(item):
    return {k: v for k, v in item.items() if not k.startswith("_")}


def dry_run():
    items = []
    for _tool, found in everything():
        kinds = {"untagged": 0, "container": 1, "shared": 2, "image": 3}
        items += [public(i) for i in sorted(found.values(), key=lambda i: kinds[i["_kind"]])]
    return {"items": items}


def act(tool, item):
    """None when done and checked, else the error."""
    t = tool.cmd
    if item["_kind"] == "container":
        cid = item["_cid"]
        r = tool.run("rm", cid, timeout=300)  # no --force: a container that runs by now is refused; no --volumes
        there = tool.exists("container", cid)
        if there is None:
            return f"{t} cannot say whether it is gone: {r.stderr.strip()}"
        if there:
            return r.stderr.strip() or "still there"
        print(f"-> {t} rm {cid[:12]}", file=sys.stderr)
        return None
    if item["_kind"] == "untagged":
        left = set(item["_ids"])
        kids = {i: set(c) & left for i, c in item["_children"].items() if i in left}
        errors = []
        while left:
            leaves = sorted(i for i in left if not kids.get(i))
            if not leaves:
                break
            r = tool.run("rmi", *leaves, timeout=900)  # by ID, never --force: one a container uses is refused
            if r.returncode != 0 and r.stderr.strip():
                errors.append(r.stderr.strip().splitlines()[-1])
            done = set()
            for i in leaves:
                there = tool.exists("image", i)
                if there is None:
                    return f"{t} cannot say whether {i[:12]} is gone"
                if not there:
                    done.add(i)
            if not done:
                break
            left -= done
            for v in kids.values():
                v -= done
        n = len(item["_ids"])
        print(f"-> {t} rmi: {n - len(left)} of {n} untagged images removed", file=sys.stderr)
        if left:
            return (errors[-1] + "; " if errors else "") + f"{len(left)} of {n} are still there"
        return None
    if item["_kind"] == "shared":
        errors = [f"{m['_tags'][0]}: {e}" for m in item["_members"] if (e := act(tool, m))]
        n = len(item["_members"])
        print(f"-> {t} rmi: {n - len(errors)} of {n} images that share their layers removed", file=sys.stderr)
        return "; ".join(errors) if errors else None
    iid = item["_iid"]
    names = []
    for tag in item["_tags"]:
        there, now = tool.image_id(tag)
        if there is None:
            return f"{t} cannot say what {tag} names now: left alone"
        if there and now != iid:
            return f"{tag} names another image by now: left alone"
        if there:
            names.append(tag)
    r = tool.run("rmi", *names, timeout=300) if names else None  # by name, never --force
    there = tool.exists("image", iid)
    if there is None:
        return f"{t} cannot say whether it is gone"
    if there:
        err = (r.stderr.strip() if r else "") or "still there"
        gone = [x for x in names if tool.exists("image", x) is False]
        return err + (f" (names removed: {', '.join(gone)}; the image stays)" if gone else "")
    print(f"-> {t} rmi {' '.join(names)}", file=sys.stderr)
    return None


def clean(ids):
    # Judged again: something may have changed since the dry run. Without sizes it is faster, but which images free
    # nothing alone needs them, so a clean of that row measures again.
    found = everything(sizes=any("-shared-images-" in i for i in ids))
    current = {iid: (tool, item) for tool, items in found for iid, item in items.items()}
    if not ids:  # what the engine cleans without names: the ticked items, nothing lost for good
        ids = [i for i, (_t, it) in current.items() if it["default"] and not it["permanent"]]
    order = {"untagged": 0, "container": 1, "image": 2, "shared": 3}
    cleaned, failed = [], []
    for iid in sorted(ids, key=lambda i: order.get(current[i][1]["_kind"], 3) if i in current else 9):
        if iid not in current:
            failed.append({"id": iid, "error": "nothing to remove by that name now (it changed since the list, or is in use)"})
            continue
        tool, item = current[iid]
        err = act(tool, item)
        if err:
            failed.append({"id": iid, "error": err})
        else:
            cleaned.append(iid)
    return {"cleaned": cleaned, "failed": failed}


def main(argv):
    sub = argv[1] if len(argv) > 1 else ""
    if sub == "clean" and argv[2:3] == ["--dry-run"]:
        print(json.dumps(dry_run()))
    elif sub == "clean":
        print(json.dumps(clean(argv[2:])))
    else:
        print(f"containers: unknown subcommand {sub!r}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
