#!/usr/bin/env python3
"""How much memory and processor time creative-island takes (Linux).

  packaging/measure.py [--seconds 20] [--together] [--check] [PROGRAM]

Each state is measured on a private screen, with settings, a music player and lyrics of its own: nothing
of yours is read or changed, and nothing goes online. Close other busy programs first: a busy computer
makes the numbers worse. Needs Xvfb, xfwm4, dbus-run-session and Python's gi.

  --together  all states at the same time: quicker, less exact
  --check     fail when a state takes far more than it should (for the builds on GitHub)

Memory is what is resident (with shared libraries); CPU is of one core.
"""
import argparse, json, os, shutil, signal, socket, subprocess, sys, tempfile, time, zlib, struct
from concurrent.futures import ThreadPoolExecutor

# name, what the settings say, whether music plays, whether the page is open, the goals (MB, %)
BASE = {"update_check": False, "open_last_page": True, "last_page": "music", "lyrics": True}
STATES = [
    ("At rest, with the clock", {}, False, False, (20, 1.0)),
    ("Music plays, pill closed", {}, True, False, (45, 3.0)),
    ("Music page with record and lyrics", {"music_look": "vinyl"}, True, True, (45, 3.0)),
    ("Music page as a cassette, with lyrics", {"music_look": "cassette"}, True, True, (45, 3.0)),
]
SETTLE = 9


