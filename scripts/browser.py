#!/usr/bin/env python3
"""Linux browser checks: two disposable profiles, ChromeDriver W3C protocol, no npm."""
from contextlib import contextmanager
from http.client import HTTPConnection
import json
import os
from pathlib import Path
import shutil
import subprocess
import time

from local_test import Client, PASSWORD, SETUP, free_port, login, scratch, server


def wait_for(predicate, label, timeout=10):
    until = time.monotonic() + timeout
    while time.monotonic() < until:
        result = predicate()
        if result:
            return result
        time.sleep(0.07)
    raise AssertionError("timed out: " + label)


class Browser:
    def __init__(self, port):
        self.port = port
        self.base = ""

    def command(self, name, data=None, method="POST"):
        conn = HTTPConnection("127.0.0.1", self.port, timeout=20)
        try:
            conn.request(method, self.base + name, json.dumps(data or {}) if method == "POST" else None,
                         {"Content-Type": "application/json"})
            response = conn.getresponse()
            value = json.load(response)["value"]
            if response.status != 200:
                raise RuntimeError(f"{name}: {value['error']}")
            return value
        finally:
            conn.close()

    def visit(self, url):
        self.command("/url", {"url": url})

    def read(self, expression, *args):
        return self.command("/execute/sync", {"script": "return " + expression, "args": args})

    def find(self, selector):
        node = wait_for(lambda: self.read("document.querySelector(arguments[0])", selector), selector)
        return "/element/" + next(iter(node.values()))

    def click(self, selector):
        self.command(self.find(selector) + "/click")

    def type(self, selector, text):
        self.command(self.find(selector) + "/value", {"text": text})

    def form(self, selector, **fields):
        for key, value in fields.items():
            self.type(selector + f" [name={key}]", value)
        self.click(selector + " button[type=submit]")

    def contains(self, text):
        wait_for(lambda: self.read("document.body.innerText.includes(arguments[0])", text), text)

    def viewport(self, width):
        self.command("/goog/cdp/execute", {"cmd": "Emulation.setDeviceMetricsOverride",
                     "params": {"width": width, "height": 840, "deviceScaleFactor": 1, "mobile": width < 600}})

    def fits(self):
        assert self.read("document.documentElement.scrollWidth <= window.innerWidth + 1"), "page overflow"

    def shortcut(self):
        self.command("/actions", {"actions": [{"type": "key", "id": "keys", "actions": [
            {"type": "keyDown", "value": "\ue009"}, {"type": "keyDown", "value": "k"},
            {"type": "keyUp", "value": "k"}, {"type": "keyUp", "value": "\ue009"}
        ]}]})
        wait_for(lambda: self.read('document.activeElement.id === "search"'), "Ctrl+K")


@contextmanager
def browser(root, width):
    b = Browser(free_port())
    driver = subprocess.Popen(["chromedriver", f"--port={b.port}"], cwd=root, stdout=subprocess.DEVNULL,
                              stderr=subprocess.DEVNULL, stdin=subprocess.DEVNULL)
    try:
        def ready():
            if driver.poll() is not None:
                raise RuntimeError("ChromeDriver did not start")
            try:
                return b.command("/status", method="GET")["ready"]
            except OSError:
                return False

        wait_for(ready, "ChromeDriver")
        binary = os.getenv("TEN_TEST_CHROME") or shutil.which("chromium") or shutil.which("google-chrome")
        chrome = {"args": ["--headless", "--no-first-run", "--disable-background-networking",
                           "--disable-sync", "--disable-default-apps", "--disable-extensions",
                           "--disable-component-update", "--disable-dev-shm-usage",
                           f"--user-data-dir={root.resolve() / str(b.port)}"]}
        if binary:
            chrome["binary"] = binary
        session = b.command("/session", {"capabilities": {"alwaysMatch": {
            "browserName": "chrome", "goog:chromeOptions": chrome,
        }}})
        b.base = "/session/" + session["sessionId"]
        b.viewport(width)
        yield b
    finally:
        try:
            if b.base:
                b.command("", method="DELETE")
        finally:
            driver.terminate()
            driver.wait(timeout=10)


