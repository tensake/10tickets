#!/usr/bin/env python3
"""A separate, loopback-only workload generator. See docs/benchmark.md."""
from collections import Counter, defaultdict
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager, nullcontext
import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import sqlite3
import statistics
import sys
import shutil
import threading
import time

from hook_probe import deliveries, sink
from local_test import BINARY, PASSWORD, Client, bootstrap, invite, login, scratch, server

USERS = ["tensake", "alex", "akira", "nadia", "mio"]
NOW = time.monotonic


def seed(data):
    """Use real access controls. Bulk-populate current-state tables while stopped."""
    with server(data, binary=data.parent / "tentickets") as (port, _):
        owner, workspace, project = bootstrap(port)
        actors = [owner] + [invite(owner, workspace, name) for name in USERS[1:]]
        tokens = [a.call("create_token", label="Codex", mode="write", password=PASSWORD)["token"]
                  for a in actors]
        for letter in "ABCDEFGHI":
            owner.call("create_project", workspace_id=workspace, name="Project " + letter, key="TEST" + letter)
    now = int(time.time())
    with sqlite3.connect(data / "10tickets.db") as db:
        db.execute("PRAGMA foreign_keys=ON")
        projects = db.execute("SELECT id,key FROM projects ORDER BY id").fetchall()
        authors = [row[0] for row in db.execute("SELECT id FROM users ORDER BY id")]
        for pid, key in projects:
            db.executemany("""INSERT INTO tickets(project_id, seq, key, title, description, status, created_at, updated_at)
                VALUES(?,?,?,?,?,?,?,?)""",
                ((pid, i, f"{key}-{i}", f"Session fixture {i}", "Проверка сессии 日本語",
                  "ready" if i % 3 else "backlog", now, now) for i in range(1, 1001)))
            db.execute("INSERT INTO ticket_sequence VALUES (?,1000) ON CONFLICT(project_id) DO UPDATE SET last_seq=1000", (pid,))
        tickets = db.execute("SELECT id,project_id FROM tickets ORDER BY id").fetchall()
        db.executemany("""INSERT INTO comments(project_id, ticket_id, author_id, body, created_at, updated_at)
            VALUES(?,?,?,?,?,?)""",
            ((pid, tid, uid, f"Track {tid} with review {uid}: Проверка готова. 見直し", now, now)
             for tid, pid in tickets for uid in authors))
        sizes = {table: db.execute(f"SELECT count(*) FROM {table}").fetchone()[0]
                 for table in ("users", "projects", "tickets", "comments")}
        if list(sizes.values()) != [5, 10, 10000, 50000]:
            raise RuntimeError(f"wrong fixture size: {sizes}")
    return project, [tid for tid, pid in tickets if pid == project][:5], tokens, sizes


def rss(pid):
    with open(f"/proc/{pid}/smaps_rollup") as f:
        return 1024 * int(next(line.split()[1] for line in f if line.startswith("Rss:")))


def hwm(pid):
    with open(f"/proc/{pid}/status") as f:
        return 1024 * int(next(line.split()[1] for line in f if line.startswith("VmHWM:")))


def cpu(pid):
    fields = Path(f"/proc/{pid}/stat").read_text().split()
    return (int(fields[13]) + int(fields[14])) / os.sysconf("SC_CLK_TCK")


class Metrics:
    def __init__(self):
        self.lock = threading.Lock()
        self.times = defaultdict(list)
        self.counts = Counter()
        self.errors = Counter()
        self.samples = []

    def inc(self, name):
        with self.lock:
            self.counts[name] += 1

    def timed(self, name, action, *args, **kwargs):
        start = NOW()
        result = action(*args, **kwargs)
        with self.lock:
            self.times[name].append((NOW() - start) * 1000)
        return result

    def run(self, job, *args, **kwargs):
        try:
            job(*args, **kwargs)
        except Exception as exc:
            # Never print response bodies, credentials or untrusted text.
            code = getattr(exc, "code", "-")
            with self.lock:
                self.errors[f"{job.__name__}: {type(exc).__name__} {code}"] += 1

    @contextmanager
    def sample(self, pid, interval=0.02):
        end = threading.Event()
        self.pid = pid
        self.samples.append(rss(pid))

        def monitor():
            while not end.wait(interval):
                self.samples.append(rss(pid))

        start, ticks = NOW(), cpu(pid)
        thread = threading.Thread(target=self.run, args=(monitor,))
        thread.start()
        try:
            yield
        finally:
            end.set()
            thread.join()
            self.samples.append(rss(pid))
            self.cpu_seconds = cpu(pid) - ticks
            self.seconds = NOW() - start
            self.high_water = hwm(pid)

    def result(self):
        def stats(xs):
            values = sorted(xs)
            return {"ok": len(values), **{f"p{p}_ms": round(values[math.ceil(len(values) * p / 100) - 1], 2)
                                         for p in (50, 95, 99, 100)}}

        return {"pid": self.pid, "seconds": round(self.seconds, 3), "cpu_seconds": round(self.cpu_seconds, 3),
                "cpu_one_core_pct": round(100 * self.cpu_seconds / self.seconds, 2),
                "rss_median_bytes": int(statistics.median(self.samples)),
                "rss_max_bytes": max(self.samples), "process_hwm_bytes": self.high_water,
                "samples": len(self.samples), "operations": {k: stats(v) for k, v in self.times.items()},
                "counts": dict(self.counts), "errors": dict(self.errors)}


