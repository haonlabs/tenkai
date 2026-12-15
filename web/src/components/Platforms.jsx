import { Icon } from './icons.jsx'
import { RevealGroup } from './Reveal.jsx'
import { revealDelay } from '../lib/motion.js'
import { MACOS_DOWNLOAD_URL, WINDOWS_DOWNLOAD_URL } from '../lib/downloads.js'

const PLATFORMS = [
  {
    os: 'macOS',
    meta: 'Apple Silicon  ·  Disk image (.dmg)',
    label: 'Download for macOS',
    href: MACOS_DOWNLOAD_URL,
    note: 'The build is unsigned, so right-click the app and choose Open the first time. Then allow Accessibility.',
  },
  {
    os: 'Windows',
    meta: 'x64  ·  Installer (.exe)',
    label: 'Download for Windows',
    href: WINDOWS_DOWNLOAD_URL,
    note: 'The build is unsigned, so when SmartScreen appears, choose More info, then Run anyway.',
  },
]

export default function Platforms() {
  return (
    <section className="sec platforms-sec" id="download" aria-labelledby="platforms-title">
      <div className="container">
        <div className="platforms-head">
          <h2 id="platforms-title" className="h-section">
            One desk, both systems.
          </h2>
          <p className="lead">Install Tenkai on each computer, then pair them.</p>
        </div>
        <RevealGroup className="platform-cards">
          {PLATFORMS.map((p, i) => (
            <div className="platform-card reveal-item" key={p.os} style={{ '--reveal-delay': `${revealDelay(i)}ms` }}>
              <div className="platform-title">
                <h3>{p.os}</h3>
                <p>{p.meta}</p>
              </div>
              <a href={p.href} className="btn btn-primary btn-platform" rel="noopener noreferrer" download>
                <Icon name="download" color="#1B2236" size={20} sw={2.2} />
                <span>{p.label}</span>
              </a>
              <p className="platform-note">{p.note}</p>
            </div>
          ))}
        </RevealGroup>
      </div>
    </section>
  )
}
