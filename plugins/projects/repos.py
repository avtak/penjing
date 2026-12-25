"""The state of the git repositories under home, for the Projects page: read by `projects.py repos`, and the one thing that
goes to the network, `projects.py fetch`. Nothing here changes a file, a branch or a commit of the user's: no pull, no push.

A repository can come from someone else (an archive unpacked in Downloads), and its own settings can name programs for git to
start. Reading goes through care_common.git, which starts none. A fetch must let git talk to a server, so it is refused for a
repository whose own settings name a program for that, and only https and ssh are let through."""
import concurrent.futures, os, re, sys

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from care_common import GIT_ENV, GIT_SAFE, _config_names, git, git_filters, run  # noqa: E402

AT_ONCE = 4
# Their pages have the repository's own address. Another host may be a server without any page.
HOSTS = {"github.com": "GitHub", "gitlab.com": "GitLab", "codeberg.org": "Codeberg", "bitbucket.org": "Bitbucket"}
PROGRAMS = r"^(core\.(sshcommand|gitproxy|askpass)|credential\.(.*\.)?helper|remote\..*\.(uploadpack|vcs))$"


def last_line(text, otherwise):
    lines = [ln for ln in text.strip().splitlines() if ln.strip()]
    return lines[-1].strip() if lines else otherwise


def web_page(url):
    """(name, address) of the repository's page: "git@github.com:me/x.git" -> ("GitHub", "https://github.com/me/x").
    Never a name, a password or a token that stands in the address."""
    m = re.fullmatch(r"(?:ssh://|https?://)?(?:[^@/\s]+@)?([A-Za-z0-9.-]+)(?::\d+)?[:/]+([\w.~/-]+?)(?:\.git)?/?", url or "", re.A)
    host = m and HOSTS.get(m[1].lower())
    return (host, f"https://{m[1].lower()}/{m[2]}") if host and ".." not in m[2] else (None, None)


def parse_status(out):
    """`git status --porcelain=v2 --branch -z`: the branch, its place against the server's, and what is not committed."""
    s = {"branch": None, "upstream": None, "ahead": None, "behind": None, "changed": 0, "new": 0, "conflicts": 0}
    parts = iter(out.split("\0"))
    for p in parts:
        if p.startswith("# branch.head "):
            s["branch"] = None if p[14:] == "(detached)" else p[14:]
        elif p.startswith("# branch.upstream "):
            s["upstream"] = p[18:]
        elif p.startswith("# branch.ab "):
            m = re.fullmatch(r"\+(\d+) -(\d+)", p[12:])
            if m:
                s["ahead"], s["behind"] = int(m[1]), int(m[2])
        elif p.startswith("1 "):
            s["changed"] += 1
        elif p.startswith("2 "):
            s["changed"] += 1
            next(parts, None)   # a renamed file's old name is a part of its own
        elif p.startswith("u "):
            s["changed"] += 1
            s["conflicts"] += 1
        elif p.startswith("? "):
            s["new"] += 1
    return s


def look(repo):
    r = git(repo, "status", "--porcelain=v2", "--branch", "-z", "--untracked-files=normal", "--ignore-submodules=all", timeout=30)
    if r.returncode != 0:
        return {"path": repo, "error": last_line(r.stderr, "git could not read it")}
    s = {"path": repo, "error": None, **parse_status(r.stdout)}
    remotes = git(repo, "remote", timeout=10).stdout.split()
    remote = (s["upstream"] or "").split("/")[0]
    remote = remote if remote in remotes else "origin" if "origin" in remotes else remotes[0] if remotes else None
    s["remote"] = remote
    s["host"], s["web"] = web_page(git(repo, "config", "--get", f"remote.{remote}.url", timeout=10).stdout.strip()) if remote else (None, None)
    if remote and s["ahead"] is None:
        # No branch of the server's to compare with (never pushed, or gone there): what no server has at all.
        n = git(repo, "rev-list", "--count", "HEAD", "--not", "--remotes", timeout=20).stdout.strip()
        s["ahead"] = int(n) if n.isdigit() else None
    try:
        s["fetched"] = int(os.stat(os.path.join(repo, ".git", "FETCH_HEAD")).st_mtime)
    except OSError:
        s["fetched"] = None
    return s


def look_all(repos):
    with concurrent.futures.ThreadPoolExecutor(AT_ONCE) as pool:
        return {"repos": list(pool.map(look, repos))}


def ssh_command():
    """The user's own ssh for git, told never to ask: a question would wait where nobody sees it."""
    own = os.environ.get("GIT_SSH_COMMAND") or run(["git", "config", "--global", "--get", "core.sshCommand"], timeout=10).stdout.strip()
    return f"{own or 'ssh'} -o BatchMode=yes -o ConnectTimeout=15"


def fetch(repo):
    """None when it worked, else why not."""
    env = {**os.environ, **GIT_ENV}
    named, filters = _config_names(repo, PROGRAMS, env), git_filters(repo)
    if named is None or filters is None:
        return "its settings cannot be read safely"
    own = sorted({k for scope, k in named if scope not in ("global", "system")})
    if own:
        return f"its own settings start a program ({own[0]}). If you trust it, run git fetch there in a terminal"
    remote = look(repo).get("remote")
    if not remote or remote.startswith("-"):
        return "it has no server to ask"
    cmd = ["git", *GIT_SAFE, *filters, "-c", "protocol.https.allow=always", "-c", "protocol.ssh.allow=always",
           "-C", repo, "fetch", "--quiet", "--no-recurse-submodules", "--no-write-commit-graph", remote]
    r = run(cmd, timeout=120, env={**env, "GIT_SSH_COMMAND": ssh_command(), "GIT_ASKPASS": "/bin/false", "SSH_ASKPASS_REQUIRE": "never"})
    if r.returncode == 0:
        return None
    err = r.stderr
    if re.search(r"Permission denied|could not read (Username|Password)|Authentication failed|terminal prompts disabled", err):
        return "the server wants a login that Penjing cannot give. git fetch in a terminal can ask you"
    if "not allowed" in err:
        return "Penjing asks only servers with https or ssh"
    return last_line(err, "git fetch failed").removeprefix("fatal: ")


def fetch_all(repos):
    with concurrent.futures.ThreadPoolExecutor(AT_ONCE) as pool:
        got = list(zip(repos, pool.map(fetch, repos)))
    return {"fetched": [p for p, why in got if why is None], "failed": [{"path": p, "error": why} for p, why in got if why]}
