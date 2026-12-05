//! A machine's turn, so the agents that share a machine never act on it at
//! once: who holds it, who waits for it in line, and how the last turn
//! ended. vma keeps them in the machine's extra data in VirtualBox, where
//! every vma on the host reads them and they go with the machine.
//!
//! A command that acts on a machine takes its turn when nobody holds it and
//! nobody waits, and is refused to anyone else while one does; a command
//! that only reads never is. A turn ends when its holder gives it back, when
//! it goes unused for its minutes, when the session holding it ends, or when
//! another takes it by force. A session is the process that stands for it
//! (the terminal an agent's commands run in, or the agent itself), found
//! above vma past the programs that only pass a command along.
//!
//! Reading and writing the keys, under a lock every vma on the host takes,
//! listing the processes, telling which still run, and the time are the
//! shell's; this decides.

use crate::core::agent::Window;
use crate::core::json::Json;

/// The extra data keys: the turn, the line, the last turn.
pub const KEYS: [&str; 3] = ["vma/turn", "vma/line", "vma/last"];

/// How long a turn lasts unused, unless `take` says otherwise.
pub const MINUTES: u32 = 10;
/// The most minutes a turn may last unused.
pub const MOST_MINUTES: u32 = 24 * 60;
/// How long `take --wait` waits, unless told otherwise, in seconds.
pub const WAIT: u32 = 600;
/// A minute, as the book counts time: in milliseconds.
const MINUTE: u64 = 60_000;
/// How long a holder acts before its turn is written again as used: a
/// write saves the machine's settings, so not each command.
const RENEW: u64 = MINUTE;
/// How late the agent inside may see a window open, in ms: it looks twice
/// a second, where the window's program didn't start with it.
const LATE: u64 = 500;

/// Programs that only pass a command along, so never stand for a session:
/// shells, and what runs a command for one. By file name, without `.exe`.
const PASSERS: [&str; 15] = [
    "bash",
    "sh",
    "dash",
    "zsh",
    "fish",
    "nu",
    "cmd",
    "powershell",
    "pwsh",
    "env",
    "timeout",
    "nohup",
    "xargs",
    "time",
    "vma",
];

/// A process as the shell lists it.
#[derive(Debug, Clone, PartialEq)]
pub struct Process {
    pub id: u32,
    pub parent: u32,
    /// Its program's file name, as `bash.exe`.
    pub program: String,
}

/// The process that stands for the session of process `me`: its nearest
/// ancestor that is no passer, or, where the chain breaks first (a parent
/// gone, or its number taken by a later process), the farthest one found.
/// `started` gives a process's start, `None` where it is gone; a parent
/// started after its child is another process with a reused number.
pub fn session(processes: &[Process], me: u32, started: impl Fn(u32) -> Option<u64>) -> u32 {
    let find = |id: u32| processes.iter().find(|p| p.id == id);
    let mut at = me;
    // A chain that loops, as numbers reused can make, ends somewhere.
    for _ in 0..processes.len() {
        let Some(parent) = find(at).and_then(|p| find(p.parent)) else {
            break;
        };
        let born = |id| started(id);
        match (born(parent.id), born(at)) {
            (Some(p), Some(c)) if p <= c => {}
            _ => break,
        }
        if !passes(&parent.program) {
            return parent.id;
        }
        at = parent.id;
    }
    at
}

/// Whether a program only passes a command along.
fn passes(program: &str) -> bool {
    let lower = program.to_ascii_lowercase();
    let name = lower.strip_suffix(".exe").unwrap_or(&lower);
    PASSERS.contains(&name)
}

/// A process's key in the book: its number and its start, so a number
/// reused by a later process is another key.
pub fn key(id: u32, started: u64) -> String {
    format!("{id}@{started}")
}

/// A key's process number and start.
pub fn process_of(key: &str) -> Option<(u32, u64)> {
    let (id, started) = key.split_once('@')?;
    Some((id.parse().ok()?, started.parse().ok()?))
}

