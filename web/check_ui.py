#!/usr/bin/env python3
"""Additional release UI checks. Disposable Chrome profile, data and downloads."""
import json
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "scripts"))
from browser import browser, wait_for
from local_test import PASSWORD, bootstrap, invite, scratch, server


def press(page, text):
    item = wait_for(lambda: page.read(
        """Array.from(document.querySelectorAll("summary,button")).find(
            t => t.textContent.trim() === arguments[0] && t.checkVisibility())""", text), text)
    page.command("/element/" + next(iter(item.values())) + "/click")


def check_project(a, base, root, owner):
    a.visit(base + "project")
    a.contains("Workspace members")
    press(a, "Outgoing webhooks")
    a.find("form#new-hook")  # No network deliveries from this test.
    press(a, "Diagnostics")
    a.contains("SQLite")
    a.command("/goog/cdp/execute", {"cmd": "Browser.setDownloadBehavior",
              "params": {"behavior": "allow", "downloadPath": str(root)}})
    press(a, "Export project")
    for label, ext in [("JSON", "json"), ("Markdown", "md")]:
        press(a, label)
        file = root / f"10tickets-1.{ext}"
        wait_for(file.is_file, f"download {label}")
        data = file.read_text()
        if ext == "json":
            assert any(item["kind"] == "ticket" for item in json.loads(data)["items"])
        else:
            assert "## ticket" in data
    press(a, "Ticket types")
    a.read("""Array.from(document.querySelectorAll("details[open] details > summary"))
                .find(t => t.textContent==="Add").click()""")
    a.form("details[open] details[open] form:has([name=colour])",
           name="Work item", colour="green", icon="star")
    wait_for(lambda: any(t["name"] == "Work item"
             for t in owner.call("get_project_context", project_id=1)["types"]), "workflow saved")
    wait_for(lambda: a.read('Array.from(document.querySelectorAll("summary")).some(t=>t.textContent==="Work item")'),
             "workflow form reloaded")
    a.read("""Array.from(document.querySelectorAll("summary"))
                .find(t => t.textContent.toLowerCase().startsWith("alex")).click()""")
    press(a, "Transfer project ownership")
    a.type("details[open] details[open] form[method=post] [name=password]", PASSWORD)
    press(a, "Transfer project")
    a.command("/alert/accept")
    wait_for(lambda: owner.call("get_project", project_id=1)["owner_id"] == 2, "owner changed")
    print("Diagnostics, JSON and Markdown exports, ticket type creation and owner transfer passed")


def check_threads(a, base, owner, member):
    scope = {"project_id": 1, "ticket_id": 1}
    member.call("add_comment", **scope, parent_id=1, body="@tensake second-level reply")
    owner.call("add_comment", **scope, parent_id=2, body="Third level")
    a.visit(base + "home")
    a.click("#personal-updates .event")
    a.contains("second-level reply")
    a.find('#comment-2[data-depth="1"]')
    a.find('#comment-3[data-depth="2"]')
    a.click("#comment-3 details > summary")
    a.click("#comment-3 details details > summary")
    a.contains("Inspect")
    a.click("#comment-3 details[open] > button")
    wait_for(lambda: a.read('!document.querySelector("#comment-3")'), "comment archived")
    a.click("[name=archived-comments]")
    a.contains("Third level")
    a.click("#comment-3 details > summary")
    a.click("#comment-3 details[open] > button")
    wait_for(lambda: len(owner.call("list_comments", **scope)["items"]) == 3, "comment restored")
    a.visit(base + "trash")
    a.click('a[href="#/1/docs/archived"]')
    a.contains("Show archived")
    assert a.read("document.querySelector('main input[type=checkbox]').checked")
    print("Home mentions, nested replies, history, comment archive/restore and Trash links passed")


def check_scroll(a, base):
    a.visit(base + "list")
    row = "#list-ticket-7"
    a.find(row)
    a.read("document.querySelector(arguments[0]).scrollIntoView({block:'center'})", row)
    y = a.read("window.scrollY")
    assert y > 250
    for browser_back in [False, True]:
        a.click(row)
        a.contains("Back to list")
        if browser_back:
            a.command("/back")
        else:
            a.click(".ticket-actions a")
        a.find(row)
        wait_for(lambda: a.read("Math.abs(window.scrollY - arguments[0]) < 2", y), "list position")
        assert a.read("document.activeElement.matches(arguments[0])", row)
    print("Long list returns to its selected row on link and browser back")


def test(root, port):
    owner, workspace, project = bootstrap(port)
    member = invite(owner, workspace)
    base = f"http://127.0.0.1:{port}/#/{project}/"
    for index in range(40):
        owner.call("create_ticket", project_id=project, title=f"Validation {index}", status="ready")
    with browser(root, 1366) as a:
        a.visit(base + "home")
        a.form("#login", username="tensake", password=PASSWORD)
        a.find("#search")
        check_scroll(a, base)
        member.call("presence", project_id=1, ticket_id=1)
        a.visit(base + "ticket/1")
        a.contains("viewing this ticket")
        a.click("form:has(.chooser [name=other_id]) button.choose")
        a.click(".choices button")
        a.click("form:has(.chooser [name=other_id]) button[type=submit]")
        a.contains("Unlink")
        assert owner.call("get_ticket", ticket_id=1, project_id=1)["blocked_by"]
        a.form("#comment", body="**Checked** this.")
        a.contains("Checked")
        a.visit(base + "docs")
        a.form("form:has(textarea[name=body])", title="Policy", body="Literal <script>no()</script>")
        a.contains("Links & backlinks")
        assert a.read('document.querySelector(".ak-markdown").innerText.includes("<script>")')
        a.visit(base + "discussion")
        a.form("form:has(textarea[name=body])", title="Question", body="One question")
        a.contains("One question")
        print("Presence, linked tickets, comment, safe Markdown and discussion passed")
        check_project(a, base, root, owner)
        check_threads(a, base, owner, member)
        a.viewport(375)
        a.click("#menu")
        a.find('#menu[aria-expanded="true"]')
        a.click('#rail a[href="#/1/board"]')
        a.find("#board")
        a.find('#menu[aria-expanded="false"]')
        a.fits()
        print("Responsive menu breakpoint, drawer dismissal and board fit passed")


if __name__ == "__main__":
    with scratch("ui") as tmp:
        folder = Path(tmp)
        with server(folder / "data") as (port, _):
            test(folder, port)
