// Modified for Tenkai (2026): rebrand from LOKA. Original: LOKA by Aufa Nirsad.
// Modified for Tenkai (2026): direction C (Cakrawala) Home — three areas, a visible device panel
// with status labels and actions, one merged connection check, add-by-IP behind a disclosure.
import { useEffect, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Menu, type MenuItemOptions, type PredefinedMenuItemOptions } from "@tauri-apps/api/menu";
import { message, open } from "@tauri-apps/plugin-dialog";
import { About, useUpdate } from "./About";
import { UpdatePrompt } from "./UpdatePrompt";
import { Calibrate } from "./Calibrate";
import { Face, type Mood } from "./Face";
import { PairPrompt, StateNote, deviceState, osLabel, quietButton, stateReason, type Device, type Peer } from "./Pairing";
import { ClipHistory } from "./ClipHistory";
import { Outbox } from "./Outbox";
import { Pointer } from "./Pointer";
import { Remote } from "./Remote";
import { Sharing } from "./Sharing";
import { Transfers } from "./Transfers";

const SELECTED_KEY = "tenkai.selected";

export function Home() {
  const [device, setDevice] = useState<Device | null>(null);
  const [peers, setPeers] = useState<Peer[]>([]);
  const [about, setAbout] = useState(false);
  // the update popup shows once per launch; "Later" keeps it away until Tenkai starts again
  const [prompt, setPrompt] = useState(true);
  const update = useUpdate();
  const refreshDevice = () => invoke<Device>("get_device").then(setDevice);

  useEffect(() => {
    const refreshPeers = () => invoke<Peer[]>("peers").then(setPeers);
    refreshDevice();
    // subscribe before the first fetch so nothing announced in between is missed
    const unPeer = listen("peer", refreshPeers);
    unPeer.then(refreshPeers);
    const unPaired = listen("paired", refreshDevice);
    const unDevice = listen("device", refreshDevice);
    const unAbout = listen("about", () => setAbout(true)); // tray menu
    const prune = setInterval(refreshPeers, 5000); // devices that went quiet drop off
    return () => {
      unPeer.then((f) => f());
      unPaired.then((f) => f());
      unDevice.then((f) => f());
      unAbout.then((f) => f());
      clearInterval(prune);
    };
  }, []);

  if (!device) return null;
  const { alias, fingerprint } = device.info;

  return (
    <main className="mx-auto flex min-h-full max-w-3xl flex-col px-8 pb-6 pt-6">
      <header className="flex items-center gap-3">
        <Face seed={fingerprint} size={34} self />
        <div className="min-w-0 flex-1 leading-tight">
          <p className="truncate font-display text-[15px] font-semibold">{alias}</p>
          <p className="text-xs text-muted">This computer</p>
        </div>
        <button
          onClick={() => setAbout(true)}
          aria-label={update.available ? `About Tenkai, ${update.available.name} available` : "About Tenkai"}
          className={`${quietButton} relative`}
        >
          About
          {update.available && <span aria-hidden className="absolute right-2 top-2 h-2 w-2 rounded-full bg-accent" />}
        </button>
      </header>

      <Area id="devices-title" title="Devices" note="Pair a computer, then place it around your screens.">
        <Devices device={device} peers={peers} onChange={refreshDevice} />
      </Area>

      <Area id="sharing-area-title" title="Sharing" note="What this computer offers, and what has moved between devices.">
        <Sharing key={String(device.sharing.folder)} initial={device.sharing} received={device.received} mac={device.info.os === "macos"} onChange={refreshDevice} />
        <ClipHistory />
        <Transfers />
      </Area>

      <PairPrompt selfSeed={fingerprint} />
      {import.meta.env.DEV && (
        <footer className="mt-auto flex justify-end pt-10">
          <button onClick={() => invoke("start_sim")} className="text-xs text-faint underline-offset-2 hover:text-muted hover:underline">
            Open phone simulator (dev)
          </button>
        </footer>
      )}

      <Outbox device={device} peers={peers} />
      {about && <About update={update} seed={fingerprint} os={device.info.os} onClose={() => setAbout(false)} onUpdate={() => (setAbout(false), setPrompt(true))} />}
      {prompt && !about && (update.installable || update.available) && <UpdatePrompt update={update} seed={fingerprint} onClose={() => setPrompt(false)} />}
    </main>
  );
}

