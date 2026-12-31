#!/usr/bin/env python3
"""Health: a few read-only checks in plain words. Changes nothing and needs no password.

status   {"group", "description", "checks": [{"id", "name", "state": ok|warn|bad|unknown, "detail"}]}

- services: failed systemd units, the system's and yours. A one-off command started with systemd-run (a transient
  unit) that failed is named but not counted: it is not a service.
- disk-*: wear of each NVMe and SATA drive, from UDisks (the desktop's disk service reads SMART without a password).
  Without UDisks it says that reading needs root (smartctl) and leaves it.
- battery: how much the battery holds now against what it held new (energy_full / energy_full_design, or charge_*).
  Left out on a machine without a battery.
- charger: whether the battery fell while the laptop was on its charger in the last 24 hours (UPower's own history):
  the laptop then used more power than the charger gives. Left out without a battery or without UPower.
- boot: when it started, how long start-up took (systemd-analyze), the slowest units (blame).
- fs-errors: filesystem and disk errors in this boot's kernel log.
- app-locks: apps that an old lock keeps from starting (common_locks.py). Left out when there is none.
Thresholds keep harmless things quiet: a battery at 80% or more, a drive under 80% of its rated writes, a start-up
under a minute are fine."""
import glob, json, os, re, shlex, subprocess, sys
from datetime import datetime

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from common_locks import dead_locks  # noqa: E402

WEAR_WARN = 80        # % of rated writes used (NVMe percent_used)
BATTERY_WARN = 80     # % of design capacity
BOOT_WARN = 60.0      # seconds from the kernel to the desktop (firmware and boot loader left out)
DRAIN_WARN = 10       # percentage points the battery may fall while on the charger before it is worth saying


def run(*cmd, timeout=20):
    try:
        r = subprocess.run(cmd, capture_output=True, text=True, stdin=subprocess.DEVNULL, timeout=timeout,
                           env={**os.environ, "LC_ALL": "C", "SYSTEMD_COLORS": "0", "SYSTEMD_PAGER": ""})
        return r.returncode, r.stdout, r.stderr
    except (OSError, subprocess.TimeoutExpired) as e:
        return 127, "", str(e)


def check(cid, name, state, detail):
    return {"id": cid, "name": name, "state": state, "detail": detail}


def listing(names, n=3):
    shown = ", ".join(names[:n])
    return shown + (f" and {len(names) - n} more" if len(names) > n else "")


# ---- services ----------------------------------------------------------------------------------------------

def failed_units(user):
    """(failed services, failed one-off commands), or None when systemctl cannot answer."""
    scope = ["--user"] if user else []
    rc, out, _ = run("systemctl", *scope, "--failed", "--no-legend", "--plain", "--no-pager")
    if rc != 0:
        return None
    units = [l.split()[0] for l in out.splitlines() if l.split()]
    real, oneoff = [], []
    for u in units:
        _, t, _ = run("systemctl", *scope, "show", "-p", "Transient", "--value", "--", u)
        (oneoff if t.strip() == "yes" else real).append(u)
    return real, oneoff


def services():
    sys_ = failed_units(False)
    usr = failed_units(True)
    if sys_ is None and usr is None:
        return check("services", "Services", "unknown", "systemctl did not answer.")
    if sys_ is None or usr is None:
        half = "the system's" if sys_ is None else "yours"
        found = sys_ or usr
        some = f" Of the others, {len(found[0])} failed: {listing(found[0])}." if found[0] else " None of the others failed."
        return check("services", "Services", "warn" if found[0] else "unknown", f"systemctl did not answer for {half}.{some}")
    real = [u for u in (sys_ or ([], []))[0]] + [f"{u} (yours)" for u in (usr or ([], []))[0]]
    oneoff = (sys_ or ([], []))[1] + (usr or ([], []))[1]
    note = ""
    if oneoff:
        note = (f" {len(oneoff)} transient unit{'s' if len(oneoff) != 1 else ''} (a one-off command or an app's "
                f"scope) failed: {listing(oneoff, 2)}; {'that is' if len(oneoff) == 1 else 'those are'} not a service.")
    if not real:
        return check("services", "Services", "ok", "No service has failed." + note)
    return check("services", "Services", "warn",
                 f"{len(real)} failed: {listing(real)}. {how_to_see_why((sys_ or ([], []))[0], (usr or ([], []))[0])}" + note)


