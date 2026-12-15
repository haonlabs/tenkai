import { useEffect, useId, useLayoutEffect, useRef, useState } from 'react'
import { Icon, PauseIcon, WindowChrome, CursorShape } from './icons.jsx'
import { useMediaQuery, useReducedMotion } from '../lib/hooks.js'
import { observeVisibility, visibleFraction } from '../lib/observe.js'
import { HERO_END, HERO_POINTS, MOBILE_HERO_POINTS, heroState } from '../lib/motion.js'
import { MACOS_DOWNLOAD_URL, WINDOWS_DOWNLOAD_URL } from '../lib/downloads.js'

const PORTAL_CENTERS = { desktop: 185, compactLeft: 187.5, compactRight: 222.5 }
const CURSOR_SCALE = { desktop: 2.0, compact: 1.8 }

function HeroDefs({ id, compact }) {
  return (
    <defs>
      <linearGradient id={`${id}-screen`} x1="0" y1="0" x2="0" y2="1">
        <stop offset="0" stopColor="#161D30" />
        <stop offset="1" stopColor="#0C101C" />
      </linearGradient>
      {compact ? (
        <>
          <linearGradient id={`${id}-fan-up`} x1="0" y1="0" x2="0" y2="1">
            <stop offset="0" stopColor="#FFB23E" stopOpacity="0" />
            <stop offset="1" stopColor="#FFB23E" stopOpacity="0.4" />
          </linearGradient>
          <linearGradient id={`${id}-fan-down`} x1="0" y1="0" x2="0" y2="1">
            <stop offset="0" stopColor="#FFB23E" stopOpacity="0.4" />
            <stop offset="1" stopColor="#FFB23E" stopOpacity="0" />
          </linearGradient>
        </>
      ) : (
        <>
          <linearGradient id={`${id}-fan-left`} x1="0" y1="0" x2="1" y2="0">
            <stop offset="0" stopColor="#FFB23E" stopOpacity="0" />
            <stop offset="1" stopColor="#FFB23E" stopOpacity="0.4" />
          </linearGradient>
          <linearGradient id={`${id}-fan-right`} x1="0" y1="0" x2="1" y2="0">
            <stop offset="0" stopColor="#FFB23E" stopOpacity="0.4" />
            <stop offset="1" stopColor="#FFB23E" stopOpacity="0" />
          </linearGradient>
          <linearGradient id={`${id}-desk`} x1="0" y1="0" x2="1" y2="0">
            <stop offset="0" stopColor="#FFFFFF" stopOpacity="0" />
            <stop offset="0.5" stopColor="#FFFFFF" stopOpacity="0.2" />
            <stop offset="1" stopColor="#FFFFFF" stopOpacity="0.2" />
          </linearGradient>
        </>
      )}
      <clipPath id={`${id}-mac-clip`}>
        {compact ? <rect x="0" y="0" width="342" height="190" rx="14" /> : <rect x="60" y="8" width="520" height="320" rx="14" />}
      </clipPath>
      <clipPath id={`${id}-pc-clip`}>
        {compact ? <rect x="0" y="220" width="342" height="190" rx="14" /> : <rect x="620" y="74" width="470" height="292" rx="14" />}
      </clipPath>
    </defs>
  )
}

function Tag({ x, y, w, h, fontSize, opacityRef }) {
  return (
    <g ref={opacityRef} opacity="0">
      <rect x={x} y={y} width={w} height={h} rx={h / 2} fill="#FFB23E" />
      <text x={x + w / 2} y={y + h / 2 + fontSize * 0.36} textAnchor="middle" className="art-sans" fontSize={fontSize} fontWeight="600" fill="#1B2236">
        Typing lands here
      </text>
    </g>
  )
}

function KeysChip({ x, y, opacityRef, scaleRef }) {
  const cx = x + 46
  const cy = y + 11
  return (
    <g ref={scaleRef} transform={`translate(${cx} ${cy}) scale(1) translate(${-cx} ${-cy})`}>
      <g ref={opacityRef} opacity="0">
        <rect x={x} y={y} width="92" height="22" rx="6" fill="#191F30" stroke="rgba(255,255,255,0.16)" />
        <text x={cx} y={y + 15} textAnchor="middle" className="art-sans" fontSize="12" fontWeight="500" fill="#ECEFF7">
          Ctrl Alt Esc
        </text>
      </g>
    </g>
  )
}

