#!/usr/bin/env python3
"""Screenshot Zorganic views with a headless Chromium (Brave/Chrome) over CDP.

Usage: zshot.py OUT_DIR [--url http://127.0.0.1:7171] [--views control,hub,...]
       [--size 1440x900] [--wait 4]
Writes OUT_DIR/<view>.png and prints one JSON line per shot.
Needs: a Chromium binary and python `websockets` (stdlib otherwise).
"""
import argparse, asyncio, base64, json, os, shutil, subprocess, tempfile, time, urllib.request

BROWSERS = ["/opt/brave.com/brave/brave", "google-chrome", "chromium", "chromium-browser", "brave-browser"]
DEFAULT_VIEWS = "control,swarm,calendar,graph,studio,files,docs,telemetry,settings,hub,duo"
PORT = 9339


def find_browser(candidates=BROWSERS):
    for b in candidates:
        p = b if os.path.isabs(b) else shutil.which(b)
        if p and os.path.exists(p):
            return p
    raise SystemExit("no Chromium-family browser found")


def wait_json(url, tries=50, delay=0.2):
    for _ in range(tries):
        try:
            return json.load(urllib.request.urlopen(url, timeout=1))
        except Exception:
            time.sleep(delay)
    raise SystemExit("browser did not expose CDP at " + url)


async def shoot(ws_url, base, views, size, wait, out):
    import websockets
    w, h = size
    async with websockets.connect(ws_url, max_size=64 * 1024 * 1024) as ws:
        seq = 0

        async def call(method, **params):
            nonlocal seq
            seq += 1
            me = seq
            await ws.send(json.dumps({"id": me, "method": method, "params": params}))
            while True:
                m = json.loads(await ws.recv())
                if m.get("id") == me:
                    return m.get("result", {})

        await call("Emulation.setDeviceMetricsOverride", width=w, height=h, deviceScaleFactor=1, mobile=False)
        await call("Page.enable")
        for v in views:
            await call("Page.navigate", url=f"{base}/?shot={v}#view={v}")
            await asyncio.sleep(wait)
            r = await call("Page.captureScreenshot", format="png")
            path = os.path.join(out, f"{v}.png")
            with open(path, "wb") as f:
                f.write(base64.b64decode(r["data"]))
            print(json.dumps({"view": v, "path": path}), flush=True)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("out")
    ap.add_argument("--url", default="http://127.0.0.1:7171")
    ap.add_argument("--views", default=DEFAULT_VIEWS)
    ap.add_argument("--size", default="1440x900")
    ap.add_argument("--wait", type=float, default=4.0)
    a = ap.parse_args()
    os.makedirs(a.out, exist_ok=True)
    size = tuple(int(x) for x in a.size.split("x"))
    prof = tempfile.mkdtemp(prefix="zshot-")
    proc = subprocess.Popen([find_browser(), "--headless=new", "--no-first-run", "--disable-gpu", "--hide-scrollbars",
                             f"--remote-debugging-port={PORT}", f"--user-data-dir={prof}", "about:blank"],
                            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        tabs = wait_json(f"http://127.0.0.1:{PORT}/json")
        page = next(t for t in tabs if t.get("type") == "page")
        asyncio.run(shoot(page["webSocketDebuggerUrl"], a.url.rstrip("/"), [v for v in a.views.split(",") if v], size, a.wait, a.out))
    finally:
        proc.terminate()
        try:
            proc.wait(5)
        except Exception:
            proc.kill()
        shutil.rmtree(prof, ignore_errors=True)


if __name__ == "__main__":
    main()
