import { Wordmark } from './icons.jsx'

export default function Footer() {
  return (
    <footer className="site-footer">
      <div className="container footer-inner">
        <div className="footer-brand">
          <Wordmark size={28} />
          <p>One mouse and keyboard for every computer on your desk.</p>
        </div>
        <div className="footer-legal">
          <p>Apache License 2.0</p>
          <p>Inspired by LOKA by Aufa Nirsad</p>
        </div>
      </div>
    </footer>
  )
}
