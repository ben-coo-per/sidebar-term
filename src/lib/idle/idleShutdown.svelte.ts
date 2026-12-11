// Idle shutdown: this Mac's Host shuts down an agent that has had no action for the limit
// (src-tauri/core/src/idle.rs); the Tab and its shell stay. This mirrors the settings for the
// Settings page and keeps them in the `idleShutdown` section. A paired Host runs its own policy
// (the daemon's `--idle-days`), not this Mac's.

import { idleState, setIdle } from "../ipc";
import { loadSection, saveSection } from "../settings/store";
import type { IdleSnapshot } from "../types";
import { DEFAULT_IDLE_DAYS, parseIdleSection } from "./model";

export const idleShutdown = $state<{ on: boolean; days: number }>({ on: true, days: DEFAULT_IDLE_DAYS });

function apply(s: IdleSnapshot) {
  idleShutdown.on = s.on;
  idleShutdown.days = s.days;
}

/** Read Rust's settings, then set them as saved. */
export async function initIdleShutdown(): Promise<void> {
  try {
    apply(await idleState());
    const saved = parseIdleSection(await loadSection("idleShutdown"));
    apply(await setIdle(saved.on, saved.days));
  } catch (e) {
    console.error("idle shutdown:", e);
  }
}

async function set(on: boolean, days: number): Promise<void> {
  try {
    apply(await setIdle(on, days));
    saveSection("idleShutdown", { on: idleShutdown.on, days: idleShutdown.days });
  } catch (e) {
    console.error("idle shutdown:", e);
  }
}

export function toggleIdleShutdown(): Promise<void> {
  return set(!idleShutdown.on, idleShutdown.days);
}

export function setIdleDays(days: number): Promise<void> {
  return set(idleShutdown.on, days);
}
