//! Idle shutdown: a Host shuts down an Agent session's agent once it has had no action for the
//! idle limit (two days unless set otherwise): nothing typed into it, no turn run, no question
//! asked or answered. The Tab and its shell stay, and the feed says what was shut down and how
//! to resume it. Each Host does it for its own Sessions, so a linked Tab's agent is its Host's
//! to shut down. See docs/architecture.md "Idle shutdown", ADR 0008.
//!
//! What counts as action is read from what the Host already keeps: the last change of the
//! Session's Agent status (`SessionInfo.history`, from the monitor: the agent started, ran a
//! turn, asked or was answered) and the last input written to the Session (`Taps`: a key typed
//! from any client, or a Terminal's own reply). An agent whose status is Running is never idle.
//! The clock is wall time (epoch ms), so a Mac asleep for a day counts the day.
//!
//! Shutting down is SIGTERM to the Session's Foreground process group (the agent and what it
//! spawned; Claude Code exits cleanly on it), then SIGKILL to the same group a tick later if the
//! agent is still there. A frozen Session is thawed first (`before`), as before a kill: a
//! stopped process takes no signal. The policy ([`Idle::decide`]) is pure and tested; [`spawn`]
//! runs it every [`TICK`] and acts ([`Idle::tick`]).

use crate::agents::{hooks, now_ms, Agents};
use crate::detect;
use crate::layout::Layout;
use crate::model::{AgentStatus, IdleSnapshot, SessionId, SessionInfo};
use crate::session::SessionManager;
use std::collections::HashMap;
use std::ops::RangeInclusive;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

/// The idle limit when Settings say nothing, in days.
pub const DEFAULT_DAYS: u8 = 2;
/// Limits Settings may set.
pub const DAYS: RangeInclusive<u8> = 1..=30;
/// How often the policy runs.
pub const TICK: Duration = Duration::from_secs(60);
/// After SIGTERM, how long the agent gets to exit before SIGKILL.
const GRACE_MS: u64 = 60_000;
const DAY_MS: u64 = 24 * 60 * 60 * 1000;
/// Characters of the resume line kept in the feed.
const LINE_MAX: usize = 120;

/// Runs before an agent is signalled (the app thaws its Session if Memory Guard froze it).
pub type Before = Box<dyn Fn(SessionId) + Send + Sync>;

/// A job sent SIGTERM, for the SIGKILL that follows if it stays.
#[derive(Debug)]
struct Terminated {
    pgid: i32,
    /// Epoch ms.
    at: u64,
}

struct Inner {
    on: bool,
    days: u8,
    terminated: HashMap<SessionId, Terminated>,
}

/// What `decide` says to do about one Session.
#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    /// SIGTERM its Foreground job: the agent has been idle past the limit.
    Terminate(SessionId),
    /// SIGKILL the job `Terminate` signalled, still there a grace period later.
    Kill { session_id: SessionId, pgid: i32 },
}

/// Idle shutdown's state: on with the default limit until a client or a flag says otherwise.
pub struct Idle {
    inner: Mutex<Inner>,
    before: Before,
}

/// Since when an Agent session has had no action, epoch ms: the later of its last status
/// change and the last input written to it. `None` while it has no agent, its agent is
/// Running, or its status has not been seen yet.
pub fn idle_since(info: &SessionInfo, last_input_at: Option<u64>) -> Option<u64> {
    info.agent?;
    if info.status == Some(AgentStatus::Running) {
        return None;
    }
    let last_change = info.history.last()?.at;
    Some(last_change.max(last_input_at.unwrap_or(0)))
}

/// "1 day" / "2 days".
fn days_text(days: u8) -> String {
    if days == 1 {
        "1 day".to_owned()
    } else {
        format!("{days} days")
    }
}

