"""Prints what a copy of the host's database holds, without touching the original."""
import os, shutil, sqlite3, sys, tempfile
d, t = sys.argv[1], tempfile.mkdtemp(); names = [n for n in os.listdir(d) if n.startswith("server.db")]
print("  ", {n: os.path.getsize(os.path.join(d, n)) for n in names}, end=" ")
for n in names:
    if not n.endswith("-shm"): shutil.copy(os.path.join(d, n), t)
c = sqlite3.connect(os.path.join(t, "server.db"))
print({k: c.execute(f"select count(*) from {k}").fetchone()[0] for k in ("rooms", "media", "subs", "messages", "titles", "library")}, c.execute("select max(at) from media_titles").fetchone())
