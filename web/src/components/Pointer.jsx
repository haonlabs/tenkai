import { CursorShape } from './icons.jsx'
import { useMediaQuery } from '../lib/hooks.js'

const GLOW = { filter: 'drop-shadow(0 0 10px rgba(255,178,62,0.7))' }

function HomeKeys() {
  return (
    <div className="home-keys" aria-label="Ctrl plus Alt plus Esc, or Ctrl twice">
      <span className="keycap" aria-hidden="true">Ctrl</span>
      <span className="keycap" aria-hidden="true">Alt</span>
      <span className="keycap" aria-hidden="true">Esc</span>
      <span className="keys-or" aria-hidden="true">or</span>
      <span className="keycap" aria-hidden="true">Ctrl</span>
      <span className="keycap" aria-hidden="true">Ctrl</span>
    </div>
  )
}

function PortalMap() {
  return (
    <svg
      className="portal-svg"
      viewBox="0 0 640 446"
      role="img"
      aria-label="Diagram: a laptop on the shelf, this computer and a desktop PC. Amber portals sit on the edges between the screens. Push into the lit stretch to cross; push past the far side to come back."
    >
      <rect x="40" y="196" width="300" height="196" rx="14" fill="#111624" stroke="rgba(255,255,255,0.16)" />
      <text x="190" y="286" textAnchor="middle" className="art-sans" fontSize="16" fontWeight="600" fill="#ECEFF7">This computer</text>
      <text x="190" y="309" textAnchor="middle" className="art-sans" fontSize="13" fill="#838CA2">macOS</text>

      <rect x="382" y="196" width="236" height="196" rx="14" fill="#111624" stroke="rgba(255,255,255,0.16)" />
      <text x="500" y="286" textAnchor="middle" className="art-sans" fontSize="16" fontWeight="600" fill="#ECEFF7">Desktop PC</text>
      <text x="500" y="309" textAnchor="middle" className="art-sans" fontSize="13" fill="#838CA2">Windows</text>

      <rect x="78" y="32" width="224" height="128" rx="14" fill="#111624" stroke="rgba(255,255,255,0.16)" />
      <text x="190" y="90" textAnchor="middle" className="art-sans" fontSize="16" fontWeight="600" fill="#ECEFF7">Laptop</text>
      <text x="190" y="113" textAnchor="middle" className="art-sans" fontSize="13" fill="#838CA2">on the shelf</text>

      <rect x="334" y="238" width="6" height="112" rx="3" fill="#FFB23E" style={GLOW} />
      <rect x="382" y="238" width="6" height="112" rx="3" fill="#FFB23E" style={GLOW} />
      <rect x="130" y="196" width="120" height="6" rx="3" fill="#FFB23E" style={GLOW} />
      <rect x="130" y="154" width="120" height="6" rx="3" fill="#FFB23E" style={GLOW} />

      <path d="M250 344 C300 344 330 300 420 300" fill="none" stroke="#FFB23E" strokeWidth="2" strokeLinecap="round" strokeDasharray="4 7" />
      <CursorShape x={420} y={296} scale={1.7} />

      <text x="40" y="434" className="art-sans" fontSize="14" fill="#B0B8CB">Push into the lit stretch to cross.</text>
      <text x="340" y="434" className="art-sans" fontSize="14" fill="#B0B8CB">Push past the far side to come back.</text>
    </svg>
  )
}

function PortalCard() {
  return (
    <svg
      className="portal-svg portal-svg--card"
      viewBox="0 0 342 164"
      role="img"
      aria-label="Diagram: this computer on the left and a desktop PC on the right, with the amber portal on the shared edge and the cursor crossing it."
    >
      <rect x="0" y="0" width="166" height="164" rx="14" fill="#111624" stroke="rgba(255,255,255,0.16)" />
      <text x="83" y="84" textAnchor="middle" className="art-sans" fontSize="14" fontWeight="600" fill="#ECEFF7">This computer</text>
      <rect x="202" y="0" width="140" height="164" rx="14" fill="#111624" stroke="rgba(255,255,255,0.16)" />
      <text x="272" y="84" textAnchor="middle" className="art-sans" fontSize="14" fontWeight="600" fill="#ECEFF7">Desktop PC</text>
      <rect x="160" y="36" width="6" height="92" rx="3" fill="#FFB23E" style={GLOW} />
      <rect x="202" y="36" width="6" height="92" rx="3" fill="#FFB23E" style={GLOW} />
      <path d="M84 126 C130 126 150 100 224 100" fill="none" stroke="#FFB23E" strokeWidth="2" strokeLinecap="round" strokeDasharray="4 7" />
      <CursorShape x={224} y={96} scale={1.5} />
    </svg>
  )
}

export default function Pointer() {
  const phone = useMediaQuery('(max-width: 760px)')

  if (phone) {
    return (
      <section className="sec pointer-sec pointer-sec--phone" id="features" aria-labelledby="pointer-title">
        <div className="container">
          <div className="pointer-phone">
            <h2 id="pointer-title" className="h-section balance">
              The cursor crosses.
              <br />
              The keyboard follows.
            </h2>
            <p className="lead body-17">
              Move to the edge of a screen and carry on to the next computer, in any direction. Typing lands wherever the cursor is.
            </p>
            <PortalCard />
            <div className="point">
              <h3>Bezel Portal</h3>
              <p>Choose the stretch of edge that faces the other computer. Push into it to cross, push past the far side to come back.</p>
            </div>
            <div className="point">
              <h3>Always a way home</h3>
              <p>Press Ctrl+Alt+Esc, or tap Ctrl twice.</p>
              <HomeKeys />
            </div>
          </div>
        </div>
      </section>
    )
  }

  return (
    <section className="sec pointer-sec" id="features" aria-labelledby="pointer-title">
      <div className="container">
        <div className="pointer-grid">
          <div className="pointer-copy">
            <h2 id="pointer-title" className="h-section">
              The cursor crosses.
              <br />
              The keyboard follows.
            </h2>
            <p className="lead">
              Move to the edge of a screen and carry on to the next computer, in any direction. Typing lands wherever the cursor is.
            </p>
            <div className="point">
              <h3>Bezel Portal</h3>
              <p>Choose the stretch of screen edge that faces the other computer. Only that stretch lets the cursor through.</p>
            </div>
            <div className="point">
              <h3>Always a way home</h3>
              <p>Press Ctrl+Alt+Esc, or tap Ctrl twice, and the cursor comes back.</p>
              <HomeKeys />
            </div>
          </div>
          <div className="pointer-art">
            <PortalMap />
          </div>
        </div>
      </div>
    </section>
  )
}
