// Modified for Tenkai (2026): rebrand from LOKA. Original: LOKA by Aufa Nirsad.
import { useId } from "react";

/**
 * Tenkai's device mark: a quiet screen with a warm light rising over one edge — half inside,
 * half spilling past the bezel. Same idea as the app icon, so a device in a list and the app in
 * the Dock read as the same family. The old mascot's moods become one status dot plus a
 * one-word title, because expression is not a label:
 *   idle      edge light soft, dot dim
 *   waiting   halo pulses on the dot (a pairing request is out)
 *   happy     edge light full, dot solid (paired)
 *   sad       edge light almost out, dot grey (declined / offline)
 *   searching rings radiate from the light (listening on the network)
 *
 * Kept API: seed, size, mood, look, label — the nine call sites stay untouched.
 * `look` lights the matching screen edge (right by default) so two marks can face each other.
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

/** how strongly the edge light burns in each mood */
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
}: {
  seed: string;
  size?: number;
  mood?: Mood;
  /** fixed gaze, overriding the pointer; "right" mirrors Oka so two of them can face each other */
  look?: "left" | "right";
  /** accessible name; omit when a visible name sits next to the mascot */
  label?: string;
}) {
  const id = useId();
  // the seed still matters: it gives every device its own breathing phase
  let h = 0;
  for (const c of seed) h = (h * 31 + c.charCodeAt(0)) >>> 0;
  const glowDelay = `-${((h % 4400) / 1000).toFixed(2)}s`;
  const light = LIGHT[mood];
  const offline = mood === "sad";
  const accent = offline ? "var(--tk-faint)" : "var(--tk-accent)";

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
          style={mood === "searching" ? { animationDelay: glowDelay } : { opacity: 0.35 + light * 0.55 }}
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
    </span>
  );
}
