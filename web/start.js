import "./aikyatchi.js";
import "./snow.js";
import init from "./tickets.js";
// Restore only the last paint colour during WASM startup, never account data.
try {
  const color = sessionStorage.getItem("10tickets.background");
  if (color && CSS.supports("color", color)) document.body.style.backgroundColor = color;
} catch {}
init({ module_or_path: new URL("./tickets_bg.wasm", import.meta.url) }).catch(error => {
  console.error(error);
  document.body.textContent = "10Tickets: failed to load. Refresh this page. Не удалось запустить приложение. Обновите страницу.";
});

// Decode locally and only send the centered, metadata-free thumbnail.
window.tenThumbnail = async file => {
  if (!["image/png", "image/jpeg", "image/webp"].includes(file.type) || file.size > 8 * 1024 * 1024)
    throw new Error("Unsupported image");
  const bitmap = await createImageBitmap(file);
  try {
    const canvas = document.createElement("canvas");
    canvas.width = canvas.height = 192;
    const ctx = canvas.getContext("2d");
    ctx.fillStyle = "#ffffff";
    ctx.fillRect(0, 0, 192, 192);
    const side = Math.min(bitmap.width, bitmap.height);
    ctx.drawImage(bitmap, (bitmap.width-side)/2, (bitmap.height-side)/2, side, side, 0, 0, 192, 192);
    return canvas.toDataURL("image/jpeg", .93).split(",")[1];
  } finally {
    bitmap.close();
  }
};

// Pair visible cards and rows by the immutable ticket ID. Leave the rail,
// toolbar and scroll containers live while the snapshots move above them.
let ticketTransition;
window.tenSwitchTickets = change => {
  ticketTransition?.skipTransition();
  if (!document.startViewTransition || !matchMedia("(prefers-reduced-motion: no-preference)").matches) {
    change();
    return;
  }
  const mark = () => {
    const board = document.getElementById("board")?.getBoundingClientRect();
    const visible = [...document.querySelectorAll("#main [data-ticket]")].filter(el => {
      const r = el.getBoundingClientRect();
      return r.bottom > Math.max(0, board?.top ?? 0) && r.top < Math.min(innerHeight, board?.bottom ?? innerHeight)
        && r.right > (board?.left ?? 0) && r.left < Math.min(innerWidth, board?.right ?? innerWidth);
    });
    for (const el of visible) el.style.viewTransitionName = "ticket-" + el.dataset.ticket;
    return visible;
  };
  const before = mark();
  let after = [];
  const transition = document.startViewTransition(async () => {
    change();
    // Let the reactive render and scroll restoration finish. Waiting for
    // requestAnimationFrame here would stall while snapshots pause painting.
    await new Promise(resolve => setTimeout(resolve, 0));
    after = mark();
  });
  ticketTransition = transition;
  transition.finished.finally(() => {
    if (ticketTransition !== transition) return;
    ticketTransition = undefined;
    for (const el of [...before, ...after]) el.style.removeProperty("view-transition-name");
  });
};