function Badge({ badgeRef }) {
  return (
    <g ref={badgeRef} opacity="0">
      <rect width="24" height="18" rx="5" fill="#FFC56B" />
      <g transform="translate(3 0) scale(0.75)">
        <path
          d="M4 6h16a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2z M6 10h.01 M10 10h.01 M14 10h.01 M18 10h.01 M8 14h8"
          fill="none"
          stroke="#1B2236"
          strokeWidth="1.9"
          strokeLinecap="round"
          strokeLinejoin="round"
          vectorEffect="non-scaling-stroke"
        />
      </g>
    </g>
  )
}

function DeskSceneDesktop({ id }) {
  const keys = []
  for (let r = 0; r < 2; r++) {
    for (let c = 0; c < 11; c++) {
      keys.push(<rect key={`${r}-${c}`} x={190 + c * 25} y={402 + r * 13} width="20" height="9" rx="2" fill="rgba(255,255,255,0.14)" />)
    }
  }
  return (
    <>
      <line x1="0" y1="386.5" x2="1200" y2="386.5" stroke={`url(#${id}-desk)`} />
      {/* Mac screen */}
      <rect x="60" y="8" width="520" height="320" rx="14" fill={`url(#${id}-screen)`} stroke="rgba(255,255,255,0.2)" />
      <g clipPath={`url(#${id}-mac-clip)`}>
        <rect x="94" y="48" width="330" height="190" rx="10" fill="#111624" stroke="rgba(255,255,255,0.16)" />
        <g transform="translate(94 48)">
          <WindowChrome w={330} title="Notes" />
        </g>
        <text x="112" y="117" className="art-sans" fontSize="17" fill="#ECEFF7">
          Standup moved to 3 pm.
        </text>
        <text x="112" y="147" className="art-sans" fontSize="17" fill="#B0B8CB">
          Bring the build from the PC.
        </text>
      </g>
      {/* Mac stand */}
      <rect x="285" y="328" width="70" height="46" fill="#1B2133" />
      <rect x="225" y="374" width="190" height="12" rx="6" fill="#2A3248" />
      {/* Windows laptop */}
      <rect x="620" y="74" width="470" height="292" rx="14" fill={`url(#${id}-screen)`} stroke="rgba(255,255,255,0.2)" />
      <g clipPath={`url(#${id}-pc-clip)`}>
        <rect x="716" y="114" width="330" height="170" rx="10" fill="#111624" stroke="rgba(255,255,255,0.16)" />
        <g transform="translate(716 114)">
          <WindowChrome w={330} title="Reply" />
        </g>
        <text x="734" y="183" className="art-sans" fontSize="17" fill="#ECEFF7">
          On it, sending now
        </text>
        <rect x="867" y="167" width="2" height="22" rx="1" fill="#FFB23E" />
      </g>
      <rect x="580" y="368" width="550" height="18" rx="9" fill="#2A3248" />
      <rect x="810" y="368" width="90" height="7" rx="3" fill="#161C2C" />
      {/* keyboard and mouse */}
      <rect x="180" y="396" width="296" height="46" rx="10" fill="#191F30" stroke="rgba(255,255,255,0.16)" />
      {keys}
      <rect x="265" y="429" width="130" height="8" rx="2" fill="rgba(255,255,255,0.14)" />
      <rect x="500" y="396" width="34" height="46" rx="17" fill="#191F30" stroke="rgba(255,255,255,0.16)" />
      <rect x="516" y="402" width="2" height="12" rx="1" fill="#FFB23E" />
      <text x="556" y="424" className="art-sans" fontSize="14" fill="#838CA2">
        macOS, with the mouse and keyboard
      </text>
      <text x="855" y="424" textAnchor="middle" className="art-sans" fontSize="14" fill="#838CA2">
        Windows
      </text>
    </>
  )
}

function DeskSceneCompact({ id }) {
  return (
    <>
      <rect x="0" y="0" width="342" height="190" rx="14" fill={`url(#${id}-screen)`} stroke="rgba(255,255,255,0.2)" />
      <g clipPath={`url(#${id}-mac-clip)`}>
        <text x="16" y="26" className="art-sans" fontSize="13" fontWeight="500" fill="#838CA2">
          macOS
        </text>
        <text x="16" y="59" className="art-sans" fontSize="15" fill="#ECEFF7">
          Standup moved to 3 pm.
        </text>
      </g>
      <rect x="0" y="220" width="342" height="190" rx="14" fill={`url(#${id}-screen)`} stroke="rgba(255,255,255,0.2)" />
      <g clipPath={`url(#${id}-pc-clip)`}>
        <text x="16" y="389" className="art-sans" fontSize="13" fontWeight="500" fill="#838CA2">
          Windows
        </text>
        <text x="16" y="331" className="art-sans" fontSize="15" fill="#ECEFF7">
          On it, sending now
        </text>
        <rect x="137" y="318" width="2" height="20" rx="1" fill="#FFB23E" />
      </g>
    </>
  )
}

