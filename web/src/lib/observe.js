// One IntersectionObserver for the whole page. Every motion trigger shares it.
// The bottom margin trims 20% of the viewport, so an element enters this observer
// exactly when its top edge passes 80% of the viewport height (the reveal trigger).
// Callbacks compute their own fraction of the full viewport where the storyboard
// needs 50% / 25% visibility.

let observer = null
const callbacks = new Map()

const THRESHOLDS = [0]
for (let i = 1; i <= 20; i++) THRESHOLDS.push(i / 20)

export function visibleFraction(entry) {
  const rect = entry.boundingClientRect
  const vh = typeof window !== 'undefined' ? window.innerHeight : 0
  if (!rect.height) return 0
  const overlap = Math.max(0, Math.min(rect.bottom, vh) - Math.max(rect.top, 0))
  return overlap / rect.height
}

function getObserver() {
  if (observer || typeof IntersectionObserver === 'undefined') return observer
  observer = new IntersectionObserver(
    (entries) => {
      for (const entry of entries) {
        const cb = callbacks.get(entry.target)
        if (cb) cb(entry)
      }
    },
    { rootMargin: '0px 0px -20% 0px', threshold: THRESHOLDS },
  )
  return observer
}

export function observeVisibility(element, callback) {
  const io = getObserver()
  if (!io) {
    callback({
      isIntersecting: true,
      intersectionRatio: 1,
      boundingClientRect: element.getBoundingClientRect(),
    })
    return () => {}
  }
  callbacks.set(element, callback)
  io.observe(element)
  return () => {
    callbacks.delete(element)
    io.unobserve(element)
  }
}
