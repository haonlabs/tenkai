import { Bintik, Icon } from './icons.jsx'
import { RevealGroup } from './Reveal.jsx'
import { revealDelay } from '../lib/motion.js'

const FEATURES = [
  ['folder', 'Folder sharing', 'Share a folder and it opens as a drive on the other computer.'],
  ['speaker', 'Sound forwarding', 'Hear what the other computer plays through this one.'],
  ['bell', 'Notification mirroring', 'See the other computer’s notifications where you are working.'],
  ['mic', 'Microphone sharing', 'Use its mic in your call app. Needs BlackHole on macOS or VB-CABLE on Windows.'],
  ['terminal', 'Built-in terminal', 'Run commands on a paired computer, once that computer allows it.'],
  ['tray', 'Waits in the tray', 'Close the window and sharing keeps running in the background.'],
  ['update', 'Signed self-update', 'Downloads the signed update, verifies it, installs and relaunches.'],
]

export default function Features() {
  return (
    <section className="sec features-sec" aria-labelledby="features-title">
      <div className="container">
        <h2 id="features-title" className="h-section features-title">
          The rest of your desk comes along.
        </h2>
        <RevealGroup className="feature-list">
          {FEATURES.map(([icon, title, body], i) => (
            <div
              className="feature-item reveal-item"
              key={title}
              style={{ '--reveal-delay': `${revealDelay(i)}ms` }}
            >
              <div className="feature-rule" />
              <div className="feature-row">
                <span className="feature-icon">
                  <Icon name={icon} size={26} sw={1.8} />
                </span>
                <div className="feature-text">
                  <h3>{title}</h3>
                  <p>{body}</p>
                </div>
              </div>
            </div>
          ))}
          <div
            className="feature-note reveal-item"
            style={{ '--reveal-delay': `${revealDelay(FEATURES.length)}ms` }}
          >
            <div className="feature-rule" />
            <div className="feature-note-row">
              <Bintik size={64} />
              <p>Sharing only happens between computers you have paired.</p>
            </div>
          </div>
        </RevealGroup>
      </div>
    </section>
  )
}