function HeroStill({ variant, id }) {
  const compact = variant === 'compact'
  const trail = compact
    ? [
        [128, 128, 5, 0.3],
        [140, 148, 6, 0.45],
        [152, 168, 7, 0.65],
        [162, 186, 8, 0.85],
      ]
    : [
        [408, 248, 5, 0.25],
        [444, 234, 6, 0.35],
        [482, 218, 7, 0.5],
        [522, 202, 8, 0.65],
        [556, 188, 9, 0.85],
      ]
  return (
    <svg
      className="hero-svg"
      viewBox={compact ? '0 0 342 410' : '0 0 1200 450'}
      role="img"
      aria-label={
        compact
          ? 'Diagram: a Mac and a Windows PC stacked vertically. The cursor sits on the lit edge between them, and typing lands on the Windows PC.'
          : 'Diagram: a Mac and a Windows PC side by side on one keyboard and mouse. The cursor sits at the lit edge between them, and typing lands on the PC.'
      }
    >
      <HeroDefs id={id} compact={compact} />
      {compact ? <DeskSceneCompact id={id} /> : <DeskSceneDesktop id={id} />}
      {compact ? (
        <>
          <rect x="71" y="144" width="200" height="46" fill={`url(#${id}-fan-up)`} />
          <rect x="71" y="185" width="200" height="5" rx="2.5" fill="#FFC56B" style={{ filter: 'drop-shadow(0 0 9px rgba(255,178,62,0.8))' }} />
          <rect x="71" y="220" width="200" height="46" fill={`url(#${id}-fan-down)`} />
          <rect x="71" y="220" width="200" height="5" rx="2.5" fill="#FFC56B" style={{ filter: 'drop-shadow(0 0 9px rgba(255,178,62,0.8))' }} />
        </>
      ) : (
        <>
          <rect x="510" y="110" width="70" height="150" fill={`url(#${id}-fan-left)`} />
          <rect x="575" y="110" width="5" height="150" rx="2.5" fill="#FFC56B" style={{ filter: 'drop-shadow(0 0 12px rgba(255,178,62,0.8))' }} />
          <rect x="620" y="110" width="70" height="150" fill={`url(#${id}-fan-right)`} />
          <rect x="620" y="110" width="5" height="150" rx="2.5" fill="#FFC56B" style={{ filter: 'drop-shadow(0 0 12px rgba(255,178,62,0.8))' }} />
        </>
      )}
      {trail.map(([cx, cy, d, o], i) => (
        <circle key={i} cx={cx} cy={cy} r={d / 2} fill="#FFB23E" opacity={o} />
      ))}
      {compact ? (
        <>
          <g>
            <rect x="218" y="194" width="112" height="24" rx="12" fill="#FFB23E" />
            <text x="274" y="210" textAnchor="middle" className="art-sans" fontSize="11.5" fontWeight="600" fill="#1B2236">
              Typing lands here
            </text>
          </g>
          <CursorShape x={172} y={194} scale={1.9} />
        </>
      ) : (
        <>
          <g>
            <rect x="912" y="52" width="120" height="26" rx="13" fill="#FFB23E" />
            <text x="972" y="69.5" textAnchor="middle" className="art-sans" fontSize="13" fontWeight="600" fill="#1B2236">
              Typing lands here
            </text>
          </g>
          <CursorShape x={587} y={160} scale={2.4} />
        </>
      )}
    </svg>
  )
}