/** One of Home's three areas: a labelled rule, then the content that belongs to it. */
function Area({ id, title, note, children }: { id: string; title: string; note: string; children: ReactNode }) {
  return (
    <section aria-labelledby={id} className="mt-12">
      <div className="flex flex-wrap items-baseline justify-between gap-x-6 gap-y-1 border-b border-line pb-3">
        <h2 id={id} className="font-display text-[19px] font-semibold tracking-[-0.02em]">
          {title}
        </h2>
        <p className="text-xs leading-relaxed text-faint">{note}</p>
      </div>
      {children}
    </section>
  );
}

type PairAnswer = "accepted" | "declined" | "noAnswer" | "unknown";
type PairState = { state: "waiting"; code?: string } | { state: Exclude<PairAnswer, "accepted"> } | { state: "error"; message: string };
type Tone = "accent" | "danger" | "faint" | "muted";

/** One word for the device, the way the old mascot's face used to say it, plus a colour dot. */
function Status({ label, tone, className = "mt-1" }: { label: string; tone: Tone; className?: string }) {
  const dot = { accent: "bg-accent-base", danger: "bg-danger", faint: "bg-faint", muted: "bg-muted" }[tone];
  const text = { accent: "text-fg", danger: "text-danger", faint: "text-faint", muted: "text-muted" }[tone];
  return (
    <span className={`flex items-center gap-1.5 text-xs ${text} ${className}`}>
      <span aria-hidden className={`h-1.5 w-1.5 shrink-0 rounded-full ${dot}`} />
      {label}
    </span>
  );
}

