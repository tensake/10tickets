#!/usr/bin/env python3
"""Additional release UI checks. Disposable Chrome profile, data and downloads."""
import json
import re
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "scripts"))
from browser import browser, wait_for
from local_test import ApiError, Client, PASSWORD, bootstrap, invite, scratch, server


def press(page, text):
    item = wait_for(lambda: page.read(
        """Array.from(document.querySelectorAll("summary,button")).find(
            t => t.textContent.trim() === arguments[0] && t.checkVisibility())""", text), text)
    page.command("/element/" + next(iter(item.values())) + "/click")


def check_agent(root, port):
    owner, _, pid = bootstrap(port)
    with browser(root, 1366) as a:
        a.visit(f"{owner.origin}/#/{pid}/settings/authentication")
        a.form("#login", username="tensake", password=PASSWORD)
        a.find("#create-token")
        # Simulate denied access first. Keep the test credential off the system clipboard.
        a.read("""void Object.defineProperty(navigator, "clipboard", {value:{
          writeText: async text => {
            if (!window.allowCopy) throw new DOMException("denied", "NotAllowedError")
            window.copied = text
          }
        }})""")
        a.find('#connect-agent.ak-button[data-variant=secondary]')
        a.command("/goog/cdp/execute", {"cmd":"Emulation.setEmulatedMedia", "params":{
            "features":[{"name":"prefers-reduced-motion","value":"no-preference"}]}})
        a.command("/actions", {"actions":[{"type":"pointer","id":"mouse","actions":[
            {"type":"pointerMove","x":0,"y":0,"origin":a.read('document.querySelector("#connect-agent")')}
        ]}]})
        a.find("#connect-agent:hover")
        assert a.read('document.querySelector(".agent-pop").textContent') == "☢️"
        wait_for(lambda: a.read('getComputedStyle(document.querySelector(".agent-pop")).opacity === "1"'), "hover pop")
        a.click("#connect-agent")
        a.find("#agent-dialog[open] .agent-confetti")
        assert a.read('document.querySelector(".agent-confetti").textContent.includes("☢️")')
        wait_for(lambda: not a.read('document.querySelector(".agent-confetti")'), "confetti cleanup")
        preview = a.read('document.querySelector("#agent-dialog code").textContent')
        assert preview.count("[TOKEN]") == 1 and owner.origin + "/mcp" in preview
        assert not owner.call("list_tokens")["items"]
        a.click("#agent-dialog button")
        wait_for(lambda: a.read('document.activeElement.id === "connect-agent"'), "focus restored")
        a.viewport(360)
        a.fits()
        a.command("/goog/cdp/execute", {"cmd":"Emulation.setEmulatedMedia", "params":{
            "features":[{"name":"prefers-reduced-motion","value":"reduce"}]}})
        a.click("#connect-agent")
        a.find("#agent-dialog[open]")
        assert not a.read('document.querySelector(".agent-confetti")')
        assert a.read('document.querySelector("#agent-dialog").scrollWidth <= window.innerWidth')
        a.form("#agent-form", password="incorrect")
        a.find("#agent-form [role=alert]:not(:empty)")
        assert not owner.call("list_tokens")["items"]
        a.command(a.find("#agent-form [name=password]") + "/clear")
        a.form("#agent-form", label=" test", password=PASSWORD)
        a.contains("Token created.")
        assert not a.read('document.querySelector("#connect-agent")')
        a.find('#agent-form button[aria-disabled="false"]')
        assert not a.read('document.querySelector("#agent-form [name=password]")')
        a.read("window.allowCopy = true")
        a.click("#agent-form button[type=submit]")
        a.contains("Prompt copied.")
        copied = a.read("window.copied")
        secret = re.search(r"tt_[0-9a-f]{64}", copied).group()
        assert copied == preview.replace("[TOKEN]", secret)
        assert not a.read("""document.body.innerHTML.includes(arguments[0])
            || JSON.stringify(localStorage).includes(arguments[0])
            || JSON.stringify(sessionStorage).includes(arguments[0])""", secret)
        a.click("#agent-form button[type=submit]")
        assert a.read("window.copied") == copied
        a.click("#agent-dialog button")
        a.viewport(1366)
        wait_for(lambda: a.read('document.activeElement.id === "search"'), "focus after creation")
        a.contains("Agent test")
        a.command("/refresh")
        a.find("#create-token")
        assert not a.read('document.querySelector("#connect-agent")')
        token, = owner.call("list_tokens")["items"]
        assert token["label"] == "Agent test" and token["mode"] == "write"
        client = Client(port, token=secret)
        client.initialize()
        assert client.tool("list_projects")["items"][0]["id"] == pid
        ticket = client.tool("create_ticket", project_id=pid, title="Agent test")
        assert ticket["title"] == "Agent test"
        a.contains("Agent test")
        a.click("#main section:has(#create-token) details summary")
        a.form("#main section:has(#create-token) details form", password=PASSWORD)
        wait_for(lambda: not owner.call("list_tokens")["items"], "token revoked")
        try:
            client.initialize()
        except ApiError as exc:
            assert exc.status == 401
        else:
            raise AssertionError("Revoked token still accepted")
        a.find("#connect-agent")
        # A read-only token from Settings also counts. Revoking just one of
        # several active tokens must not bring back the onboarding button.
        a.form("#create-token", password=PASSWORD)
        a.click("#copy-secret-dismiss")
        assert not a.read('document.querySelector("#connect-agent")')
        a.form("#create-token", password=PASSWORD)
        a.click("#copy-secret-dismiss")
        a.find("#main section:has(#create-token) details + details")
        a.click("#main section:has(#create-token) details summary")
        a.form("#main section:has(#create-token) details form", password=PASSWORD)
        wait_for(lambda: len(owner.call("list_tokens")["items"]) == 1, "one token left")
        assert not a.read('document.querySelector("#connect-agent")')
        print("Connect Agent effects, visibility, confirmation, clipboard retry, MCP write and revocation passed")


