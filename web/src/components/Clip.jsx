import { useEffect, useId, useLayoutEffect, useRef, useState } from 'react'
import { ICON_PATHS, Keycap, PauseIcon, WindowChrome, CursorShape } from './icons.jsx'
import { useMediaQuery } from '../lib/hooks.js'
import { observeVisibility, visibleFraction } from '../lib/observe.js'
import { FILE_DESKTOP, FILE_DURATION, FILE_MOBILE, fileState } from '../lib/motion.js'

const CARD_W = 136
const CARD_H = 34
const CURSOR_OFFSET = [108, 24]
const CURSOR_SCALE = 1.6

function ClipDefs({ id, variant }) {
  const mobile = variant === 'mobile'
  return (
    <defs>
      <linearGradient id={`${id}-screen`} x1="0" y1="0" x2="0" y2="1">
        <stop offset="0" stopColor="#161D30" />
        <stop offset="1" stopColor="#0C101C" />
      </linearGradient>
      {mobile ? (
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
        </>
      )}
    </defs>
  )
}

function ClipScene({ variant, id }) {
  const folder = ICON_PATHS().folder
  if (variant === 'mobile') {
    return (
      <>
        {/* MacBook window */}
        <rect x="0" y="0" width="342" height="128" rx="10" fill="#111624" stroke="rgba(255,255,255,0.16)" />
        <WindowChrome w={342} title="MacBook" />
        <rect x="16" y="50" width="178" height="28" rx="4" fill="rgba(255,178,62,0.27)" />
        <text x="28" y="69" className="art-mono" fontSize="15" fill="#ECEFF7">192.168.1.24:8080</text>
        <Keycap label="⌘ C" x={16} y={88} />

        <path d="M171 132 L171 152 M164 145 L171 153 L178 145" fill="none" stroke="#FFB23E" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" />

        {/* Desktop PC window */}
        <rect x="0" y="160" width="342" height="128" rx="10" fill="#111624" stroke="rgba(255,255,255,0.16)" />
        <g transform="translate(0 160)">
          <WindowChrome w={342} title="Desktop PC" />
        </g>
        <rect x="16" y="210" width="178" height="28" rx="4" fill="rgba(255,178,62,0.27)" />
        <text x="28" y="229" className="art-mono" fontSize="15" fill="#ECEFF7">192.168.1.24:8080</text>
        <rect x="198" y="210" width="2" height="22" rx="1" fill="#FFB23E" />
        <Keycap label="Ctrl V" x={16} y={248} />

        {/* screens */}
        <rect x="0" y="306" width="342" height="110" rx="14" fill={`url(#${id}-screen)`} stroke="rgba(255,255,255,0.2)" />
        <text x="16" y="328" className="art-sans" fontSize="13" fontWeight="500" fill="#838CA2">MacBook</text>
        <rect x="0" y="446" width="342" height="164" rx="14" fill={`url(#${id}-screen)`} stroke="rgba(255,255,255,0.2)" />
        <text x="16" y="468" className="art-sans" fontSize="13" fontWeight="500" fill="#838CA2">Desktop PC</text>

        <rect x="83" y="486" width="176" height="40" rx="10" fill="#111624" stroke="rgba(255,255,255,0.16)" />
        <g transform="translate(101 494) scale(1)">
          <path d={folder} fill="none" stroke="#FFB23E" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" vectorEffect="non-scaling-stroke" />
        </g>
        <text x="133" y="511" className="art-mono" fontSize="12.5" fontWeight="500" fill="#ECEFF7">Downloads/Tenkai</text>
        <rect x="83" y="538" width="176" height="34" rx="8" fill="none" stroke="rgba(255,255,255,0.16)" strokeDasharray="4 4" />
      </>
    )
  }
  return (
    <>
      {/* clipboard windows */}
      <rect x="0" y="0" width="290" height="150" rx="10" fill="#111624" stroke="rgba(255,255,255,0.16)" />
      <WindowChrome w={290} title="MacBook" />
      <rect x="18" y="56" width="178" height="28" rx="4" fill="rgba(255,178,62,0.27)" />
      <text x="20" y="76" className="art-mono" fontSize="17" fill="#ECEFF7">192.168.1.24:8080</text>
      <Keycap label="⌘ C" x={18} y={100} />

      <rect x="350" y="0" width="290" height="150" rx="10" fill="#111624" stroke="rgba(255,255,255,0.16)" />
      <g transform="translate(350 0)">
        <WindowChrome w={290} title="Desktop PC" />
      </g>
      <text x="370" y="76" className="art-mono" fontSize="17" fill="#ECEFF7">192.168.1.24:8080</text>
      <rect x="548" y="58" width="2" height="22" rx="1" fill="#FFB23E" />
      <Keycap label="Ctrl V" x={368} y={100} />

      <path d="M292 74 L342 74 M334 67 L343 74 L334 81" fill="none" stroke="#FFB23E" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" />

      {/* screens */}
      <rect x="0" y="196" width="300" height="210" rx="14" fill={`url(#${id}-screen)`} stroke="rgba(255,255,255,0.2)" />
      <text x="18" y="225" className="art-sans" fontSize="13" fontWeight="500" fill="#838CA2">MacBook</text>
      <rect x="340" y="196" width="300" height="210" rx="14" fill={`url(#${id}-screen)`} stroke="rgba(255,255,255,0.2)" />
      <text x="358" y="225" className="art-sans" fontSize="13" fontWeight="500" fill="#838CA2">Desktop PC</text>

      <rect x="402" y="256" width="176" height="100" rx="10" fill="#111624" stroke="rgba(255,255,255,0.16)" />
      <g transform="translate(470 272) scale(1.667)">
        <path d={folder} fill="none" stroke="#FFB23E" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" vectorEffect="non-scaling-stroke" />
      </g>
      <text x="490" y="337" textAnchor="middle" className="art-mono" fontSize="14" fontWeight="500" fill="#ECEFF7">Downloads/Tenkai</text>
      <rect x="418" y="362" width="176" height="34" rx="8" fill="none" stroke="rgba(255,255,255,0.16)" strokeDasharray="4 4" />
    </>
  )
}