/** Every Tenkai nearby. Any of them can be paired and placed around this computer's screens; any paired one can drive this one too. */
function Devices({ device, peers, onChange }: { device: Device; peers: Peer[]; onChange: () => void }) {
  const [selected, setSelected] = useState<string | null>(() => localStorage.getItem(SELECTED_KEY));
  const [pairing, setPairing] = useState<Record<string, PairState>>({});
  const [kvm, setKvm] = useState<{ active: boolean; error?: string | null; device?: string }>({ active: false });
  const [locked, setLocked] = useState(false);
  const mac = device.info.os === "macos";

  useEffect(() => {
    const un = listen<{ active: boolean; error?: string | null; device?: string }>("kvm", (e) => setKvm(e.payload));
    const unLock = listen<boolean>("lock", (e) => setLocked(e.payload));
    // the requester's half of the pairing code arrives once both nonces are exchanged
    const unCode = listen<{ fingerprint: string; code: string }>("pair-code", ({ payload: { fingerprint: f, code } }) =>
      setPairing((s) => (s[f]?.state === "waiting" ? { ...s, [f]: { state: "waiting", code } } : s)),
    );
    return () => {
      un.then((f) => f());
      unLock.then((f) => f());
      unCode.then((f) => f());
    };
  }, []);

  // a failed crossing is news for a moment, not a state: it goes by itself (or with its ×)
  const dismiss = () => setKvm((k) => ({ ...k, error: null }));
  useEffect(() => {
    if (!kvm.error) return;
    const t = setTimeout(dismiss, 8000);
    return () => clearTimeout(t);
  }, [kvm.error]);

  const isPaired = (f: string) => device.paired.some((p) => p.fingerprint === f);
  const stateOf = (p: Peer) => deviceState(p, isPaired(p.info.fingerprint), device.info);
  const outdated = (p: Peer) => stateOf(p) === "update";
  const select = (f: string | null) => {
    setSelected(f);
    if (f) localStorage.setItem(SELECTED_KEY, f);
    else localStorage.removeItem(SELECTED_KEY);
  };

  const offlinePaired = device.paired.filter((p) => !peers.some((c) => c.info.fingerprint === p.fingerprint));
  const current = peers.find((c) => c.info.fingerprint === selected && isPaired(selected) && !outdated(c));
  const selPeer = peers.find((c) => c.info.fingerprint === selected);
  const selState = deviceState(selPeer, true, device.info);
  const placed = (f: string) => f in device.portals;

  /** Resolves with whether the other device accepted. */
  const pair = async (p: Peer) => {
    const f = p.info.fingerprint;
    setPairing((s) => ({ ...s, [f]: { state: "waiting" } }));
    try {
      const answer = await invoke<PairAnswer>("pair", { fingerprint: f });
      setPairing(({ [f]: _, ...rest }) => (answer === "accepted" ? rest : { ...rest, [f]: { state: answer } }));
      if (answer === "accepted") select(f);
      return answer === "accepted";
    } catch (e) {
      setPairing((s) => ({ ...s, [f]: { state: "error", message: String(e) } }));
      return false;
    }
  };

  const moodOf = (p: Peer): Mood => {
    const f = p.info.fingerprint;
    const s = pairing[f];
    if (outdated(p)) return "sad";
    if (s?.state === "waiting") return "waiting";
    if (isPaired(f)) return selected === f ? "happy" : "idle";
    if (s?.state === "declined" || s?.state === "noAnswer" || s?.state === "unknown" || s?.state === "error") return "sad";
    return "idle";
  };

  const statusOf = (p: Peer): { label: string; tone: Tone } => {
    const f = p.info.fingerprint;
    const s = pairing[f];
    if (outdated(p)) return { label: "Needs update", tone: "danger" };
    if (s?.state === "waiting") return { label: "Waiting", tone: "accent" };
    if (stateOf(p) === "setup") return { label: "Needs setup", tone: "danger" };
    if (isPaired(f)) return { label: "Paired", tone: "accent" };
    if (s?.state === "declined") return { label: "Declined", tone: "danger" };
    if (s?.state === "noAnswer") return { label: "No answer", tone: "danger" };
    if (s?.state === "unknown") return { label: "Unreachable", tone: "danger" };
    if (s?.state === "error") return { label: "Failed", tone: "danger" };
    return { label: "Unpaired", tone: "muted" };
  };

  const wake = (f: string) => void invoke("wake", { fingerprint: f });
  const control = (f: string) => void invoke("control", { fingerprint: f });
  const takeOff = (f: string) => void invoke("set_portal", { fingerprint: f, portal: null, sync: true }).then(onChange);

  /** Right-click on a device: the OS's own menu with what can be done to it right now. */
  const menu = async (e: React.MouseEvent, items: (MenuItemOptions | PredefinedMenuItemOptions | false)[]) => {
    e.preventDefault();
    const m = await Menu.new({ items: items.filter((i) => i !== false) });
    await m.popup();
  };
  const sendFiles = async (f: string) => {
    const paths = await open({ multiple: true });
    if (paths?.length) invoke("send_paths", { fingerprint: f, paths }).catch((err) => message(String(err), { title: "Couldn't send", kind: "error" }));
  };
  const unpair = (f: string) => {
    invoke("unpair", { fingerprint: f });
    if (selected === f) select(null);
  };
  const peerMenu = (p: Peer): (MenuItemOptions | PredefinedMenuItemOptions | false)[] => {
    const f = p.info.fingerprint;
    if (outdated(p)) return [{ text: "Needs a Tenkai update", enabled: false }];
    if (!isPaired(f)) return [{ text: "Pair…", enabled: pairing[f]?.state !== "waiting", action: () => void pair(p) }];
    return [
      { text: stateOf(p) === "setup" ? `Control: finish setup on ${p.info.alias}` : "Control", enabled: placed(f) && stateOf(p) === "ready", action: () => control(f) },
      { text: "Send files…", action: () => void sendFiles(f) },
      placed(f) && { text: "Take off screens", action: () => takeOff(f) },
      { item: "Separator" },
      { text: "Unpair", action: () => unpair(f) },
    ];
  };

  const empty = peers.length === 0 && offlinePaired.length === 0;
  const waiting = Object.values(pairing).find((s) => s.state === "waiting");
  const waitingCode = waiting?.state === "waiting" ? waiting.code : undefined;
  const unseen = peers.find((p) => pairing[p.info.fingerprint]?.state === "unknown");
  const selPaired = selected ? device.paired.find((d) => d.fingerprint === selected) : undefined;
  const selName = selPeer?.info.alias ?? selPaired?.alias;
  const panelStatus: { label: string; tone: Tone } = selPeer ? statusOf(selPeer) : { label: "Offline", tone: "faint" };
  const canControl = !!selected && isPaired(selected) && placed(selected) && selState === "ready";

  return (
    <>
      <p className="rise mt-5 max-w-[56ch] text-[15px] leading-relaxed text-muted" style={{ "--i": 1 } as React.CSSProperties}>
        {waiting
          ? waitingCode
            ? `Check that the other device shows ${waitingCode}, then accept there.`
            : "Asking the other device…"
          : unseen
            ? `${unseen.info.alias} can't see this computer on the network. Check both are on the same network, or add this computer by IP there.`
            : current
              ? `Move the pointer past this screen's edge to use ${current.info.alias}. Move it back out the far side to return, or the other device can reach this one the same way.`
              : "Every computer running Tenkai shows up here. Pick one to pair, then place it where it sits on your desk."}
      </p>

      {empty ? (
        <div className="rise mt-8 flex items-center gap-5 rounded-card bg-raised p-6 ring-1 ring-line" style={{ "--i": 2 } as React.CSSProperties}>
          <Face seed={device.info.fingerprint} size={56} mood="searching" self />
          <div>
            <p className="font-display text-lg font-semibold">Looking for other computers…</p>
            <p className="mt-1 text-sm text-muted">Open Tenkai on the other computer.</p>
          </div>
        </div>
      ) : (
        <ul className="mt-8 flex flex-wrap gap-x-4 gap-y-6">
          {peers.map((p, i) => {
            const f = p.info.fingerprint;
            const active = selected === f && isPaired(f);
            const status = statusOf(p);
            return (
              // on the <li>: a disabled button (waiting, outdated) gets no mouse events at all
              <li key={f} onContextMenu={(e) => menu(e, peerMenu(p))} className="rise" style={{ "--i": 2 + i } as React.CSSProperties}>
                <button
                  disabled={pairing[f]?.state === "waiting" || outdated(p)}
                  onClick={() => (isPaired(f) ? select(f) : pair(p))}
                  aria-pressed={active}
                  aria-label={`${p.info.alias}, ${osLabel(p.info.os)}. ${stateReason(stateOf(p), p.info.alias, p.info.os) ?? status.label}`}
                  className={`group flex w-32 flex-col items-center rounded-node px-2 pb-3 pt-4 transition-colors duration-200 hover:bg-line focus-visible:outline-2 focus-visible:outline-accent ${outdated(p) ? "disabled:cursor-not-allowed" : "disabled:cursor-wait"}`}
                >
                  <span className={`rounded-2xl p-1 ring-2 transition-shadow duration-200 ${active ? "ring-accent" : "ring-transparent"}`}>
                    <Face seed={f} size={68} mood={moodOf(p)} />
                  </span>
                  <span className="mt-3 w-full truncate text-center text-sm font-semibold">{p.info.alias}</span>
                  <Status label={status.label} tone={status.tone} />
                </button>
              </li>
            );
          })}
          {offlinePaired.map((p, i) => (
            <li
              key={p.fingerprint}
              onContextMenu={(e) =>
                menu(e, [device.wakeable.includes(p.fingerprint) && { text: "Wake up", action: () => wake(p.fingerprint) }, { text: "Forget", action: () => unpair(p.fingerprint) }])
              }
              className="rise flex w-32 flex-col items-center px-2 pb-3 pt-4"
              style={{ "--i": 2 + peers.length + i } as React.CSSProperties}
            >
              <span className="p-1 grayscale">
                <Face seed={p.fingerprint} size={68} mood="sad" />
              </span>
              <span className="mt-3 w-full truncate text-center text-sm font-semibold">{p.alias}</span>
              <Status label="Offline" tone="faint" />
              {device.wakeable.includes(p.fingerprint) && (
                <button onClick={() => wake(p.fingerprint)} className="mt-1 text-xs text-accent underline-offset-2 hover:underline">
                  Wake up
                </button>
              )}
              <button onClick={() => unpair(p.fingerprint)} className="mt-1 text-xs text-faint underline-offset-2 hover:text-danger hover:underline">
                Forget
              </button>
            </li>
          ))}
        </ul>
      )}

      {selected && selName && (
        <div className="rise mt-8 rounded-card bg-raised p-5 ring-1 ring-line" aria-label={`${selName} actions`}>
          <div className="flex flex-wrap items-start gap-4">
            <Face seed={selected} size={44} mood={selPeer ? moodOf(selPeer) : "sad"} />
            <div className="min-w-0 flex-1">
              <p className="truncate font-display text-[17px] font-semibold">{selName}</p>
              <div className="mt-1 flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted">
                {selPeer && <span>{osLabel(selPeer.info.os)}</span>}
                {selPeer && <span aria-hidden>·</span>}
                <Status label={panelStatus.label} tone={panelStatus.tone} className="" />
              </div>
            </div>
            <div className="flex flex-wrap items-center gap-2">
              {isPaired(selected) ? (
                <>
                  <button onClick={() => control(selected)} disabled={!canControl} className={primaryAction}>
                    Control
                  </button>
                  <button onClick={() => void sendFiles(selected)} className={actionButton}>
                    Send files…
                  </button>
                  {placed(selected) && (
                    <button onClick={() => takeOff(selected)} className={actionButton}>
                      Take off screens
                    </button>
                  )}
                  {selState === "offline" && device.wakeable.includes(selected) && (
                    <button onClick={() => wake(selected)} className={actionButton}>
                      Wake up
                    </button>
                  )}
                  <button onClick={() => unpair(selected)} className="min-h-11 px-2 text-xs text-faint underline-offset-2 hover:text-danger hover:underline">
                    Unpair
                  </button>
                </>
              ) : (
                <button onClick={() => selPeer && void pair(selPeer)} disabled={!selPeer} className={primaryAction}>
                  Pair…
                </button>
              )}
            </div>
          </div>

          {isPaired(selected) && selState !== "ready" && (
            <div className="mt-4 border-t border-line pt-4">
              <StateNote
                state={selState}
                alias={selPaired?.alias ?? selName}
                os={selPeer?.info.os}
                onWake={device.wakeable.includes(selected) ? () => wake(selected) : undefined}
              />
            </div>
          )}
          {isPaired(selected) && (
            <div className="mt-4 border-t border-line pt-4">
              <Diagnose key={selected} fingerprint={selected} alias={selName} />
            </div>
          )}
        </div>
      )}

      <AddHost hosts={device.hosts} ips={device.ips} onChange={onChange} />

      {!empty && <Calibrate device={device} peers={peers} selected={selected} onSelect={select} onPair={pair} onChange={onChange} />}

      {current && selected && (
        <Area id="feel-title" title="Feel" note="Pointer behaviour, and the light at the edge of each screen.">
          <Pointer initial={device.cursor} mac={mac} />
          <Remote key={selected} fingerprint={selected} alias={current.info.alias} mac={mac} />
        </Area>
      )}

      {/* status toast while input is on another device, locked, or why it couldn't move */}
      {(kvm.active || kvm.error || locked) && (
        <div
          role="status"
          className="fixed bottom-5 left-1/2 z-20 flex w-max max-w-[calc(100%-2.5rem)] -translate-x-1/2 items-center gap-3 rounded-full bg-raised py-2 pl-2 pr-4 text-sm ring-1 ring-line"
          style={{ animation: "sheet-in 0.4s var(--ease-calm)" }}
        >
          {kvm.active && kvm.device ? (
            <Face seed={kvm.device} size={26} mood="happy" />
          ) : (
            <Face seed={kvm.error ? "error" : device.info.fingerprint} size={26} mood={kvm.error ? "sad" : "idle"} self={!kvm.error} />
          )}
          {kvm.active ? (
            <span>
              Using {peers.find((p) => p.info.fingerprint === kvm.device)?.info.alias ?? "the other device"}
              {locked && " · locked"} · <kbd className="rounded-md bg-line px-1.5 py-0.5 font-sans text-xs text-muted">{mac ? "⌃ ⌥ Esc" : "Ctrl Alt Esc"}</kbd> to return
            </span>
          ) : kvm.error ? (
            <>
              <span className="text-danger">Couldn't move over: {kvm.error}</span>
              <button
                onClick={dismiss}
                aria-label="Dismiss"
                className="-mr-2 grid h-7 w-7 shrink-0 place-items-center rounded-full text-faint transition-colors hover:bg-line hover:text-fg focus-visible:outline-2 focus-visible:outline-accent"
              >
                <svg aria-hidden viewBox="0 0 12 12" className="h-3 w-3" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round">
                  <path d="M2.5 2.5l7 7M9.5 2.5l-7 7" />
                </svg>
              </button>
            </>
          ) : (
            <span>
              Pointer locked here · <kbd className="rounded-md bg-line px-1.5 py-0.5 font-sans text-xs text-muted">{mac ? "F14" : "Scroll Lock"}</kbd> to release
            </span>
          )}
        </div>
      )}
    </>
  );
}

