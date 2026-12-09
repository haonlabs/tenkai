// Modified for Tenkai (2026): rebrand from LOKA. Original: LOKA by Aufa Nirsad.

/**
 * Tenkai's device mark: the Lingkar rings from the app icon — this computer is the dot at the
 * centre, the solid ring is its reach, the broken ring is the boundary, and the dot past the
 * boundary is the cursor that crossed over. Same shapes and amber tokens as the app icon, so a
 * device in a list and the app in the Dock read as one family. The old mascot's moods become one
 * status dot plus a one-word title, because expression is not a label:
 *   idle      boundary open, cursor dot dim
 *   waiting   the cursor dot pulses (a pairing request is out)
 *   happy     boundary closes and the cursor dot is solid (paired — the tray's active glyph)
 *   sad       everything in --tk-faint, faded (declined / offline)
 *   searching rings spread out from the centre (listening on the network)
 *
 * Kept API: seed, size, mood, look, label — the nine call sites stay untouched.
 * `look` mirrors the mark so two of them can face each other.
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

/** how strongly the cursor dot burns in each mood */
const DOT: Record<Mood, number> = {
  idle: 0.55,
  waiting: 0.8,
  happy: 1,
  sad: 0.5,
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
  /** fixed gaze, overriding the pointer; "right" mirrors the mark so two of them can face each other */
  look?: "left" | "right";
  /** accessible name; omit when a visible name sits next to the mark */
  label?: string;
}) {
  // the seed still matters: it gives every device its own breathing phase while it searches
  let h = 0;
  for (const c of seed) h = (h * 31 + c.charCodeAt(0)) >>> 0;
  const phase = `-${((h % 4400) / 1000).toFixed(2)}s`;
  const offline = mood === "sad";
  const accent = offline ? "var(--tk-faint)" : "var(--tk-accent)";
  // paired closes the boundary: the same "complete ring" the tray shows while crossing
  const closed = mood === "happy";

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
    </span>
  );
}