def check_project(a, base, root, owner):
    a.visit(base + "project")
    a.contains("Workspace members")
    a.find(".workspace-project")
    a.click(".workspace-project a[href$='/project/settings']")
    press(a, "Outgoing webhooks")
    a.find("form#new-hook")  # No network deliveries from this test.
    press(a, "Diagnostics")
    a.contains("SQLite")
    assert not any(name in a.read("document.body.innerText") for name in ("Inbox", "Documents", "Discussions"))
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
    a.click(".workspace-hub a[href$='/project']")
    a.click(".member[data-user='2'] > summary")
    press(a, "Transfer project ownership")
    a.type(".transfer [name=password]", PASSWORD)
    press(a, "Transfer project")
    a.command("/alert/accept")
    wait_for(lambda: owner.call("get_project", project_id=1)["owner_id"] == 2, "owner changed")
    print("Diagnostics, JSON and Markdown exports, ticket type creation and owner transfer passed")


def check_threads(a, base, owner, member):
    scope = {"project_id": 1, "ticket_id": 1}
    member.call("add_comment", **scope, parent_id=1, body="@tensake second-level reply")
    owner.call("add_comment", **scope, parent_id=2, body="Third level")
    a.visit(base + "home")
    a.click("#bell")
    a.find("#alert-panel:popover-open .event")
    wait_for(lambda: a.read("getComputedStyle(document.querySelector('#alert-panel')).opacity === '1'"), "bell open")
    a.click("#alert-panel:popover-open .event")
    a.contains("second-level reply")
    a.find('#comment-2[data-depth="1"]')
    a.find('#comment-3[data-depth="2"]')
    a.click("#comment-3 .edit-comment")
    a.type("#edit-comment-3 textarea", " discarded")
    press(a, "Cancel")
    a.find("#comment-3 .ak-markdown")
    assert "discarded" not in a.read("document.body.innerText")
    a.click("#comment-3 .edit-comment")
    a.form("#edit-comment-3", body=" edited")
    a.contains("Third level edited")
    member.call("react_to_comment", project_id=1, comment_id=3, emoji="👍", active=True)
    a.find("#comment-3 .reaction")
    a.click("#comment-3 .reply")
    a.type("#comment-message","Reply draft")
    a.click("#comment-3 .reaction")
    a.find('#comment-3 .reaction[aria-pressed=true]')
    assert a.read("document.querySelector('#comment-3 .reaction').textContent")=="👍2"
    a.read("""document.querySelector('#comment-3 .reaction-picker').addEventListener('transitionrun', event => {
        if (event.propertyName === 'transform') window.pickerMotion=(window.pickerMotion||0)+1;
    })""")
    a.click("#comment-3 .add-reaction")
    wait_for(lambda:a.read("window.pickerMotion && getComputedStyle(document.querySelector('#comment-3 .reaction-picker')).opacity==='1'"),"picker expanded")
    a.click("#comment-3 .reaction-picker:popover-open button:nth-child(3)")
    wait_for(lambda:a.read("window.pickerMotion>=2"),"picker collapsed")
    a.find("#comment-3 .reaction + .reaction + .add-reaction")
    assert a.read("document.querySelector('#comment-message').value")=="Reply draft"
    a.click("#comment-3 .reaction")
    a.find('#comment-3 .reaction[aria-pressed=false]')
    a.click("#comment-3 .more-comment")
    a.click("#comment-3 .comment-options summary")
    a.contains("Inspect")
    a.click("#comment-3 .comment-options > button")
    wait_for(lambda: a.read('!document.querySelector("#comment-3")'), "comment archived")
    a.click("[name=archived-comments]")
    a.contains("Third level")
    a.click("#comment-3 .more-comment")
    a.click("#comment-3 .comment-options > button")
    wait_for(lambda: len(owner.call("list_comments", **scope)["items"]) == 3, "comment restored")
    a.visit(base + "trash")
    a.find(".dashboard")
    assert a.read("location.hash.endsWith('/home')")
    print("Bell mentions, nested replies, history, comment archive/restore and hidden Trash routes passed")