def how_to_see_why(system, yours, n=3):
    """The command that says why, with the real unit names: one for the system's units, one for yours."""
    def cmd(scope, units):
        return f"systemctl {scope}status {' '.join(shlex.quote(u) for u in units[:n])}"
    cmds = ([cmd("", system)] if system else []) + ([cmd("--user ", yours)] if yours else [])
    if not cmds:
        return ""
    return "To see why, run " + " and ".join(cmds) + "."


# ---- disks -------------------------------------------------------------------------------------------------

def udisks_objects():
    rc, out, _ = run("busctl", "--system", "--json=short", "call", "org.freedesktop.UDisks2", "/org/freedesktop/UDisks2",
                     "org.freedesktop.DBus.ObjectManager", "GetManagedObjects")
    if rc != 0:
        return None
    try:
        return json.loads(out)["data"][0]
    except (ValueError, KeyError, IndexError, TypeError):
        return None


def prop(obj, iface, name, default=None):
    try:
        return obj[iface][name]["data"]
    except (KeyError, TypeError):
        return default


def nvme_attributes(path):
    rc, out, _ = run("busctl", "--system", "--json=short", "call", "org.freedesktop.UDisks2", path,
                     "org.freedesktop.UDisks2.NVMe.Controller", "SmartGetAttributes", "a{sv}", "0")
    if rc != 0:
        return None
    try:
        return {k: v["data"] for k, v in json.loads(out)["data"][0].items()}
    except (ValueError, KeyError, IndexError, TypeError, AttributeError):
        return None


def disks():
    objs = udisks_objects()
    if objs is None:
        return [check("disks", "Disk wear", "unknown",
                      "The disk service (UDisks) did not answer, and reading a disk's wear without it needs root "
                      "(smartctl). Not checked.")]
    out = []
    drives = sorted((p, o) for p, o in objs.items() if "/drives/" in p)
    for path, o in drives:
        drive = "org.freedesktop.UDisks2.Drive"
        if prop(o, drive, "Removable") or prop(o, drive, "MediaRemovable"):
            continue  # USB sticks and card readers come and go
        model = (prop(o, drive, "Model", "") or "Disk").strip()
        size = prop(o, drive, "Size", 0) or 0
        name = f"Disk {model} ({size / 1e9:.0f} GB)" if size else f"Disk {model}"
        cid = "disk-" + re.sub(r"[^a-z0-9]+", "-", path.rsplit("/", 1)[-1].lower()).strip("-")[:40]
        if "org.freedesktop.UDisks2.NVMe.Controller" in o:
            out.append(nvme(cid, name, path, o))
        elif "org.freedesktop.UDisks2.Drive.Ata" in o:
            out.append(ata(cid, name, o))
    if not out:
        return [check("disks", "Disk wear", "unknown", "No NVMe or SATA disk that reports its health was found.")]
    return out


