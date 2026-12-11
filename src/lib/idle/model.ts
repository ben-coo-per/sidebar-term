// Pure rules for Idle shutdown's webview side: its settings section and the limits on offer. The
// policy itself is the Host's (src-tauri/core/src/idle.rs): an agent with no action for the limit
// is shut down, and its Tab stays.

/** Limits offered in Settings, in days. Rust clamps to 1..30. */
export const IDLE_DAYS: readonly number[] = [1, 2, 3, 5, 7, 14];
export const DEFAULT_IDLE_DAYS = 2;

/** The `idleShutdown` settings section. */
export interface IdleSettings {
  on: boolean;
  days: number;
}

/** A saved section, or the defaults (on, 2 days) for anything missing or malformed. */
export function parseIdleSection(raw: unknown): IdleSettings {
  const r = typeof raw === "object" && raw !== null ? (raw as Record<string, unknown>) : {};
  const days = r.days;
  return {
    on: r.on !== false,
    days: typeof days === "number" && IDLE_DAYS.includes(days) ? days : DEFAULT_IDLE_DAYS,
  };
}

/** "1 day" / "2 days". */
export function daysText(days: number): string {
  return days === 1 ? "1 day" : `${days} days`;
}