def ordinary(data, fixture, seconds, idle, report, hooks=True):
    project, tickets, tokens, _ = fixture
    with (sink() if hooks else nullcontext((None, None))) as (url, received), \
            server(data, binary=data.parent / "tentickets", TEN_WEBHOOK_ALLOW_LOCAL=url) as (port, pid):
        members = [login(port, name) for name in USERS]
        agents = [Client(port, token) for token in tokens]
        revisions = []
        for client, tid in zip(members, tickets):
            client.call("list_tickets", project_id=project, limit=30)
            revisions.append(client.call("get_ticket", ticket_id=tid)["revision"])
        start_cursor = members[0].call("get_project_context", project_id=project)["cursor"]
        warm = Metrics()
        with warm.sample(pid, interval=0.1):
            time.sleep(idle)
        report["warm_idle"] = warm.result()
        stats = Metrics()
        done = threading.Event()

        def browser(i):
            client = members[i]
            step = 0
            revision = revisions[i]
            while not done.is_set():
                if step % 15 == 0:
                    joined = stats.timed("presence", client.call, "presence", project_id=project)
                    if len(joined["items"]) == 5:
                        stats.inc("all_five_online")
                result = stats.timed("board", client.call, "list_tickets", project_id=project, limit=30)
                if not result["items"]:
                    raise ValueError("no tickets")
                result = stats.timed("edit", client.call, "update_ticket", project_id=project, ticket_id=tickets[i],
                                     expected_revision=revision, priority=step % 5)
                revision = result["revision"]
                if done.wait(0.5):
                    return
                result = stats.timed("search", client.call, "search", project_id=project,
                                     query=["Session", "Проверка", "日本語"][step % 3], limit=10)
                if not result["items"]:
                    raise ValueError("search missed fixture")
                step += 1
                done.wait(0.5)

        def mcp(i):
            c = agents[i]
            version = stats.timed("mcp_init", c.initialize)
            stats.inc("negotiated_" + version)
            cursor = start_cursor
            while not done.is_set():
                changes = stats.timed("mcp_sync", c.tool, "get_changes", project_id=project, cursor=cursor, limit=20)
                cursor = changes.get("next_cursor") or cursor
                if done.wait(0.5):
                    return
                stats.timed("mcp_ticket", c.tool, "get_ticket", ticket_id=tickets[i])
                done.wait(0.5)

        def stream(i):
            c = members[i]
            last = start_cursor
            first = True
            events = 0
            while not done.is_set():
                url = f"/api/v1/events?project_id={project}"
                if first:
                    url += f"&cursor={last}"
                with c.open(url, headers={} if first else {"Last-Event-ID": str(last)}) as response:
                    stats.inc("sse_open" if first else "sse_reopen")
                    first = False
                    while not done.is_set():
                        line = response.readline()
                        if not line:
                            raise ConnectionError("unexpected EOF")
                        if line.startswith(b"data:"):
                            event = json.loads(line[5:])
                            if "id" not in event:
                                continue
                            if event["id"] <= last:
                                raise ValueError("replayed old event")
                            last = event["id"]
                            events += 1
                            stats.inc("sse_events")
                            if not events % 12:
                                break
            if not events:
                raise RuntimeError("no SSE data")

        def signin():
            step = 0
            while not done.is_set():
                who = USERS[step % 5]
                client = stats.timed("login", login, port, who)
                stats.timed("logout", client.call, "logout")
                step += 1
                done.wait(4)

        with stats.sample(pid), ThreadPoolExecutor(max_workers=17) as pool:
            for task in [stream, mcp, browser]:
                for idx in range(5):
                    pool.submit(stats.run, task, idx)
            pool.submit(stats.run, signin)
            if hooks:
                pool.submit(stats.run, deliveries, members[0], url, received, stats, done)
            try:
                time.sleep(seconds)
            finally:
                done.set()
                # Wake pending SSE readers at the end, including a final reconnect.
                stats.run(members[0].call, "create_inbox_item", project_id=project, text="load run complete")
        if not stats.counts["all_five_online"]:
            stats.errors["missing concurrent online users"] += 1
        if seconds >= 10 and stats.counts["sse_reopen"] < 5:
            stats.errors["insufficient SSE reconnects"] += 1
        report["ordinary"] = stats.result()
        report["ordinary"]["last_rss_bytes"] = rss(pid)
        cool = Metrics()
        # If the scheduler spills memory, allow a moment to quiesce but report last RSS above.
        time.sleep(0.25)
        with cool.sample(pid, interval=0.1):
            time.sleep(idle)
        report["after_idle"] = cool.result()