def check_snow(a, base, owner):
    a.visit(base + "settings/appearance")
    a.find('.snow-option input[name="snow"]')
    # Mock only the local calendar. Session expiry and claim clocks still use Date.now().
    a.read("""(() => {
        window.calendar = [2027, 6, 1];
        window.Date = class extends Date {
            constructor(...args) { super(...(args.length ? args : window.calendar)); }
        };
    })()""")
    def calendar(month, day, enabled):
        a.read("""(() => {
            window.calendar = [2027, arguments[0] - 1, arguments[1], 12];
            window.dispatchEvent(new Event('pageshow'));
        })()""", month, day)
        wait_for(lambda: a.read("""document.querySelector('.snow-option input').checked === arguments[0]
            && document.querySelectorAll('#snowfall').length === Number(arguments[0])
            && document.querySelector('.tickets').classList.contains('snow') === arguments[0]""", enabled),
            f"local snow {month}/{day}")
    calendar(12, 13, False)
    calendar(12, 14, True)
    calendar(1, 14, True)
    assert a.read("getComputedStyle(document.querySelector('#snowfall')).pointerEvents") == "none"
    assert a.read("getComputedStyle(document.querySelector('#preferences .ak-section'),'::after').backgroundImage.startsWith('url(')")
    wait_for(lambda: a.read("""document.querySelector('#snowfall').getContext('2d')
        .getImageData(0,0,innerWidth,innerHeight).data.some(value=>value>0)"""), "snow painted")
    a.command("/goog/cdp/execute", {"cmd": "Emulation.setEmulatedMedia", "params": {
        "features": [{"name": "prefers-reduced-motion", "value": "reduce"}]}})
    wait_for(lambda: a.read("!document.querySelector('#snowfall').checkVisibility()"), "no falling snow")
    a.viewport(390)
    a.command("/goog/cdp/execute", {"cmd": "Emulation.setEmulatedMedia", "params": {"features":[]}})
    wait_for(lambda: a.read("document.querySelector('#snowfall').width === 390"), "snow resumed at new width")
    a.viewport(1366)
    calendar(1, 15, False)
    a.click(".snow-option input")
    wait_for(lambda: owner.call("me")["user"]["snow"] == "on", "snow on")
    calendar(6, 10, True)
    a.command("/refresh")
    a.find(".snow-option input:checked")
    a.find("#snowfall")
    a.click(".snow-option input")
    wait_for(lambda: owner.call("me")["user"]["snow"] == "off", "snow off")
    a.command("/refresh")
    a.find(".snow-option input:not(:checked)")
    assert not a.read("document.querySelector('#snowfall')")
    a.click(".snow-option button")
    wait_for(lambda: owner.call("me")["user"]["snow"] == "auto", "seasonal snow restored")
    a.contains("Automatic · Dec 14 – Jan 14")
    print("Snow season boundaries, rendered snow, overrides, reset and reload passed")


def check_list_resize(a):
    # Observe actual keyframes even on a slow test runner that may miss a short animation.
    a.read("""(() => {
        window.listPanel = document.querySelector('.ticket-results [data-ak-log]');
        window.listMotion = [];
        new MutationObserver(() => {
            for (const animation of listPanel.getAnimations()) {
                const [first, last] = animation.effect.getKeyframes();
                if (first.height && last.height) listMotion.push(Math.sign(parseFloat(last.height)-parseFloat(first.height)));
            }
        }).observe(listPanel, {attributes:true, attributeFilter:['data-ak-log-resizing']});
    })()""")
    a.type("#filters [name=q]", "Validation 39")
    wait_for(lambda: a.read("listMotion.includes(-1) && listPanel.querySelectorAll('.ticket-row').length === 1"), "list shrinks")
    a.type("#filters [name=q]", "\ue00c")
    wait_for(lambda: a.read("listMotion.includes(1) && listPanel.querySelectorAll('.ticket-row').length === 40"), "list grows")
    wait_for(lambda: a.read("!listPanel.hasAttribute('data-ak-log-resizing')"), "list settled")
    assert a.read("listPanel.isConnected && Math.abs(listPanel.clientHeight - listPanel.firstElementChild.clientHeight)<2")
    a.click('#filters [name=status] option[value=active]')
    a.find(".ticket-results .empty")
    a.click("#saved-views")
    press(a, "Save current filters")
    a.command("/alert/text", {"text": "Active only"})
    a.command("/alert/accept")
    press(a, "Reset filters")
    a.find(".listing")
    a.click("#saved-views")
    press(a, "Active only")
    a.find(".ticket-results .empty")
    assert a.read("listPanel.isConnected && document.querySelector('#filters [name=status]').value === 'active'")
    a.click("#saved-views")
    press(a, "Reset filters")
    a.find(".listing")
    wait_for(lambda: a.read("listPanel.isConnected && !listPanel.hasAttribute('data-ak-log-resizing')"), "reset settled")
    print("Ticket list resized for typing, saved views, empty results and reset")


