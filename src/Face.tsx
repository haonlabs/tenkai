// Modified for Tenkai (2026): rebrand from LOKA. Original: LOKA by Aufa Nirsad.
import { useId } from "react";

/**
 * Two marks, one API.
 *
 * On this computer (`self`), the Lingkar rings from the app icon: the dot at the centre is this
 * computer, the solid ring is its reach, the broken ring is the boundary, and the dot past the
 * boundary is the cursor that crossed over.
 *
 * On any other device (nearby, paired, remote), the Cakrawala device mark: a quiet screen with a
 * warm light rising over one edge — half inside, half spilling past the bezel.
 *
 * The old mascot's moods become one status dot plus a one-word title, because expression is not a
 * label:
 *   idle      edge light soft / boundary open, cursor dot dim
 *   waiting   halo pulses on the dot (a pairing request is out)
 *   happy     edge light full / boundary closes, dot solid (paired)
 *   sad       edge light almost out / everything in --tk-faint, faded (declined / offline)
 *   searching rings radiate (listening on the network)
 *
 * Kept API: seed, size, mood, look, label — plus `self`, defaulted off so callers that omit it keep
 * the device mark. `look` mirrors the mark so two of them can face each other.
 */
export type Mood = "idle" | "waiting" | "happy" | "sad" | "searching";

/** one word per mood: the status label the mascot's face used to carry */
const STATUS: Record<Mood, string> = {
  idle: "ready",
  waiting: "waiting",
  happy: "paired",
  sad: "offline",
  searching: "searching",
};

/** how strongly this computer's cursor dot burns in each mood */
const DOT: Record<Mood, number> = {
  idle: 0.55,
  waiting: 0.8,
  happy: 1,
  sad: 0.5,
  searching: 0.8,
};

/** how strongly the other device's edge light burns in each mood */
const LIGHT: Record<Mood, number> = {
  idle: 0.55,
  waiting: 0.6,
  happy: 1,
  sad: 0.14,
  searching: 0.8,
};

export function Face({
  seed,
  size = 64,
  mood = "idle",
  look,
  label,
  self = false,
}: {
  seed: string;
  size?: number;
  mood?: Mood;
  /** fixed gaze, overriding the pointer; "right" mirrors the mark so two of them can face each other */
  look?: "left" | "right";
  /** accessible name; omit when a visible name sits next to the mark */
  label?: string;
  /** true for this computer (the Lingkar rings); false, the default, for any other device (the device mark) */
  self?: boolean;
}) {
  const id = useId();
  // the seed still matters: it gives every device its own breathing phase
  let h = 0;
  for (const c of seed) h = (h * 31 + c.charCodeAt(0)) >>> 0;
  const phase = `-${((h % 4400) / 1000).toFixed(2)}s`;
  const offline = mood === "sad";
  const accent = offline ? "var(--tk-faint)" : "var(--tk-accent)";
  // paired closes the boundary: the same "complete ring" the tray shows while crossing
  const closed = mood === "happy";
  const light = LIGHT[mood];

  return (
    <span
      role={label ? "img" : undefined}
      aria-label={label}
      aria-hidden={label ? undefined : true}
      title={label ? undefined : STATUS[mood]}
      data-mood={mood}
      className="relative inline-block shrink-0"
      style={{ width: size, height: size }}
    >
      {self ? (
        // this computer: the Lingkar rings from the app icon
        <svg
          viewBox="0 0 100 100"
          className="relative block h-full w-full"
          style={{ transform: look === "left" ? "scaleX(-1)" : undefined, opacity: offline ? 0.75 : 1 }}
        >
          {/* searching: rings spread out from this computer, phased per device */}
          {mood === "searching" &&
            [0, 1].map((i) => (
              <circle
                key={i}
                cx="40"
                cy="60"
                r="29"
                fill="none"
                stroke={accent}
                strokeWidth="1.8"
                className="mark-pulse"
                style={{ animationDelay: i === 0 ? phase : `${i * 1.4}s` }}
              />
            ))}

          {/* this computer */}
          <circle cx="40" cy="60" r="7.2" fill={accent} />
          {/* its reach */}
          <circle cx="40" cy="60" r="17" fill="none" stroke={accent} strokeWidth="6" />
          {/* the boundary: broken where the cursor leaves, whole once paired */}
          <circle
            cx="40"
            cy="60"
            r="31"
            fill="none"
            stroke={accent}
            strokeWidth="4.6"
            strokeOpacity="0.72"
            {...(closed ? {} : { strokeDasharray: "156 39", transform: "rotate(-8 40 60)" })}
          />

          {/* the cursor, out past the boundary — the old moods live in this dot */}
          <circle cx="70" cy="31" r="5.6" fill={accent} fillOpacity={DOT[mood]} />
          {mood === "waiting" && (
            <circle
              cx="70"
              cy="31"
              r="5.6"
              fill="none"
              stroke={accent}
              strokeWidth="2"
              className="mark-pulse"
            />
          )}
        </svg>
      ) : (
        // any other device: a screen with a warm light rising over one edge
        <>
          {mood === "searching" &&
            [0, 1].map((i) => (
              <span
                key={i}
                className="pointer-events-none absolute left-[70%] top-[46%] h-[46%] w-[46%] -translate-x-1/2 -translate-y-1/2 rounded-full"
                style={{ border: `1.5px solid ${accent}`, animation: `ripple 3.2s ${i * 1.6}s ease-out infinite` }}
              />
            ))}
          <svg
            viewBox="0 0 100 100"
            className="relative block h-full w-full"
            style={{ transform: look === "left" ? "scaleX(-1)" : undefined }}
          >
            <defs>
              <radialGradient id={id}>
                <stop offset="0" stopColor={accent} stopOpacity={0.5} />
                <stop offset="0.55" stopColor={accent} stopOpacity={0.14} />
                <stop offset="1" stopColor={accent} stopOpacity="0" />
              </radialGradient>
            </defs>

            {/* light spilling past the bezel */}
            <circle
              cx="70"
              cy="46"
              r="34"
              fill={`url(#${id})`}
              className={mood === "searching" ? "mark-breathe" : undefined}
              style={mood === "searching" ? { animationDelay: phase } : { opacity: 0.35 + light * 0.55 }}
            />

            {/* the screen itself, and its stand */}
            <rect
              x="10"
              y="26"
              width="60"
              height="40"
              rx="9"
              fill="currentColor"
              fillOpacity="0.04"
              stroke="currentColor"
              strokeOpacity="0.28"
              strokeWidth="2.4"
            />
            <path d="M31 81h18" stroke="currentColor" strokeOpacity="0.28" strokeWidth="2.4" strokeLinecap="round" />

            {/* the light: half in, half out */}
            <circle cx="70" cy="46" r="13" fill={accent} fillOpacity={offline ? 0.45 : 0.65 + light * 0.35} />
            <path d="M70 34.5v23" stroke="#fff8e8" strokeWidth="2.6" strokeLinecap="round" strokeOpacity={offline ? 0.5 : 0.9} />

            {/* the old moods, as a dot: pulsing = waiting, solid = paired, grey = offline */}
            <circle cx="84" cy="19" r="6" fill={accent} fillOpacity={offline ? 0.65 : mood === "idle" ? 0.5 : 1} />
            {mood === "waiting" && (
              <circle
                cx="84"
                cy="19"
                r="6"
                fill="none"
                stroke={accent}
                strokeWidth="2"
                className="mark-pulse"
              />
            )}
          </svg>
        </>
      )}
    </span>
  );
}
