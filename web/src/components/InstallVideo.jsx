import { useRef, useState } from 'react'
import installVideo from '../assets/install.mp4'
import installPoster from '../assets/install-poster.jpg'

export default function InstallVideo() {
  const videoRef = useRef(null)
  const [playing, setPlaying] = useState(false)

  return (
    <section className="sec install-sec" id="install" aria-labelledby="install-title">
      <div className="container">
        <div className="install-head">
          <h2 id="install-title" className="h-section">Watch the install</h2>
          <p className="lead">See paired devices, pointer controls, and clipboard sharing settings.</p>
        </div>
        <div className="install-card">
          <div className={`install-frame${playing ? ' is-playing' : ''}`}>
            <video
              ref={videoRef}
              className="install-video"
              src={installVideo}
              poster={installPoster}
              preload="none"
              controls
              playsInline
              aria-label="Tenkai install walkthrough"
              onPlay={() => setPlaying(true)}
              onPause={() => setPlaying(false)}
              onEnded={() => setPlaying(false)}
            />
            {!playing && (
              <button
                className="install-play"
                type="button"
                aria-label="Play the Tenkai install walkthrough"
                onClick={() => {
                  const video = videoRef.current
                  if (!video) return
                  video.focus()
                  video.play()
                }}
              >
                <svg viewBox="0 0 24 24" aria-hidden="true">
                  <path d="M8 5.8v12.4L18 12 8 5.8Z" />
                </svg>
              </button>
            )}
            <span className="install-duration" aria-label="Duration 2 minutes 15 seconds">2:15</span>
          </div>
        </div>
      </div>
    </section>
  )
}
