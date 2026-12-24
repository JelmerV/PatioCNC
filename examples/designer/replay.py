"""Exercise the built designer example against the gallery. No G-code export."""
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET


def run(*args, reject=False):
    result = subprocess.run(
        [sys.argv[1], *map(str, args)], capture_output=True, encoding="utf-8"
    )
    if reject:
        assert result.returncode == 1 and json.loads(result.stderr)["error"], result
        assert not result.stdout
        return
    assert result.returncode == 0, result.stderr
    return json.loads(result.stdout)


def preview(source, dest):
    report = run("preview", source, dest)
    assert report["sha256"] == sha256(source.read_bytes()).hexdigest()
    assert report == json.loads((dest / "report.json").read_text(encoding="utf-8"))
    pieces = report["pieces"]
    assert run("verify", source, dest)["matching_preview_pieces"] == len(pieces)
    for piece in pieces:
        views = piece["views"]
        for key in ("layout", "paths"):
            svg = ET.parse(dest / views[key]["file"])
            assert svg.findall(".//{http://www.w3.org/2000/svg}path")
        assert (dest / views["stock"]["file"]).read_bytes().startswith(b"\x89PNG")
        assert all(op["cut_moves"] for op in piece["operations"])
    return pieces


def exercise(root):
    tray = run("tray", 240, root / "tray")
    source = Path(tray["project"])
    first = preview(source, root / "original")[0]
    assert [op["shape_ids"] for op in first["operations"]] == [[2, 3], [1]]
    assert [op["deepest_below_top_mm"] for op in first["operations"]] == [8, 18]
    run("tray", 240, source.parent, reject=True)
    run("resize", source, tray["sha256"], 230, root / "invalid", reject=True)
    run("resize", source, "old", 250, root / "invalid", reject=True)
    revised = run("resize", source, tray["sha256"], 250, root / "wide")
    wide = Path(revised["project"])
    second = preview(wide, root / "updated")[0]
    assert second["contours"][2]["bounds_mm"] == [199, 30, 255, 150]
    assert sha256(source.read_bytes()).hexdigest() == tray["sha256"]
    run("verify", wide, root / "original", reject=True)
    print("Organizer: resize, clearance, revision and no-overwrite checks passed")

    gallery = Path(__file__).resolve().parents[2] / "website/gallery"
    for name, op_id, step in [("house-sign", 5, 1.5), ("finger-joint-box", 1, 0.75)]:
        path = gallery / f"{name}.project.json"
        digest = sha256(path.read_bytes()).hexdigest()
        before = preview(path, root / f"{name}-initial")[0]
        run("pass", path, digest, op_id, 10, root / "invalid", reject=True)
        edit = run("pass", path, digest, op_id, step, root / name)
        after = preview(Path(edit["project"]), root / f"{name}-edited")[0]
        assert before["contours"] == after["contours"]
        assert before["stock_mm"] == after["stock_mm"]
        assert before["tool_transitions"] == after["tool_transitions"]
        assert before["operations"][:-1] == after["operations"][:-1]
        assert after["operations"][-1]["pass_override_mm"] == step
        assert after["estimated_minutes"] > before["estimated_minutes"]
        assert sha256(path.read_bytes()).hexdigest() == digest
        print(f"{name}: {before['estimated_minutes']:.2f} to "
              f"{after['estimated_minutes']:.2f} estimated minutes")

    path = gallery / "diamond-inlay-sign.project.json"
    dest = root / "inlay"
    main, plug = preview(path, dest)
    assert [main["stock_mm"][2], plug["stock_mm"][2]] == [12, 6]
    assert [op["id"] for op in plug["operations"]] == [4]
    stock = dest / plug["views"]["stock"]["file"]
    stock.write_bytes(b"changed")
    run("verify", path, dest, reject=True)
    stock.unlink()
    run("verify", path, dest, reject=True)
    assert not (root / "invalid").exists()
    print("Separate inlay stock, changed and missing image checks passed")


if __name__ == "__main__":
    if len(sys.argv) != 2 or not __debug__:
        sys.exit("Run python3 examples/designer/replay.py PATH_TO_DESIGNER without -O")
    with tempfile.TemporaryDirectory() as work:
        exercise(Path(work))
