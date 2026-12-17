"""Isolated Linux test runs. Never connect to a configured instance, proxy or cloud service."""
from contextlib import contextmanager
from http.client import HTTPConnection
from http.cookies import SimpleCookie
import json
import os
from pathlib import Path
import secrets
import signal
import socket
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
BINARY = Path(os.getenv("TEN_TEST_BINARY", ROOT / "target/release/tentickets")).resolve()
SETUP = secrets.token_urlsafe(32)
PASSWORD = secrets.token_urlsafe(20)


def scratch(name):
    root = ROOT / "target"
    root.mkdir(exist_ok=True)
    return tempfile.TemporaryDirectory(prefix=f"tentickets-{name}-", dir=root)


def free_port():
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        return probe.getsockname()[1]


class ApiError(RuntimeError):
    def __init__(self, operation, status, code):
        self.code, self.status = code, status
        super().__init__(f"{operation}: {status} {code}")


class Client:
    """One fresh loopback connection per request. Retain only cookie/CSRF or a single token."""
    def __init__(self, port, token=None):
        self.port = port
        self.origin = f"http://127.0.0.1:{port}"
        self.headers = {"Origin": self.origin}
        if token:
            self.headers["Authorization"] = f"Bearer {token}"
        self.seq = 0

    @contextmanager
    def open(self, path, body=None, headers=None):
        conn = HTTPConnection("127.0.0.1", self.port, timeout=15)
        try:
            conn.request("POST" if body is not None else "GET", path, body, self.headers | (headers or {}))
            with conn.getresponse() as response:
                if not 200 <= response.status < 300:
                    try:
                        code = json.loads(response.read(4096))["error"]["code"]
                    except (ValueError, TypeError, KeyError):
                        code = "request failed"
                    raise ApiError(path.split("?")[0], response.status, code)
                cookie = SimpleCookie()
                for header in response.headers.get_all("Set-Cookie", []):
                    cookie.load(header)
                if cookie:
                    self.headers["Cookie"] = "; ".join(f"{k}={v.value}" for k, v in cookie.items())
                yield response
        finally:
            conn.close()

    def request(self, path, data, headers=None):
        with self.open(path, json.dumps(data).encode(), {"Content-Type": "application/json"} | (headers or {})) as response:
            value = json.load(response)
            if "csrf" in value and value["csrf"]:
                self.headers["X-CSRF-Token"] = value["csrf"]
            return value

    def call(self, operation, **fields):
        return self.request("/api/v1/" + operation, fields)

    def rpc(self, method, params):
        self.seq += 1
        msg = {"jsonrpc": "2.0", "method": method, "params": params}
        if method != "notifications/initialized":
            msg["id"] = self.seq
        with self.open("/mcp", json.dumps(msg).encode(), {
            "Content-Type": "application/json", "Accept": "application/json, text/event-stream",
            "MCP-Protocol-Version": "2025-11-25",
        }) as response:
            if "id" not in msg:
                response.read()
                return
            obj = json.load(response)
        if obj.get("id") != self.seq or "error" in obj or obj["result"].get("isError"):
            raise RuntimeError(f"MCP error: {params.get('name', method)}")
        return obj["result"]

    def initialize(self):
        info = self.rpc("initialize", {"protocolVersion": "2025-11-25", "capabilities": {},
                    "clientInfo": {"name": "10tickets-fixture", "version": "1.0"}})
        self.rpc("notifications/initialized", {})
        return info["protocolVersion"]

    def tool(self, name, **fields):
        return self.rpc("tools/call", {"name": name, "arguments": fields})["structuredContent"]

    def upload(self, project, ticket, payload):
        url = f"/api/v1/attachments?project_id={project}&ticket_id={ticket}&filename=example.bin"
        with self.open(url, payload, {"Content-Type": "application/octet-stream"}) as response:
            return json.load(response)

    def get(self, path):
        with self.open(path) as response:
            return response.read()


@contextmanager
def server(data, binary=BINARY, **options):
    """Start the exact test binary, not cargo run. Leave the user's normal server untouched."""
    port = free_port()
    origin = f"http://127.0.0.1:{port}"
    env = {"TMPDIR": str(data.parent), "PATH": os.environ.get("PATH", ""), "TEN_BIND": f"127.0.0.1:{port}",
           "TEN_ORIGIN": origin, "TEN_SETUP_KEY": SETUP, "TEN_DATA": str(data),
           "TEN_ASSETS": os.environ.get("TEN_TEST_ASSETS", str(ROOT / "web/dist")), **options}
    env = {k: v for k, v in env.items() if v is not None}
    with tempfile.TemporaryFile(dir=data.parent) as log:
        proc = subprocess.Popen([str(binary)], stdin=subprocess.DEVNULL, env=env,
                                stdout=log, stderr=log, cwd=data.parent)
        try:
            for _ in range(200):
                if proc.poll() is not None:
                    raise RuntimeError(f"server exited at startup ({proc.returncode}); check migrations and configuration")
                try:
                    Client(port).get("/health")
                    break
                except OSError:
                    time.sleep(0.05)
            else:
                raise TimeoutError("local server not ready")
            yield port, proc.pid
            if proc.poll() is not None:
                raise RuntimeError("server exited unexpectedly")
        finally:
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait()
                    raise
                if proc.returncode not in (0, -signal.SIGTERM):
                    raise RuntimeError(f"shutdown failed: {proc.returncode}")


def bootstrap(port):
    owner = Client(port)
    owner.call("bootstrap", setup_key=SETUP, username="tensake", password=PASSWORD,
               workspace="Flight lab", project="Control panel", key="TEN")
    workspace = owner.call("list_workspaces")["items"][0]["id"]
    project = owner.call("list_projects", workspace_id=workspace)["items"][0]["id"]
    return owner, workspace, project


def invite(owner, workspace, username="Alex", role="member"):
    link = owner.call("create_invite", workspace_id=workspace, role=role, password=PASSWORD)["invite"]
    member = Client(owner.port)
    member.call("accept_invite", invite=link, username=username, password=PASSWORD)
    return member


def login(port, username="tensake"):
    user = Client(port)
    user.call("login", username=username, password=PASSWORD)
    return user
