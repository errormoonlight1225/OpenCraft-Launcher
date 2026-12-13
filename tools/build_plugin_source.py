#!/usr/bin/env python3
"""Package plugin-source/src/<id>/ into .ocplugin archives and write index.json.

Each plugin folder holds plugin.json + Lua files (packed into the archive) and
an optional store.json with store-only metadata (not packed).
Run from anywhere:  python3 tools/build_plugin_source.py
"""
import hashlib, json, os, zipfile

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "plugin-source")
SRC = os.path.join(ROOT, "src")
OUT = os.path.join(ROOT, "plugins")
FIXED_TIME = (2026, 1, 1, 0, 0, 0)  # reproducible archives


def pack(src_dir, dest):
    with zipfile.ZipFile(dest, "w", zipfile.ZIP_DEFLATED) as z:
        for base, dirs, files in os.walk(src_dir):
            dirs.sort()
            for f in sorted(files):
                if f == "store.json":
                    continue
                full = os.path.join(base, f)
                rel = os.path.relpath(full, src_dir).replace(os.sep, "/")
                info = zipfile.ZipInfo(rel, FIXED_TIME)
                info.compress_type = zipfile.ZIP_DEFLATED
                info.external_attr = 0o644 << 16
                with open(full, "rb") as fh:
                    z.writestr(info, fh.read())


def check():
    """Verify index.json against the archives on disk (zlib output can differ
    between machines, so CI checks consistency instead of rebuilding)."""
    import sys
    index = json.load(open(os.path.join(ROOT, "index.json"), encoding="utf-8"))
    bad = 0
    ids = set()
    for e in index["plugins"]:
        ids.add(e["id"])
        data = open(os.path.join(ROOT, e["download"]), "rb").read()
        if hashlib.sha256(data).hexdigest() != e["sha256"] or len(data) != e["size"]:
            print(f"{e['id']}: sha256/size mismatch"); bad += 1
        with zipfile.ZipFile(os.path.join(ROOT, e["download"])) as z:
            man = json.loads(z.read("plugin.json"))
            if man["version"] != e["version"] or man["id"] != e["id"]:
                print(f"{e['id']}: archive manifest differs from index"); bad += 1
        src = json.load(open(os.path.join(SRC, e["id"], "plugin.json"), encoding="utf-8"))
        if src["version"] != e["version"]:
            print(f"{e['id']}: src version {src['version']} not packaged; run the build script"); bad += 1
    for pid in os.listdir(SRC):
        if os.path.isfile(os.path.join(SRC, pid, "plugin.json")) and pid not in ids:
            print(f"{pid}: not in index.json"); bad += 1
    print("ok" if not bad else f"{bad} problem(s)")
    sys.exit(1 if bad else 0)


def main():
    import sys
    if "--check" in sys.argv:
        return check()
    os.makedirs(OUT, exist_ok=True)
    for f in os.listdir(OUT):
        if f.endswith(".ocplugin"):
            os.remove(os.path.join(OUT, f))
    plugins, featured = [], []
    for pid in sorted(os.listdir(SRC)):
        d = os.path.join(SRC, pid)
        if not os.path.isfile(os.path.join(d, "plugin.json")):
            continue
        man = json.load(open(os.path.join(d, "plugin.json"), encoding="utf-8"))
        store = {}
        if os.path.isfile(os.path.join(d, "store.json")):
            store = json.load(open(os.path.join(d, "store.json"), encoding="utf-8"))
        assert man["id"] == pid, f"{pid}: id mismatch"
        name = f"{pid}-{man['version']}.ocplugin"
        dest = os.path.join(OUT, name)
        pack(d, dest)
        data = open(dest, "rb").read()
        icon = f"plugins/{pid}.svg" if os.path.exists(os.path.join(OUT, pid + ".svg")) else ""
        changelog = store.get("changelog", [])
        plugins.append({
            "id": pid,
            "name": man["name"],
            "version": man["version"],
            "description": man.get("description", ""),
            "subtitle": store.get("subtitle", ""),
            "longDescription": store.get("longDescription", ""),
            "author": man.get("author", ""),
            "homepage": store.get("homepage", man.get("homepage", "")),
            "tags": store.get("tags", []),
            "permissions": man.get("permissions", []),
            "icon": icon,
            "color": man.get("color", ""),
            "download": f"plugins/{name}",
            "sha256": hashlib.sha256(data).hexdigest(),
            "size": len(data),
            "changelog": changelog,
            "updated": changelog[0]["date"] if changelog else "",
            "screenshots": store.get("screenshots", []),
        })
        if store.get("featured"):
            featured.append(pid)
        print(f"  {name}  {len(data)} bytes")
    index = {
        "name": "Open Craft 官方源",
        "description": "Official plugins for Open Craft Launcher",
        "icon": "plugins/source.svg",
        "featured": featured,
        "plugins": plugins,
    }
    with open(os.path.join(ROOT, "index.json"), "w", encoding="utf-8") as fh:
        json.dump(index, fh, ensure_ascii=False, indent=2)
        fh.write("\n")
    print(f"wrote index.json with {len(plugins)} plugins")


if __name__ == "__main__":
    main()
