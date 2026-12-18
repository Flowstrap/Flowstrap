/**
 * Flowstrap M3E Top-Center Floating Island Component
 * Official M3E Expressive Springs:
 *   fastSpatial    (zeta=0.6, k=800)
 *   defaultSpatial (zeta=0.8, k=380)
 *   fastEffects    (zeta=1.0, k=3800)
 *   defaultEffects (zeta=1.0, k=1600)
 */

const SPRINGS = {
  fastSpatial:    { zeta: 0.6, k: 800 },
  defaultSpatial: { zeta: 0.8, k: 380 },
  fastEffects:    { zeta: 1.0, k: 3800 },
  defaultEffects: { zeta: 1.0, k: 1600 }
};

class M3ESpring {
  constructor(value, preset = SPRINGS.defaultSpatial) {
    this.value = value;
    this.target = value;
    this.velocity = 0;
    this.zeta = preset.zeta;
    this.k = preset.k;
  }
  step(dt) {
    if (dt === null) {
      this.value = this.target;
      this.velocity = 0;
      return this.value;
    }
    const steps = 4;
    const h = Math.min(dt, 0.032) / steps;
    const c = 2 * this.zeta * Math.sqrt(this.k);
    for (let i = 0; i < steps; i++) {
      const f = -this.k * (this.value - this.target) - c * this.velocity;
      this.velocity += f * h;
      this.value += this.velocity * h;
    }
    if (Math.abs(this.value - this.target) < 0.0005 && Math.abs(this.velocity) < 0.0005) {
      this.value = this.target;
      this.velocity = 0;
    }
    return this.value;
  }
}

const ICON_SVG = `
<svg class="fs-island-icon" viewBox="0 0 512 512" fill="none" aria-hidden="true">
  <defs>
    <path id="fs-band" d="M -140 -8 L -140 -106 A 34 34 0 0 1 -106 -140 L 106 -140 A 34 34 0 0 1 140 -106 L 140 -38 Q 140 -26 128 -26 C 92 -26 86 12 56 12 Q 45 12 45 0 L 45 -35 A 10 10 0 0 0 35 -45 L -35 -45 A 10 10 0 0 0 -45 -35 Q -45 -34 -56 -34 C -86 -34 -92 4 -128 4 Q -140 4 -140 -8 Z"/>
    <clipPath id="fs-up"><use href="#fs-band"/></clipPath>
    <clipPath id="fs-lo"><use href="#fs-band" transform="rotate(180)"/></clipPath>
    <path id="fs-wave" d="M -420 -86 C -373 -86 -327 -116 -280 -116 C -233 -116 -187 -86 -140 -86 C -93 -86 -47 -116 0 -116 C 47 -116 93 -86 140 -86 C 187 -86 233 -116 280 -116 C 327 -116 373 -86 420 -86 L 420 -160 L -420 -160 Z"/>
  </defs>
  <g transform="translate(256 256)">
    <g class="fs-cookie-spin" style="fill: var(--brand-outer)">
      <rect x="-198" y="-198" width="396" height="396" rx="108"/>
      <rect x="-198" y="-198" width="396" height="396" rx="108" transform="rotate(45)"/>
    </g>
    <g class="fs-cookie-spin" style="fill: var(--brand-inner)">
      <rect x="-166" y="-166" width="332" height="332" rx="90"/>
      <rect x="-166" y="-166" width="332" height="332" rx="90" transform="rotate(45)"/>
    </g>
    <g transform="rotate(14) scale(0.96)">
      <g clip-path="url(#fs-up)">
        <rect x="-150" y="-150" width="300" height="300" style="fill: var(--brand-upper)"/>
        <g class="fs-wave-flow"><use href="#fs-wave" style="fill: var(--brand-upper-wave)"/></g>
      </g>
      <g clip-path="url(#fs-lo)">
        <rect x="-150" y="-150" width="300" height="300" style="fill: var(--brand-lower)"/>
        <g transform="rotate(180)"><g class="fs-wave-flow"><use href="#fs-wave" style="fill: var(--brand-lower-wave)"/></g></g>
      </g>
    </g>
  </g>
</svg>`;

