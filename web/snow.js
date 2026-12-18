// Adapted from viiu-dev/miiru, crates/miiru-client/src/snow.rs (e3d7094, GPL-3.0).
// Cached backgrounds scroll, clip and animate with their own surfaces.
function randomSource(seed) {
  return () => {
    seed = (Math.imul(1664525, seed) + 1013904223) >>> 0;
    return seed / 4294967296;
  };
}

function drift(seed) {
  const random = randomSource(seed);
  const canvas = document.createElement("canvas");
  const width = 640, height = 14;
  canvas.width = width * 2;
  canvas.height = height * 2;
  const ctx = canvas.getContext("2d");
  if (!ctx) return "none";
  ctx.scale(2, 2);

  function noise(scale) {
    const samples = Array.from({length: Math.ceil(width / scale) + 2}, random);
    return x => {
      const i = Math.floor(x / scale);
      const t = x / scale - i;
      return samples[i] + (samples[i + 1] - samples[i]) * t * t * (3 - 2 * t);
    };
  }
  for (const front of [false, true]) {
    const broad = noise(105), medium = noise(39), fine = noise(12);
    const fill = ctx.createLinearGradient(0, 2, 0, height);
    fill.addColorStop(0, front ? "#fff" : "#daecff");
    fill.addColorStop(1, front ? "#b7d4ee" : "#83a8cb");
    ctx.globalAlpha = front ? .94 : .64;
    ctx.beginPath();
    ctx.moveTo(0, height);
    for (let x = 0; x <= width; x += 2) {
      const taper = Math.min(x / 26, (width - x) / 26, 1) ** .7;
      const mound = 2 + broad(x) * (front ? 5 : 7) + medium(x) * 2.6 + fine(x) * 1.3;
      ctx.lineTo(x, height - mound * taper);
    }
    ctx.fillStyle = fill;
    ctx.fill();
    ctx.strokeStyle = "#fff";
    ctx.stroke();
  }
  return 'url("' + canvas.toDataURL() + '")';
}

function snowfall(root) {
  const canvas = document.createElement("canvas");
  canvas.id = "snowfall";
  canvas.setAttribute("aria-hidden", "true");
  const ctx = canvas.getContext("2d");
  if (!ctx) return () => {};
  document.body.append(canvas);

  const motion = matchMedia("screen and (prefers-reduced-motion: no-preference) and (forced-colors: none)");
  const scheme = matchMedia("(prefers-color-scheme: light)");
  let color, glow, frame, previous;
  let width, height, flakes = [];

  function palette() {
    color = getComputedStyle(root).colorScheme === "light" ? "#8aa8ce" : "#ecf5ff";
    glow = ctx.createRadialGradient(0, 0, 0, 0, 0, 1);
    glow.addColorStop(0, color);
    glow.addColorStop(.55, color + "99");
    glow.addColorStop(1, color + "00");
  }

  function resize() {
    const scale = Math.min(devicePixelRatio, 2);
    const oldWidth = width, oldHeight = height;
    width = canvas.clientWidth;
    height = canvas.clientHeight;
    if (oldWidth === width && oldHeight === height && canvas.width === Math.round(width * scale)) return;
    canvas.width = Math.round(width * scale);
    canvas.height = Math.round(height * scale);
    ctx.setTransform(scale, 0, 0, scale, 0, 0);
    // Keep positions stable during a resize (including mobile browser chrome).
    const random = randomSource(0x5a0f1a4e);
    const count = Math.min(115, Math.max(40, Math.round(width * height / 14500)));
    flakes = Array.from({length: count}, (_, i) => {
      const depth = random() ** 2;
      const flake = {
        depth, x: random() * width, y: random() * height,
        speed: 10 + depth * 32 + random() * 6, drift: (random() - .5) * 7,
        phase: random() * Math.PI * 2, frequency: .7 + random() * 1.4,
        crystal: depth > .76 && random() > .55,
      };
      if (flakes[i] && oldWidth && oldHeight) {
        flake.x = flakes[i].x * width / oldWidth;
        flake.y = flakes[i].y * height / oldHeight;
      }
      return flake;
    });
  }

  function draw(now) {
    frame = requestAnimationFrame(draw);
    const elapsed = now - previous;
    if (elapsed < 32) return;
    previous = now;
    const dt = Math.min(.06, elapsed / 1000), t = now / 1000;
    const wind = Math.sin(t * .23) * 6 + Math.sin(t * .61) * 3;
    ctx.clearRect(0, 0, width, height);
    for (const f of flakes) {
      const {depth, phase} = f;
      const sway = .65 * Math.sin(t * .72 + phase) + .35 * Math.cos(t * 1.45 + phase * 3);
      f.x += dt * (f.drift + sway * (4.5 + depth * 15) + wind * (.35 + depth * .65));
      f.y += dt * f.speed;
      if (f.y > height + 6) f.y = -6;
      if (f.x < -6) f.x = width + 6;
      if (f.x > width + 6) f.x = -6;
      const radius = .65 + depth * 2.95;
      ctx.globalAlpha = (.22 + depth * .62) * (.83 + .17 * Math.sin(t * f.frequency + phase));
      if (depth < .55) {
        ctx.beginPath();
        ctx.arc(f.x, f.y, radius, 0, 2 * Math.PI);
        ctx.fillStyle = color;
        ctx.fill();
      } else {
        ctx.save();
        ctx.translate(f.x, f.y);
        ctx.scale(radius * 1.45, radius * 1.45);
        ctx.fillStyle = glow;
        ctx.fillRect(-1, -1, 2, 2);
        if (f.crystal) {
          ctx.rotate(phase);
          ctx.globalAlpha *= .55;
          ctx.strokeStyle = color;
          ctx.lineWidth = .16;
          ctx.beginPath();
          for (let i = 0; i < 3; i++) {
            ctx.rotate(Math.PI / 3);
            ctx.moveTo(-1, 0);
            ctx.lineTo(1, 0);
          }
          ctx.stroke();
        }
        ctx.restore();
      }
    }
  }

  function play() {
    cancelAnimationFrame(frame);
    if (document.hidden || !motion.matches) {
      ctx.clearRect(0, 0, canvas.width, canvas.height);
      return;
    }
    resize();
    previous = performance.now();
    frame = requestAnimationFrame(draw);
  }

  const theme = new MutationObserver(palette);
  theme.observe(root, {attributes: true, attributeFilter: ["data-ak-theme"]});
  scheme.addEventListener("change", palette);
  motion.addEventListener("change", play);
  document.addEventListener("visibilitychange", play);
  window.addEventListener("resize", resize);
  palette();
  play();
  return () => {
    cancelAnimationFrame(frame);
    theme.disconnect();
    scheme.removeEventListener("change", palette);
    motion.removeEventListener("change", play);
    document.removeEventListener("visibilitychange", play);
    window.removeEventListener("resize", resize);
    canvas.remove();
  };
}

let stop, banks;
window.tenSnow = enabled => {
  const root = document.querySelector(".tickets");
  if (!root || enabled === Boolean(stop)) return;
  root.classList.toggle("snow", enabled);
  if (enabled) {
    banks ??= [1337, 916, 2412].map(drift);
    banks.forEach((image, i) => root.style.setProperty("--drift-" + i, image));
    stop = snowfall(root);
  } else {
    stop();
    stop = undefined;
    banks.forEach((_, i) => root.style.removeProperty("--drift-" + i));
  }
};