function HeroAnimated({ variant, paused, setPaused }) {
  const compact = variant === 'compact'
  const id = useId().replace(/:/g, '')
  const points = compact ? MOBILE_HERO_POINTS : HERO_POINTS
  const wrapperRef = useRef(null)
  const cursorRef = useRef(null)
  const badgeRef = useRef(null)
  const tagRef = useRef(null)
  const keysRef = useRef(null)
  const keysScaleRef = useRef(null)
  const leftRef = useRef(null)
  const rightRef = useRef(null)
  const pausedRef = useRef(paused)
  const controllerRef = useRef(null)

  const leftCenter = compact ? PORTAL_CENTERS.compactLeft : PORTAL_CENTERS.desktop
  const rightCenter = compact ? PORTAL_CENTERS.compactRight : PORTAL_CENTERS.desktop
  const keysPos = compact ? [238, 376] : [24, 412]
  const keysCenter = [keysPos[0] + 46, keysPos[1] + 11]
  const scale = CURSOR_SCALE[variant]
  const initial = heroState(0, points)

  useLayoutEffect(() => {
    const cursor = cursorRef.current
    const badge = badgeRef.current
    const tag = tagRef.current
    const keys = keysRef.current
    const keysScale = keysScaleRef.current
    const left = leftRef.current
    const right = rightRef.current
    if (!cursor) return

    const applyFrame = (t) => {
      const st = heroState(t, points)
      cursor.setAttribute('transform', `translate(${st.cur[0]} ${st.cur[1]}) scale(${scale * st.curS})`)
      cursor.setAttribute('opacity', st.curO)
      badge.setAttribute('opacity', st.badgeO)
      badge.setAttribute('transform', `translate(${st.badge[0]} ${st.badge[1]})`)
      tag.setAttribute('opacity', st.tag)
      keys.setAttribute('opacity', st.keys)
      keysScale.setAttribute(
        'transform',
        `translate(${keysCenter[0]} ${keysCenter[1]}) scale(${st.press}) translate(${-keysCenter[0]} ${-keysCenter[1]})`,
      )
      const leftK = 0.6 + 0.4 * st.left
      left.setAttribute('opacity', st.left)
      left.setAttribute('transform', `translate(0 ${leftCenter}) scale(1 ${leftK}) translate(0 ${-leftCenter})`)
      const rightK = 0.6 + 0.4 * st.right
      right.setAttribute('opacity', st.right)
      right.setAttribute('transform', `translate(0 ${rightCenter}) scale(1 ${rightK}) translate(0 ${-rightCenter})`)
    }

    const ls = { t: 0, raf: 0, running: false, ratio: 0, hidden: document.hidden, fonts: false }
    let disposed = false
    let last = 0

    const tick = (now) => {
      if (!ls.running) return
      const dt = Math.min(now - last, 100)
      last = now
      ls.t = (ls.t + dt) % HERO_END
      applyFrame(ls.t)
      ls.raf = requestAnimationFrame(tick)
    }

    const startLoop = () => {
      if (ls.running) return
      ls.running = true
      last = performance.now()
      ls.raf = requestAnimationFrame(tick)
    }

    const stopLoop = () => {
      ls.running = false
      cancelAnimationFrame(ls.raf)
    }

    const maybePlay = () => {
      if (pausedRef.current || ls.hidden || !ls.fonts || ls.ratio < 0.5) {
        stopLoop()
        return
      }
      startLoop()
    }

    applyFrame(0)
    controllerRef.current = {
      onPauseChange: () => {
        if (pausedRef.current) stopLoop()
        else maybePlay()
      },
    }

    const stopObserving = observeVisibility(wrapperRef.current, (entry) => {
      const vis = visibleFraction(entry)
      ls.ratio = vis
      if (vis < 0.25) {
        stopLoop()
        ls.t = 0
        applyFrame(0)
      } else if (vis >= 0.5) {
        maybePlay()
      } else {
        stopLoop()
      }
    })

    const onVisibility = () => {
      ls.hidden = document.hidden
      if (ls.hidden) {
        stopLoop()
        ls.t = 0
        applyFrame(0)
      } else {
        maybePlay()
      }
    }
    document.addEventListener('visibilitychange', onVisibility)

    if (document.fonts?.ready) {
      document.fonts.ready.then(() => {
        if (disposed) return
        ls.fonts = true
        maybePlay()
      })
    } else {
      ls.fonts = true
    }

    return () => {
      disposed = true
      stopLoop()
      stopObserving()
      document.removeEventListener('visibilitychange', onVisibility)
      controllerRef.current = null
    }
  }, [points, scale, leftCenter, rightCenter, keysCenter[0], keysCenter[1]])

  useEffect(() => {
    pausedRef.current = paused
    controllerRef.current?.onPauseChange()
  }, [paused])

  return (
    <div className={`hero-art hero-art--${variant} has-pause`} ref={wrapperRef}>
      <svg
        className="hero-svg"
        viewBox={compact ? '0 0 342 410' : '0 0 1200 450'}
        role="img"
        aria-label={
          compact
            ? 'Animation: the cursor crosses the lit edge from the Mac to the Windows PC, typing lands there, then Ctrl Alt Esc brings the cursor home.'
            : 'Animation: the cursor crosses the lit edge from the Mac to the Windows PC, typing lands there, then Ctrl Alt Esc brings the cursor home.'
        }
      >
        <HeroDefs id={id} compact={compact} />
        {compact ? <DeskSceneCompact id={id} /> : <DeskSceneDesktop id={id} />}
        {compact ? (
          <>
            <g ref={leftRef} opacity={initial.left}>
              <rect x="71" y="144" width="200" height="46" fill={`url(#${id}-fan-up)`} />
              <rect x="71" y="185" width="200" height="5" rx="2.5" fill="#FFC56B" style={{ filter: 'drop-shadow(0 0 9px rgba(255,178,62,0.8))' }} />
            </g>
            <g ref={rightRef} opacity={initial.right}>
              <rect x="71" y="220" width="200" height="46" fill={`url(#${id}-fan-down)`} />
              <rect x="71" y="220" width="200" height="5" rx="2.5" fill="#FFC56B" style={{ filter: 'drop-shadow(0 0 9px rgba(255,178,62,0.8))' }} />
            </g>
            <Tag x={218} y={194} w={112} h={24} fontSize={11.5} opacityRef={tagRef} />
          </>
        ) : (
          <>
            <g ref={leftRef} opacity={initial.left}>
              <rect x="510" y="110" width="70" height="150" fill={`url(#${id}-fan-left)`} />
              <rect x="575" y="110" width="5" height="150" rx="2.5" fill="#FFC56B" style={{ filter: 'drop-shadow(0 0 12px rgba(255,178,62,0.8))' }} />
            </g>
            <g ref={rightRef} opacity={initial.right}>
              <rect x="620" y="110" width="70" height="150" fill={`url(#${id}-fan-right)`} />
              <rect x="620" y="110" width="5" height="150" rx="2.5" fill="#FFC56B" style={{ filter: 'drop-shadow(0 0 12px rgba(255,178,62,0.8))' }} />
            </g>
            <Tag x={912} y={52} w={120} h={26} fontSize={13} opacityRef={tagRef} />
          </>
        )}
        <Badge badgeRef={badgeRef} />
        <KeysChip x={keysPos[0]} y={keysPos[1]} opacityRef={keysRef} scaleRef={keysScaleRef} />
        <g ref={cursorRef} opacity={initial.curO} transform={`translate(${points.P0[0]} ${points.P0[1]}) scale(${scale})`}>
          <path
            d="M0 0 L0 17 L4.6 12.9 L7.6 19.6 L11 18.1 L8 11.6 L14 11.4 Z"
            fill="#FFFFFF"
            stroke="#1B2236"
            strokeWidth="1.6"
            strokeLinejoin="round"
            vectorEffect="non-scaling-stroke"
            style={{ filter: 'drop-shadow(0 3px 8px rgba(0,0,0,0.45))' }}
          />
        </g>
      </svg>
      <button
        type="button"
        className="pause-btn hero-pause"
        aria-label={paused ? 'Play animation' : 'Pause animation'}
        onClick={() => setPaused((p) => !p)}
      >
        <span className="pause-disc">
          <PauseIcon playing={!paused} />
        </span>
      </button>
    </div>
  )
}