def nvme(cid, name, path, o):
    ctl = "org.freedesktop.UDisks2.NVMe.Controller"
    warnings = prop(o, ctl, "SmartCriticalWarning", []) or []
    a = nvme_attributes(path)
    if a is None:
        if warnings:
            return check(cid, name, "bad", f"The drive reports a critical warning ({', '.join(warnings)}). Back up now.")
        return check(cid, name, "unknown", "Its wear could not be read without root (smartctl). Not checked.")
    used, spare, thresh = a.get("percent_used"), a.get("avail_spare"), a.get("spare_thresh")
    media = a.get("media_errors", 0) or 0
    hours = prop(o, ctl, "SmartPowerOnHours")
    facts = []
    if used is not None:
        facts.append(f"{used}% of its rated writes used")
    if spare is not None:
        facts.append(f"spare blocks at {spare}%")
    facts.append(f"{media} media error{'s' if media != 1 else ''}" if media else "no media errors")
    if hours:
        facts.append(f"{hours} hours switched on")
    text = "; ".join(facts) + "."
    # UDisks names the critical warning bits: spare, temperature, degraded, readonly, volatile_mem, pmr_readonly.
    serious = [w for w in warnings if w != "temperature"]
    if serious or (spare is not None and thresh is not None and spare < thresh):
        why = f"The drive reports a critical warning ({', '.join(warnings)}). " if serious else "Its spare blocks are below the maker's limit. "
        return check(cid, name, "bad", why + text + " Back up now and plan to replace it.")
    if "temperature" in warnings:
        return check(cid, name, "warn", "The drive reports it is or was too hot. " + text + " Let it cool; check the air can get to it.")
    if used is not None and used >= 100:
        return check(cid, name, "warn", text + " It has reached the writes its maker rates it for: an estimate, not a "
                     "failure, but keep backups current and plan to replace it.")
    if media or (used is not None and used >= WEAR_WARN):
        return check(cid, name, "warn", text + " Keep backups current; it may need replacing in time.")
    return check(cid, name, "ok", text[0].upper() + text[1:])


def ata(cid, name, o):
    ata_ = "org.freedesktop.UDisks2.Drive.Ata"
    if not prop(o, ata_, "SmartSupported") or not prop(o, ata_, "SmartEnabled"):
        return check(cid, name, "unknown", "The drive does not report its health (SMART is off or not supported).")
    if prop(o, ata_, "SmartUpdated", 0) == 0:
        return check(cid, name, "unknown", "Its health has not been read yet; reading it needs root (smartctl). Not checked.")
    failing = prop(o, ata_, "SmartFailing", False)
    # -1 means UDisks does not know.
    bad_sectors = max(0, prop(o, ata_, "SmartNumBadSectors", 0) or 0)
    failing_attrs = max(0, prop(o, ata_, "SmartNumAttributesFailing", 0) or 0)
    secs = prop(o, ata_, "SmartPowerOnSeconds", 0) or 0
    hours = f"; {secs // 3600} hours switched on" if secs else ""
    if failing:
        return check(cid, name, "bad", f"The drive says it is failing{hours}. Back up now and replace it.")
    if bad_sectors or failing_attrs:
        return check(cid, name, "warn", f"{bad_sectors} bad sector{'s' if bad_sectors != 1 else ''}, "
                     f"{failing_attrs} health value{'s' if failing_attrs != 1 else ''} past the maker's limit{hours}. "
                     "Keep backups current.")
    return check(cid, name, "ok", f"No bad sectors, and the drive's own health check passes{hours}.")


# ---- battery -----------------------------------------------------------------------------------------------

def read_int(path):
    try:
        return int(open(path).read().strip())
    except (OSError, ValueError):
        return None


def battery():
    out = []
    bats = []
    for b in sorted(glob.glob("/sys/class/power_supply/BAT*")):
        try:
            if open(os.path.join(b, "type")).read().strip() == "Battery":
                bats.append(b)
        except OSError:
            continue
    for b in bats:
        full, design = read_int(f"{b}/energy_full"), read_int(f"{b}/energy_full_design")
        if not full or not design:
            full, design = read_int(f"{b}/charge_full"), read_int(f"{b}/charge_full_design")
        cycles = read_int(f"{b}/cycle_count")
        name = "Battery" if len(bats) == 1 else f"Battery {os.path.basename(b)}"
        cid = "battery-" + os.path.basename(b).lower()
        if not full or not design:
            out.append(check(cid, name, "unknown", "The battery does not report what it held new."))
            continue
        pct = round(100 * full / design)
        cyc = f", after {cycles} charge cycles" if cycles else ""
        if pct >= BATTERY_WARN:
            out.append(check(cid, name, "ok", f"Holds {min(pct, 100)}% of what it held new{cyc}."))
        else:
            out.append(check(cid, name, "warn", f"Holds {pct}% of what it held new{cyc}: it runs out sooner. "
                             "Normal for an older battery; replace it when it no longer lasts long enough."))
    return out