const primaryAction =
  "rounded-full bg-fg px-4 py-2 text-sm font-semibold text-ink transition-opacity duration-200 hover:opacity-90 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent disabled:opacity-40";
const actionButton =
  "rounded-full px-4 py-2 text-sm font-medium text-fg ring-1 ring-line transition-colors duration-200 hover:bg-line focus-visible:outline-2 focus-visible:outline-accent disabled:opacity-40";

type Probe = { ok: boolean; ms: number | null; error: string | null };
type Check = { kvm: Probe; transfer: Probe; hint: string | null };
type FixStep = { title: string; result: "ok" | "fixed" | "failed"; detail: string };

/** One button for both checks — the QUIC probes and the portal walk — showing only what failed. */
function Diagnose({ fingerprint, alias }: { fingerprint: string; alias: string }) {
  const [busy, setBusy] = useState(false);
  const [failures, setFailures] = useState<string[] | null>(null);

  const run = async () => {
    setBusy(true);
    setFailures(null);
    const failed: string[] = [];
    let hint: string | null = null;
    try {
      const check = await invoke<Check>("check_device", { fingerprint });
      hint = check.hint;
      if (!check.kvm.ok) failed.push(`Mouse and keyboard: ${check.kvm.error ?? "not reached"}`);
      if (!check.transfer.ok) failed.push(`Files: ${check.transfer.error ?? "not reached"}`);
      const steps = await invoke<FixStep[]>("troubleshoot", { fingerprint });
      for (const s of steps) if (s.result === "failed") failed.push(`${s.title}: ${s.detail}`);
    } catch (e) {
      failed.push(String(e));
    }
    if (failed.length && hint) failed.push(hint);
    setFailures(failed);
    setBusy(false);
  };

  return (
    <div className="min-w-0">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
        <button onClick={run} disabled={busy} className={quietButton + " min-h-11 ring-1 ring-line disabled:opacity-50"}>
          {busy ? "Checking…" : "Check connection"}
        </button>
        {busy && <p className="text-xs text-faint">The pointer visits {alias} for a moment and comes back.</p>}
      </div>
      <div role="status" aria-live="polite" className="px-1 text-xs leading-relaxed">
        {failures &&
          (failures.length ? (
            <ul className="mt-2 space-y-1 text-danger">
              {failures.map((f, i) => (
                <li key={i}>{f}</li>
              ))}
            </ul>
          ) : (
            <p className="mt-2 text-muted">Mouse and keyboard and file transfer both reached {alias}.</p>
          ))}
      </div>
    </div>
  );
}