def check_scroll(a, base):
    a.visit(base + "tickets")
    a.find("#board .card")
    a.read("window.filterBox = document.querySelector('#filters [name=q]')")
    a.type("#filters [name=q]", "Validation 39")
    wait_for(lambda:a.read("document.querySelectorAll('#board .card').length === 1"), "live search")
    assert a.read("window.filterBox === document.activeElement")
    a.type("#filters [name=q]", "\ue00c")
    wait_for(lambda:a.read("document.querySelectorAll('#board .card').length === 40"), "clear live search")
    a.click('#filters [name=status] option[value=active]')
    wait_for(lambda:a.read("!document.querySelector('#board .card')"), "live status")
    a.click('#filters [name=status] option[value=""]')
    a.find("#board .card")
    toolbar=a.read("document.querySelector('.toolbar').getBoundingClientRect().width")
    assert a.read("document.querySelectorAll('#rail a[href$=\"/tickets\"]').length") == 1
    # Check that the browser actually animates the same ticket between layouts.
    a.read("""document.addEventListener('animationstart', e => {
        if(e.pseudoElement?.startsWith('::view-transition-group(ticket-'))
            window.ticketMoved = true;
    })""")
    a.click("[data-view=list]")
    a.find(".ticket-row")
    assert a.read("document.querySelector('.toolbar').getBoundingClientRect().width")==toolbar
    wait_for(lambda: a.read("window.ticketMoved"), "shared ticket animation")
    a.find('[data-view=list][aria-pressed=true]')
    a.command("/refresh")
    a.find(".listing")
    check_list_resize(a)
    a.command("/goog/cdp/execute", {"cmd": "Emulation.setEmulatedMedia", "params": {
        "features": [{"name": "prefers-reduced-motion", "value": "reduce"}]}})
    a.read("window.listMotion = []")
    a.click('#filters [name=status] option[value=active]')
    a.find(".ticket-results .empty")
    a.click('#filters [name=status] option[value=""]')
    a.find(".listing")
    assert a.read("listPanel.isConnected && listMotion.length === 0")
    a.click("[data-view=board]")
    a.find("#board .card")
    assert not a.read("document.querySelector('[style*=view-transition-name]')")
    a.click("[data-view=list]")
    a.command("/goog/cdp/execute", {"cmd": "Emulation.setEmulatedMedia", "params": {"features":[]}})
    print("Shared ticket motion, persisted view and reduced motion passed")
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
        check_snow(a, base, owner)
        check_scroll(a, base)
        member.call("presence", project_id=1, ticket_id=1)
        a.visit(base + "ticket/1")
        a.contains("viewing this ticket")
        a.click(".ticket-links summary")
        a.click("form:has(.chooser [name=other_id]) button.choose")
        a.click(".choices button")
        a.click("form:has(.chooser [name=other_id]) button[type=submit]")
        a.contains("Unlink")
        assert owner.call("get_ticket", ticket_id=1, project_id=1)["blocked_by"]
        a.form("#comment", body="**Checked** this.")
        a.contains("Checked")
        assert a.read('document.querySelector(".comment .ak-markdown strong").innerText') == "Checked"
        a.viewport(375)
        a.fits()
        a.click("#comment-1 .add-reaction")
        a.find(".reaction-picker:popover-open")
        wait_for(lambda:a.read("getComputedStyle(document.querySelector('.reaction-picker:popover-open')).opacity==='1'"),"picker settled")
        member.call("react_to_comment", project_id=1, comment_id=1, emoji="🚀", active=True)
        a.find("#comment-1 .reaction")
        a.find("#comment-1 .reaction-picker:popover-open")
        a.fits()
        a.click("#comment-1 .add-reaction")
        a.viewport(1366)
        print("Presence, linked tickets, comments and responsive ticket page passed")
        check_project(a, base, root, owner)
        check_threads(a, base, owner, member)
        a.viewport(375)
        a.click("#menu")
        a.find('#menu[aria-expanded="true"]')
        a.click('#rail a[href="#/1/tickets"]')
        a.find(".listing")
        a.click("[data-view=board]")
        a.find("#board")
        a.find('#menu[aria-expanded="false"]')
        a.fits()
        print("Responsive menu breakpoint, drawer dismissal and board fit passed")



def drag(page, start, end):
    def center(selector):
        return page.read("""((el) => {
          const box = el.getBoundingClientRect();
          return {x:Math.round(box.x+box.width/2), y:Math.round(box.y+box.height/2)};
        })(document.querySelector(arguments[0]))""", selector)
    a, b = center(start), center(end)
    page.command("/actions", {"actions": [{"type": "pointer", "id": "mouse",
        "parameters": {"pointerType": "mouse"}, "actions": [
            {"type": "pointerMove", **a}, {"type": "pointerDown", "button": 0},
            {"type": "pointerMove", "duration": 120, "x": a["x"] + 12, "y": a["y"]},
            {"type": "pause", "duration": 120},
            {"type": "pointerMove", "duration": 200, **b},
            {"type": "pointerMove", "duration": 90, "x": b["x"]+4, "y": b["y"]+2},
            {"type": "pointerMove", "duration": 90, **b},
            {"type": "pause", "duration": 100}, {"type": "pointerUp", "button": 0}
        ]}]})


