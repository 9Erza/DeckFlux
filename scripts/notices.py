"""Writes the licences of everything compiled into the Windows application.

Run from the repository root after `npm ci` in `app`; the release workflow ships
the result with the installer.
"""

import json
import pathlib
import subprocess
import sys

TARGET = "x86_64-pc-windows-msvc"
NAMES = ("LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE")


def texts(folder):
    files = sorted(p for p in folder.iterdir() if p.is_file() and p.name.upper().startswith(NAMES))
    return [p.read_text(encoding="utf-8", errors="replace").strip() for p in files]


def rust():
    command = ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", TARGET]
    data = json.loads(subprocess.check_output(command, encoding="utf-8"))
    packages = {p["id"]: p for p in data["packages"]}
    nodes = {n["id"]: n for n in data["resolve"]["nodes"]}
    root = next(i for i, p in packages.items() if p["name"] == "deckflux")
    seen, queue = set(), [root]
    while queue:
        node = queue.pop()
        if node in seen:
            continue
        seen.add(node)
        for dep in nodes[node]["deps"]:
            # Build and test tools are not part of the program.
            if any(kind["kind"] is None for kind in dep["dep_kinds"]):
                queue.append(dep["pkg"])
    for package in sorted((packages[i] for i in seen), key=lambda p: (p["name"], p["version"])):
        if package["source"]:
            folder = pathlib.Path(package["manifest_path"]).parent
            yield package["name"], package["version"], package["license"], texts(folder)


def javascript():
    modules = pathlib.Path("app/node_modules")
    # What the built interface contains.
    for name in ("svelte", "lucide-static", "@tauri-apps/api", "@tauri-apps/plugin-autostart",
                 "@tauri-apps/plugin-dialog"):
        folder = modules / name
        package = json.loads((folder / "package.json").read_text(encoding="utf-8"))
        yield name, package["version"], package.get("license"), texts(folder)


def main(out):
    lines = ["Third-party software in DeckFlux", "", "Packages and their licences:", ""]
    # Many packages ship the very same text, which is written once.
    shared = {}
    for name, version, licence, found in [*rust(), *javascript()]:
        lines.append(f"{name} {version}: {licence}")
        for text in found:
            shared.setdefault(text, []).append(f"{name} {version}")
    for text, packages in shared.items():
        lines += ["", "=" * 72, ", ".join(packages), "", text]
    pathlib.Path(out).write_text("\n".join(lines) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main(sys.argv[1])
