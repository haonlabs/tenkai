import { useLayoutEffect, useRef, useState } from 'react'
import { observeVisibility } from '../lib/observe.js'

export function RevealGroup({ as: Tag = 'div', className = '', children, ...rest }) {
  const ref = useRef(null)
  const [state, setState] = useState('ready')

  useLayoutEffect(() => {
    const el = ref.current
    if (!el) return
    const rect = el.getBoundingClientRect()
    if (rect.top < window.innerHeight * 0.8) {
      setState('shown')
      return
    }
    setState('armed')
    const stop = observeVisibility(el, (entry) => {
      if (entry.isIntersecting && entry.boundingClientRect.top < window.innerHeight * 0.8) {
        setState('shown')
        stop()
      }
    })
    return stop
  }, [])

  return (
    <Tag ref={ref} className={`reveal-group ${className}`} data-reveal={state} {...rest}>
      {children}
    </Tag>
  )
}