function ClipArtSvg({ variant, id, refs, initial, still = false }) {
  const mobile = variant === 'mobile'
  return (
    <svg
      className={`clip-svg clip-svg--${variant}`}
      viewBox={mobile ? '0 0 342 620' : '0 0 640 406'}
      role="img"
      aria-label="Diagram: copy a link on the MacBook and paste it on the desktop PC with Ctrl V, then drag holiday.mov from the MacBook across the lit edge into Downloads/Tenkai on the desktop PC."
    >
      <ClipDefs id={id} variant={variant} />
      <ClipScene variant={variant} id={id} />

      {/* portals */}
      {mobile ? (
        <>
          <g ref={refs?.leftRef} opacity={still ? 0 : initial.portal}>
            <rect x="71" y="370" width="200" height="46" fill={`url(#${id}-fan-up)`} />
            <rect x="71" y="411" width="200" height="5" rx="2.5" fill="#FFC56B" style={{ filter: 'drop-shadow(0 0 9px rgba(255,178,62,0.8))' }} />
          </g>
          <g ref={refs?.rightRef} opacity={still ? 0 : initial.portal}>
            <rect x="71" y="446" width="200" height="46" fill={`url(#${id}-fan-down)`} />
            <rect x="71" y="446" width="200" height="5" rx="2.5" fill="#FFC56B" style={{ filter: 'drop-shadow(0 0 9px rgba(255,178,62,0.8))' }} />
          </g>
        </>
      ) : (
        <>
          <g ref={refs?.leftRef} opacity={still ? 0 : initial.portal}>
            <rect x="244" y="236" width="56" height="130" fill={`url(#${id}-fan-left)`} />
            <rect x="295" y="236" width="5" height="130" rx="2.5" fill="#FFC56B" style={{ filter: 'drop-shadow(0 0 12px rgba(255,178,62,0.8))' }} />
          </g>
          <g ref={refs?.rightRef} opacity={still ? 0 : initial.portal}>
            <rect x="340" y="236" width="56" height="130" fill={`url(#${id}-fan-right)`} />
            <rect x="340" y="236" width="5" height="130" rx="2.5" fill="#FFC56B" style={{ filter: 'drop-shadow(0 0 12px rgba(255,178,62,0.8))' }} />
          </g>
        </>
      )}

      {/* dragged file card */}
      <g
        ref={refs?.cardRef}
        transform={`translate(${initial.x} ${initial.y}) translate(${CARD_W / 2} ${CARD_H / 2}) scale(${initial.scale}) translate(${-CARD_W / 2} ${-CARD_H / 2})`}
      >
        <rect ref={refs?.shadowRef} x="0" y="8" width={CARD_W} height={CARD_H} rx="10" fill="#000000" opacity={initial.shadow * 0.6} style={{ filter: 'blur(7px)' }} />
        <rect x="0" y="0" width={CARD_W} height={CARD_H} rx="10" fill="#FFC56B" />
        <g transform="translate(10 9) scale(0.667)">
          <path d={ICON_PATHS().file} fill="none" stroke="#1B2236" strokeWidth="2.4" strokeLinecap="round" strokeLinejoin="round" vectorEffect="non-scaling-stroke" />
        </g>
        <text x="32" y="22" className="art-sans" fontSize="13.5" fontWeight="600" fill="#1B2236">holiday.mov</text>
        <g
          ref={refs?.checkRef}
          opacity={initial.done}
          transform={`translate(${CARD_W - 10} 11) scale(${initial.checkScale}) translate(${-(CARD_W - 10)} -11)`}
        >
          <circle cx={CARD_W - 10} cy="11" r="9" fill="#FFFFFF" />
          <g transform={`translate(${CARD_W - 17} 4) scale(0.6)`}>
            <path d="M20 6 9 17l-5-5" fill="none" stroke="#1B2236" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round" vectorEffect="non-scaling-stroke" />
          </g>
        </g>
      </g>

      {/* pointer dragging the card */}
      <g
        ref={refs?.cursorRef}
        opacity={initial.curO}
        transform={`translate(${initial.x + CURSOR_OFFSET[0]} ${initial.y + CURSOR_OFFSET[1]}) scale(${CURSOR_SCALE})`}
      >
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
  )
}