/// A turn on a machine.
#[derive(Debug, Clone, PartialEq)]
pub struct Turn {
    /// The name others message its holder by; `None` where a command took
    /// it, not `take`.
    pub name: Option<String>,
    /// What for, as `take --for` says it.
    pub purpose: Option<String>,
    /// The key of the session holding it.
    pub caller: String,
    /// When it began, and when its holder last acted, in milliseconds since
    /// 1970, as every time in the book.
    pub since: u64,
    pub used: u64,
    pub minutes: u32,
    /// Until when a command its holder started may still run: the turn
    /// lasts at least that long.
    pub busy: u64,
}

impl Turn {
    /// When it lapses, unused from now on.
    pub fn ends(&self) -> u64 {
        (self.used + u64::from(self.minutes) * MINUTE).max(self.busy)
    }

    fn json(&self) -> Json {
        let mut members = vec![("caller", Json::text(&self.caller))];
        if let Some(name) = &self.name {
            members.push(("name", Json::text(name)));
        }
        if let Some(purpose) = &self.purpose {
            members.push(("for", Json::text(purpose)));
        }
        members.extend([
            ("since", Json::number(self.since)),
            ("used", Json::number(self.used)),
            ("minutes", Json::number(self.minutes)),
            ("busy", Json::number(self.busy)),
        ]);
        Json::object(members)
    }

    fn from_json(json: &Json) -> Option<Turn> {
        Some(Turn {
            name: text(json, "name"),
            purpose: text(json, "for"),
            caller: text(json, "caller")?,
            since: whole(json, "since")?,
            used: whole(json, "used")?,
            minutes: u32::try_from(whole(json, "minutes")?).ok()?,
            busy: whole(json, "busy").unwrap_or(0),
        })
    }
}

/// A session waiting in line for a turn.
#[derive(Debug, Clone, PartialEq)]
pub struct Waiter {
    pub name: Option<String>,
    pub caller: String,
    /// The key of the process that waits: once it is gone, so is its place.
    pub waiting: String,
    pub since: u64,
}

impl Waiter {
    fn json(&self) -> Json {
        let mut members = vec![("caller", Json::text(&self.caller))];
        if let Some(name) = &self.name {
            members.push(("name", Json::text(name)));
        }
        members.extend([
            ("waiting", Json::text(&self.waiting)),
            ("since", Json::number(self.since)),
        ]);
        Json::object(members)
    }

    fn from_json(json: &Json) -> Option<Waiter> {
        Some(Waiter {
            name: text(json, "name"),
            caller: text(json, "caller")?,
            waiting: text(json, "waiting")?,
            since: whole(json, "since")?,
        })
    }
}

/// How a turn ended.
#[derive(Debug, Clone, PartialEq)]
pub enum End {
    Given,
    Lapsed,
    /// Its session ended.
    Gone,
    /// Taken by force, by the one named, if it gave a name.
    Taken(Option<String>),
}

/// The turn that ended last.
#[derive(Debug, Clone, PartialEq)]
pub struct Last {
    pub name: Option<String>,
    pub caller: String,
    pub since: u64,
    pub ended: u64,
    pub how: End,
}

impl Last {
    fn json(&self) -> Json {
        let mut members = vec![("caller", Json::text(&self.caller))];
        if let Some(name) = &self.name {
            members.push(("name", Json::text(name)));
        }
        let how = match &self.how {
            End::Given => "given",
            End::Lapsed => "lapsed",
            End::Gone => "gone",
            End::Taken(_) => "taken",
        };
        members.extend([
            ("since", Json::number(self.since)),
            ("ended", Json::number(self.ended)),
            ("how", Json::text(how)),
        ]);
        if let End::Taken(Some(by)) = &self.how {
            members.push(("by", Json::text(by)));
        }
        Json::object(members)
    }

    fn from_json(json: &Json) -> Option<Last> {
        let how = match text(json, "how")?.as_str() {
            "given" => End::Given,
            "lapsed" => End::Lapsed,
            "gone" => End::Gone,
            "taken" => End::Taken(text(json, "by")),
            _ => return None,
        };
        Some(Last {
            name: text(json, "name"),
            caller: text(json, "caller")?,
            since: whole(json, "since")?,
            ended: whole(json, "ended")?,
            how,
        })
    }