// Native invoker + popover handle dismissal and focus. Keep the same controls
// available offline on engines without invokers or discrete top-layer exits.
const nativeAlerts = "popover" in HTMLElement.prototype;
const nativeInvoker = "commandForElement" in HTMLButtonElement.prototype;
function positionAlerts(panel) {
  const rect = document.getElementById("bell").getBoundingClientRect();
  panel.style.setProperty("--alert-x", Math.max(10, document.documentElement.clientWidth - rect.right) + "px");
  panel.style.setProperty("--alert-y", (rect.bottom + 9) + "px");
}
function alertsOpen(panel) {
  return nativeAlerts ? panel.matches(":popover-open") : panel.hasAttribute("data-open");
}
async function hideAlerts(panel) {
  if (!alertsOpen(panel)) return;
  if (!nativeAlerts || !CSS.supports("overlay", "auto")) {
    panel.setAttribute("data-closing", "");
    await Promise.allSettled(panel.getAnimations().map(a => a.finished));
    panel.removeAttribute("data-closing");
  }
  if (nativeAlerts && panel.isConnected) panel.hidePopover();
  else {
    panel.removeAttribute("data-open");
    document.getElementById("bell")?.setAttribute("aria-expanded", "false");
  }
}
document.addEventListener("beforetoggle", event => {
  if (event.target.id !== "alert-panel") return;
  const open = event.newState === "open";
  if (open) positionAlerts(event.target);
  document.getElementById("bell")?.setAttribute("aria-expanded", String(open));
}, true);
document.addEventListener("click", event => {
  const panel = document.getElementById("alert-panel");
  if (!panel) return;
  const bell = event.target.closest("#bell");
  if (bell) {
    if (alertsOpen(panel) && (!nativeInvoker || !CSS.supports("overlay", "auto"))) {
      event.preventDefault();
      hideAlerts(panel);
    } else if (!nativeInvoker || !nativeAlerts) {
      event.preventDefault();
      if (nativeAlerts) panel.showPopover();
      else {
        positionAlerts(panel);
        panel.setAttribute("data-open", "");
        bell.setAttribute("aria-expanded", "true");
      }
    }
  } else if (event.target.closest("#alert-panel a") || (!nativeAlerts && !panel.contains(event.target))) {
    hideAlerts(panel);
  }
});
if (!nativeAlerts) document.addEventListener("keydown", event => {
  const panel = document.getElementById("alert-panel");
  if (event.key === "Escape" && panel && alertsOpen(panel)) {
    hideAlerts(panel);
    document.getElementById("bell").focus();
  }
});
window.addEventListener("resize", () => {
  const panel = document.getElementById("alert-panel");
  if (panel && alertsOpen(panel)) positionAlerts(panel);
});

// Keep the reaction choices within reach even on deeply indented replies.
function placeReactions(picker) {
  const trigger = picker.previousElementSibling.getBoundingClientRect();
  const top = trigger.top - picker.offsetHeight - 6;
  const left = Math.min(trigger.left, document.documentElement.clientWidth - picker.offsetWidth - 8);
  picker.style.left = Math.max(8, left) + "px";
  picker.style.top = (top >= 8 ? top : trigger.bottom + 6) + "px";
  picker.style.transformOrigin = (trigger.left + trigger.width / 2 - Math.max(8, left)) +
      "px " + (top >= 8 ? "calc(100% + 1.25rem)" : "-1.25rem");
}
if (nativeAlerts) {
  // The toggle event can run a paint late. Measure after showPopover's
  // default action, before painting the first visible frame.
  document.addEventListener("beforetoggle", event => {
    const picker = event.target;
    if (event.newState !== "open" || !picker.matches(".reaction-picker")) return;
    requestAnimationFrame(() => {
      if (picker.matches(":popover-open")) placeReactions(picker);
    });
  }, true);
  const reposition = () => {
    const picker = document.querySelector(".reaction-picker:popover-open");
    if (picker) placeReactions(picker);
  };
  window.addEventListener("resize", reposition);
  window.addEventListener("scroll", reposition, {passive:true});
} else {
  function closePicker() {
    const picker = document.querySelector(".reaction-picker[data-open]");
    if (!picker) return;
    picker.removeAttribute("data-open");
    picker.previousElementSibling.setAttribute("aria-expanded","false");
    return picker.previousElementSibling;
  }
  document.addEventListener("click", event => {
    const trigger = event.target.closest(".add-reaction");
    const last = closePicker();
    if (!trigger || last === trigger) return;
    trigger.setAttribute("aria-expanded","true");
    trigger.nextElementSibling.setAttribute("data-open","");
    placeReactions(trigger.nextElementSibling);
  });
  document.addEventListener("keydown", event => {
    if (event.key === "Escape") closePicker()?.focus();
  });
}