def stress(data, fixture, report, uploads=True):
    project, tickets, _, _ = fixture
    for phase in (["login_burst", "upload_burst"] if uploads else ["login_burst"]):
        with server(data, binary=data.parent / "tentickets") as (port, pid):
            users = [login(port, name) for name in USERS]
            stats = Metrics()

            def sign(i):
                stats.timed("login", login, port, USERS[i % 5])

            def upload(i):
                payload = bytes([i]) * 1048576
                client = users[i % 5]
                meta = stats.timed("upload", client.upload, project, tickets[i % 5], payload)
                body = stats.timed("download", client.get, "/api/v1/attachments/" + str(meta["id"]))
                if body != payload:
                    raise ValueError("attachment round-trip mismatch")

            with stats.sample(pid), ThreadPoolExecutor(max_workers=10 if phase == "login_burst" else 2) as pool:
                for i in range(30 if phase == "login_burst" else 15):
                    pool.submit(stats.run, sign if phase == "login_burst" else upload, i)
            report[phase] = stats.result()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--seconds", type=int, default=120)
    parser.add_argument("--idle", type=int, default=10)
    parser.add_argument("--runs", type=int, default=1)
    parser.add_argument("--skip-hooks", action="store_true", help="intermediate builds only")
    parser.add_argument("--skip-uploads", action="store_true", help="intermediate builds only")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    if min(args.seconds, args.idle, args.runs) < 1:
        parser.error("all intervals and counts must be positive")
    with BINARY.open("rb") as binary:
        sha = hashlib.file_digest(binary, "sha256").hexdigest()
    cpu_name = next((s.split(":", 1)[1].strip() for s in Path("/proc/cpuinfo").read_text().splitlines()
                     if s.startswith("model name")), platform.machine())
    result = {"binary_sha256": sha, "platform": platform.platform(), "cpu": cpu_name,
              "logical_cpus": os.cpu_count(), "os": platform.freedesktop_os_release()["PRETTY_NAME"],
              "page_size": os.sysconf("SC_PAGESIZE"), "duration": args.seconds, "runs": [],
              "not_exercised": (["webhooks"] if args.skip_hooks else []) + (["uploads"] if args.skip_uploads else [])}
    failed = False
    for _ in range(args.runs):
        with scratch("bench") as directory:
            copy = Path(directory) / "tentickets"
            shutil.copy2(BINARY, copy)
            with copy.open("rb") as check:
                if hashlib.file_digest(check, "sha256").hexdigest() != sha:
                    raise RuntimeError("binary changed during run")
            data = Path(directory) / "data"
            fixture = seed(data)
            record = {"seed": fixture[-1]}
            ordinary(data, fixture, args.seconds, args.idle, record, not args.skip_hooks)
            stress(data, fixture, record, not args.skip_uploads)
            result["runs"].append(record)
            idle = record["warm_idle"]
            active = record["ordinary"]
            print(f'Idle max {idle["rss_max_bytes"]} B; ordinary max {active["rss_max_bytes"]} B; '
                  f'process HWM {active["process_hwm_bytes"]} B', file=sys.stderr)
            failed |= any(v.get("errors") for v in record.values())
            failed |= max(idle["rss_max_bytes"], record["after_idle"]["rss_max_bytes"]) >= 15_000_000
            failed |= max(active["rss_max_bytes"], active["process_hwm_bytes"]) >= 50_000_000
    output = json.dumps(result, indent=2, sort_keys=True)
    if args.output:
        args.output.write_text(output + "\n")
    print(output)
    raise SystemExit(int(failed))
