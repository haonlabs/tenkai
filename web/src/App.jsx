import Nav from './components/Nav.jsx'
import { Hero } from './components/Hero.jsx'
import Pointer from './components/Pointer.jsx'
import Clipboard from './components/Clip.jsx'
import Features from './components/Features.jsx'
import Rust from './components/Rust.jsx'
import Security from './components/Security.jsx'
import InstallVideo from './components/InstallVideo.jsx'
import Platforms from './components/Platforms.jsx'
import Footer from './components/Footer.jsx'

export default function App() {
  return (
    <>
      <a className="skip-link" href="#main">
        Skip to content
      </a>
      <Nav />
      <main id="main">
        <Hero />
        <Pointer />
        <Clipboard />
        <Features />
        <Rust />
        <Security />
        <InstallVideo />
        <Platforms />
      </main>
      <Footer />
    </>
  )
}
