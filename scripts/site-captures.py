#!/usr/bin/env python3
"""Makes the project page's pictures and videos of the app again (Linux; needs xvfb, ffmpeg and python3-pil).

  scripts/site-captures.py                    # all of them, into captures/ (not in git), compared with the published ones
  scripts/site-captures.py showcase thumb-    # only the captures whose name contains one of these words
  scripts/site-captures.py --apply            # publish: copy what changed in the last run to where the page reads it
  scripts/site-captures.py --list             # every capture and the file it makes
  scripts/site-captures.py -b path/to/patiocnc

docs/captures/captures.json lists the captures: a project, the state the app opens in and, for a video, the script of clicks
it plays (docs/captures/*.steps.json; the steps are in docs/screenshots.md). Look at captures/review.html before --apply: it shows
published, new and what differs. A picture counts as changed when more than 0.3 % of it does, so an unchanged one is not
committed again. A step that no longer finds its button fails that capture and says what is on screen; captures/<name>-failed.png
shows the window at that moment.
"""
import argparse, html, json, os, shutil, subprocess, sys, tempfile, time
from concurrent.futures import ThreadPoolExecutor

try:
    from PIL import Image, ImageChops
except ImportError:
    sys.exit("python3-pil is missing (pip install pillow)")

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
SPEC = os.path.join(ROOT, "docs", "captures")
OUT = os.path.join(ROOT, "captures")
CHANGED = 0.003
TIMEOUT = 1500  # seconds for one capture


def load():
    with open(os.path.join(SPEC, "captures.json"), encoding="utf-8") as f:
        spec = json.load(f)
    captures = {}
    for name, c in spec["captures"].items():
        captures[name] = {**spec["defaults"], **c, "env": {**spec["defaults"]["env"], **c.get("env", {})}}
    # a thumbnail for each project of the gallery that has one (no_thumbnail: the picture is not one of the app)
    gallery = os.path.join(ROOT, "website", "gallery")
    for f in sorted(os.listdir(gallery)):
        gid = f.removesuffix(".project.json")
        if gid != f and gid not in spec["no_thumbnail"] and os.path.exists(os.path.join(gallery, gid + ".png")):
            base = spec["thumbnail"]
            captures["thumb-" + gid] = {**spec["defaults"], **base, "to": f"website/gallery/{gid}.png",
                                        "project": f"website/gallery/{f}", "env": {**spec["defaults"]["env"], **base["env"]}}
    return captures


def changed_project(path, sets, folder):
    """A copy of the project with some values set ("machine.x": 400), for a picture that needs another machine."""
    with open(os.path.join(ROOT, path), encoding="utf-8") as f:
        project = json.load(f)
    for key, value in sets.items():
        at = project.get("data", project)
        *parents, last = key.split(".")
        for p in parents:
            at = at.setdefault(p, {})
        at[last] = value
    copy = os.path.join(folder, os.path.basename(path))
    with open(copy, "w", encoding="utf-8") as f:
        json.dump(project, f)
    return copy


