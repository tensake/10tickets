#!/usr/bin/env python3
"""Verify a real native install, token permissions and a cold backup/restore."""
from pathlib import Path
import hashlib
import os
import sqlite3

from local_test import ApiError, Client, PASSWORD, invite, login, scratch, server
from snapshot import snapshot


def denied(operation):
    try:
        operation()
    except ApiError as e:
        if e.status not in (401, 403, 404):
            raise
    else:
        raise AssertionError("request should have been rejected")


def check(root):
    data = root / "private"
    with server(data, TEN_SETUP_KEY=None) as (port, _):
        key = data / "setup.key"
        assert key.stat().st_mode & 0o777 == 0o600
        owner = Client(port)
        assert owner.call("me")["bootstrap"] is True
        for path in ("/", "/mark.svg", "/start.js", "/snow.js", "/tickets.js", "/tickets_bg.wasm",
                     "/aikyatchi.css", "/aikyatchi.js", "/app.css"):
            asset = owner.get(path)
            assert asset and (not path.endswith(".wasm") or asset.startswith(b"\0asm"))
        info = owner.call("bootstrap", setup_key=key.read_text().strip(), username="tensake",
                          password=PASSWORD, workspace="Test", project="Demo", key="TEN")
        assert not key.exists() and info["recovery_code"] and info["user"]["username"] == "tensake"
        workspace, project = info["workspace_id"], info["project_id"]
        friend = invite(owner, workspace)
        assert not Client(port).call("me")["bootstrap"]
        secret = owner.call("create_token", label="Codex", mode="read", password=PASSWORD)
        reader = Client(port, secret["token"])
        assert reader.call("get_project", project_id=project)["key"] == "TEN"
        denied(lambda: reader.call("create_ticket", project_id=project, title="Not allowed"))
        private = owner.call("create_project", workspace_id=workspace, key="SEC", name="Restricted", private=True)["id"]
        ticket = owner.call("create_ticket", project_id=private, title="Restricted note")["id"]
        owner.call("add_comment", ticket_id=ticket, project_id=private, body="Review 権限 Привет")
        payload = os.urandom(102401)
        file = owner.upload(private, ticket, payload)
        file_url = "/api/v1/attachments/" + str(file["id"])
        assert hashlib.sha256(payload).hexdigest() == file["sha256"]
        assert owner.get(file_url) == payload
        denied(lambda: friend.get(file_url))
        denied(lambda: reader.upload(private, ticket, payload))
        denied(lambda: Client(port).get(file_url))
        denied(lambda: friend.call("get_ticket", ticket_id=ticket))
        assert friend.call("search", query="権限")["items"] == []
        owner.call("revoke_token", token_id=secret["id"], password=PASSWORD)
        denied(lambda: reader.call("get_project", project_id=project))
        expected = owner.call("get_ticket", ticket_id=ticket)
    print("Setup key, generated assets, accounts, permissions, revoked token and files passed")
    backup, restored = root / "backup", root / "restored"
    snapshot("backup", data, backup)
    snapshot("restore", backup, restored)
    with sqlite3.connect(data / "10tickets.db") as db, sqlite3.connect(restored / "10tickets.db") as copy:
        for table in ["users", "members", "sessions", "projects", "tickets", "comments", "events", "audit"]:
            sql = f"SELECT * FROM {table} ORDER BY rowid"
            assert db.execute(sql).fetchall() == copy.execute(sql).fetchall(), table
    with server(restored) as (port, _):
        after = login(port)
        assert after.call("get_ticket", ticket_id=ticket) == expected
        assert after.get(file_url) == payload
        denied(lambda: login(port, "Alex").get(file_url))
    # A damaged source must not produce an apparently valid backup.
    (data / "attachments" / file["sha256"]).write_bytes(bytes(len(payload)))
    try:
        snapshot("backup", data, root / "bad-source")
    except ValueError as exc:
        assert "attachment" in str(exc)
    else:
        raise AssertionError("damaged attachment accepted")
    assert not (root / "bad-source").exists()
    # Damage only this disposable fixture, then ensure the restore fails closed.
    (backup / "data" / "tamper").write_bytes(b"unexpected file")
    try:
        snapshot("restore", backup, root / "bad")
    except ValueError as exc:
        assert "checksum" in str(exc)
    else:
        raise AssertionError("damaged backup accepted")
    assert not (root / "bad").exists()
    print("Restored database, authorisation, file checksum and tamper detection passed")


if __name__ == "__main__":
    with scratch("verify") as tmp:
        check(Path(tmp))
