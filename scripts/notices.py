"""Collects the licenses of every library that ends up in the Windows app into THIRD_PARTY_NOTICES.txt.
Run after changing dependencies: python3 scripts/notices.py (needs `cargo fetch` and `npm ci` first)."""
import hashlib, json, pathlib, re, subprocess
root = pathlib.Path(__file__).parent.parent
meta = json.loads(subprocess.run(["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", "x86_64-pc-windows-gnu"], cwd=root, capture_output=True, check=True).stdout)
pk, nodes = {p["id"]: p for p in meta["packages"]}, {n["id"]: n for n in meta["resolve"]["nodes"]}
todo, seen = [i for i, p in pk.items() if p["name"] in ("afterlight-cinema", "afterlight-desktop")] or [i for i, p in pk.items() if p["manifest_path"].endswith("src-tauri/Cargo.toml")], set()
while todo:
    i = todo.pop()
    if i in seen: continue
    seen.add(i); todo += [d["pkg"] for d in nodes[i]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
name = re.compile(r"^(licen[cs]e|copying|notice|copyright|patents|ofl)", re.I)
def texts(d):
    out = []
    for f in sorted(p for p in d.rglob("*") if p.is_file() and name.match(p.name) and p.suffix.lower() not in (".rs", ".js", ".json", ".toml") and "node_modules" not in p.relative_to(d).parts and "test" not in str(p.relative_to(d)).lower()):
        t = f.read_text("utf-8", "replace").replace("\r\n", "\n").strip()
        if 40 < len(t) < 80_000: out.append(t)
    return out
items = [(p["name"], p["version"], p["license"] or "see text", p["repository"] or "", texts(pathlib.Path(p["manifest_path"]).parent)) for p in (pk[i] for i in seen) if p["source"]]
app = root / "apps/desktop"
for k, v in json.loads((app / "package-lock.json").read_text())["packages"].items():
    if k and not v.get("dev") and (app / k / "package.json").exists():
        j = json.loads((app / k / "package.json").read_text()); r = j.get("repository") or ""
        items.append((j["name"], j["version"], j.get("license", "see text"), r if isinstance(r, str) else r.get("url", ""), texts(app / k)))
items.sort(key=lambda x: (x[0].lower(), x[1])); num, body, bare = {}, [], []
lines = ["Libraries inside Afterlight Cinema and their licenses.", "FFmpeg, libmpv and uv come with their own files in this folder.", ""]
for n, v, l, r, ts in items:
    ids = []
    for t in ts:
        h = hashlib.sha256(t.encode()).hexdigest()
        if h not in num: num[h] = len(num) + 1; body.append(f"\n{'=' * 78}\n[{num[h]}]\n\n{t}\n")
        ids.append(num[h])
    if not ids: bare.append(n)
    lines.append(f"{n} {v}  |  {l}  |  {r}  |  text {', '.join(map(str, sorted(set(ids)))) or 'not included by its authors; see its page'}")
(root / "THIRD_PARTY_NOTICES.txt").write_text("\n".join(lines) + "\n" + "".join(body), "utf-8")
print(len(items), "libraries,", len(num), "texts,", len(bare), "without a text:", *bare[:60]); print({l for _, _, l, _, _ in items})