    /// How it ended, and when, as `status` says it: `given 2 min ago`.
    fn ending(&self, now: u64) -> String {
        let ago = span(now.saturating_sub(self.ended));
        match &self.how {
            End::Given => format!("given back {ago} ago"),
            End::Lapsed => format!("lapsed {ago} ago, unused"),
            End::Gone => format!("ended with its session {ago} ago"),
            End::Taken(by) => format!("taken by {} {ago} ago", who(by)),
        }
    }
}

/// `take`'s request.
#[derive(Debug, Clone, PartialEq)]
pub struct Ask {
    pub name: String,
    pub purpose: Option<String>,
    pub minutes: u32,
    pub wait: bool,
    pub force: bool,
}

/// What acting on a machine did to its turn.
#[derive(Debug, PartialEq)]
pub enum Acted {
    /// Nothing to write: the caller's turn, used a moment ago.
    Same,
    /// The caller's turn, written as used now.
    Renewed,
    /// The caller took it, as nobody held it.
    Took,
}

/// What `take` did.
#[derive(Debug, PartialEq)]
pub enum Took {
    Taken,
    /// The caller held it already: its name, purpose and minutes are the
    /// ones asked now.
    Renewed,
    /// In line, behind these, the holder first.
    Waiting(Vec<String>),
}

/// What `give` did.
#[derive(Debug, PartialEq)]
pub enum Gave {
    /// The caller's turn, given back.
    Given(Turn),
    /// Nothing to give: why, in a line.
    Nothing(String),
}

/// A machine's turn, its line and its last turn.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Book {
    pub turn: Option<Turn>,
    pub line: Vec<Waiter>,
    pub last: Option<Last>,
}

impl Book {
    /// The book from the values of `KEYS`, as VirtualBox gives them: empty
    /// where a key is unset. A value vma can't read counts as unset, so a
    /// damaged key frees the machine rather than holding it for good.
    pub fn read(values: [&str; 3]) -> Book {
        let json = |v: &str| Json::parse(v).ok();
        Book {
            turn: json(values[0]).as_ref().and_then(Turn::from_json),
            line: match json(values[1]) {
                Some(Json::Array(items)) => items.iter().filter_map(Waiter::from_json).collect(),
                _ => Vec::new(),
            },
            last: json(values[2]).as_ref().and_then(Last::from_json),
        }
    }

    /// The values of `KEYS`, empty where a key is to be unset.
    pub fn values(&self) -> [String; 3] {
        [
            self.turn
                .as_ref()
                .map_or(String::new(), |t| t.json().write()),
            if self.line.is_empty() {
                String::new()
            } else {
                Json::Array(self.line.iter().map(Waiter::json).collect()).write()
            },
            self.last
                .as_ref()
                .map_or(String::new(), |l| l.json().write()),
        ]
    }

    /// Ends a turn that lapsed or whose session is gone, and drops the
    /// waiters whose waiting process is gone. `alive` tells whether a key's
    /// process still runs.
    pub fn tidy(&mut self, now: u64, alive: &dyn Fn(&str) -> bool) {
        if let Some(t) = &self.turn {
            let ended = if !alive(&t.caller) {
                Some((now, End::Gone))
            } else if now >= t.ends() {
                Some((t.ends(), End::Lapsed))
            } else {
                None
            };
            if let Some((ended, how)) = ended {
                let t = self.turn.take().expect("a turn, looked at above");
                self.last = Some(Last {
                    name: t.name,
                    caller: t.caller,
                    since: t.since,
                    ended,
                    how,
                });
            }
        }
        self.line.retain(|w| alive(&w.waiting));
    }