def play(binary, name, c, folder, video):
    """Runs the app on a screen of its own until its script ends; the pictures and frames land in `folder`."""
    os.makedirs(os.path.join(folder, "config"))
    # no update status in the picture
    with open(os.path.join(folder, "config", "settings.json"), "w", encoding="utf-8") as f:
        f.write('{"update_check": false}')
    env = {k: v for k, v in os.environ.items() if not k.startswith("PATIOCNC_") and k not in ("WAYLAND_DISPLAY", "XDG_SESSION_TYPE")}
    env.update(c["env"], PATIOCNC_WIN=c["size"], PATIOCNC_THEME=c["theme"], PATIOCNC_LANG="en", PATIOCNC_SKIP_SETUP="1",
               PATIOCNC_CONFIG_DIR=os.path.join(folder, "config"), PATIOCNC_SHOWCASE=os.path.join(SPEC, c["steps"] + ".steps.json"),
               PATIOCNC_SHOWCASE_OUT=folder, WINIT_UNIX_BACKEND="x11", LIBGL_ALWAYS_SOFTWARE="1")
    args = [binary]
    if c.get("project"):
        args.append(changed_project(c["project"], c.get("set", {}), folder))
    encoder = None
    if video:
        pipe = os.path.join(folder, "frames")
        os.mkfifo(pipe)
        encoder = subprocess.Popen(
            ["ffmpeg", "-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", c["size"], "-r", "30", "-i", pipe,
             "-c:v", "libx264", "-preset", "slow", "-crf", str(c["crf"]), "-pix_fmt", "yuv420p", "-movflags", "+faststart", video],
            stdin=subprocess.DEVNULL)
    ready, tell = os.pipe()
    screen = subprocess.Popen(["Xvfb", "-displayfd", str(tell), "-screen", "0", c["size"] + "x24", "-nolisten", "tcp"],
                              pass_fds=[tell], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    os.close(tell)
    app = None
    try:
        with os.fdopen(ready) as f:
            env["DISPLAY"] = ":" + f.readline().strip()
        app = subprocess.Popen(args, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True)
        end = time.time() + TIMEOUT
        while True:
            try:
                said = app.communicate(timeout=1)[1]
                break
            except subprocess.TimeoutExpired:
                # without a reader the app waits for its pipe for ever
                if encoder and encoder.poll():
                    raise RuntimeError(f"ffmpeg ended with code {encoder.returncode}")
                if time.time() > end:
                    raise RuntimeError(f"not done after {TIMEOUT} seconds")
        if app.returncode != 0:
            shot = os.path.join(folder, "failed.png")
            if os.path.exists(shot):
                shutil.copy(shot, os.path.join(OUT, name + "-failed.png"))
            raise RuntimeError(f"the app ended with code {app.returncode}: " + said.strip()[:1500])
        if encoder and encoder.wait(timeout=60) != 0:
            raise RuntimeError("ffmpeg could not write the video")
    except subprocess.TimeoutExpired as e:
        raise RuntimeError("ffmpeg did not finish the video") from e
    finally:
        for p in (app, encoder, screen):
            if p and p.poll() is None:
                p.kill()
                p.wait()


def staged(path):
    """Where a run keeps its version of a published file."""
    return os.path.join(OUT, "new", path)


def make(binary, name, c):
    """One capture; returns the published paths it made a version of."""
    with tempfile.TemporaryDirectory(prefix="captures-") as folder:
        to = staged(c["to"])
        os.makedirs(os.path.dirname(to), exist_ok=True)
        if not c["to"].endswith(".mp4"):
            play(binary, name, c, folder, None)
            shot = os.path.join(folder, "window.png")
            if c.get("crop") == "thumbnail":
                thumbnail(shot, to)
            else:
                Image.open(shot).save(to, optimize=True)
            return [c["to"]]
        video = os.path.join(folder, "video.mp4")
        play(binary, name, c, folder, video)
        shutil.move(video, to)
        made = [c["to"]]
        if c.get("poster"):
            Image.open(os.path.join(folder, "poster.png")).convert("RGB").save(staged(c["poster"]), quality=85, optimize=True)
            made.append(c["poster"])
        if c.get("captions"):
            shutil.copy(os.path.join(folder, "captions.vtt"), staged(c["captions"]))
            made.append(c["captions"])
        return made


def thumbnail(src, dst):
    """The board in the 3D preview with a margin around it, 765 x 420."""
    full = Image.open(src).convert("RGB")
    # look for the board without the window chrome, the step label, the view cube and the stock/plug tabs at the foot of the preview
    left, top = 2, 130
    im = full.crop((left, top, 1740, 870))
    edge = im.crop((5, 0, 6, im.height)).resize(im.size)  # the background, row by row (a gradient)
    l, t, r, b = ImageChops.difference(im, edge).convert("L").point(lambda v: 255 if v > 30 else 0).getbbox()
    cx, cy, w, h = left + (l + r) / 2, top + (t + b) / 2, (r - l) * 1.2, (b - t) * 1.2
    w, h = max(w, h * 765 / 420), max(h, w * 420 / 765)
    box = (int(cx - w / 2), int(cy - h / 2), int(cx + w / 2), int(cy + h / 2))
    if box[0] < 0 or box[1] < 0 or box[2] > full.width or box[3] > full.height:
        raise RuntimeError("the board does not stand alone in the picture: is a new bar or notice over the 3D preview?")
    full.crop(box).resize((765, 420), Image.LANCZOS).save(dst, optimize=True)


def picture(path, folder, at=None):
    """A picture to compare: the file itself, or a frame of a video."""
    if not path.endswith(".mp4"):
        return Image.open(path).convert("RGBA")
    frame = os.path.join(folder, "frame.png")
    subprocess.run(["ffmpeg", "-v", "error", "-y", "-ss", str(at), "-i", path, "-frames:v", "1", frame], check=True)
    return Image.open(frame).convert("RGBA")


def seconds(path):
    r = subprocess.run(["ffprobe", "-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", path],
                       capture_output=True, text=True, check=True)
    return float(r.stdout)


def share(path):
    """How much of a published file the new version changes, from 0 to 1."""
    old, new = os.path.join(ROOT, path), staged(path)
    if not os.path.exists(old):
        return 1.0
    if path.endswith(".vtt"):
        with open(old, encoding="utf-8") as a, open(new, encoding="utf-8") as b:
            return 0.0 if a.read() == b.read() else 1.0
    with tempfile.TemporaryDirectory() as folder:
        if not path.endswith(".mp4"):
            return difference(picture(old, folder), picture(new, folder), staged(path) + ".diff.png")
        a, b = seconds(old), seconds(new)
        if abs(a - b) > 0.1:
            return 1.0
        return max(difference(picture(old, folder, t), picture(new, folder, t)) for t in [a * k / 20 for k in range(20)])


def difference(old, new, to=None):
    if old.size != new.size:
        return 1.0
    grey = Image.new("RGBA", old.size, (128, 128, 128, 255))
    old, new = (Image.alpha_composite(grey, i).convert("RGB") for i in (old, new))
    d = ImageChops.difference(old, new).convert("L").point(lambda v: 255 if v > 24 else 0)
    if to:
        d.save(to)
    return d.histogram()[255] / (d.width * d.height)


def results():
    """What the last runs made: capture -> published path -> how much of it changed."""
    path = os.path.join(OUT, "results.json")
    if not os.path.exists(path):
        return {}
    with open(path, encoding="utf-8") as f:
        return json.load(f)


def review(rows):
    def show(path):
        if not os.path.exists(path):
            return "<p>none</p>"
        src = html.escape(os.path.relpath(path, OUT))
        if path.endswith(".mp4"):
            return f'<video controls preload="metadata" src="{src}"></video>'
        if path.endswith(".vtt"):
            return f'<iframe src="{src}"></iframe>'
        return f'<a href="{src}"><img src="{src}"></a>'

    body = "".join(
        f"<h2>{html.escape(p)} <small>{s * 100:.1f} % changed</small></h2><div>"
        f"{show(os.path.join(ROOT, p))}{show(staged(p))}{show(staged(p) + '.diff.png')}</div>" for p, s in rows)
    with open(os.path.join(OUT, "review.html"), "w", encoding="utf-8") as f:
        f.write("<!doctype html><meta charset=utf-8><title>Captures: published, new, difference</title><style>"
                "body{font:15px sans-serif;margin:24px;background:#777;color:#fff}div{display:grid;gap:12px;"
                "grid-template-columns:repeat(3,1fr);align-items:start}img,video,iframe{width:100%;border:0;background:#999}"
                "small{font-weight:normal}</style><h1>Published | new | difference</h1>" + body)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("only", nargs="*")
    ap.add_argument("--apply", action="store_true")
    ap.add_argument("--list", action="store_true")
    ap.add_argument("-j", "--jobs", type=int, default=max(1, (os.cpu_count() or 2) // 2))
    ap.add_argument("-b", "--binary", default="")
    a = ap.parse_args()
    captures = {n: c for n, c in load().items() if not a.only or any(w in n for w in a.only)}
    if not captures:
        sys.exit("no capture has a name with " + " or ".join(a.only))
    if a.list:
        for n, c in captures.items():
            print(f"{n:28} {c['to']}")
        return
    if a.apply:
        for name, made in results().items():
            for p, s in made.items() if name in captures else []:
                if s > CHANGED:
                    shutil.copy(staged(p), os.path.join(ROOT, p))
                    print("published", p)
        return
    target = os.environ.get("CARGO_TARGET_DIR", os.path.join(ROOT, "target"))
    binary = a.binary or os.path.join(target, "release", "patiocnc")
    if not os.access(binary, os.X_OK):
        sys.exit(f"No program at {binary}. Build it first: cargo build --release -p patiocnc-gui")
    for tool in ("Xvfb", "ffmpeg", "ffprobe"):
        if not shutil.which(tool):
            sys.exit(f"{tool} is missing (Debian and Ubuntu: apt install xvfb ffmpeg)")
    # a run of some of them leaves the others as the last run made them
    kept = {n: m for n, m in results().items() if n not in captures} if a.only else {}
    if not a.only:
        shutil.rmtree(OUT, ignore_errors=True)
    os.makedirs(OUT, exist_ok=True)

    def one(item):
        name, c = item
        t0 = time.time()
        try:
            made, error = make(binary, name, c), None
        except (RuntimeError, OSError, subprocess.SubprocessError) as e:
            made, error = [], str(e)
        print(f"  {name}: {'FAILED' if error else 'done'} ({time.time() - t0:.0f} s)", flush=True)
        return name, made, error

    # the videos take longest: they start first
    order = sorted(captures.items(), key=lambda i: not i[1]["to"].endswith(".mp4"))
    print(f"{len(order)} captures, {a.jobs} at a time")
    with ThreadPoolExecutor(a.jobs) as pool:
        runs = list(pool.map(one, order))
    now = {name: {p: share(p) for p in made} for name, made, _ in runs}
    with open(os.path.join(OUT, "results.json"), "w", encoding="utf-8") as f:
        json.dump({**kept, **now}, f, indent=1)
    rows = sorted(((p, s) for made in {**kept, **now}.values() for p, s in made.items()), key=lambda r: -r[1])
    review(rows)
    changed = [(p, s) for made in now.values() for p, s in made.items() if s > CHANGED]
    print("\nchanged against the published files:" if changed else "\nnothing changed against the published files")
    for p, s in changed:
        print(f"  {s * 100:5.1f} %  {p}")
    if changed:
        print("look at captures/review.html, then run scripts/site-captures.py --apply")
    failed = [(n, e) for n, _, e in runs if e]
    for n, e in failed:
        print(f"\nFAILED {n}: {e}")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
