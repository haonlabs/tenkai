import { useEffect, useRef, useState } from 'react'
import { PauseIcon } from './icons.jsx'
import { RevealGroup } from './Reveal.jsx'
import { useMediaQuery, useReducedMotion } from '../lib/hooks.js'
import { observeVisibility, visibleFraction } from '../lib/observe.js'
import { revealDelay } from '../lib/motion.js'

const WEB_STACK = [
  ['App code in JavaScript', 'extra'],
  ['Node runtime or native bridge', 'extra'],
  ['WebView or bundled Chromium', 'extra'],
  ['Operating system', 'os'],
]
const RUST_STACK = [
  ['Tenkai, in Rust', 'own'],
  ['GPUI, drawing on the GPU', 'own'],
  ['Operating system', 'os'],
]
const SPEED = [
  ['Less to carry', 'No bundled browser engine to load or keep in memory while Tenkai waits in the tray.'],
  [
    'Native all the way',
    'GPUI draws the interface on the GPU. No web layer sits between a mouse move and the system.',
  ],
  [
    'Safe concurrency',
    'Pointer, clipboard, QUIC streams and file transfer run side by side. Safe Rust will not compile a data race, and no garbage collector pauses them.',
  ],
  ['One native binary', 'Compiled to machine code: one app for Apple Silicon Macs and one for x64 Windows.'],
]
const MARQUEE_ITEMS = ['Rust', 'GPUI 0.3', 'quinn (QUIC)', 'rustls TLS 1.3']

function Stack({ title, layers, strong = false }) {
  return (
    <div className={`stack${strong ? ' stack--tenkai' : ''}`}>
      <p className="stack-title">{title}</p>
      {layers.map(([label, kind]) => (
        <div key={label} className={`stack-layer stack-layer--${kind}`}>
          {label}
        </div>
      ))}
    </div>
  )
}

function MarqueeUnit() {
  return (
    <div className="marquee-unit">
      {MARQUEE_ITEMS.map((text) => (
        <span className="marquee-piece" key={text}>
          <span className="marquee-item" style={{ '--chars': text.length }}>
            {text}
          </span>
          <span className="marquee-dot-box" aria-hidden="true">
            <span className="marquee-dot" />
          </span>
        </span>
      ))}
    </div>
  )
}

function Marquee() {
  const [userPaused, setUserPaused] = useState(false)
  const [inView, setInView] = useState(true)
  const [tabHidden, setTabHidden] = useState(false)
  const stripRef = useRef(null)

  useEffect(() => {
    const stop = observeVisibility(stripRef.current, (entry) => {
      setInView(entry.isIntersecting && visibleFraction(entry) > 0)
    })
    const onVisibility = () => setTabHidden(document.hidden)
    onVisibility()
    document.addEventListener('visibilitychange', onVisibility)
    return () => {
      stop()
      document.removeEventListener('visibilitychange', onVisibility)
    }
  }, [])

  const paused = userPaused || !inView || tabHidden

  return (
    <div className="marquee-row">
      <div
        ref={stripRef}
        className={`tech-marquee${paused ? ' is-paused' : ''}`}
        role="group"
        aria-label="Technology stack: Rust, GPUI 0.3, quinn (QUIC), rustls TLS 1.3"
        tabIndex={0}
      >
        <div className="marquee-track" aria-hidden="true">
          <MarqueeUnit />
          <MarqueeUnit />
          <MarqueeUnit />
        </div>
      </div>
      <button
        type="button"
        className="pause-btn marquee-pause"
        aria-label={userPaused ? 'Play animation' : 'Pause animation'}
        onClick={() => setUserPaused((p) => !p)}
      >
        <span className="pause-disc">
          <PauseIcon playing={!userPaused} />
        </span>
      </button>
    </div>
  )
}

function StaticStrip({ phone }) {
  if (phone) {
    return (
      <div className="tech-strip tech-strip--phone">
        <span>Rust  ·  GPUI 0.3</span>
        <span>quinn (QUIC)  ·  rustls TLS 1.3</span>
      </div>
    )
  }
  return (
    <div className="tech-strip tech-strip--static">
      <span>Rust  ·  GPUI 0.3  ·  quinn (QUIC)  ·  rustls TLS 1.3</span>
    </div>
  )
}

export default function Rust() {
  const reduced = useReducedMotion()
  const phone = useMediaQuery('(max-width: 760px)')

  return (
    <section className="sec rust-sec" id="speed" aria-labelledby="rust-title">
      <div className="container">
        <div className="rust-head">
          <div className="rust-copy">
            <h2 id="rust-title" className="h-rust balance">
              Pure Rust. No browser inside.
            </h2>
            <p className="rust-lead">
              Tenkai is a native app built on GPUI, the framework behind Zed. No WebView, no Node, no npm.
            </p>
          </div>
          <div className="rust-stacks">
            {!phone && <Stack title="A typical web-based desktop app" layers={WEB_STACK} />}
            <Stack title="Tenkai" layers={RUST_STACK} strong />
          </div>
        </div>

        <RevealGroup className="rust-points">
          {SPEED.map(([title, body], i) => (
            <div className="rust-point reveal-item" key={title} style={{ '--reveal-delay': `${revealDelay(i)}ms` }}>
              <div className="rust-rule" />
              <h3>{title}</h3>
              <p>{body}</p>
            </div>
          ))}
        </RevealGroup>

        {phone || reduced ? <StaticStrip phone={phone} /> : <Marquee />}
      </div>
    </section>
  )
}