    /// Whether `caller` may act with no change to the book: its turn, used
    /// a moment ago, lasting past a command that may take `busy` ms, and no
    /// stop or destroy (`ending`) while others wait.
    pub fn quick(&self, caller: &str, now: u64, busy: u64, ending: bool) -> bool {
        self.turn.as_ref().is_some_and(|t| {
            t.caller == caller
                && now < t.ends()
                && now.saturating_sub(t.used) < RENEW
                && now + busy <= t.ends()
        }) && !(ending && !self.line.is_empty())
    }

    /// `caller` about to act on the machine `machine` with a command that
    /// may take `busy` ms, one that stops or destroys it where
    /// `ending`: its turn renewed, or taken where nobody holds it and nobody
    /// waits before it; refused otherwise, saying why and what to do.
    /// Called after `tidy`.
    pub fn act(
        &mut self,
        machine: &str,
        caller: &str,
        now: u64,
        busy: u64,
        ending: bool,
    ) -> Result<Acted, String> {
        let Some(t) = &self.turn else {
            if let Some(first) = self.line.first().filter(|w| w.caller != caller) {
                return Err(self.waits_first(machine, first));
            }
            let name = self
                .line
                .iter()
                .find(|w| w.caller == caller)
                .and_then(|w| w.name.clone());
            self.line.retain(|w| w.caller != caller);
            let mut turn = Turn {
                name,
                purpose: None,
                caller: caller.to_string(),
                since: now,
                used: now,
                minutes: MINUTES,
                busy: 0,
            };
            if now + busy > turn.ends() {
                turn.busy = now + busy;
            }
            self.turn = Some(turn);
            return Ok(Acted::Took);
        };
        if t.caller != caller {
            return Err(self.refusal(machine, caller, now));
        }
        if ending && let Some(first) = self.line.first() {
            return Err(format!(
                "{} waits in line for {machine}: vma give hands it over as it is; stop or \
                 destroy it only once nobody waits",
                who(&first.name)
            ));
        }
        let t = self.turn.as_mut().expect("a turn, looked at above");
        if now.saturating_sub(t.used) < RENEW && now + busy <= t.ends() {
            return Ok(Acted::Same);
        }
        t.used = now;
        if now + busy > t.ends() {
            t.busy = now + busy;
        }
        Ok(Acted::Renewed)
    }

    /// `caller`'s command done, one whose time until `end` held its turn
    /// past its minutes: from now on, its minutes hold it, unless another
    /// command of the caller's holds it longer still. Whether the book
    /// changed.
    pub fn done(&mut self, caller: &str, end: u64, now: u64) -> bool {
        match &mut self.turn {
            Some(t) if t.caller == caller && t.busy == end => {
                t.busy = 0;
                t.used = now;
                true
            }
            _ => false,
        }
    }

    /// The time a command that may take `busy` ms holds `caller`'s turn
    /// until, where it holds it past the turn's minutes: what `done` takes
    /// once the command ends.
    pub fn held_until(&self, caller: &str, now: u64, busy: u64) -> Option<u64> {
        self.turn
            .as_ref()
            .filter(|t| t.caller == caller && busy > 0 && t.busy == now + busy)
            .map(|t| t.busy)
    }

    /// `caller` reading the machine: its turn, if it holds one, written as
    /// used where it wasn't a moment ago. Whether the book changed.
    pub fn look(&mut self, caller: &str, now: u64) -> bool {
        match &mut self.turn {
            Some(t)
                if t.caller == caller && now < t.ends() && now.saturating_sub(t.used) >= RENEW =>
            {
                t.used = now;
                true
            }
            _ => false,
        }
    }