// Native EventSource can stop retrying on HTTP errors, and a dead proxy
// connection can appear OPEN indefinitely. Use one reconnect path for both.
window.tenSubscribe = notify => {
  let source, retry, watchdog, status, cursor = "", failures = 0, stopped = false;
  const report = (kind, data = "") => { if (!stopped) notify(kind, data); };
  function close() {
    clearTimeout(watchdog);
    clearTimeout(retry);
    source?.close();
    source = undefined;
  }
  function lost() {
    close();
    if (stopped) return;
    if (!status) status = setTimeout(() => report("offline"), 1200);
    const delay = Math.min(15000, 600 * 2 ** Math.min(5, failures++));
    retry = setTimeout(start, delay + Math.random() * 250);
  }
  function start() {
    if (stopped) return;
    close();
    let stream;
    try {
      // Drop a rejected cursor after repeated failures (e.g. restored database).
      // A successful open always refreshes the active data and unread counts.
      if (failures >= 3) cursor = "";
      source = stream = new EventSource("/api/v1/events?heartbeat=true" +
          (cursor ? "&cursor=" + encodeURIComponent(cursor) : ""));
    } catch { lost(); return; }
    watchdog = setTimeout(lost, 18000);
    function pulse() {
      if (source !== stream) return;
      clearTimeout(watchdog);
      watchdog = setTimeout(lost, 42000);
    }
    stream.onopen = () => {
      if (source !== stream) return;
      clearTimeout(status);
      status = undefined;
      failures = 0;
      pulse();
      report("open");
    };
    stream.addEventListener("heartbeat", pulse);
    stream.addEventListener("reset", () => {
      if (source !== stream) return;
      cursor = "";
      report("reset");
      lost();
    });
    stream.onmessage = event => {
      if (source !== stream) return;
      cursor = event.lastEventId || cursor;
      pulse();
      report("change", event.data);
    };
    stream.onerror = () => {
      if (source !== stream) return;
      if (stream.readyState === EventSource.CLOSED) report("reset");
      lost();
    };
  }
  function wake() {
    if (!document.hidden && (!source || source.readyState === EventSource.CLOSED)) start();
  }
  function leave() { close(); }
  window.addEventListener("online", wake);
  window.addEventListener("offline", lost);
  window.addEventListener("pageshow", wake);
  window.addEventListener("pagehide", leave);
  document.addEventListener("visibilitychange", wake);
  start();
  return () => {
    stopped = true;
    close();
    clearTimeout(status);
    window.removeEventListener("online", wake);
    window.removeEventListener("offline", lost);
    window.removeEventListener("pageshow", wake);
    window.removeEventListener("pagehide", leave);
    document.removeEventListener("visibilitychange", wake);
  };
};

// Keep the last frame during fast, nested reads. A slow request still renders
// its loading UI, and rapid navigation always uses the newest hash.
window.tenShowPage = change => {
  if (!document.startViewTransition || document.hidden || !document.querySelector("#main")) {
    change();
    return;
  }
  document.startViewTransition(async () => {
    change();
    const deadline = performance.now() + 150;
    do {
      await new Promise(resolve => setTimeout(resolve, 5));
    } while (document.querySelector("#main .loading") && performance.now() < deadline);
  });
};
window.tenRememberBackground = () => requestAnimationFrame(() => {
  const app = document.querySelector(".tickets");
  if (!app) return;
  const color = getComputedStyle(app).getPropertyValue("--ak-bg").trim();
  if (!color || !CSS.supports("color",color)) return;
  document.body.style.backgroundColor = color;
  try { sessionStorage.setItem("10tickets.background", color); } catch {}
});

// Decode raster images locally into a small data URL for safe previews under img-src 'self' data:.
window.tenPreviewBlob = async blob => {
  if (!blob || blob.size > 16 * 1024 * 1024) return "";
  try {
    const bitmap = await createImageBitmap(blob);
    try {
      const max = 320;
      const scale = Math.min(1, max / Math.max(bitmap.width, bitmap.height, 1));
      const canvas = document.createElement("canvas");
      canvas.width = Math.max(1, Math.round(bitmap.width * scale));
      canvas.height = Math.max(1, Math.round(bitmap.height * scale));
      const ctx = canvas.getContext("2d");
      ctx.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
      return canvas.toDataURL("image/jpeg", .84);
    } finally {
      bitmap.close();
    }
  } catch {
    return "";
  }
};
window.tenPreviewAttachment = async url => {
  try {
    const res = await fetch(url, { credentials: "same-origin" });
    if (!res.ok) return "";
    return await window.tenPreviewBlob(await res.blob());
  } catch {
    return "";
  }
};