# UPower's states (org.freedesktop.UPower.Device.State): on the charger are charging, full and "pending charge" (at a
# charge limit). UPower's history keeps "charging" while the level falls, which is what this looks for.
ON_CHARGER = {1, 4, 5}
DISCHARGING = 2


def upower(*args):
    """busctl's JSON answer from UPower, or None."""
    rc, out, _ = run("busctl", "--system", "--json=short", *args, timeout=10)
    if rc != 0:
        return None
    try:
        return json.loads(out)
    except ValueError:
        return None


def worst_drain(samples):
    """From (time, percent, state) sorted by time: the largest fall while on the charger, as (points, from %, to %,
    start time, end time), or None. A fall ends when the level climbs 2 points again (it charged) or the laptop runs
    on its battery; each fall counts on its own."""
    best, peak, low = None, None, None
    for t, pct, state in samples:
        if state not in ON_CHARGER:
            peak = low = None
            continue
        if peak is None or pct >= low[1] + 2 or pct > peak[1]:
            peak = low = (t, pct)
            continue
        if pct < low[1]:
            low = (t, pct)
            fall = peak[1] - pct
            if best is None or fall > best[0]:
                best = (fall, peak[1], pct, peak[0], t)
    return best


def charger_watts():
    """What the charger gives, from a USB-C or mains supply that reports voltage and current, or None."""
    for p in glob.glob("/sys/class/power_supply/*"):
        if read_int(f"{p}/online") != 1:
            continue
        v, a = read_int(f"{p}/voltage_now"), read_int(f"{p}/current_now")
        if v and a:
            return round(v * a / 1e12)
    return None


def charger(now=None):
    devs = upower("call", "org.freedesktop.UPower", "/org/freedesktop/UPower", "org.freedesktop.UPower", "EnumerateDevices")
    paths = [d for d in (devs or {}).get("data", [[]])[0] if "/battery_" in d]
    if not paths:
        return []
    hist = upower("call", "org.freedesktop.UPower", paths[0], "org.freedesktop.UPower.Device", "GetHistory", "suu", "charge", "86400", "2000")
    state = upower("get-property", "org.freedesktop.UPower", paths[0], "org.freedesktop.UPower.Device", "State")
    on_batt = upower("get-property", "org.freedesktop.UPower", "/org/freedesktop/UPower", "org.freedesktop.UPower", "OnBattery")
    if hist is None:
        return []
    samples = sorted((int(t), float(p), int(st)) for t, p, st in hist.get("data", [[]])[0] if p > 0)
    watts = charger_watts()
    gives = f" The charger gives about {watts} W." if watts else ""
    why = (" Heavy work at once (builds, virtual machines, many apps) and a phone or tablet charging from the laptop's"
           " other USB-C port add up. Less at once, or a charger with more watts, stops it.")
    name = "Battery on the charger"
    if (on_batt or {}).get("data") is False and (state or {}).get("data") == DISCHARGING:
        return [check("charger", name, "warn", "The laptop is on its charger, but the battery is running down now: it uses more"
                      f" power than the charger gives.{gives}{why}")]
    d = worst_drain(samples)
    if d and d[0] >= DRAIN_WARN:
        fall, a, b, t0, t1 = d
        when = f"{datetime.fromtimestamp(t0):%H:%M} to {datetime.fromtimestamp(t1):%H:%M}"
        return [check("charger", name, "warn", f"On the charger, the battery fell from {a:.0f}% to {b:.0f}% ({when}): the laptop"
                      f" used more power than the charger gives.{gives}{why}")]
    return [check("charger", name, "ok", "No fall on the charger in the last 24 hours.")]