    /// `take`, by `caller`, whose process `waiting` waits where it must.
    /// Called after `tidy`.
    pub fn take(
        &mut self,
        machine: &str,
        caller: &str,
        waiting: &str,
        ask: &Ask,
        now: u64,
    ) -> Result<Took, String> {
        if let Some(t) = self.turn.as_mut().filter(|t| t.caller == caller) {
            t.name = Some(ask.name.clone());
            t.purpose = ask.purpose.clone();
            t.minutes = ask.minutes;
            t.used = now;
            return Ok(Took::Renewed);
        }
        let first = self.line.first().is_none_or(|w| w.caller == caller);
        if (self.turn.is_none() && first) || ask.force {
            if let Some(old) = self.turn.take() {
                self.last = Some(Last {
                    name: old.name,
                    caller: old.caller,
                    since: old.since,
                    ended: now,
                    how: End::Taken(Some(ask.name.clone())),
                });
            }
            self.line.retain(|w| w.caller != caller);
            self.turn = Some(Turn {
                name: Some(ask.name.clone()),
                purpose: ask.purpose.clone(),
                caller: caller.to_string(),
                since: now,
                used: now,
                minutes: ask.minutes,
                busy: 0,
            });
            return Ok(Took::Taken);
        }
        if !ask.wait {
            return Err(match (&self.turn, self.line.first()) {
                (None, Some(w)) => self.waits_first(machine, w),
                _ => self.refusal(machine, caller, now),
            });
        }
        match self.line.iter_mut().find(|w| w.caller == caller) {
            Some(w) => {
                w.name = Some(ask.name.clone());
                w.waiting = waiting.to_string();
            }
            None => self.line.push(Waiter {
                name: Some(ask.name.clone()),
                caller: caller.to_string(),
                waiting: waiting.to_string(),
                since: now,
            }),
        }
        let holder = self.turn.iter().map(|t| who(&t.name));
        let before = self
            .line
            .iter()
            .take_while(|w| w.caller != caller)
            .map(|w| who(&w.name));
        Ok(Took::Waiting(holder.chain(before).collect()))
    }

    /// `caller` out of the line, as a wait that ends without the turn.
    pub fn leave(&mut self, caller: &str) {
        self.line.retain(|w| w.caller != caller);
    }

    /// `give`, by `caller`: its turn ended, and its place in line left.
    pub fn give(&mut self, machine: &str, caller: &str, now: u64) -> Gave {
        let waited = self.line.iter().any(|w| w.caller == caller);
        self.leave(caller);
        match &self.turn {
            Some(t) if t.caller == caller => {
                let t = self.turn.take().expect("a turn, looked at above");
                self.last = Some(Last {
                    name: t.name.clone(),
                    caller: t.caller.clone(),
                    since: t.since,
                    ended: now,
                    how: End::Given,
                });
                Gave::Given(t)
            }
            _ if waited => Gave::Nothing(format!("you left the line for {machine}")),
            Some(t) => Gave::Nothing(format!(
                "{machine} is taken by {}, not by you: nothing to give",
                who(&t.name)
            )),
            None => match &self.last {
                Some(l) if l.caller == caller => Gave::Nothing(format!(
                    "your turn on {machine} was {}: nothing to give",
                    l.ending(now)
                )),
                _ => Gave::Nothing(format!("nobody has {machine}'s turn: nothing to give")),
            },
        }
    }

    /// The book as `status` says it to `caller`: the turn, the line, the
    /// last turn.
    pub fn lines(&self, caller: &str, now: u64) -> Vec<(&'static str, String)> {
        let mut lines = vec![(
            "turn",
            match &self.turn {
                None => "free".to_string(),
                Some(t) => format!(
                    "{}{}{}, for {} now; free once unused for {} more",
                    who(&t.name),
                    if t.caller == caller { " (yours)" } else { "" },
                    t.purpose
                        .as_ref()
                        .map_or(String::new(), |p| format!(", for {p}")),
                    span(now.saturating_sub(t.since)),
                    span(t.ends().saturating_sub(now)),
                ),
            },
        )];
        if !self.line.is_empty() {
            let names: Vec<String> = self
                .line
                .iter()
                .map(|w| {
                    let you = if w.caller == caller { " (you)" } else { "" };
                    format!("{}{you}", who(&w.name))
                })
                .collect();
            lines.push(("waiting", names.join(", ")));
        }
        if let Some(l) = &self.last {
            lines.push(("last turn", format!("{}, {}", who(&l.name), l.ending(now))));
        }
        lines
    }