// Scroll Kanban board lanes horizontally with the mouse wheel when not
// scrolling vertically inside an overflowing lane.
document.addEventListener("wheel", event => {
  if (event.ctrlKey || event.metaKey || event.defaultPrevented) return;
  const board = event.target?.closest?.("#board");
  if (!board || board.scrollWidth <= board.clientWidth + 1) return;
  if (Math.abs(event.deltaX) > Math.abs(event.deltaY) || event.deltaY === 0) return;
  let delta = event.deltaY;
  if (event.deltaMode === 1) delta *= 16;
  else if (event.deltaMode === 2) delta *= board.clientHeight;
  const lane = event.target.closest("#board .lane");
  const onHeader = Boolean(event.target.closest("#board .lane > h2"));
  if (lane && !onHeader && !event.shiftKey && lane.scrollHeight > lane.clientHeight + 1) {
    const canScrollUp = delta < 0 && lane.scrollTop > 0;
    const canScrollDown = delta > 0 && lane.scrollTop + lane.clientHeight < lane.scrollHeight - 1;
    if (canScrollUp || canScrollDown) return;
  }
  const canScrollLeft = delta < 0 && board.scrollLeft > 0;
  const canScrollRight = delta > 0 && board.scrollLeft + board.clientWidth < board.scrollWidth - 1;
  if (!canScrollLeft && !canScrollRight) return;
  event.preventDefault();
  board.scrollLeft += delta;
}, { passive: false });

// Both bursts live inside the modal's top layer, above its backdrop. Sample
// short ballistic paths once and let the browser play them without a frame loop.
window.tenAgentBurst = dialog => {
  const button = document.getElementById("connect-agent");
  if (!button || !matchMedia("(prefers-reduced-motion: no-preference)").matches) return;
  const trigger = button.getBoundingClientRect();
  const panel = dialog.getBoundingClientRect();
  const layer = document.createElement("div");
  layer.className = "agent-confetti";
  layer.setAttribute("aria-hidden", "true");
  dialog.append(layer);
  const colors = ["#7dff2a", "#ffd000", "#ff1e42", "#39ff14"];
  const flights = [];
  function spray(x, y, direction, delay) {
    for (let i = 0; i < 12; i++) {
      const piece = document.createElement("span");
      if (i % 3 === 0) piece.textContent = "☢️";
      else Object.assign(piece.style, {
        width: "6px", height: "11px", borderRadius: "2px", background: colors[i % colors.length]
      });
      layer.append(piece);
      const sign = direction || (i % 2 ? 1 : -1);
      const dx = sign * (50 + i * 20 + Math.random() * 22);
      const lift = Math.min(y * 3, 520) * (.35 + Math.random() * .65);
      const spin = sign * (180 + Math.random() * 360);
      const frames = Array.from({ length: 11 }, (_, step) => {
        const t = step / 10;
        const px = x + dx * t;
        const py = y - lift * t + (lift + 180 + i * 14) * t * t;
        return {
          transform: `translate(${px}px,${py}px) translate(-50%,-50%) rotate(${spin*t}deg) scale(${Math.min(1, .3 + t*6)})`,
          opacity: Math.min(1, t * 10, (1 - t) * 3)
        };
      });
      flights.push(piece.animate(frames, {
        duration: 820 + Math.random() * 360, delay: delay + i * 7, fill: "both"
      }).finished);
    }
  }
  spray(trigger.left + trigger.width / 2, trigger.top + trigger.height / 2, 0, 0);
  spray(panel.left + panel.width * .2, panel.top + 32, -1, 80);
  spray(panel.right - panel.width * .2, panel.top + 32, 1, 80);
  Promise.allSettled(flights).then(() => layer.remove());
};
