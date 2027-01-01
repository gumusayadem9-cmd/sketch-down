"""Collect dependency license files from the local, locked Cargo registry."""
import json
from pathlib import Path
import subprocess
import sys

def read(*cmd):
    return subprocess.check_output(cmd, encoding="utf-8")

host = next(line.split()[1] for line in read("rustc", "-vV").splitlines() if line.startswith("host:"))
args = ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", host]
if "--windows" in sys.argv:
    args[-1] = "x86_64-pc-windows-msvc"
if "windows" in args[-1]:
    args += ["--features", "bundled-mesa"]
packages = json.loads(read(*args))["packages"]
dest = Path("dist/THIRD-PARTY.txt")
dest.parent.mkdir(exist_ok=True)
with dest.open("w", encoding="utf-8") as out:
    for p in sorted(packages, key=lambda x: x["name"]):
        if not p["source"]:
            continue
        print(p["name"], p["version"], p["license"], p.get("repository") or "", file=out)
        root = Path(p["manifest_path"]).parent
        for f in sorted(root.iterdir()):
            if f.name.lower().startswith(("license", "licence", "copying", "notice", "copyright")) and f.is_file():
                print(f.read_text(encoding="utf-8", errors="replace"), file=out)
        print("\n", file=out)

    if "windows" in host or "--windows" in sys.argv:
        for name in ("MESA-LICENSE.txt", "LLVM-LICENSE.txt"):
            print((Path(__file__).parent / name).read_text(encoding="utf-8"), file=out)