def check_refresh(root, port):
    import base64
    from local_test import ApiError, Client
    owner, _, project = bootstrap(port)
    base = f"http://127.0.0.1:{port}/#/{project}/"
    with browser(root, 1440) as a, browser(root, 390) as b:
        a.visit(base + "settings/invites")
        a.form("#login", username="tensake", password=PASSWORD)
        a.form("#invite", password=PASSWORD)
        a.find("#secret-dialog[open]")
        code = a.read("document.querySelector('code.secret').textContent")
        a.click("#copy-secret-dismiss")
        member = Client(port)
        member.call("accept_invite", username="Alex", password=PASSWORD, invite=code)
        b.visit(base + "settings")
        b.form("#login", username="Alex", password=PASSWORD)
        b.find("#profile")
        assert not b.read("document.querySelector('[href$=\"/settings/users\"]')")
        b.click('a[href$="/settings/appearance"]')
        b.find("#preferences")
        assert not b.read("document.querySelector('[href$=\"/settings/invites\"]')")
        b.fits()
        t = member.call("create_ticket", project_id=project, title="Team task", status="ready")
        tid = t["id"]
        a.visit(base + f"ticket/{tid}")
        press(a, "Claim")
        a.contains("Release")
        a.command("/refresh")
        a.contains("Renew")
        try:
            member.call("transition_ticket", ticket_id=tid, expected_revision=1, status="active")
            raise AssertionError("Claim bypass")
        except ApiError as exc:
            assert exc.code == "claim_conflict"
        a.click("#edit-ticket-button")
        a.type("#edit-ticket [name=title]", " discarded")
        press(a, "Cancel")
        a.find(".ticket-title")
        assert a.read('document.querySelector(".ticket-title").innerText') == "Team task"
        a.click("#edit-ticket-button")
        a.form("#edit-ticket", title=" edited")
        a.contains("Team task edited")
        a.click("#rail .brand")
        a.click('.work-widget a[href$="/mine"]')
        a.find(f"#list-ticket-{tid}")
        a.click(".select-ticket input")
        a.find(".listing form:not([hidden])")
        a.click(".listing form option[value='3']")
        a.form(".listing form")
        a.contains("High")
        a.visit(base + "board")
        a.command("/refresh")
        card = f'.card[href$="/ticket/{tid}"]'
        a.find(card)
        target = '.lane:has([data-category=active])'
        drag(a, card, target + ' h2')
        a.find(target + " " + card)
        a.click(card)
        press(a, "Release")
        a.contains("Claim")
        a.visit(base + "mine")
        a.contains("No tickets in this view.")
        print("Refresh preserved personal claims for editing, bulk updates, drag, release and access checks")
        closed=owner.call("create_ticket", project_id=project, title="Completed task", status="ready")
        lease=owner.call("claim_ticket",ticket_id=closed["id"])
        owner.call("complete_ticket",ticket_id=closed["id"],claim_id=lease["claim_id"],expected_revision=closed["revision"],evidence="Checked")
        a.click("#quick-create")
        a.find(".create-ticket .ticket-stub")
        a.form("#new-ticket", title="Personal work")
        a.find(".ticket-main .ticket-stub")
        a.contains("Personal work")
        a.click("#rail .brand")
        a.find(".work-widget:has([href$='/mine']) .work-row")
        a.contains("Personal work")
        assert "Completed task" not in a.read("document.querySelector('.work-widget:has([href$=\"/mine\"])').innerText")
        a.click('.work-widget a[href$="/mine"]')
        a.find(".listing")
        a.contains("Personal work")
        assert not a.read("document.querySelector('#list-ticket-'+arguments[0])",closed["id"])
        a.type("#filters [name=q]", "not a match")
        a.contains("No tickets in this view.")
        a.click('#rail a[href$="/ideas"]')
        a.click("#idea-edit-0")
        a.form("#new-idea", title="New proposal")
        a.contains("New proposal")
        a.click("#rail .brand")
        a.find(".dashboard .idea-preview")
        a.contains("New proposal")
        assert not a.read("document.querySelector('.work-widget:has([href$=\"/mine\"])').innerText.includes('New proposal')")
        message = member.call("create_inbox_item", project_id=project, text="What next?")
        lease = member.call("claim_inbox_item", inbox_id=message["id"])
        result = member.call("process_inbox_item", project_id=project, inbox_id=message["id"],
                             claim_id=lease["claim_id"], expected_revision=lease["revision"],
                             idempotency_key="hidden-source", create=[{"title":"Next action","status":"ready"}])
        a.visit(base + f"ticket/{result['created'][0]['id']}")
        a.contains("Next action")
        a.find("form:has(.chooser [name=other_id])")
        assert not a.read("document.querySelector('a[href*=\"/entry/\"]')")
        for old in ("docs","docs/1","docs/archived","discussion","discussion/1","discussion/archived","inbox", "inbox/archived", f"entry/{message['id']}", "notifications"):
            a.visit(base + old)
            wait_for(lambda: a.read("location.hash") == f"#/{project}/home", "old route returns Home")
            a.find(".dashboard")
        a.command("/refresh")
        a.find(".activity-feed .ak-badge")
        a.find(".ak-chart")
        a.contains("Next action")
        assert a.read("getComputedStyle(document.querySelector('#rail .brand')).userSelect") == "none"
        assert a.read("document.querySelector('.activity-feed').offsetLeft > document.querySelector('.work-grid').offsetLeft")
        a.fits()
        a.click('.work-widget a[href$="/tickets/available"]')
        a.find("#board .card")
        a.click("[data-view=list]")
        a.find(".listing")
        a.contains("Next action")
        assert not a.read("document.querySelector('.listing').textContent.includes('Personal work')")
        a.click("#rail .brand")
        a.find(".activity-feed")
        print("Direct creation, Ideas, filter isolation, hidden Inbox routes, logo and dashboard passed")
        a.click("#rail .profile")
        a.find("#profile")
        a.click('a[href$="/settings/appearance"]')
        a.find('[data-tab="tickets"]')
        assert not a.read("document.querySelector('[data-tab=inbox],[data-tab=docs],[data-tab=discussion],[data-tab=trash]')")
        drag(a, '[data-tab=tickets] .grip', '[data-tab=home] .grip')
        a.find("#rail nav li:first-child a[href$='/tickets']")
        a.click("[data-tab=ideas] input")
        a.click("#preferences select[name=density] option[value=comfortable]")
        a.click("#preferences .ak-theme-card:has(input[value=light])")
        wait_for(lambda: owner.call("me")["user"]["theme"] == "light", "theme saved")
        a.command("/refresh")
        a.find(".ak-ui[data-ak-theme=light] #rail nav[data-ak-enhanced] li:first-child a[href$='/tickets']")
        assert not a.read("document.querySelector('#rail nav a[href$=\"/ideas\"],.compact')")
        a.command("/goog/cdp/execute", {"cmd": "Emulation.setEmulatedMedia", "params": {
            "features": [{"name": "prefers-reduced-motion", "value": "reduce"}]}})
        a.type("[data-tab=tickets] button:last-child", "\ue007")
        a.find("#rail nav li:first-child a[href$='/home']")
        a.click("a[href$='/settings/profile']")
        a.find("#photo")
        assert not a.read("document.querySelector('#profile [name=avatar]')")
        a.type("#profile [name=display_name]"," Example")
        wait_for(lambda: a.read("document.querySelector('#profile .monogram').innerText.endsWith('E')"), "automatic initials")
        image = root / "avatar.png"
        image.write_bytes(base64.b64decode(a.read("document.createElement('canvas').toDataURL().split(',')[1]")))
        a.type("#photo", str(image.resolve()))
        a.find("#profile img[src^='data:']")
        a.form("#profile", display_name=" test")
        a.contains("Profile saved")
        a.find("#rail img.user-photo")
        a.command("/refresh")
        a.find("#profile img.user-photo")
        b.visit(base + "home")
        b.find(".actor .user-photo")
        wait_for(lambda: b.read("Array.from(document.querySelectorAll('.actor img')).some(i => i.naturalWidth === 192)"), "other user's image")
        b.fits()
        assert member.get("/api/v1/avatar/1").startswith(b"\xff\xd8")
        assert a.read("!document.querySelector('input[type=checkbox]:not(.ak-check-input)')")
        a.visit(base + "home")
        a.find(".ak-chart")
        a.fits()
        a.viewport(375)
        a.fits()
        a.visit(base + "settings/authentication")
        a.contains("This session")
        a.fits()
        assert not a.read("document.querySelector('.error')")
        print("Invites, avatar visibility in another account, appearance, sidebar drag and keyboard alternatives passed")