# ---- boot --------------------------------------------------------------------------------------------------

def seconds(s):
    """'1min 2.5s', '566ms', '8.615s' -> seconds."""
    total = 0.0
    for num, unit in re.findall(r"([\d.]+)\s*(h|min|ms|s|us|µs)\b", s):
        total += float(num) * {"h": 3600, "min": 60, "s": 1, "ms": 0.001, "us": 1e-6, "µs": 1e-6}[unit]
    return total


def short(t):
    return f"{t:.1f} s" if t < 60 else f"{int(t // 60)} min {int(t % 60)} s"


def boot():
    rc, out, err = run("systemd-analyze", "time", "--no-pager")
    line = out.strip().splitlines()[0] if out.strip() else ""
    started = ""
    try:
        up = float(open("/proc/uptime").read().split()[0])
        started = "Started " + datetime.fromtimestamp(datetime.now().timestamp() - up).strftime("%-d %B at %H:%M") + "."
    except (OSError, ValueError, IndexError):
        pass
    if rc != 0 or "finished in" not in line:
        why = "start-up has not finished yet" if "not yet finished" in (out + err) else "systemd-analyze did not answer"
        return check("boot", "Start-up", "unknown", f"{started} How long it took is not known: {why}.".strip())
    parts = dict((name, seconds(val)) for val, name in re.findall(r"([\d.]+(?:min|ms|s|h|us)(?:\s[\d.]+(?:ms|s))?)\s*\((\w+)\)", line))
    total = seconds(line.split("=")[-1]) if "=" in line else sum(parts.values())
    # Only userspace is judged: firmware and loader are the machine's, and the initrd includes the time spent typing
    # a disk passphrase.
    ours = parts.get("userspace", 0.0)
    # One line per part and per slow unit, so the window can show them as a list (23.11.2026: a paragraph was hard
    # to read).
    words = {"firmware": "Firmware", "loader": "Boot loader", "kernel": "Kernel", "initrd": "Initrd (includes typing a disk password)",
             "userspace": "System services (userspace)"}
    lines = [f"Started {started[len('Started '):].rstrip('.')}, took {short(total)}:" if started else f"Took {short(total)}:"]
    lines += [f"• {words.get(k, k)}: {short(v)}" for k, v in parts.items()]
    rc, blame, _ = run("systemd-analyze", "blame", "--no-pager")
    slow = []
    for l in blame.splitlines()[:3]:
        m = re.match(r"\s*(.+?)\s+(\S+\.\w+)$", l)
        if m:
            slow.append(f"• {m.group(2).removesuffix('.service')}: {short(seconds(m.group(1)))}")
    if slow:
        lines += ["Slowest units (they run side by side, some after the desktop is up, so they do not add up):", *slow]
    text = "\n".join(lines)
    if ours > BOOT_WARN:
        return check("boot", "Start-up", "warn", text + "\nOver a minute for the system's own start-up (userspace) is slow.")
    return check("boot", "Start-up", "ok", text)


# ---- filesystem errors -------------------------------------------------------------------------------------

FS_ERROR = re.compile(
    r"EXT4-fs error|EXT4-fs \(.*\): (?:error|warning: mounting fs with errors|Remounting filesystem read-only)|"
    r"BTRFS:? (?:error|critical)|BTRFS.*(?:Transaction aborted|forced readonly)|"
    r"BTRFS warning .*(?:csum failed|checksum verify failed|corrupt|read error|write error)|"
    r"XFS \(.*\): (?:Corruption|metadata I/O error|Metadata corruption)|F2FS-fs .*(?:error|corrupt)|"
    r"I/O error, dev |Buffer I/O error|critical (?:medium|target) error|ata\d+(?:\.\d+)?: (?:failed command|exception Emask)|"
    r"FAT-fs .*error|exFAT-fs .*error|nvme\d+: .*(?:I/O .* timeout|controller is down|Removing after probe failure)", re.I)