function ClipAnimated({ variant }) {
  const id = useId().replace(/:/g, '')
  const points = variant === 'mobile' ? FILE_MOBILE : FILE_DESKTOP
  const wrapperRef = useRef(null)
  const cardRef = useRef(null)
  const shadowRef = useRef(null)
  const checkRef = useRef(null)
  const cursorRef = useRef(null)
  const leftRef = useRef(null)
  const rightRef = useRef(null)
  const [paused, setPaused] = useState(false)
  const [finished, setFinished] = useState(false)
  const pausedRef = useRef(false)
  const initial = fileState(0, points)

  useEffect(() => {
    pausedRef.current = paused
  }, [paused])

  useLayoutEffect(() => {
    const card = cardRef.current
    const shadow = shadowRef.current
    const check = checkRef.current
    const cursor = cursorRef.current
    const left = leftRef.current
    const right = rightRef.current
    if (!card) return
    const mobile = variant === 'mobile'
    const leftCenter = mobile ? 413.5 : 301
    const rightCenter = mobile ? 448.5 : 301

    const applyFrame = (t) => {
      const st = fileState(t, points)
      card.setAttribute(
        'transform',
        `translate(${st.x} ${st.y}) translate(${CARD_W / 2} ${CARD_H / 2}) scale(${st.scale}) translate(${-CARD_W / 2} ${-CARD_H / 2})`,
      )
      shadow.setAttribute('opacity', st.shadow * 0.6)
      cursor.setAttribute('opacity', st.curO)
      cursor.setAttribute('transform', `translate(${st.x + CURSOR_OFFSET[0]} ${st.y + CURSOR_OFFSET[1]}) scale(${CURSOR_SCALE})`)
      left.setAttribute('opacity', st.portal)
      left.setAttribute('transform', `translate(0 ${leftCenter}) scale(1 ${st.portalScale}) translate(0 ${-leftCenter})`)
      right.setAttribute('opacity', st.portal)
      right.setAttribute('transform', `translate(0 ${rightCenter}) scale(1 ${st.portalScale}) translate(0 ${-rightCenter})`)
      check.setAttribute('opacity', st.done)
      check.setAttribute('transform', `translate(${CARD_W - 10} 11) scale(${st.checkScale}) translate(${-(CARD_W - 10)} -11)`)
    }

    const ls = { phase: 'idle', raf: 0, elapsed: 0, last: 0 }
    const tick = (now) => {
      const dt = Math.min(now - ls.last, 100)
      ls.last = now
      if (!pausedRef.current) {
        ls.elapsed += dt
        const t = Math.min(ls.elapsed, FILE_DURATION)
        applyFrame(t)
        if (t >= FILE_DURATION) {
          ls.phase = 'done'
          setFinished(true)
          return
        }
      }
      ls.raf = requestAnimationFrame(tick)
    }
    const start = () => {
      if (ls.phase !== 'idle') return
      ls.phase = 'playing'
      ls.last = performance.now()
      ls.raf = requestAnimationFrame(tick)
    }
    const jumpDone = () => {
      if (ls.phase === 'done') return
      cancelAnimationFrame(ls.raf)
      ls.phase = 'done'
      setFinished(true)
      applyFrame(FILE_DURATION)
    }

    applyFrame(0)
    const stopObserving = observeVisibility(wrapperRef.current, (entry) => {
      if (visibleFraction(entry) > 0 && ls.phase === 'idle') start()
      else if (!entry.isIntersecting && ls.phase === 'playing') jumpDone()
    })
    return () => {
      cancelAnimationFrame(ls.raf)
      stopObserving()
    }
  }, [points, variant])

  return (
    <div className="clip-art-wrap" ref={wrapperRef}>
      <ClipArtSvg
        variant={variant}
        id={id}
        initial={initial}
        refs={{ cardRef, shadowRef, checkRef, cursorRef, leftRef, rightRef }}
      />
      {!finished && (
        <button
          type="button"
          className="pause-btn clip-pause"
          aria-label={paused ? 'Play animation' : 'Pause animation'}
          onClick={() => setPaused((p) => !p)}
        >
          <span className="pause-disc">
            <PauseIcon playing={!paused} />
          </span>
        </button>
      )}
    </div>
  )
}

export function ClipArt({ variant }) {
  return <ClipAnimated variant={variant} />
}

export default function Clipboard() {
  const phone = useMediaQuery('(max-width: 760px)')
  return (
    <section className="sec clipboard-sec" aria-labelledby="clipboard-title">
      <div className="container">
        <div className="clipboard-grid">
          <div className="clipboard-copy">
            <h2 id="clipboard-title" className="h-section balance">
              Copy here. Paste there.
            </h2>
            <p className="lead">
              The clipboard comes with the pointer: copy on one computer and paste on another.
            </p>
            <div className="point">
              <h3>Files cross the edge too</h3>
              <p>Drag a file across the edge, or drop it on the edge, and it arrives in Downloads/Tenkai on the other machine.</p>
            </div>
          </div>
          <div className="clipboard-art">
            <ClipArt variant={phone ? 'mobile' : 'desktop'} />
          </div>
        </div>
      </div>
    </section>
  )
}