def check_registration(root, port):
    owner, _, _ = bootstrap(port)
    url = f"http://127.0.0.1:{port}/"
    with browser(root, 1440) as a, browser(root, 390) as b:
        a.visit(url)
        a.form("#login", username="tensake", password=PASSWORD)
        a.click("#rail .profile")
        a.find("#profile")
        a.click('a[href$="/settings/users"]')
        a.contains("Invite only")
        a.form("#registration-invite", password=PASSWORD)
        a.find("#secret-dialog[open]")
        link = a.read("document.querySelectorAll('code.secret')[1].textContent")
        a.click("#copy-secret-dismiss")
        b.visit(link)
        b.form("#join", username="Newbie", password=PASSWORD)
        b.click("#copy-secret-dismiss")
        b.find("details[open] #create-workspace")
        assert not b.read("document.querySelector('#create-project')")
        b.fits()
        b.form("#create-workspace", name="Personal")
        b.form("#create-project", name="Private work", key="MINE")
        b.find(".dashboard")
        b.fits()
        assert len(owner.call("list_projects")["items"]) == 1
        a.click("#registration input[type=checkbox]")
        a.form("#registration", password=PASSWORD)
        wait_for(lambda: owner.call("list_users")["registration_open"], "registration enabled")
        a.command("/refresh")
        a.find("#registration input:checked")
        a.contains("Newbie")
        a.click("#registration input[type=checkbox]")
        a.form("#registration", password=PASSWORD)
        a.contains("Invite only")
        assert not owner.call("list_users")["registration_open"]
        print("Instance codes, workspace onboarding, registration switch and isolation passed")


