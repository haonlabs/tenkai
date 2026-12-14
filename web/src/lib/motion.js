// Shared timing, easing and the frame-counted timelines from the motion storyboard.
// Only transform and opacity are animated everywhere on the page.

export const DUR = { fast: 160, base: 320, slow: 640 }
export const STAGGER = 80
export const DWELL = 150
export const REST = 1200

export const EASE = {
  carry: [0.45, 0, 0.2, 1],
  settle: [0.16, 1, 0.3, 1],
  leave: [0.4, 0, 1, 1],
  linear: [0, 0, 1, 1],
}

export function ease(name, x) {
  const [x1, y1, x2, y2] = EASE[name]
  x = Math.min(1, Math.max(0, x))
  if (x === 0) return 0
  if (x === 1) return 1
  let lo = 0
  let hi = 1
  let u = x
  for (let i = 0; i < 30; i++) {
    u = (lo + hi) / 2
    const v = 3 * u * (1 - u) ** 2 * x1 + 3 * u * u * (1 - u) * x2 + u ** 3
    if (v < x) lo = u
    else hi = u
  }
  return 3 * u * (1 - u) ** 2 * y1 + 3 * u * u * (1 - u) * y2 + u ** 3
}

export function at(t, start, dur, name, a = 0, b = 1) {
  return a + (b - a) * ease(name, (t - start) / dur)
}

function lerp(a, b, k) {
  return [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k]
}

// 1. Hero: the cursor is carried across. Coordinates are those of the 1200x450 desk map.
export const HERO_END = 4710
export const HERO_POINTS = {
  P0: [320, 190],
  P1: [568, 175],
  P2: [632, 175],
  P3: [884, 186],
}
export const MOBILE_HERO_POINTS = {
  P0: [80, 60],
  P1: [171, 183],
  P2: [171, 227],
  P3: [158, 326],
}
export const BADGE_OFFSET = [22, 30]

export function heroState(t, points = HERO_POINTS) {
  const { P0, P1, P2, P3 } = points
  let cur
  if (t <= 640) cur = lerp(P0, P1, ease('carry', t / 640))
  else if (t <= 790) cur = P1
  else if (t <= 950) cur = lerp(P1, P2, ease('carry', (t - 790) / 160))
  else if (t < 3030) cur = lerp(P2, P3, ease('settle', (t - 950) / 320))
  else cur = P0

  let curO = 1
  let curS = 1
  if (t >= 2870 && t < 3030) curO = at(t, 2870, 160, 'leave', 1, 0)
  else if (t >= 3030 && t < 3350) {
    curO = at(t, 3030, 320, 'settle')
    curS = at(t, 3030, 320, 'settle', 1.25, 1)
  }

  const badge = lerp(
    [P2[0] - 40, P2[1] + 36],
    [P3[0] + BADGE_OFFSET[0], P3[1] + BADGE_OFFSET[1]],
    at(t, 1030, 320, 'settle'),
  )
  const badgeO = t < 2870 ? at(t, 870, 160, 'settle') : at(t, 2870, 160, 'leave', 1, 0)
  const left = t < 1190 ? at(t, 320, 320, 'settle') : at(t, 1190, 160, 'leave', 1, 0)
  const right = t < 1190 ? at(t, 790, 160, 'settle') : at(t, 1190, 160, 'leave', 1, 0)
  const tag = t < 2870 ? at(t, 1190, 160, 'settle') : at(t, 2870, 160, 'leave', 1, 0)
  const keys = t < 3350 ? at(t, 2550, 160, 'settle') : at(t, 3350, 160, 'leave', 1, 0)
  const press = 1 - 0.04 * Math.max(0, 1 - Math.abs(t - 2790) / 80)

  return { cur, curO, curS, badge, badgeO, left, right, tag, keys, press }
}

// 3. A file crosses the edge. Coordinates are the card's top-left in the 640x406 clipboard art.
export const FILE_DURATION = 1440
export const FILE_DESKTOP = {
  home: [48, 270],
  edge: [222, 326],
  across: [350, 318],
  row: [418, 362],
}
export const FILE_MOBILE = {
  home: [24, 340],
  edge: [108, 382],
  across: [112, 446],
  row: [83, 538],
}

export function fileState(t, pts = FILE_DESKTOP) {
  let pos
  if (t <= 160) pos = pts.home
  else if (t <= 800) pos = lerp(pts.home, pts.edge, at(t, 160, 640, 'carry'))
  else if (t <= 960) pos = lerp(pts.edge, pts.across, at(t, 800, 160, 'carry'))
  else pos = lerp(pts.across, pts.row, at(t, 960, 320, 'settle'))

  const lift = t < 960 ? at(t, 0, 160, 'settle') : at(t, 960, 320, 'settle', 1, 0)
  const portal = t < 1120 ? at(t, 480, 320, 'settle') : at(t, 1120, 320, 'leave', 1, 0)
  const done = at(t, 1280, 160, 'settle')
  const curO = at(t, 960, 160, 'leave', 1, 0)

  return {
    x: pos[0],
    y: pos[1],
    scale: 1 + 0.04 * lift,
    shadow: lift,
    portal,
    portalScale: 0.6 + 0.4 * portal,
    done,
    checkScale: 0.8 + 0.2 * done,
    curO,
  }
}

// 4. The pairing code. Both screens share one clock; 482 913 is an example code.
export const PAIR_CODE = '482913'
export const PAIR_END = 1360
export const REEL_ROWS = 4

export function reelStrip(digit) {
  const d = Number(digit)
  return ['·', String((d + 6) % 10), String((d + 3) % 10), String(d)]
}

export function revealDelay(index) {
  return Math.min(index, 5) * STAGGER
}