const motion = matchMedia('(prefers-reduced-motion: reduce)');
const clamp = (n, low, high) => Math.min(high, Math.max(low, n));
const frames = {
  friend_request_sent: ['已发送 Roblox 好友申请', '已发出', 4200],
  friend_request_received: ['收到 Roblox 好友申请', '待处理', 4200],
  friend_request_accepted: ['已自动同意好友申请', '自动通过', 3000],
  ready: ['Flowstrap 叠加层已就绪', '', 3800],
};

function keycaps(chord) {
  const group = document.createElement('div');
  group.className = 'fs-keycap-group';
  const keys = chord.split('+');
  group.classList.toggle('compact', keys.length > 2);
  keys.forEach((key, index) => {
    if (index) {
      const plus = document.createElement('span');
      plus.className = 'fs-key-plus';
      plus.textContent = '+';
      group.append(plus);
    }
    const cap = document.createElement('kbd');
    cap.className = 'fs-keycap-tile';
    cap.style.setProperty('--delay', `${240 + index * 90}ms`);
    cap.textContent = key;
    group.append(cap);
  });
  return group;
}

function badge(label, accepted) {
  const chip = document.createElement('div');
  chip.className = accepted ? 'fs-auto-chip' : 'fs-request-chip';
  if (accepted) {
    chip.innerHTML = `<span class="fs-auto-ring"><svg width="13" height="13" viewBox="0 0 16 16" aria-hidden="true"><path class="fs-auto-check" d="M3.2 8.4 L6.5 11.6 L12.8 4.8"/></svg></span>`;
  }
  chip.append(label);
  return chip;
}