def test(root, port):
    url = f"http://127.0.0.1:{port}/"
    with browser(root, 1366) as a, browser(root, 390) as b:
        a.visit(url)
        a.form("#bootstrap", setup_key=SETUP, username="tensake", password=PASSWORD,
               workspace="Test team", project="Project")
        a.click("#copy-secret-dismiss")
        a.find("#search")
        a.shortcut()
        a.fits()
        a.viewport(390)
        a.find('#menu[aria-expanded="false"]')
        a.click("#menu")
        a.find('#menu[aria-expanded="true"]')
        a.click('#rail a[href$="/tickets"]')
        a.find('#menu[aria-expanded="false"]')
        a.find(".ticket-results")
        a.fits()
        a.viewport(1366)
        a.find('#menu[aria-expanded="true"]')
        full_rail = a.read('document.querySelector("#rail").getBoundingClientRect().width')
        assert a.read('Array.from(document.querySelectorAll("#rail select")).filter(el => el.labels.length).length') == 2
        a.click("#menu")
        a.find('#menu[aria-expanded="false"]')
        wait_for(lambda: a.read('document.querySelector(".frame").getAnimations().length === 0'), "rail folded")
        compact_rail = a.read('document.querySelector("#rail").getBoundingClientRect().width')
        assert 40 <= compact_rail < full_rail / 2, "collapsed sidebar should remain visible as a slim rail"
        a.click('#rail a[href$="/ideas"]')
        a.find(".ideas-intro")
        a.click('#rail a[href$="/tickets"]')
        a.find("#board")
        a.click("#menu")
        a.find('#menu[aria-expanded="true"]')
        a.fits()
        print("Resizing and reopening the navigation drawer preserved its accessible state")
        owner = login(port)
        workspace = owner.call("list_workspaces")["items"][0]["id"]
        project = owner.call("list_projects", workspace_id=workspace)["items"][0]["id"]
        code = owner.call("create_invite", workspace_id=workspace, role="member", password=PASSWORD)["invite"]
        b.visit(url + "#invite=" + code)
        b.form("#join", username="Alex", password=PASSWORD)
        b.click("#copy-secret-dismiss")
        print("Browser bootstrap, keyboard and invitation passed")
        session = login(port, "Alex").call("create_ticket", project_id=project, title="Sessions", status="active")
        source = "Сессии уже делает Алекс. Нужны вход через GitHub и восстановление пароля. 2FA потом."
        owner.call("create_inbox_item", project_id=project, text=source)
        board = url + f"#/{project}/board"
        for client in (a, b):
            client.visit(board)
            client.find("#board")
        a.fits()
        b.fits()
        marker = "Session priority <em>literal</em>"
        probe = owner.call("create_ticket", project_id=project, title=marker, status="ready",
                           description='**Preview**\n\n<img src=x onerror="void(0)"> [bad](javascript:void(0))')
        for client in (a, b):
            client.contains(marker)
            client.fits()
        for selector in ("#board .lane", "#board .card"):
            assert a.read("getComputedStyle(document.querySelector(arguments[0])).borderTopWidth", selector) == "0px"
        assert a.read('getComputedStyle(document.querySelector("#board .card")).backgroundColor !== getComputedStyle(document.querySelector("#board .lane")).backgroundColor')
        print("Both boards updated live; literal markup and narrow viewport passed")
        # The harness, never 10Tickets, decides how to interpret the source.
        token = owner.call("create_token", label="Codex", mode="write", password=PASSWORD)
        agent = Client(port, token["token"])
        agent.initialize()
        inbox = agent.tool("list_inbox", project_id=project)["items"][0]
        assert inbox["text"] == source
        lease = agent.tool("claim_inbox_item", inbox_id=inbox["id"])
        batch = dict(project_id=project, inbox_id=inbox["id"], claim_id=lease["claim_id"],
                     expected_revision=lease["revision"], idempotency_key="demo-retry",
                     create=[{"title": "GitHub login", "status": "ready"},
                             {"title": "Recovery", "status": "ready"}],
                     ideas=["2FA"], link=[session["id"]])
        result = agent.tool("process_inbox_item", **batch)
        assert agent.tool("process_inbox_item", **batch) == result
        assert [i["title"] for i in agent.tool("list_ideas", workspace_id=workspace)["items"]] == ["2FA"]
        ticket = result["created"][0]
        ref = f'.card[href$="/ticket/{ticket["id"]}"]'
        for client in (a, b):
            client.find(".lane:has([data-category=ready]) " + ref)
        claim = agent.tool("claim_ticket", ticket_id=ticket["id"])
        for client in (a, b):
            client.find(ref + " .lease .actor")
            client.contains("Codex")
        agent.tool("report_progress", ticket_id=ticket["id"], claim_id=claim["claim_id"],
                   text="Handed off for review")
        agent.tool("complete_ticket", ticket_id=ticket["id"], claim_id=claim["claim_id"],
                   expected_revision=ticket["revision"], evidence="Sample report only")
        for client in (a, b):
            client.find(".lane:has([data-category=done]) " + ref)
            client.fits()
        b.visit(url + f"#/{project}/ticket/{ticket['id']}")
        b.contains("Handed off for review")
        b.contains("Codex")
        print("Real Inbox → MCP batch, retry, attributed claim and completion on both boards passed")
        a.visit(url + f"#/{project}/ticket/{probe['id']}")
        a.contains("Preview")
        assert not a.read("""document.querySelector('main [onerror], main [href^="javascript:"], main script')""")
        a.click("#edit-ticket-button")
        a.type("#edit-ticket [name=title]", " unsent")
        owner.call("update_ticket", ticket_id=probe["id"], expected_revision=probe["revision"], title="Remote")
        a.find(".sync")
        a.form("#edit-ticket")
        a.contains("Someone edited")
        assert a.read('document.querySelector("#edit-ticket [name=title]").value').endswith(" unsent")
        assert owner.call("get_ticket", ticket_id=probe["id"])["title"] == "Remote"
        print("Hostile Markdown stayed inert and stale editing preserved the unsent draft")
        a.visit(url + f"#/{project}/settings")
        a.find("#profile")
        a.click('a[href$="/settings/appearance"]')
        a.click("#preferences select[name=locale] option[value=ja]")
        a.contains("変更は自動的に保存されます")
        a.command("/refresh")
        a.find("html[lang=ja] #preferences")
        a.contains("チケット")
        a.fits()
        a.click("#preferences .ak-theme-card:has(input[value=light])")
        a.click("#preferences select[name=locale] option[value=ru]")
        a.contains("Настройки сохраняются автоматически")
        a.command("/refresh")
        a.find("html[lang=ru] .ak-ui[data-ak-theme=light]")
        a.contains("Настройки сохраняются автоматически")
        b.find("html[lang=en] .ak-ui[data-ak-theme=catppuccin-mocha]")
        print("Japanese and Russian preferences and independent persisted themes passed")
        a.visit(board)
        a.find("#board")
        assert a.read('getComputedStyle(document.querySelector("#board .lane")).borderTopWidth') == "0px"
        second = owner.call("create_project", workspace_id=workspace, key="TWO", name="Second project")["id"]
        other = owner.call("create_workspace", name="Second workspace")["id"]
        other_project = owner.call("create_project", workspace_id=other, key="OTH", name="Other project")["id"]
        a.command("/refresh")
        for kind, value, dest in (("project", second, second), ("workspace", other, other_project)):
            selector = f"#rail #{kind}-select"
            if kind == "workspace":
                a.click("#menu")
                a.find('.frame.collapsed #rail')
            # Exercise the native keyboard picker, including proper change handling.
            a.find(f'{selector} option[value="{value}"]')
            a.command(a.find(selector) + "/value", {"text": "\ue010\ue007"})
            wait_for(lambda: a.read("location.hash") == f"#/{dest}/home", "selector changes project")
        a.fits()
        print("Workspace and project selectors switch correctly by keyboard")


if __name__ == "__main__":
    with scratch("chrome") as tmp:
        root = Path(tmp)
        with server(root / "data") as (port, _):
            test(root, port)
