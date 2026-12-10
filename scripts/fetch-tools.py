# Used by the Dockerfile: downloads yt-dlp (standalone Linux build), QuickJS and tini into /out, each
# checked against its SHA-256 (yt-dlp's from the release's SHA2-256SUMS, tini's from its .sha256sum).
# When bumping yt-dlp, also bump the Windows pin in install.ps1.
import hashlib, os, urllib.request

TOOLS = [
    ("https://github.com/yt-dlp/yt-dlp/releases/download/2026.12.06/yt-dlp_linux",
     "babeaad74de6d6457ea026b3934fff8de57e0d65a353d93895957af07c427046", "/out/yt-dlp"),
    ("https://github.com/quickjs-ng/quickjs/releases/download/v0.18.0/qjs-linux-x86_64",
     "85ded23b9fabe8c1644fc40a8d2bbdd71157affcbd807359c618cc717ee24d7d", "/out/qjs"),
    # PID 1: forwards SIGTERM to the server and reaps the processes yt-dlp and ffmpeg leave behind
    ("https://github.com/krallin/tini/releases/download/v0.19.0/tini-static-amd64",
     "c5b0666b4cb676901f90dfcb37106783c5fe2077b04590973b885950611b30ee", "/out/tini"),
]
os.makedirs("/out", exist_ok=True)
for url, sha, dest in TOOLS:
    data = urllib.request.urlopen(url, timeout=120).read()
    got = hashlib.sha256(data).hexdigest()
    if got != sha:
        raise SystemExit(f"{url}: sha256 {got}, expected {sha}")
    with open(dest, "wb") as f:
        f.write(data)
    os.chmod(dest, 0o755)