def cover(path):
    """A picture of 300 by 300 with some colour in it."""
    rows = b"".join(b"\0" + bytes(v for x in range(300) for v in (200, (x * y // 350) % 256, 60 + y // 3)) for y in range(300))
    part = lambda k, d: struct.pack(">I", len(d)) + k + d + struct.pack(">I", zlib.crc32(k + d))
    with open(path, "wb") as f:
        f.write(b"\x89PNG\r\n\x1a\n" + part(b"IHDR", struct.pack(">IIBBBBB", 300, 300, 8, 2, 0, 0, 0)) + part(b"IDAT", zlib.compress(rows)) + part(b"IEND", b""))


def player(art):
    """A music player on the session bus, 30 s into a song."""
    from gi.repository import Gio, GLib
    start = time.monotonic() - 30
    song = {"mpris:trackid": GLib.Variant("o", "/track/1"), "mpris:length": GLib.Variant("x", 240_000_000), "mpris:artUrl": GLib.Variant("s", "file://" + art),
            "xesam:title": GLib.Variant("s", "A song to measure with"), "xesam:artist": GLib.Variant("as", ["Nobody"])}
    yes = {k: GLib.Variant("b", True) for k in ("CanSeek", "CanGoNext", "CanGoPrevious", "CanPlay", "CanPause", "CanControl")}
    props = {"PlaybackStatus": GLib.Variant("s", "Playing"), "Metadata": GLib.Variant("a{sv}", song), "Rate": GLib.Variant("d", 1.0), **yes}
    kinds = {"Position": "x", **{k: v.get_type_string() for k, v in props.items()}}
    xml = "<node><interface name='org.mpris.MediaPlayer2.Player'>%s</interface></node>" % "".join(f"<property name='{k}' type='{t}' access='read'/>" for k, t in kinds.items())
    get = lambda c, s, p, i, name: GLib.Variant("x", int((time.monotonic() - start) * 1e6)) if name == "Position" else props[name]
    bus = Gio.bus_get_sync(Gio.BusType.SESSION)
    bus.register_object("/org/mpris/MediaPlayer2", Gio.DBusNodeInfo.new_for_xml(xml).interfaces[0], None, get, None)
    Gio.bus_own_name_on_connection(bus, "org.mpris.MediaPlayer2.measure", 0, None, None)
    GLib.MainLoop().run()


def used(pid):
    """Nanoseconds on a processor, of all threads that there are."""
    out = {}
    for t in os.listdir(f"/proc/{pid}/task"):
        try:
            with open(f"/proc/{pid}/task/{t}/schedstat") as f:
                out[t] = int(f.read().split()[0])
        except OSError:
            pass
    return out


def resident(pid):
    with open(f"/proc/{pid}/status") as f:
        return next(int(l.split()[1]) for l in f if l.startswith("VmRSS")) / 1024


def inside(program, plays, opens, seconds, folder):
    """On the private bus and screen: start everything, wait, measure."""
    subprocess.Popen(["xfwm4", "--compositor=off"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    if plays:
        subprocess.Popen([sys.executable, __file__, "--player", folder + "/cover.png"])
    time.sleep(1)
    app = subprocess.Popen([program], stdout=subprocess.DEVNULL, stderr=open(folder + "/log", "w"))
    time.sleep(3)
    if opens:
        subprocess.run([program, "--pin"])
    time.sleep(SETTLE)
    if app.poll() is not None:
        with open(folder + "/log") as f:
            sys.exit(f"creative-island ended by itself ({app.returncode}):\n{f.read()}")
    if shot := os.environ.get("MEASURE_PICTURES"):
        subprocess.run(["scrot", "-o", f"{shot}/{os.path.basename(folder)}.png"])
    before, t0 = used(app.pid), time.monotonic()
    time.sleep(seconds)
    after, t1 = used(app.pid), time.monotonic()
    ns = sum(v - before.get(t, 0) for t, v in after.items())
    print(json.dumps({"mb": resident(app.pid), "cpu": ns / (t1 - t0) / 1e7}))
    if keep := os.environ.get("MEASURE_LOGS"):
        with open(f"{keep}/{os.path.basename(folder)}.threads", "w") as f:
            for t, v in sorted(after.items(), key=lambda e: before.get(e[0], 0) - e[1]):
                with open(f"/proc/{app.pid}/task/{t}/comm") as name:
                    f.write(f"{(v - before.get(t, 0)) / (t1 - t0) / 1e7:.2f} % {name.read()}")
        shutil.copy(folder + "/log", f"{keep}/{os.path.basename(folder)}.log")
        shutil.copy(f"/proc/{app.pid}/smaps", f"{keep}/{os.path.basename(folder)}.smaps")
    app.kill()


def measure(i, program, seconds):
    _, settings, plays, opens, _ = STATES[i]
    home = tempfile.mkdtemp(prefix=f"measure-{i}-")
    try:
        for d in ("config/creative-island", "data", "run", "bin"):
            os.makedirs(f"{home}/{d}", mode=0o700)
        with open(home + "/config/creative-island/settings.json", "w") as f:
            json.dump({**BASE, **settings}, f)
        cover(home + "/cover.png")
        # the lyrics come through curl: this one answers by itself, and knows nothing else
        words = "\n".join(f"[{s // 60:02}:{s % 60:02}.00] <{s // 60:02}:{s % 60:02}.00>Some <{s // 60:02}:{s % 60:02}.80>words <{s // 60:02}:{s % 60 + 1:02}.60>to sing" for s in range(0, 240, 3))
        with open(home + "/answer", "w") as f:
            json.dump({"id": 1, "trackName": "A song to measure with", "artistName": "Nobody", "duration": 240, "syncedLyrics": words}, f)
        with open(home + "/bin/curl", "w") as f:
            f.write(f'#!/bin/sh\ncase "$(cat)" in *lrclib*) cat "{home}/answer"; printf 200;; *) printf 404;; esac\n')
        os.chmod(home + "/bin/curl", 0o755)
        env = {k: v for k, v in os.environ.items() if k not in ("WAYLAND_DISPLAY", "DBUS_SESSION_BUS_ADDRESS", "XAUTHORITY")}
        env.update(HOME=home, XDG_CONFIG_HOME=home + "/config", XDG_DATA_HOME=home + "/data", XDG_CACHE_HOME=home + "/cache", XDG_RUNTIME_DIR=home + "/run",
                   PATH=home + "/bin:" + env["PATH"], LANG="C.UTF-8", DISPLAY=f":{90 + i}")
        screen = subprocess.Popen(["Xvfb", env["DISPLAY"], "-screen", "0", "1920x1080x24", "-nolisten", "tcp"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        cmd = ["dbus-run-session", "--", sys.executable, os.path.abspath(__file__), "--inside", str(int(plays)), str(int(opens)), str(seconds), home, program]
        # a network of its own, where our port is free
        if alone():
            cmd = ["unshare", "-rn", "sh", "-c", 'ip link set lo up; exec "$@"', "sh"] + cmd
        try:
            time.sleep(1)
            out = subprocess.run(cmd, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, timeout=seconds + 60, start_new_session=True)
            if out.returncode or not out.stdout.strip():
                sys.exit(f"{STATES[i][0]}: not measured\n{out.stderr}")
            return json.loads(out.stdout.strip().splitlines()[-1])
        finally:
            screen.send_signal(signal.SIGTERM)
            screen.wait()
    finally:
        shutil.rmtree(home, ignore_errors=True)


def alone():
    return subprocess.run(["unshare", "-rn", "ip", "link", "set", "lo", "up"], stderr=subprocess.DEVNULL).returncode == 0


def main():
    a = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    a.add_argument("program", nargs="?", default="target/release/creative-island")
    a.add_argument("--seconds", type=float, default=20)
    a.add_argument("--together", action="store_true")
    a.add_argument("--check", action="store_true")
    o = a.parse_args()
    if not alone():
        if o.together:
            sys.exit("--together needs a network for each state (unshare), and that is not allowed here")
        with socket.socket() as s:
            if s.connect_ex(("127.0.0.1", 48651)) == 0:
                sys.exit("creative-island is running: quit it first")
    program = os.path.abspath(o.program)
    with ThreadPoolExecutor(len(STATES) if o.together else 1) as pool:
        all = list(pool.map(lambda i: measure(i, program, o.seconds), range(len(STATES))))
    print("| State | Memory | Processor | Goal |\n|---|---|---|---|")
    bad = False
    for (name, _, _, _, (mb, cpu)), r in zip(STATES, all):
        print(f"| {name} | {r['mb']:.1f} MB | {r['cpu']:.2f} % | {mb} MB, {cpu:g} % |")
        # (other computers are slower and busy: only what can't be chance)
        bad |= r["mb"] > mb * 1.5 or r["cpu"] > cpu * 3
    sys.exit("far over the goal" if o.check and bad else 0)


if __name__ == "__main__":
    if sys.argv[1:2] == ["--player"]:
        player(sys.argv[2])
    elif sys.argv[1:2] == ["--inside"]:
        inside(sys.argv[6], sys.argv[2] == "1", sys.argv[3] == "1", float(sys.argv[4]), sys.argv[5])
    else:
        main()