export function createFlowstrapIsland(el) {
  const stage = el.querySelector('.fs-island-stage');
  const icon = el.querySelector('.fs-island-icon-slot');
  const title = el.querySelector('.fs-island-title');
  const sub = el.querySelector('.fs-island-sub');
  const progress = el.querySelector('.fs-wavy-progress');
  const right = el.querySelector('.fs-island-right');
  icon.innerHTML = ICON_SVG;

  async function show({ type, username, shortcut }, fromBottom = false) {
    if (!Object.hasOwn(frames, type)) return;
    const [heading, label, dwell] = frames[type];
    const ready = type === 'ready';
    const accepted = type === 'friend_request_accepted';
    const wide = !ready || shortcut.split('+').length > 2;
    el.dataset.type = type;
    el.classList.toggle('wide', wide);
    title.textContent = ready && innerWidth < 390 ? '叠加层已就绪' : heading;
    sub.textContent = ready ? '按快捷键打开游戏内菜单' : accepted && innerWidth >= 400 && username.length <= 16 ? `${username} 已加入好友列表` : username;
    right.replaceChildren(ready ? keycaps(shortcut) : badge(label, accepted));
    const spoken = `${heading}。${sub.textContent} ${shortcut || ''}`;
    if (document.ariaNotify) document.ariaNotify(spoken);
    else document.querySelector('.announcement').textContent = spoken;
    el.style.opacity = 0;
    el.hidden = false;
    el.showPopover?.();
    try {
      el.style.transformOrigin = fromBottom ? 'center bottom' : 'center top';
      await play(dwell, wide, fromBottom ? -1 : 1);
    } finally {
      el.hidePopover?.();
      el.hidden = true;
      el.classList.remove('revealed');
    }
  }

  // Original template: a 64dp seed, expansion, staggered text and trailing
  // affordance, then the reverse. Only the clip and transforms change, so
  // even a long username cannot reflow while the two edges are moving.
  function play(dwell, wide, direction) {
    return new Promise(resolve => {
      const spatial = v => new M3ESpring(v, SPRINGS.fastSpatial);
      const effect = v => new M3ESpring(v, SPRINGS.defaultEffects);
      const y = spatial(-68), scale = spatial(.72), width = spatial(64);
      const radius = new M3ESpring(20), rotation = spatial(-42), mark = spatial(.62);
      const opacity = new M3ESpring(0, SPRINGS.fastEffects);
      const titleX = spatial(-14), titleOp = effect(0), subX = spatial(-10), subOp = effect(0);
      const endScale = spatial(.72), endOp = effect(0);
      let start, previous, lastProgress = 0, expanded = false, revealed = false;
      const targetWidth = () => Math.min(wide ? 420 : 392, innerWidth - 32);
      const reduced = motion.matches;
      progress.variant = reduced ? 'flat' : 'wavy';
      progress.value = 100;
      const hold = reduced ? 0 : 385;
      const end = hold + dwell;

      function draw(dt) {
        const top = y.step(dt), size = scale.step(dt), w = Math.max(64, width.step(dt));
        const r = clamp(radius.step(dt), 12, 32);
        const vy = clamp(y.velocity * .00014, -.07, .07);
        const vw = clamp(width.velocity * .000032, -.045, .045);
        const sx = size * (1 - vy * .65 + vw * .45);
        const sy = size * (1 + vy - vw * .75);
        el.style.clipPath = `inset(0 calc(50% - ${w / 2}px) round ${r}px)`;
        el.style.transform = `translateY(${top * direction}px) scale(${sx}, ${sy})`;
        el.style.opacity = opacity.step(dt);
        stage.style.transform = `translateX(${-w / 2}px)`;
        icon.style.transform = `rotate(${rotation.step(dt)}deg) scale(${mark.step(dt)})`;
        title.style.opacity = titleOp.step(dt);
        title.style.transform = `translateX(${titleX.step(dt)}px)`;
        sub.style.opacity = progress.style.opacity = subOp.step(dt);
        sub.style.transform = `translateX(${subX.step(dt)}px)`;
        right.style.opacity = endOp.step(dt);
        right.style.transform = `scale(${endScale.step(dt)})`;
      }

      function tick(now) {
        start ??= now;
        const t = now - start;
        const dt = (now - (previous ?? now)) / 1000;
        previous = now;
        if (t >= end + (reduced ? 0 : 620)) return resolve();
        if (t >= 20 || reduced) {
          y.target = 0; scale.target = mark.target = opacity.target = 1; rotation.target = 0;
        }
        if (t >= 235 || reduced) {
          if (!expanded) rotation.velocity += 220;
          expanded = true;
          width.target = targetWidth(); radius.target = 32;
        }
        if (t >= 295 || reduced) { titleOp.target = 1; titleX.target = 0; }
        if (t >= 340 || reduced) { subOp.target = 1; subX.target = 0; }
        if (t >= hold) {
          endOp.target = endScale.target = 1;
          if (!revealed) {
            el.classList.add('revealed');
            revealed = true;
          }
        }
        if (t >= end) {
          endOp.target = titleOp.target = subOp.target = 0;
          endScale.target = .8; titleX.target = -10; subX.target = -8;
          if (t >= end + 85) {
            width.target = 64; radius.target = 20; rotation.target = -24; mark.target = .9;
          }
          if (t >= end + 330) {
            y.target = -88; scale.target = .72; opacity.target = 0;
          }
        }
        if (reduced || t < 1150 || t >= end || width.value !== width.target) draw(reduced ? null : dt);
        if (!reduced && t >= hold && now - lastProgress >= 32) {
          progress.value = Math.max(0, (end - t) / dwell * 100);
          lastProgress = now;
        }
        if (reduced) return setTimeout(resolve, dwell);
        requestAnimationFrame(tick);
      }
      if (reduced) tick(performance.now());
      else requestAnimationFrame(tick);
    });
  }
  return { show };
}