def check_workspace(root, port):
    owner, wid, first = bootstrap(port)
    member = invite(owner, wid)
    viewer = invite(owner, wid, "Reader", "viewer")
    second = owner.call("create_project", workspace_id=wid, key="LAB", name="Studio")["id"]
    private = owner.call("create_project", workspace_id=wid, key="SEC", name="Restricted", private=True)["id"]
    for pid, name in [(first, "Shared A"), (second, "Shared B"), (private, "Secret")]:
        owner.call("create_ticket", project_id=pid, title=name, status="ready")
        owner.call("create_inbox_item", project_id=pid, text=name + " message")
        owner.call("create_document", project_id=pid, title=name + " doc", body="Example")
        owner.call("create_discussion", project_id=pid, title=name + " discussion", body="Example")
    owner.call("add_comment", project_id=first, discussion_id=1, body="@Alex hiddenmessage")
    owner.call("add_comment", project_id=first, ticket_id=1, body="@Alex hello")
    for op in ("list_workspace_tickets","list_workspace_inbox","list_workspace_documents",
               "list_workspace_discussions","get_workspace_dashboard"):
        rows = member.call(op, workspace_id=wid)["items"]
        assert {r["project_id"] for r in rows} == {first, second}, op
    assert len(member.call("list_notifications", unread_only=True)["items"]) == 4
    member.call("update_profile", navigation=["home", "inbox", "docs", "discussion", "tickets", "ideas"])
    assert member.call("search", query="message")["items"]
    assert not member.call("search", query="message", exclude_inbox=True)["items"]
    for query in ("Shared", "A"):
        assert all(m["kind"] != "inbox" for m in member.call("search", query=query, exclude_inbox=True)["items"])
    for query in ("Shared","A","hiddenmessage"):
        assert all(m["kind"]=="ticket" or (m["kind"]=="comment" and m["ticket_id"]) for m in member.call("search", query=query, exclude_inbox=True, exclude_docs_and_discussions=True)["items"])
    filtered = member.call("get_workspace_dashboard", workspace_id=wid, exclude_inbox=True, exclude_docs_and_discussions=True)
    assert all(row["entity"] not in ("inbox","discussion","document") and row["discussion_id"] is None for row in filtered["items"])
    assert sum(filtered["days"]) + 7 == sum(member.call("get_workspace_dashboard", workspace_id=wid)["days"])
    base = f"http://127.0.0.1:{port}/#/"
    with browser(root, 1366) as a:
        a.visit(base + f"{first}/home")
        a.form("#login", username="Alex", password=PASSWORD)
        a.find(".dashboard")
        a.find('#rail nav li:nth-child(2) a[href$="/tickets"]')
        assert not a.read("document.querySelector('a[href*=\"/inbox\"]')")
        assert not a.read("document.querySelector('#rail a[href$=\"/mine\"],#rail a[href$=\"/notifications\"]')")
        a.click("#project-select option:first-child")
        a.contains("Shared B")
        a.command("/refresh")
        a.contains("Shared A")
        a.contains("Shared B")
        assert not a.read("document.body.innerText.includes('Secret')")
        a.click('#rail a[href$="/tickets"]')
        a.find(f'.card[href="#/{second}/ticket/2"]')
        assert a.read("document.querySelectorAll('.card').length") == 2
        a.click("[data-view=list]")
        a.click("#list-ticket-2")
        a.contains("Shared B")
        a.click(".ticket-actions a")
        a.find("#list-ticket-1")
        assert a.read("location.hash") == f"#/-{wid}/tickets"
        assert not a.read("document.querySelector('#rail a[href$=\"/docs\"],#rail a[href$=\"/discussion\"]')")
        assert not a.read("document.querySelector('a[href*=\"/trash\"]')")
        a.click('#rail a[href$="/project"]')
        a.find(".roster")
        a.find(".workspace-project")
        assert len(a.read("Array.from(document.querySelectorAll('.workspace-project code'),e=>e.textContent)")) == 2
        assert not a.read("document.querySelector('.member-access,#invite')")
        assert not a.read("document.querySelector('a[href*=\"/inbox\"]')")
        a.type("#search", "message\ue007")
        a.contains("No results.")
        a.click('#rail a[href$="/ideas"]')
        a.click("#idea-edit-0")
        a.type("#new-idea textarea", "Work in progress")
        a.find("#bell .unread")
        a.read("""document.querySelector('#alert-panel').addEventListener('transitionrun', e => {
            if(e.propertyName === 'transform') window.bellMotion=(window.bellMotion||0)+1;
        })""")
        a.click("#bell")
        a.find("#alert-panel:popover-open .mark-all")
        assert a.read("document.querySelectorAll('#alert-panel .alert-item').length") == 1
        assert a.read("document.querySelector('#bell .unread').innerText") == "1"
        assert "Inbox" not in a.read("document.querySelector('#alert-panel').innerText")
        wait_for(lambda: a.read("window.bellMotion && document.querySelector('#alert-panel').getAnimations().length === 0"), "bell expanded")
        a.click("#bell")
        wait_for(lambda: a.read("window.bellMotion >= 2"), "bell collapsing")
        wait_for(lambda: a.read("getComputedStyle(document.querySelector('#alert-panel')).display === 'none'"), "close bell")
        a.viewport(375)
        a.click("#bell")
        a.find("#alert-panel:popover-open")
        a.fits()
        wait_for(lambda: a.read("window.bellMotion >= 3 && document.querySelector('#alert-panel').getAnimations().length === 0"), "mobile bell expanded")
        a.click("#alert-panel .mark-all")
        a.find("#alert-panel .empty")
        assert a.read("parseFloat(getComputedStyle(document.querySelector('#alert-panel .empty')).paddingLeft)")>=10
        assert not a.read("document.querySelector('#bell .unread')")
        assert a.read("document.querySelector('#new-idea textarea').value") == "Work in progress"
        assert not member.call("list_notifications", unread_only=True, exclude_inbox=True, exclude_docs_and_discussions=True)["items"]
        assert [n["kind"] for n in member.call("list_notifications", unread_only=True)["items"]] == ["mention", "inbox", "inbox"]
        assert len(viewer.call("list_notifications", unread_only=True)["items"]) == 2
        assert len(member.call("list_workspace_inbox", workspace_id=wid)["items"]) == 2
        a.command("/refresh")
        a.find(".ideas-intro")
        a.find("#alert-panel .empty")
        assert a.read("parseFloat(getComputedStyle(document.querySelector('#alert-panel .empty')).paddingLeft)")>=10
        assert not a.read("document.querySelector('#bell .unread')")
        a.viewport(1366)
        a.find('#menu[aria-expanded="true"]')
        a.click("#idea-edit-0")
        a.form("#new-idea", title="A shared proposal", description="Team-wide")
        a.find(".proposal")
        a.click(f'#project-select option[value="{second}"]')
        a.find(f'#rail .profile[href="#/{second}/settings"]')
        a.contains("Team-wide")
        assert viewer.call("list_ideas", workspace_id=wid)["items"][0]["title"] == "A shared proposal"
        assert len(member.call("list_workspace_tickets", workspace_id=wid)["items"]) == 2
        a.click(".proposal .idea-edit")
        a.type(".idea-form textarea"," discarded")
        press(a,"Cancel")
        a.contains("Team-wide")
        assert "discarded" not in a.read("document.body.innerText")
        a.click(".proposal .idea-edit")
        a.form(".idea-form",description=" edited")
        a.contains("Team-wide edited")
        a.click(".proposal .idea-archive")
        a.find(".idea-list .empty")
        a.click('.ideas-intro a')
        a.find(".proposal")
        a.click(".proposal .idea-archive")
        a.find(".idea-list .empty")
        print("All projects, private visibility, personal alert clearing and workspace Ideas passed")