impl Idle {
    pub fn open(before: Before) -> Self {
        Self {
            inner: Mutex::new(Inner { on: true, days: DEFAULT_DAYS, terminated: HashMap::new() }),
            before,
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn snapshot(&self) -> IdleSnapshot {
        let inner = self.lock();
        IdleSnapshot { on: inner.on, days: inner.days }
    }

    /// Turn Idle shutdown on or off and set the limit (clamped to 1..=30 days).
    pub fn set(&self, on: bool, days: u8) -> IdleSnapshot {
        let mut inner = self.lock();
        inner.on = on;
        inner.days = days.clamp(*DAYS.start(), *DAYS.end());
        IdleSnapshot { on: inner.on, days: inner.days }
    }

    /// What to do about the live Sessions' facts at `now` (epoch ms): terminate the agents idle
    /// past the limit, kill those terminated a grace period ago and still there. Forgets a
    /// terminated job whose agent is gone. Nothing while off, beyond forgetting.
    pub fn decide(
        &self,
        facts: &[SessionInfo],
        last_input_at: impl Fn(SessionId) -> Option<u64>,
        now: u64,
    ) -> Vec<Step> {
        let mut inner = self.lock();
        inner
            .terminated
            .retain(|id, _| facts.iter().any(|i| i.session_id == *id && i.agent.is_some()));
        if !inner.on {
            return Vec::new();
        }
        let limit = u64::from(inner.days) * DAY_MS;
        let mut steps = Vec::new();
        for info in facts {
            let id = info.session_id;
            if let Some(t) = inner.terminated.get(&id) {
                if now.saturating_sub(t.at) >= GRACE_MS {
                    steps.push(Step::Kill { session_id: id, pgid: t.pgid });
                }
                continue;
            }
            if let Some(since) = idle_since(info, last_input_at(id)) {
                if now.saturating_sub(since) >= limit {
                    steps.push(Step::Terminate(id));
                }
            }
        }
        steps
    }

    /// Session `id`'s job `pgid` was sent SIGTERM at `now`.
    pub fn terminated(&self, id: SessionId, pgid: i32, now: u64) {
        self.lock().terminated.insert(id, Terminated { pgid, at: now });
    }

    /// One run of the policy: decide on the Host's facts, then signal, note and log.
    pub fn tick(&self, sessions: &SessionManager, layout: &Layout, agents: &Agents) {
        let facts = layout.facts();
        let now = now_ms();
        for step in self.decide(&facts, |id| sessions.last_input_at(id), now) {
            match step {
                Step::Terminate(id) => self.terminate(id, &facts, sessions, agents, now),
                Step::Kill { session_id, pgid } => {
                    self.lock().terminated.remove(&session_id);
                    match sessions.signal_foreground(session_id, libc::SIGKILL, Some(pgid)) {
                        Ok(Some(_)) => eprintln!("idle shutdown: Session {session_id}'s agent did not exit on SIGTERM; killed"),
                        Ok(None) => {}
                        Err(e) => eprintln!("idle shutdown: Session {session_id}: {e}"),
                    }
                }
            }
        }
    }

    fn terminate(&self, id: SessionId, facts: &[SessionInfo], sessions: &SessionManager, agents: &Agents, now: u64) {
        let name = facts
            .iter()
            .find(|i| i.session_id == id)
            .and_then(|i| i.foreground.clone())
            .unwrap_or_else(|| "agent".to_owned());
        // How to start it again, read while it still runs (Claude Code's conversation id).
        let resume = sessions
            .probe_target(id)
            .and_then(|t| detect::resume::entry("", &t))
            .map(|e| e.line);
        (self.before)(id);
        match sessions.signal_foreground(id, libc::SIGTERM, None) {
            Ok(Some(pgid)) => {
                self.terminated(id, pgid, now);
                let days = days_text(self.snapshot().days);
                eprintln!("idle shutdown: Session {id}'s {name} shut down after {days} idle");
                let text = match resume {
                    Some(line) => format!("Shut down after {days} idle · {}", hooks::one_line(&line, LINE_MAX)),
                    None => format!("Shut down after {days} idle"),
                };
                agents.note(id, text);
            }
            // The job left between the facts and now.
            Ok(None) => {}
            Err(e) => eprintln!("idle shutdown: Session {id}: {e}"),
        }
    }
}

/// Start the thread that runs the policy every [`TICK`]. A panicking tick is skipped; the
/// thread never exits.
pub fn spawn(idle: Arc<Idle>, sessions: Arc<SessionManager>, layout: Arc<Layout>, agents: Agents) {
    let started = thread::Builder::new()
        .name("idle-shutdown".into())
        .spawn(move || loop {
            thread::sleep(TICK);
            if catch_unwind(AssertUnwindSafe(|| idle.tick(&sessions, &layout, &agents))).is_err() {
                eprintln!("idle shutdown: the tick panicked; skipping it");
            }
        });
    if let Err(e) = started {
        eprintln!("idle shutdown: could not start thread: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AgentKind, StatusChange};

    fn agent(id: SessionId, status: AgentStatus, changed_at: u64) -> SessionInfo {
        SessionInfo {
            agent: Some(AgentKind::Claude),
            foreground: Some("claude".into()),
            status: Some(status),
            history: vec![StatusChange { status: Some(status), at: changed_at }],
            ..SessionInfo::empty(id)
        }
    }

    fn idle() -> Idle {
        Idle::open(Box::new(|_| {}))
    }

    #[test]
    fn idle_since_is_the_later_of_the_last_change_and_the_last_input() {
        let done = agent(1, AgentStatus::Done, 1000);
        assert_eq!(idle_since(&done, None), Some(1000));
        assert_eq!(idle_since(&done, Some(500)), Some(1000), "typing before the change does not count");
        assert_eq!(idle_since(&done, Some(1500)), Some(1500));
        assert_eq!(idle_since(&agent(1, AgentStatus::NeedsInput, 1000), None), Some(1000), "a question nobody answered is idle too");
        assert_eq!(idle_since(&agent(1, AgentStatus::Running, 1000), Some(5000)), None, "working is never idle");
        assert_eq!(idle_since(&SessionInfo::empty(1), Some(5000)), None, "no agent");
        let unseen = SessionInfo { history: Vec::new(), ..agent(1, AgentStatus::Done, 0) };
        assert_eq!(idle_since(&unseen, None), None, "no change seen yet");
    }

    #[test]
    fn terminates_an_agent_idle_past_the_limit_and_kills_it_if_it_stays() {
        let idle = idle();
        let limit = 2 * DAY_MS;
        let facts = [agent(1, AgentStatus::Done, 0), agent(2, AgentStatus::Done, 100), SessionInfo::empty(3)];
        assert!(idle.decide(&facts, |_| None, limit - 1).is_empty(), "not yet");
        assert_eq!(idle.decide(&facts, |_| None, limit), [Step::Terminate(1)]);
        assert_eq!(idle.decide(&facts, |id| (id == 2).then_some(50), limit + 100), [Step::Terminate(1), Step::Terminate(2)]);
        assert_eq!(idle.decide(&facts, |id| (id == 2).then_some(200), limit + 100), [Step::Terminate(1)], "input keeps 2 alive");

        idle.terminated(1, 4242, limit);
        let one = [agent(1, AgentStatus::Done, 0)];
        assert!(idle.decide(&one, |_| None, limit + GRACE_MS - 1).is_empty(), "within the grace: wait");
        assert_eq!(idle.decide(&one, |_| None, limit + GRACE_MS), [Step::Kill { session_id: 1, pgid: 4242 }]);
        // Its agent gone, the job is forgotten; a new agent there starts a new clock.
        let after = [SessionInfo::empty(1), agent(2, AgentStatus::Done, limit + GRACE_MS)];
        assert!(idle.decide(&after, |_| None, limit + GRACE_MS + 1).is_empty());
        assert!(idle.lock().terminated.is_empty());
        let again = [agent(1, AgentStatus::Done, limit + GRACE_MS + 1)];
        assert!(idle.decide(&again, |_| None, limit + GRACE_MS + 2).is_empty());
    }

    #[test]
    fn off_does_nothing_and_the_limit_is_clamped() {
        let idle = idle();
        assert_eq!(idle.snapshot(), IdleSnapshot { on: true, days: DEFAULT_DAYS });
        assert_eq!(idle.set(true, 0).days, 1);
        assert_eq!(idle.set(true, 99).days, 30);
        assert_eq!(idle.set(false, 2), IdleSnapshot { on: false, days: 2 });
        let facts = [agent(1, AgentStatus::Done, 0)];
        assert!(idle.decide(&facts, |_| None, 100 * DAY_MS).is_empty());
        idle.set(true, 1);
        assert_eq!(idle.decide(&facts, |_| None, DAY_MS), [Step::Terminate(1)]);
    }

    #[test]
    fn days_read_right() {
        assert_eq!(days_text(1), "1 day");
        assert_eq!(days_text(2), "2 days");
    }
}
