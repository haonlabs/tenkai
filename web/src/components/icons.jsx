import { useId } from 'react'

export function Mark({ size = 36 }) {
  const id = useId().replace(/:/g, '')
  return (
    <svg className="mark" width={size} height={size} viewBox="0 0 64 64" aria-hidden="true" focusable="false">
      <defs>
        <linearGradient id={id} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="#141A2B" />
          <stop offset="1" stopColor="#0A0D17" />
        </linearGradient>
      </defs>
      <rect x="0.75" y="0.75" width="62.5" height="62.5" rx="13.5" fill={`url(#${id})`} stroke="rgba(255,255,255,0.16)" strokeWidth="1.5" />
      <path d="M29.5 17 A21 21 0 1 0 47 36" fill="none" stroke="#C68A2F" strokeWidth="3.6" strokeLinecap="round" />
      <circle cx="26" cy="38" r="11.5" fill="none" stroke="#FFB23E" strokeWidth="5" />
      <circle cx="26" cy="38" r="4" fill="#FFB23E" />
      <circle cx="45.25" cy="19.25" r="3.75" fill="#FFB23E" />
    </svg>
  )
}

export function Wordmark({ size = 30 }) {
  return (
    <span className="wordmark" style={{ '--wordmark-size': `${size}px` }}>
      <Mark size={size + 6} />
      <span className="wordmark-text">Tenkai</span>
    </span>
  )
}

const ICONS = {
  laptop:
    'M20 16V7a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v9m16 0H4m16 0 1.28 2.55a1 1 0 0 1-.9 1.45H3.62a1 1 0 0 1-.9-1.45L4 16',
  folder:
    'M4 20h16a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.93a2 2 0 0 1-1.66-.9l-.82-1.2A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13c0 1.1.9 2 2 2z',
  speaker:
    'M11 5 6 9H2v6h4l5 4V5z M15.54 8.46a5 5 0 0 1 0 7.07 M19.07 4.93a10 10 0 0 1 0 14.14',
  bell: 'M6 8a6 6 0 0 1 12 0c0 7 3 9 3 9H3s3-2 3-9 M10.3 21a1.94 1.94 0 0 0 3.4 0',
  mic: 'M12 2a3 3 0 0 0-3 3v7a3 3 0 0 0 6 0V5a3 3 0 0 0-3-3z M19 10v2a7 7 0 0 1-14 0v-2 M12 19v3',
  terminal: 'M4 17l6-6-6-6 M12 19h8',
  tray: 'M3 5h18v14H3z M3 15h18 M16 17h2',
  update: 'M21 12a9 9 0 1 1-3-6.7L21 8 M21 3v5h-5',
  lock: 'M5 11h14a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-7a2 2 0 0 1 2-2z M7 11V7a5 5 0 0 1 10 0v4',
  download: 'M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4 M7 10l5 5 5-5 M12 15V3',
  file: 'M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z M14 2v6h6',
  menu: 'M3 6h18 M3 12h18 M3 18h18',
  close: 'M6 6l12 12 M18 6L6 18',
}

export function Icon({ name, color = '#FFB23E', size = 24, sw = 1.8, className }) {
  return (
    <svg
      className={className}
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke={color}
      strokeWidth={sw}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      focusable="false"
    >
      <path d={ICONS[name]} />
    </svg>
  )
}

export function ICON_PATHS() {
  return ICONS
}

export function PauseIcon({ playing, color = '#ECEFF7' }) {
  return (
    <svg width="14" height="14" viewBox="0 0 24 24" aria-hidden="true" focusable="false">
      {playing ? (
        <path d="M8 5v14 M16 5v14" fill="none" stroke={color} strokeWidth="2.2" strokeLinecap="round" />
      ) : (
        <path d="M8 5l11 7-11 7z" fill={color} />
      )}
    </svg>
  )
}

export function Bintik({ size = 64 }) {
  return (
    <svg width={size} height={size} viewBox="0 0 64 64" aria-hidden="true" focusable="false">
      <circle cx="51" cy="13" r="6" fill="#FFB23E" stroke="#0B0F1A" strokeWidth="2.6" />
      <circle cx="30" cy="37" r="17" fill="#FFB23E" stroke="#0B0F1A" strokeWidth="3" />
      <circle cx="24" cy="34" r="2.8" fill="#1B2236" />
      <circle cx="36" cy="34" r="2.8" fill="#1B2236" />
      <path d="M27 44 Q30 46.6 33 44" fill="none" stroke="#1B2236" strokeWidth="2.6" strokeLinecap="round" />
    </svg>
  )
}

export function CursorShape({ x = 0, y = 0, scale = 1.6, opacity = 1 }) {
  return (
    <g
      transform={`translate(${x} ${y}) scale(${scale})`}
      opacity={opacity}
      style={{ filter: 'drop-shadow(0 3px 8px rgba(0,0,0,0.45))' }}
    >
      <path
        d="M0 0 L0 17 L4.6 12.9 L7.6 19.6 L11 18.1 L8 11.6 L14 11.4 Z"
        fill="#FFFFFF"
        stroke="#1B2236"
        strokeWidth="1.6"
        strokeLinejoin="round"
        vectorEffect="non-scaling-stroke"
      />
    </g>
  )
}

export function Keycap({ label, x = 0, y = 0 }) {
  const w = 10 + label.length * 7.2 + 10
  return (
    <g transform={`translate(${x} ${y})`}>
      <rect width={w} height="28" rx="8" fill="#191F30" stroke="rgba(255,255,255,0.16)" />
      <text x={w / 2} y="18.5" textAnchor="middle" className="art-sans" fontSize="14" fontWeight="500" fill="#ECEFF7">
        {label}
      </text>
    </g>
  )
}

export function WindowChrome({ w, title }) {
  return (
    <>
      <circle cx="16" cy="16" r="4" fill="#3A4257" />
      <circle cx="30" cy="16" r="4" fill="#3A4257" />
      <circle cx="44" cy="16" r="4" fill="#3A4257" />
      <text x="60" y="20" className="art-sans" fontSize="12" fontWeight="500" fill="#838CA2">
        {title}
      </text>
      <line x1="0" y1="31.5" x2={w} y2="31.5" stroke="rgba(255,255,255,0.08)" />
    </>
  )
}