def check_recovery_and_members(root, port):
    owner, wid, pid = bootstrap(port)
    member = invite(owner, wid)
    private = owner.call("create_project",workspace_id=wid,key="DES",name="Design",private=True)["id"]
    base = f"http://127.0.0.1:{port}/#/"
    with browser(root, 1366) as a:
        a.visit(base+f"{pid}/tickets")
        a.form("#login", username="tensake", password=PASSWORD)
        a.find(".wire.live")
        a.find("#board")
        a.read("window.searchField=document.querySelector('#filters [name=q]')")
        # Simulate the stream endpoint going down while ordinary HTTP still
        # works. Block retries too, including fatal EventSource.CLOSED errors.
        a.command("/goog/cdp/execute", {"cmd":"Network.enable","params":{}})
        def offline(value):
            a.command("/goog/cdp/execute", {"cmd":"Network.setBlockedURLs",
                       "params":{"urls":["*/api/v1/events*"] if value else []}})
            a.read("window.dispatchEvent(new Event(arguments[0]))","offline" if value else "online")
        offline(True)
        a.find(".wire:not(.live)")
        member.call("create_ticket", project_id=pid, title="Offline event",status="ready")
        offline(False)
        a.find(".wire.live")
        a.contains("Offline event")
        member.call("create_ticket", project_id=pid, title="After recovery",status="ready")
        a.contains("After recovery")
        assert a.read("window.searchField === document.querySelector('#filters [name=q]')")
        print("Interrupted connection recovered missed and new events without rebuilding filters")
        a.visit(base+f"{private}/project")
        a.find(".roster")
        a.click(".invite-people > summary")
        a.form("#invite", password=PASSWORD)
        a.find("#secret-dialog[open]")
        a.click("#copy-secret-dismiss")
        a.click(".invite-people > summary")
        def alice():
            return owner.call("list_members",workspace_id=wid,project_id=private)["items"][1]
        assert not alice()["project_access"]
        for grant in [True,False]:
            a.click(".member[data-user='2'] > summary")
            a.click(".member details:has(.project-access) > summary")
            a.form(".project-access", password=PASSWORD)
            wait_for(lambda: alice()["project_access"]==grant,"access updated")
            wait_for(lambda: a.read("document.querySelector('.member details:has(.project-access) > summary').textContent.includes(arguments[0])","Revoke" if grant else "Grant"),"effective access in roster")
            a.find(".member[data-user='2']:not([open])")
        a.visit(base+f"-{wid}/project")
        a.find("#rail .profile[href='#/-1/settings']")
        a.click(".member[data-user='2'] > summary")
        a.click(".member-access option[value=viewer]")
        a.form(".member-access",password=PASSWORD)
        wait_for(lambda: alice()["role"]=="viewer","workspace role changed")
        a.find(".member[data-user='2']:not([open])")
        a.click(".member[data-user='2'] > summary")
        a.click(".member-access option[value=remove]")
        a.form(".member-access",password=PASSWORD)
        a.command("/alert/accept")
        wait_for(lambda: len(owner.call("list_members",workspace_id=wid)["items"])==1,"workspace member removed")
        a.click(".workspace-create .add-project > summary")
        a.form("#create-project",name="Test project",key="EX")
        a.find(".dashboard")
        print("Invites, private project grants and revocation, roles, removal and project creation passed")


if __name__ == "__main__":
    with scratch("ui") as tmp:
        folder = Path(tmp)
        with server(folder / "agent") as (port, _):
            check_agent(folder, port)
        with server(folder / "recovery") as (port, _):
            check_recovery_and_members(folder,port)
        with server(folder / "workspace") as (port, _):
            check_workspace(folder, port)
        with server(folder / "instance") as (port, _):
            check_registration(folder, port)
        with server(folder / "data") as (port, _):
            test(folder, port)
        with server(folder / "refresh") as (port, _):
            check_refresh(folder, port)
