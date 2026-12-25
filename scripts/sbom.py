"""Writes a list of everything a release is made of, in the CycloneDX format that scanners read.

    python3 scripts/sbom.py 1.2.3 out.json

It comes from the lock files alone, so it names what was allowed in, tools for building included."""
import base64
import hashlib
import json
import pathlib
import re
import sys
import tomllib

root = pathlib.Path(__file__).resolve().parent.parent
parts = {}


def add(kind, name, version, digest=None, **more):
    url = f"pkg:{kind}/{name.replace('@', '%40')}@{version}"
    parts[url] = {"type": "library", "bom-ref": url, "purl": url, "name": name, "version": version, **more}
    if digest:
        parts[url]["hashes"] = [{"alg": digest[0], "content": digest[1]}]


for p in tomllib.loads((root / "Cargo.lock").read_text())["package"]:
    if "source" in p:
        add("cargo", p["name"], p["version"], ("SHA-256", p["checksum"]) if "checksum" in p else None)
for path, p in json.loads((root / "apps/desktop/package-lock.json").read_text())["packages"].items():
    if path and "version" in p:
        i = p.get("integrity", "")
        digest = ("SHA-512", base64.b64decode(i[7:]).hex()) if i.startswith("sha512-") else None
        add("npm", path.split("node_modules/")[-1], p["version"], digest, scope="excluded" if p.get("dev") else "required")
for name, version in re.findall(r"(?m)^([\w.-]+)==([\w.]+)", (root / "services/subtitle-worker/gpu.lock").read_text()):
    add("pypi", name.lower(), version, scope="optional")
lib = root / "apps/desktop/src-tauri/lib"
if (lib / "revisions").exists():
    ffmpeg, mpv, _ = (lib / "revisions").read_text().split()
    for f in sorted([*lib.glob("*.dll"), *lib.glob("*.exe"), *lib.glob("ffmpeg/*.dll"), *lib.glob("ffmpeg/*.exe")]):
        with f.open("rb") as x:
            digest = hashlib.file_digest(x, "sha256").hexdigest()
        version = mpv if "mpv" in f.name else ffmpeg
        if f.name == "uv.exe":
            version = re.search(r"uv==([\d.]+)", (root / "scripts/fetch-runtime.sh").read_text())[1]
        add("generic", f.name, version, ("SHA-256", digest))
json.dump(
    {
        "bomFormat": "CycloneDX",
        "specVersion": "1.5",
        "version": 1,
        "metadata": {"component": {"type": "application", "name": "Afterlight Cinema", "version": sys.argv[1]}},
        "components": [parts[k] for k in sorted(parts)],
    },
    open(sys.argv[2], "w", encoding="utf-8"),
    indent=1,
)
print(len(parts), "parts")
