import { useEffect, useRef, useState } from 'react'
import { Icon } from './icons.jsx'
import { RevealGroup } from './Reveal.jsx'
import { useReducedMotion } from '../lib/hooks.js'
import { observeVisibility, visibleFraction } from '../lib/observe.js'
import { PAIR_CODE, reelStrip, revealDelay } from '../lib/motion.js'

const SECURITY = [
  ['QUIC over TLS 1.3', 'Every link is encrypted and pinned to each device’s certificate fingerprint.'],
  ['No account, no cloud', 'Nothing to sign up for. Your computers talk to each other over your local network.'],
  ['Paired computers only', 'A computer can use nothing until you have compared the code and accepted it.'],
]

function PairCode() {
  return (
    <>
      <span className="sr-only">482 913</span>
      <span className="pair-code" aria-hidden="true">
        {PAIR_CODE.split('').map((digit, i) => (
          <span className="reel-slot" key={i} style={{ '--i': i, marginLeft: i === 3 ? '0.18em' : undefined }}>
            <span className="reel">
              {reelStrip(digit).map((char, row) => (
                <span className="reel-char" key={row}>
                  {char}
                </span>
              ))}
            </span>
          </span>
        ))}
      </span>
    </>
  )
}

function PairArt() {
  const reduced = useReducedMotion()
  const [phase, setPhase] = useState(reduced ? 'done' : 'idle')
  const wrapperRef = useRef(null)
  const phaseRef = useRef(reduced ? 'done' : 'idle')

  useEffect(() => {
    if (reduced) {
      phaseRef.current = 'done'
      setPhase('done')
      return
    }
    let timer = 0
    const set = (next) => {
      phaseRef.current = next
      setPhase(next)
    }
    const stop = observeVisibility(wrapperRef.current, (entry) => {
      if (visibleFraction(entry) >= 0.5 && phaseRef.current === 'idle') {
        set('playing')
        timer = window.setTimeout(() => set('done'), 1450)
      } else if (!entry.isIntersecting && phaseRef.current === 'playing') {
        window.clearTimeout(timer)
        set('done')
      }
    })
    return () => {
      stop()
      window.clearTimeout(timer)
    }
  }, [reduced])

  return (
    <div className={`pair-art is-${phase}`} ref={wrapperRef}>
      <div className="pair-cards">
        <div className="pair-card">
          <p className="pair-name">MacBook</p>
          <PairCode />
          <p className="pair-status pair-ready">Waiting for the other side</p>
        </div>
        <div className="pair-connector" aria-hidden="true">
          <span className="pair-lock">
            <Icon name="lock" color="#1B2236" size={22} sw={2.2} />
          </span>
        </div>
        <div className="pair-card">
          <p className="pair-name">Desktop PC</p>
          <PairCode />
          <div className="pair-actions pair-ready" aria-hidden="true">
            <span className="pair-button">Pair</span>
            <span className="pair-notnow">Not now</span>
          </div>
        </div>
      </div>
      <p className="pair-caption">Both screens show the same 6-digit code.</p>
    </div>
  )
}

export default function Security() {
  return (
    <section className="sec security-sec" id="security" aria-labelledby="security-title">
      <div className="container">
        <div className="security-head">
          <div className="security-copy">
            <h2 id="security-title" className="h-section balance">
              Paired locally, never through a server.
            </h2>
            <p className="lead">
              Start pairing on one computer, check that the other shows the same code, and accept it there.
            </p>
          </div>
          <PairArt />
        </div>
        <RevealGroup className="security-facts">
          {SECURITY.map(([title, body], i) => (
            <div className="fact reveal-item" key={title} style={{ '--reveal-delay': `${revealDelay(i)}ms` }}>
              <div className="fact-rule" />
              <h3>{title}</h3>
              <p>{body}</p>
            </div>
          ))}
        </RevealGroup>
      </div>
    </section>
  )
}