# Lines that match but are not damage: a mistyped mount option, a filesystem that was not mounted.
NOT_DAMAGE = re.compile(r"unrecognized mount option|open_ctree failed|bad option|unable to find|unknown parameter", re.I)
DEVICE = re.compile(r"\(device ([\w.-]+)\)|dev ([\w.-]+)|\(([\w.-]+)\):|I/O error on dev ([\w.-]+)|^(ata\d+)")


def device_of(line):
    m = DEVICE.search(line)
    return next((g for g in m.groups() if g), None) if m else None


def removable(dev):
    """A drive that comes and goes (a USB stick pulled out without ejecting, an empty disc drive, a loop file):
    errors there are not this computer's disk failing."""
    if not dev:
        return False
    if re.match(r"(sr|loop|zram)\d", dev):
        return True
    path = f"/sys/class/block/{dev}"
    if os.path.exists(f"{path}/partition"):
        path = os.path.dirname(os.path.realpath(path))
    try:
        if open(f"{path}/removable").read().strip() == "1":
            return True
        return "/usb" in os.path.realpath(f"{path}/device")
    except OSError:
        return False


def fs_errors():
    # Info and above: btrfs says "forced readonly" at info.
    rc, out, err = run("journalctl", "-b", "-k", "-p", "info", "-o", "cat", "--no-pager", timeout=30)  # no -q: it hides the hint that the account cannot read the journal
    if rc != 0 or "insufficient permissions" in err or "not seeing messages" in err:
        return check("fs-errors", "Filesystem errors", "unknown",
                     "Your account cannot read this start's kernel log (it needs the systemd-journal or wheel group). Not checked.")
    hits = [l.strip() for l in out.splitlines() if FS_ERROR.search(l) and not NOT_DAMAGE.search(l)]
    fixed = [l for l in hits if not removable(device_of(l))]
    if not hits:
        return check("fs-errors", "Filesystem errors", "ok", "None in the kernel log since this start.")
    devs = sorted({d for d in map(device_of, fixed or hits) if d})
    where = f" on {', '.join(devs[:3])}" if devs else ""
    first = (fixed or hits)[0][:160]
    n = len(fixed or hits)
    lines = f"{n} error line{'s' if n != 1 else ''}{where} since this start, the first: \"{first}\". See them with: journalctl -b -k"
    if not fixed:
        return check("fs-errors", "Filesystem errors", "warn",
                     f"{lines}. Only on a removable drive or disc: often one pulled out without ejecting it. Check it "
                     "before trusting what is on it.")
    return check("fs-errors", "Filesystem errors", "bad", f"{lines}. Back up what matters before anything else.")


# ---- apps that cannot start --------------------------------------------------------------------------------

def app_locks():
    """Only when there is one: nobody needs to read that no app is blocked."""
    locks = dead_locks()
    if not locks:
        return []
    names = listing([x["app"] for x in locks])
    return [check("app-locks", "Apps that cannot start", "warn",
                  f"{names}: an old lock from when this computer was called {locks[0]['computer']} makes the app close at once. "
                  "Cleanup moves it to the Trash; your login and settings stay.")]


def status():
    checks = [services(), *disks(), *battery(), *charger(), boot(), fs_errors(), *app_locks()]
    return {"group": "Health", "description": "A few read-only checks. Nothing here changes the system.", "checks": checks}


def main(argv):
    sub = argv[1] if len(argv) > 1 else ""
    if sub == "status":
        print(json.dumps(status()))
        return 0
    print(f"health: unknown subcommand {sub!r}", file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv))
