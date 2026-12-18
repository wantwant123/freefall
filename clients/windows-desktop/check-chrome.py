"""Isolated Windows runner only. Test real Chrome input with a local planner and destination."""

import json
import os
from pathlib import Path
import subprocess
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlsplit

QUERY = "成都今天天气"
ready = threading.Event()
received = threading.Event()
planned = threading.Event()
takeover = threading.Event()
resumed = threading.Event()
verified = threading.Event()
checks = []
visits = []


def move_during_page_load():
    import ctypes
    from ctypes.wintypes import POINT

    user = ctypes.windll.user32
    # Untagged movement in the isolated desktop. Several packets of jitter
    # used to kill the task. Only the final deliberate move should pause it.
    time.sleep(0.15)
    for dx in [1, -1] * 5:
        user.mouse_event(0x2001, dx, 0, 0, 0)
        time.sleep(0.015)
    time.sleep(0.4)
    pt = POINT()
    if user.GetCursorPos(ctypes.byref(pt)):
        takeover.set()
        user.mouse_event(0x2001, 140 if pt.x < 200 else -140, 0, 0, 0)



class Handler(BaseHTTPRequestHandler):
    def reply(self, body, mime="text/html"):
        self.send_response(200)
        self.send_header("Content-Type", mime + "; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        url = urlsplit(self.path)
        if url.path == "/start":
            ready.set()
        if url.path == "/result" and parse_qs(url.query).get("q") == [QUERY]:
            visits.append(self.path)
            if not received.is_set():
                received.set()
                threading.Thread(target=move_during_page_load, daemon=True).start()
        self.reply(b"<title>Freefall browser test</title><h1>Local browser test</h1>")

    def do_POST(self):
        data = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if self.path != "/v1/chat/completions" or data["model"] != "browser-test":
            return self.send_error(404)
        answer = 'done "finished"\n'
        messages = json.dumps(data["messages"], ensure_ascii=False)
        if "[工作流核验]" in messages:
            if "image_url" not in messages:
                return self.send_error(400)
            checks.append(verified.is_set())
            answer = "PASS"
        elif "Verify the title of the local results page" in messages:
            if not resumed.is_set() or "image_url" not in messages or "finished" not in messages:
                return self.send_error(400)
            verified.set()
            answer = 'done "verified"\n'
        elif "[继续上次任务]" in messages:
            if not takeover.is_set() or "image_url" not in messages or "press return" not in messages:
                return self.send_error(400)
            resumed.set()
        elif not planned.is_set():
            if "image_url" not in messages:
                return self.send_error(400)
            planned.set()
            answer = (
                f'press ctrl+t\nwait 700\ntype "{base}/result?q={QUERY}"\n'
                'press return\nwait 2500\ndone "finished"\n'
            )
        chunk = json.dumps({"choices": [{"delta": {"content": answer}}]})
        self.reply(f"data: {chunk}\n\ndata: [DONE]\n\n".encode(), "text/event-stream")


if __name__ == "__main__":
    if os.environ.get("RUNNER_ENVIRONMENT") != "github-hosted" or os.name != "nt":
        raise SystemExit("Only run on a disposable GitHub-hosted Windows runner.")
    chrome = Path(os.environ["ProgramFiles"]) / "Google/Chrome/Application/chrome.exe"
    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server, tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as profile:
        base = f"http://127.0.0.1:{server.server_port}"
        threading.Thread(target=server.serve_forever, daemon=True).start()
        proc = subprocess.Popen([
            str(chrome), f"--user-data-dir={profile}", "--no-first-run", "--no-default-browser-check",
            "--disable-background-networking", "--disable-sync", "--disable-extensions",
            "--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1", "--new-window", base + "/start",
        ])
        try:
            if not ready.wait(25):
                raise RuntimeError("Chrome did not reach the local test page")
            time.sleep(2)
            subprocess.run([
                "cargo", "test", "--release", "--features", "custom-protocol", "--locked",
                "--manifest-path", "clients/windows-desktop/src-tauri/Cargo.toml", "--lib",
                "--", "--include-ignored", "--nocapture", "--test-threads=1",
            ], env=dict(os.environ, FREEFALL_TEST_CHROME_PID=str(proc.pid), FREEFALL_TEST_PLANNER=base), check=True, timeout=240)
            if not received.wait(5):
                raise RuntimeError("No matching navigation from Chrome")
            if checks != [False, True] or not verified.is_set() or len(visits) != 1:
                raise RuntimeError("Expected one submission and a fresh plan after resuming")
            print("Chrome submitted once, ignored jitter, resumed, verified both workflow steps and saved progress")
        finally:
            if proc.poll() is None:
                subprocess.run(["taskkill", "/PID", str(proc.pid), "/T", "/F"], check=False)
            server.shutdown()