    /// What `take` says once it has the turn: whose it is, how it ends,
    /// and the last turn, where it wasn't the caller's own.
    pub fn taken(&self, machine: &str, caller: &str, now: u64) -> Vec<String> {
        let mut lines = Vec::new();
        if let Some(t) = &self.turn {
            lines.push(format!(
                "{machine} is yours, {}: vma give hands it back; unused for {} min, it lapses",
                who(&t.name),
                t.minutes
            ));
        }
        if let Some(l) = self.last.as_ref().filter(|l| l.caller != caller) {
            lines.push(format!(
                "the last turn: {}, {}",
                who(&l.name),
                l.ending(now)
            ));
        }
        lines
    }

    /// What a command says once it took the turn as nobody held it.
    pub fn took(&self, machine: &str, caller: &str, now: u64) -> Vec<String> {
        let mut lines = vec![format!(
            "{machine}'s turn is yours now, as nobody held it: vma take NAME gives others your \
             name, vma give hands it back; unused for {MINUTES} min, it lapses"
        )];
        lines.extend(self.taken(machine, caller, now).into_iter().skip(1));
        lines
    }

    /// Why `caller` may not act: whose turn it is, since when, how it ends,
    /// and how to wait for it.
    fn refusal(&self, machine: &str, caller: &str, now: u64) -> String {
        let t = self.turn.as_ref().expect("a refusal is for a turn held");
        let yours = match &self.last {
            Some(l) if l.caller == caller => match &l.how {
                End::Taken(by) => format!(
                    "your turn on {machine} was taken by {} {} ago; ",
                    who(by),
                    span(now.saturating_sub(l.ended))
                ),
                End::Lapsed => format!(
                    "your turn on {machine} lapsed {} ago, unused; ",
                    span(now.saturating_sub(l.ended))
                ),
                _ => String::new(),
            },
            _ => String::new(),
        };
        format!(
            "{yours}{machine} is taken by {}{}, for {} now; it is free once given back, once \
             unused for {} more, or once that session ends: vma take NAME --wait waits in line \
             for it",
            who(&t.name),
            t.purpose
                .as_ref()
                .map_or(String::new(), |p| format!(" for {p}")),
            span(now.saturating_sub(t.since)),
            span(t.ends().saturating_sub(now)),
        )
    }

    fn waits_first(&self, machine: &str, first: &Waiter) -> String {
        format!(
            "{machine} is free, but {} waits in line for it: vma take NAME --wait waits in line \
             too",
            who(&first.name)
        )
    }
}

/// The windows still open that opened between `since` and `until`, by the
/// age the agent inside gives each, at `now`, the time the agent was asked:
/// a window's age, counted when the agent answers, makes it look a little
/// older, so one opened just before a turn is never taken for the turn's.
pub fn opened(windows: &[Window], since: u64, until: u64, now: u64) -> Vec<&Window> {
    windows
        .iter()
        .filter(|w| {
            w.age.is_some_and(|age| {
                let at = now.saturating_sub(age);
                at >= since && at <= until + LATE
            })
        })
        .collect()
}

/// A holder or waiter as named to others.
fn who(name: &Option<String>) -> String {
    name.clone()
        .unwrap_or_else(|| "a session that gave no name".into())
}

/// A span of milliseconds in words, rounded down: `40 s`, `3 min`,
/// `2 h 5 min`.
pub fn span(ms: u64) -> String {
    let seconds = ms / 1000;
    match seconds {
        0..60 => format!("{seconds} s"),
        60..3600 => format!("{} min", seconds / 60),
        _ => match (seconds / 3600, seconds % 3600 / 60) {
            (h, 0) => format!("{h} h"),
            (h, m) => format!("{h} h {m} min"),
        },
    }
}

fn text(json: &Json, key: &str) -> Option<String> {
    json.get(key).and_then(Json::as_str).map(String::from)
}

fn whole(json: &Json, key: &str) -> Option<u64> {
    json.get(key)
        .and_then(Json::as_i64)
        .and_then(|n| u64::try_from(n).ok())
}

#[cfg(test)]
mod tests;
