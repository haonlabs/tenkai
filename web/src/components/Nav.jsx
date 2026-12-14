import { useCallback, useEffect, useRef, useState } from 'react'
import { Icon, Wordmark } from './icons.jsx'
import { useMediaQuery } from '../lib/hooks.js'

export const NAV_ITEMS = [
  { id: 'features', label: 'Features' },
  { id: 'speed', label: 'Speed' },
  { id: 'security', label: 'Security' },
  { id: 'download', label: 'Download' },
]

const SECTION_IDS = NAV_ITEMS.map((n) => n.id)
const MARKER_BASE = 100

export default function Nav() {
  const isMobile = useMediaQuery('(max-width: 760px)')
  const [scrolled, setScrolled] = useState(false)
  const [active, setActive] = useState(null)
  const [open, setOpen] = useState(false)
  const toggleRef = useRef(null)
  const menuRef = useRef(null)
  const linksRef = useRef(null)
  const linkRefs = useRef({})
  const markerRef = useRef(null)
  const markerPos = useRef({ x: 0, scale: 1 })

  useEffect(() => {
    let ticking = false
    const update = () => {
      ticking = false
      setScrolled(window.scrollY > 8)
      const vh = window.innerHeight
      let current = null
      for (const id of SECTION_IDS) {
        const el = document.getElementById(id)
        if (el && el.getBoundingClientRect().top <= vh * 0.4) current = id
      }
      setActive((prev) => (prev === current ? prev : current))
    }
    const onScroll = () => {
      if (!ticking) {
        ticking = true
        requestAnimationFrame(update)
      }
    }
    update()
    window.addEventListener('scroll', onScroll, { passive: true })
    window.addEventListener('resize', onScroll)
    return () => {
      window.removeEventListener('scroll', onScroll)
      window.removeEventListener('resize', onScroll)
    }
  }, [])

  const placeMarker = useCallback(() => {
    const marker = markerRef.current
    if (!marker) return
    if (!active) {
      marker.classList.remove('is-visible')
      return
    }
    const link = linkRefs.current[active]
    if (!link) return
    const x = link.offsetLeft
    const scale = link.offsetWidth / MARKER_BASE
    markerPos.current = { x, scale }
    marker.style.transform = `translateX(${x}px) scaleX(${scale})`
    marker.classList.add('is-visible')
  }, [active])

  useEffect(() => {
    placeMarker()
    window.addEventListener('resize', placeMarker)
    return () => window.removeEventListener('resize', placeMarker)
  }, [placeMarker, isMobile])

  useEffect(() => {
    if (!isMobile && open) setOpen(false)
  }, [isMobile, open])

  const closeMenu = useCallback((restoreFocus = true) => {
    setOpen(false)
    if (restoreFocus) toggleRef.current?.focus()
  }, [])

  useEffect(() => {
    if (!open) return
    const previousOverflow = document.body.style.overflow
    document.body.style.overflow = 'hidden'
    const first = menuRef.current?.querySelector('a[href]')
    const focusTimer = requestAnimationFrame(() => first?.focus())

    const onKeyDown = (event) => {
      if (event.key === 'Escape') {
        event.preventDefault()
        closeMenu(true)
        return
      }
      if (event.key !== 'Tab') return
      const focusables = [toggleRef.current, ...(menuRef.current?.querySelectorAll('a[href], button') ?? [])].filter(
        (el) => el && el.offsetParent !== null,
      )
      if (!focusables.length) return
      const firstEl = focusables[0]
      const lastEl = focusables[focusables.length - 1]
      const current = document.activeElement
      if (!focusables.includes(current)) {
        event.preventDefault()
        firstEl.focus()
      } else if (event.shiftKey && current === firstEl) {
        event.preventDefault()
        lastEl.focus()
      } else if (!event.shiftKey && current === lastEl) {
        event.preventDefault()
        firstEl.focus()
      }
    }
    document.addEventListener('keydown', onKeyDown)
    return () => {
      cancelAnimationFrame(focusTimer)
      document.removeEventListener('keydown', onKeyDown)
      document.body.style.overflow = previousOverflow
    }
  }, [open, closeMenu])

  return (
    <header className={`site-header${scrolled ? ' is-scrolled' : ''}${open ? ' is-menu-open' : ''}`}>
      <div className="nav-backdrop" aria-hidden="true" />
      <nav className="nav container" aria-label="Primary">
        <a className="wordmark-link" href="#top" aria-label="Tenkai home">
          <Wordmark size={isMobile ? 26 : 30} />
        </a>

        {!isMobile && (
          <div className="nav-links" ref={linksRef}>
            {NAV_ITEMS.map((item) => (
              <a
                key={item.id}
                ref={(el) => {
                  linkRefs.current[item.id] = el
                }}
                href={`#${item.id}`}
                className={`nav-link${active === item.id ? ' is-active' : ''}`}
                aria-current={active === item.id ? 'true' : undefined}
              >
                {item.label}
              </a>
            ))}
            <span ref={markerRef} className="nav-marker" aria-hidden="true" />
          </div>
        )}

        {!isMobile && (
          <a className="btn btn-primary nav-download" href="#download">
            Download
          </a>
        )}

        {isMobile && (
          <button
            ref={toggleRef}
            type="button"
            className="menu-toggle"
            aria-expanded={open}
            aria-controls="mobile-menu"
            aria-label={open ? 'Close menu' : 'Open menu'}
            onClick={() => (open ? closeMenu(true) : setOpen(true))}
          >
            <Icon name={open ? 'close' : 'menu'} color="#ECEFF7" size={24} sw={2} />
          </button>
        )}
      </nav>

      {isMobile && (
        <div
          id="mobile-menu"
          ref={menuRef}
          className={`mobile-menu${open ? ' is-open' : ''}`}
          role="dialog"
          aria-modal="true"
          aria-label="Menu"
          aria-hidden={!open}
          inert={!open}
        >
          <div className="mobile-menu-inner">
            <ul className="mobile-links">
              {NAV_ITEMS.map((item) => (
                <li key={item.id}>
                  <a href={`#${item.id}`} onClick={() => closeMenu(true)}>
                    {item.label}
                  </a>
                </li>
              ))}
            </ul>
            <a className="btn btn-primary btn-wide" href="#download" onClick={() => closeMenu(true)}>
              Download
            </a>
          </div>
        </div>
      )}
    </header>
  )
}