export function Hero() {
  const reduced = useReducedMotion()
  const compact = useMediaQuery('(max-width: 959px)')
  const phone = useMediaQuery('(max-width: 760px)')
  const [paused, setPaused] = useState(false)
  const stillId = useId().replace(/:/g, '')

  return (
    <section className="hero" id="top" aria-labelledby="hero-title">
      <div className="container hero-inner">
        <div className="hero-head">
          <h1 id="hero-title">One mouse and keyboard for every computer on your desk.</h1>
          <p className="hero-sub">Push past the edge of one screen and keep going. Clipboard and files come too.</p>
        </div>
        <div className="hero-actions">
          <div className="cta-row">
            <a href={MACOS_DOWNLOAD_URL} className="btn btn-primary btn-download" rel="noopener noreferrer" download>
              <Icon name="download" color="#1B2236" size={20} sw={2.2} />
              <span className="btn-label">
                <span>Download for macOS</span>
                <span className="btn-sub">Apple Silicon</span>
              </span>
            </a>
            <a href={WINDOWS_DOWNLOAD_URL} className="btn btn-secondary btn-download" rel="noopener noreferrer" download>
              <Icon name="download" color="#ECEFF7" size={20} sw={2.2} />
              <span className="btn-label">
                <span>Download for Windows</span>
                <span className="btn-sub">x64</span>
              </span>
            </a>
          </div>
          <p className="hero-note">
            {phone ? 'Tenkai runs on your computer. Open this page there to install it.' : 'No account. No cloud.'}
          </p>
        </div>
        <div className="hero-art-wrap">
          {reduced ? (
            <div className={`hero-art hero-art--${compact ? 'compact' : 'desktop'}`}>
              <HeroStill variant={compact ? 'compact' : 'desktop'} id={stillId} />
            </div>
          ) : (
            <HeroAnimated variant={compact ? 'compact' : 'desktop'} paused={paused} setPaused={setPaused} />
          )}
        </div>
      </div>
    </section>
  )
}
