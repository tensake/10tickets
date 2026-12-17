#!/usr/bin/env python3
"""Test a local image by ID. An ephemeral loopback port and tmpfs, no persistent volume."""
import json
from pathlib import Path
import re
import subprocess
import sys
import time

from local_test import Client, PASSWORD, free_port


def docker(*args):
    return subprocess.check_output(["docker", "--host", "unix:///var/run/docker.sock", *args], text=True).strip()


def cgroup(pid):
    # Report the app container's cgroup, not the generator or the entire daemon.
    try:
        entry = Path(f"/proc/{pid}/cgroup").read_text().splitlines()[0]
        _, _, path = entry.split(":", 2)
        if path.startswith("/") and path != "/" and ".." not in Path(path).parts:
            root = Path("/sys/fs/cgroup") / path.lstrip("/")
            return {name: int((root / name).read_text()) for name in ("memory.current", "memory.peak")}
    except (ValueError, OSError):
        pass
    return {}


def check(image):
    if not re.fullmatch("sha256:[a-f0-9]{64}", image):
        raise ValueError("use the sha256 image ID from the local build")
    port = free_port()
    client = Client(port)
    cid = docker("run", "--rm", "--pull=never", "--detach", "--read-only", "--cap-drop=ALL",
                 "--security-opt", "no-new-privileges", "--tmpfs", "/data:uid=10001,gid=10001,mode=0700",
                 "-p", f"127.0.0.1:{port}:7310", "-e", f"TEN_ORIGIN={client.origin}", image)
    if not re.fullmatch("[a-f0-9]{64}", cid):
        raise RuntimeError("failed to start the disposable container")
    try:
        for _ in range(100):
            try:
                health = json.loads(client.get("/health"))
                break
            except OSError:
                time.sleep(0.1)
        else:
            raise RuntimeError("container never became healthy")
        assert health["ok"] and client.get("/tickets_bg.wasm").startswith(b"\0asm")
        key = docker("exec", cid, "cat", "/data/setup.key")
        member = client.call("bootstrap", setup_key=key, username="operator", password=PASSWORD,
                             workspace="Local", project="Demo", key="TEN")
        issue = client.call("create_ticket", project_id=member["project_id"], title="Container check")
        data = b"test attachment"
        attach = client.upload(member["project_id"], issue["id"], data)
        assert client.get(attach["download_path"]) == data
        pid = int(docker("inspect", "--format", "{{.State.Pid}}", cid))
        stats = cgroup(pid) or {"docker_stats": docker("stats", "--no-stream", "--format", "{{.MemUsage}}", cid)}
        print("Local container: health, WASM, bootstrap, ticket and attachment OK", health, stats)
    finally:
        docker("stop", "--time", "10", cid)


if __name__ == "__main__":
    check(sys.argv[1])
