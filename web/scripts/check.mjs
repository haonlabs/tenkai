// Small runnable check for the storyboard math the page depends on.
// Run: npm run check  (from web/)
import assert from 'node:assert/strict'
import { MACOS_DOWNLOAD_URL, WINDOWS_DOWNLOAD_URL } from '../src/lib/downloads.js'
import {
  DUR,
  EASE,
  FILE_DESKTOP,
  FILE_DURATION,
  FILE_MOBILE,
  HERO_END,
  HERO_POINTS,
  MOBILE_HERO_POINTS,
  PAIR_CODE,
  at,
  ease,
  fileState,
  heroState,
  reelStrip,
  revealDelay,
} from '../src/lib/motion.js'

const near = (a, b, eps = 1e-6) => assert.ok(Math.abs(a - b) <= eps, `${a} is not within ${eps} of ${b}`)
const nearPt = (a, b, eps = 1e-6) => {
  near(a[0], b[0], eps)
  near(a[1], b[1], eps)
}

// Tokens and easing
assert.deepEqual(DUR, { fast: 160, base: 320, slow: 640 })
assert.deepEqual(EASE.carry, [0.45, 0, 0.2, 1])
for (const name of Object.keys(EASE)) {
  near(ease(name, 0), 0)
  near(ease(name, 1), 1)
  assert.ok(ease(name, 0.5) >= 0 && ease(name, 0.5) <= 1)
}
near(ease('linear', 0.37), 0.37, 1e-5)
assert.equal(at(1000, 500, 500, 'carry', 1, 0), 0)

// Reveal stagger: 80 ms between siblings, capped at the sixth
assert.deepEqual([0, 1, 2, 3, 4, 5, 6, 7, 12].map(revealDelay), [0, 80, 160, 240, 320, 400, 400, 400, 400])

// Pairing reels: dot, two digits, final digit; same strip on both screens
assert.equal(PAIR_CODE, '482913')
assert.deepEqual(reelStrip('4'), ['·', '0', '7', '4'])
assert.deepEqual(reelStrip('9'), ['·', '5', '2', '9'])
assert.deepEqual(reelStrip('3'), ['·', '9', '6', '3'])
for (const d of PAIR_CODE) assert.equal(reelStrip(d)[3], d)

// Hero loop: out, edge delay, across, settle, rest, home, quiet pause
const h = (t, p) => heroState(t, p)
{
  const s0 = h(0)
  nearPt(s0.cur, HERO_POINTS.P0)
  assert.equal(s0.curO, 1)
  assert.equal(s0.left, 0)
  assert.equal(s0.right, 0)
  assert.equal(s0.badgeO, 0)
  assert.equal(s0.tag, 0)
  assert.equal(s0.keys, 0)
  assert.equal(s0.press, 1)

  const s640 = h(640)
  nearPt(s640.cur, HERO_POINTS.P1)
  near(s640.left, 1)
  assert.equal(s640.right, 0)

  const s790 = h(790)
  nearPt(s790.cur, HERO_POINTS.P1)
  assert.equal(s790.left, 1)

  const s950 = h(950)
  nearPt(s950.cur, HERO_POINTS.P2)
  near(s950.right, 1)
  near(s950.left, 1)
  assert.equal(s950.tag, 0)

  const s1350 = h(1350)
  nearPt(s1350.cur, HERO_POINTS.P3)
  nearPt(s1350.badge, [HERO_POINTS.P3[0] + 22, HERO_POINTS.P3[1] + 30])
  assert.equal(s1350.badgeO, 1)
  assert.equal(s1350.tag, 1)
  assert.equal(s1350.left, 0)
  assert.equal(s1350.right, 0)

  assert.equal(h(2549).keys, 0)
  near(h(2550).keys, 0)
  assert.equal(h(2710).keys, 1)
  near(h(2790).press, 0.96)
  assert.equal(h(2870).press, 1)

  assert.equal(h(2870).curO, 1)
  assert.equal(h(3030).curO, 0)
  nearPt(h(3030).cur, HERO_POINTS.P0)
  assert.equal(h(3030).curS, 1.25)
  assert.equal(h(3350).curO, 1)
  assert.equal(h(3350).curS, 1)
  assert.equal(h(3510).keys, 0)
  assert.equal(h(HERO_END).curO, 1)
  near(h(HERO_END).left, 0)
  near(h(HERO_END).right, 0)
  assert.equal(h(HERO_END).badgeO, 0)
  assert.equal(h(HERO_END).tag, 0)
}
{
  // Phones: same timing, stacked coordinates
  nearPt(h(640, MOBILE_HERO_POINTS).cur, MOBILE_HERO_POINTS.P1)
  nearPt(h(1270, MOBILE_HERO_POINTS).cur, MOBILE_HERO_POINTS.P3)
  assert.equal(h(640, MOBILE_HERO_POINTS).left, 1)
  assert.equal(h(950, MOBILE_HERO_POINTS).right, 1)
}

// File drag across the edge
{
  const f0 = fileState(0, FILE_DESKTOP)
  nearPt([f0.x, f0.y], FILE_DESKTOP.home)
  assert.equal(f0.scale, 1)
  assert.equal(f0.shadow, 0)
  assert.equal(f0.portal, 0)
  assert.equal(f0.done, 0)
  assert.equal(f0.curO, 1)

  const f160 = fileState(160, FILE_DESKTOP)
  nearPt([f160.x, f160.y], FILE_DESKTOP.home)
  near(f160.scale, 1.04)
  near(f160.shadow, 1)

  const f800 = fileState(800, FILE_DESKTOP)
  nearPt([f800.x, f800.y], FILE_DESKTOP.edge)
  near(f800.portal, 1)
  near(f800.portalScale, 1)

  const f960 = fileState(960, FILE_DESKTOP)
  nearPt([f960.x, f960.y], FILE_DESKTOP.across)
  assert.equal(f960.curO, 1)

  const f1120 = fileState(1120, FILE_DESKTOP)
  near(f1120.portal, 1)
  assert.equal(f1120.curO, 0)

  const fEnd = fileState(FILE_DURATION, FILE_DESKTOP)
  nearPt([fEnd.x, fEnd.y], FILE_DESKTOP.row)
  assert.equal(fEnd.scale, 1)
  assert.equal(fEnd.shadow, 0)
  assert.equal(fEnd.portal, 0)
  assert.equal(fEnd.done, 1)
  assert.equal(fEnd.checkScale, 1)
  assert.equal(fEnd.curO, 0)

  const mEnd = fileState(FILE_DURATION, FILE_MOBILE)
  nearPt([mEnd.x, mEnd.y], FILE_MOBILE.row)
  assert.equal(mEnd.done, 1)
}

// Download buttons point at stable unversioned latest-release assets.
assert.equal(MACOS_DOWNLOAD_URL, 'https://github.com/haonlabs/tenkai/releases/latest/download/Tenkai_aarch64.dmg')
assert.equal(WINDOWS_DOWNLOAD_URL, 'https://github.com/haonlabs/tenkai/releases/latest/download/Tenkai_x64-setup.exe')

console.log('ok: easing, stagger, pairing reels, hero loop (desktop + phone), file drag, download URLs')