/** Fallback for networks that drop discovery (guest Wi-Fi, client isolation): reach a device by its address. */
export function AddHost({ hosts, ips, onChange }: { hosts: string[]; ips: string[]; onChange: () => void }) {
  const [ip, setIp] = useState("");
  const [error, setError] = useState("");

  const add = (e: React.FormEvent) => {
    e.preventDefault();
    invoke("add_host", { ip }).then(
      () => {
        setIp("");
        setError("");
        onChange();
      },
      (err) => setError(String(err)),
    );
  };

  return (
    <details className="mt-8 text-sm">
      <summary className="w-fit cursor-pointer list-none rounded-full text-sm text-muted underline-offset-2 transition-colors hover:text-fg hover:underline focus-visible:outline-2 focus-visible:outline-accent [&::-webkit-details-marker]:hidden">
        Not showing up?
      </summary>
      <div className="mt-3">
        <p className="max-w-[52ch] text-xs leading-relaxed text-faint">Reach a device by its address when discovery is blocked, such as on guest Wi-Fi or a network that isolates clients.</p>
        <form onSubmit={add} className="mt-3 flex flex-wrap items-center gap-2">
          <label htmlFor="add-ip" className="sr-only">
            Address
          </label>
          <input
            id="add-ip"
            value={ip}
            onChange={(e) => setIp(e.target.value)}
            placeholder="192.168.1.20"
            inputMode="decimal"
            spellCheck={false}
            aria-describedby={error ? "add-ip-error" : undefined}
            className="w-40 rounded-full bg-line px-4 py-2 font-mono text-fg ring-1 ring-line placeholder:text-faint focus-visible:outline-2 focus-visible:outline-accent"
          />
          <button type="submit" disabled={!ip.trim()} className={quietButton + " ring-1 ring-line disabled:opacity-50"}>
            Add
          </button>
        </form>
        {ips.length > 0 && (
          <p className="mt-2 text-xs text-faint">
            This device's address: <span className="select-text font-mono text-fg">{ips.join(", ")}</span>
          </p>
        )}
        {error && (
          <p id="add-ip-error" role="alert" className="mt-2 text-xs text-danger">
            {error}
          </p>
        )}
        {hosts.length > 0 && (
          <ul className="mt-3 flex flex-wrap gap-2" aria-label="Added by IP">
            {hosts.map((h) => (
              <li key={h} className="flex items-center gap-1 rounded-full bg-line py-1 pl-3 pr-1 font-mono text-xs text-muted ring-1 ring-line">
                {h}
                <button
                  onClick={() => invoke("remove_host", { ip: h }).then(onChange)}
                  aria-label={`Remove ${h}`}
                  className="grid h-6 w-6 place-items-center rounded-full hover:bg-raised hover:text-danger focus-visible:outline-2 focus-visible:outline-accent"
                >
                  ×
                </button>
              </li>
            ))}
          </ul>
        )}
      </div>
    </details>
  );
}
