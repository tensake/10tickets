"""An ephemeral loopback-only webhook destination for the load generator."""
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, HTTPServer
import hmac
import threading

from local_test import PASSWORD


@contextmanager
def sink():
    received = []

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def do_POST(self):
            size = int(self.headers.get("content-length", -1))
            if not 0 < size <= 262144 or self.path != "/hook":
                self.send_error(400)
                return
            received.append((self.rfile.read(size), self.headers.get("X-10Tickets-Signature", "")))
            self.send_response(204)
            self.end_headers()

    with HTTPServer(("127.0.0.1", 0), Handler) as httpd:
        thread = threading.Thread(target=httpd.serve_forever, daemon=True)
        thread.start()
        try:
            yield f"http://127.0.0.1:{httpd.server_port}/hook", received
        finally:
            httpd.shutdown()
            thread.join(timeout=2)


def deliveries(owner, url, received, metrics, done):
    # The tenth project gets no board edits, keeping this check separate.
    project = owner.call("list_projects")["items"][-1]["id"]
    hook = metrics.timed("new_hook", owner.call, "create_webhook", project_id=project,
                         url=url, password=PASSWORD)
    meta = {"project_id": project, "webhook_id": hook["id"]}
    requested = set()
    for _ in range(2):
        delivery = metrics.timed("test_hook", owner.call, "test_webhook", **meta, password=PASSWORD)
        requested.add(delivery["delivery_id"])
    for _ in range(120):
        history = owner.call("list_deliveries", **meta)["items"]
        passed = {x["id"] for x in history if x["state"] == "succeeded"}
        if len(requested) == 2 and requested <= passed:
            break
        if done.wait(0.15):
            raise TimeoutError("webhook receipts not confirmed in time")
    else:
        raise TimeoutError("webhook receipts unavailable")
    if len(received) != 2:
        raise ValueError("expected two distinct POST requests")
    for raw, signature in received:
        wanted = "sha256=" + hmac.digest(hook["secret"].encode(), raw, "sha256").hex()
        if not hmac.compare_digest(wanted, signature):
            raise ValueError("invalid webhook signature")
        metrics.inc("signed_deliveries")
