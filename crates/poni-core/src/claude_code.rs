//! Claude Code sessions on the island (`specs/claude-code-sessions`).
//!
//! Claude Code runs the island's exe as a hook (`dynamic-island.exe
//! --claude-hook`) on session events and hands it a JSON object on stdin.
//! That process keeps a few fields ([`from_hook_input`]), sends them to the
//! running island as one small message ([`encode`], `WM_COPYDATA` with
//! [`COPYDATA_ID`]) and exits. The island reads it back ([`parse_message`])
//! and keeps a table of sessions ([`Sessions`]).
//!
//! The hooks themselves live in Claude Code's `settings.json`;
//! [`install_hooks`] and [`remove_hooks`] edit that text and leave the rest of
//! the file as it was. Everything here is pure: no files, no windows.

use serde_json::{json, Map, Value};

/// `WM_COPYDATA`'s `dwData` for these messages ("DICL").
pub const COPYDATA_ID: usize = 0x4449_434C;
/// The longest message the island reads.
pub const MESSAGE_MAX: usize = 2048;
/// Where the Claude app puts a chat's name for the chat's processes.
pub const CHAT_ENV: &str = "CLAUDE_CODE_HOST_SESSION_ID";
/// The exe's flag for hook mode; also how our hook entries are recognised.
pub const HOOK_ARG: &str = "--claude-hook";
/// The exe's flag for the hook that waits for the person's answer to a
/// permission request ([`crate::claude_ask`]).
pub const ASK_ARG: &str = "--claude-ask";
/// Seconds that hook may take; it gives up a little earlier by itself.
pub const ASK_TIMEOUT_S: u64 = 310;
/// The hook events the island listens to.
pub const EVENTS: [&str; 7] = ["SessionStart", "UserPromptSubmit", "PreToolUse", "PostToolUse", "Notification", "Stop", "SessionEnd"];
/// A working session with no event for this long counts as idle: an
/// interrupted turn (Esc) sends no `Stop`.
pub const IDLE_AFTER: f64 = 20.0 * 60.0;
/// Any session with no event for this long is forgotten (closed without
/// `SessionEnd`).
pub const FORGET_AFTER: f64 = 6.0 * 3600.0;
/// The table keeps at most this many sessions; the oldest goes first.
/// A Stop this soon after the session's last event is the same finish.
pub const STOP_AGAIN_AFTER: f64 = 2.0;
pub const MAX_SESSIONS: usize = 32;
const PROJECT_MAX: usize = 64;
const SESSION_MAX: usize = 80;
/// A task or an action is cut to this many characters.
const DETAIL_MAX: usize = 100;

/// What a hook event means for its session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Start,
    Prompt,
    /// A tool is about to run (`PreToolUse`): the session's action.
    Doing,
    /// A tool ran (`PostToolUse`): working again after a permission prompt.
    Tool,
    Waiting,
    Stop,
    End,
}

impl Kind {
    fn code(self) -> &'static str {
        match self {
            Kind::Start => "start",
            Kind::Prompt => "prompt",
            Kind::Doing => "doing",
            Kind::Tool => "tool",
            Kind::Waiting => "wait",
            Kind::Stop => "stop",
            Kind::End => "end",
        }
    }

    fn from_code(s: &str) -> Option<Self> {
        Some(match s {
            "start" => Kind::Start,
            "prompt" => Kind::Prompt,
            "doing" => Kind::Doing,
            "tool" => Kind::Tool,
            "wait" => Kind::Waiting,
            "stop" => Kind::Stop,
            "end" => Kind::End,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HookEvent {
    pub session: String,
    /// The last part of the session's working folder.
    pub project: String,
    pub kind: Kind,
    /// The prompt's first line (`Prompt`), the action (`Doing`) or what the
    /// session waits for (`Waiting`); empty otherwise.
    pub detail: String,
    /// The window the session runs in (a terminal, the Claude app), as a
    /// number; 0 when unknown. Hook mode finds it on `Start` and `Prompt`.
    pub window: u64,
    /// The session's Claude Code process; 0 when unknown. Hook mode finds it
    /// on `Start`, `Prompt` and `Waiting`.
    pub process: u32,
    /// Its chat in the Claude app ([`chat_of`]); 0 for a terminal's session.
    pub chat: u128,
    /// Which tool call ran (`Tool`), as [`call_hash`]; 0 otherwise.
    pub call: u64,
}

/// A number for one tool call, the same in `PermissionRequest` and
/// `PostToolUse`: those have no id in common (FNV-1a over both, as Claude
/// Code wrote them).
pub fn call_hash(tool: &str, input: &Value) -> u64 {
    let text = input.to_string();
    let h = tool.bytes().chain([0]).chain(text.bytes()).fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3));
    h.max(1)
}

fn cut(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// "C:\Users\me\code\island\" → "island". A worktree the Claude app
/// made (`<project>\.claude\worktrees\<random-name>`) is named for its
/// project; a chat without a folder (`scratch-<date>-<id>`) is "No project".
pub fn project_name(cwd: &str) -> String {
    let t = cwd.trim_end_matches(['/', '\\']);
    let parts: Vec<&str> = t.split(['/', '\\']).filter(|p| !p.is_empty()).collect();
    if let Some(i) = parts.windows(2).rposition(|w| w[0] == ".claude" && w[1] == "worktrees") {
        if i > 0 {
            return cut(parts[i - 1], PROJECT_MAX);
        }
    }
    let name = parts.last().copied().unwrap_or("");
    if name.starts_with("scratch-") && name.len() > "scratch-".len() + 10 && name.as_bytes()["scratch-".len()].is_ascii_digit() {
        return "No project".to_string();
    }
    cut(if name.is_empty() { t } else { name }, PROJECT_MAX)
}

fn first_line(s: &str) -> String {
    cut(s.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or(""), DETAIL_MAX)
}

fn file_name(p: &str) -> &str {
    p.rsplit(['/', '\\']).next().unwrap_or(p)
}

fn host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    rest.split(['/', '?', '#']).next().unwrap_or(rest)
}

/// What a session does, from the tool it is about to run: "Editing app.rs",
/// "Running: Build the app", "Using <tool>".
pub fn action_of(tool: &str, input: &Value) -> String {
    let s = |k: &str| input.get(k).and_then(Value::as_str).unwrap_or("").trim();
    let a = match tool {
        "Edit" | "MultiEdit" | "Write" => format!("Editing {}", file_name(s("file_path"))),
        "NotebookEdit" => format!("Editing {}", file_name(s("notebook_path"))),
        "Read" => format!("Reading {}", file_name(s("file_path"))),
        "Bash" | "PowerShell" => {
            let d = s("description");
            format!("Running: {}", first_line(if d.is_empty() { s("command") } else { d }))
        }
        "Grep" | "Glob" => format!("Searching: {}", s("pattern")),
        "WebFetch" => format!("Fetching {}", host(s("url"))),
        "WebSearch" => format!("Searching the web: {}", s("query")),
        "Task" | "Agent" => format!("Running an agent: {}", s("description")),
        "TodoWrite" => "Updating its plan".to_string(),
        t if t.starts_with("mcp__") => format!("Using {}", t.rsplit("__").next().unwrap_or(t)),
        t => format!("Using {t}"),
    };
    cut(a.trim_end_matches([':', ' ']), DETAIL_MAX)
}

/// Read Claude Code's hook input. `None`: an event the island doesn't use
/// (or not a hook's input at all).
pub fn from_hook_input(stdin: &[u8]) -> Option<HookEvent> {
    let v: Value = serde_json::from_slice(stdin).ok()?;
    let kind = match v.get("hook_event_name")?.as_str()? {
        "SessionStart" => Kind::Start,
        "UserPromptSubmit" => Kind::Prompt,
        "PreToolUse" => Kind::Doing,
        "PostToolUse" => Kind::Tool,
        "PermissionRequest" => Kind::Waiting,
        "Notification" => match v.get("notification_type").and_then(Value::as_str) {
            Some("permission_prompt" | "elicitation_dialog") => Kind::Waiting,
            Some(_) => return None,
            // Versions without the type: only the message tells.
            None if v.get("message").and_then(Value::as_str).is_some_and(|m| m.contains("permission")) => Kind::Waiting,
            None => return None,
        },
        "Stop" => Kind::Stop,
        "SessionEnd" => Kind::End,
        _ => return None,
    };
    let session = v.get("session_id")?.as_str()?;
    if session.is_empty() {
        return None;
    }
    let project = v.get("cwd").and_then(Value::as_str).map(project_name).unwrap_or_default();
    let text = |k: &str| v.get(k).and_then(Value::as_str).map(first_line).unwrap_or_default();
    let detail = match kind {
        Kind::Prompt => text("prompt"),
        Kind::Doing => action_of(v.get("tool_name").and_then(Value::as_str).unwrap_or(""), v.get("tool_input").unwrap_or(&Value::Null)),
        Kind::Waiting => text("message"),
        _ => String::new(),
    };
    let call = match (kind, v.get("tool_name").and_then(Value::as_str)) {
        (Kind::Tool, Some(t)) => call_hash(t, v.get("tool_input").unwrap_or(&Value::Null)),
        _ => 0,
    };
    Some(HookEvent { session: cut(session, SESSION_MAX), project, kind, detail, window: 0, process: 0, chat: 0, call })
}

/// The Claude app's own number for a chat, `local_` and a UUID, as it gives it
/// to the processes of that chat in [`CHAT_ENV`]. 0: anything else. Kept as a
/// number, so nothing but a chat can get into [`chat_link`].
pub fn chat_of(name: &str) -> u128 {
    let Some(uuid) = name.strip_prefix("local_") else { return 0 };
    let dashes = uuid.len() == 36 && uuid.bytes().enumerate().all(|(i, b)| if matches!(i, 8 | 13 | 18 | 23) { b == b'-' } else { b.is_ascii_hexdigit() });
    if dashes { u128::from_str_radix(&uuid.replace('-', ""), 16).unwrap_or(0) } else { 0 }
}

/// [`chat_of`] back to the app's name; empty for 0.
fn chat_name(chat: u128) -> String {
    if chat == 0 {
        return String::new();
    }
    let h = format!("{chat:032x}");
    format!("local_{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..])
}

/// The link that opens the Claude app at `chat` (the one the app itself gives
/// for a chat); without a chat, just the app.
pub fn chat_link(chat: u128) -> String {
    if chat == 0 { "claude://".into() } else { format!("claude://claude.ai/epitaxy/{}", chat_name(chat)) }
}

/// The message hook mode sends: `{"v":1,"s":…,"p":…,"k":…}`.
pub fn encode(e: &HookEvent) -> Vec<u8> {
    json!({"v": 1, "s": e.session, "p": e.project, "k": e.kind.code(), "d": e.detail, "w": e.window, "o": e.process, "h": chat_name(e.chat), "c": e.call}).to_string().into_bytes()
}

/// The message that a permission request waits behind the pipe `token`.
pub fn encode_ask(token: &str) -> Vec<u8> {
    json!({"v": 1, "ask": token}).to_string().into_bytes()
}

/// Read [`encode_ask`]'s message: 32 hex digits, nothing else.
pub fn parse_ask(bytes: &[u8]) -> Option<String> {
    if bytes.len() > MESSAGE_MAX {
        return None;
    }
    let v: Value = serde_json::from_slice(bytes).ok()?;
    let t = v.get("ask")?.as_str()?;
    (t.len() == 32 && t.bytes().all(|b| b.is_ascii_hexdigit())).then(|| t.to_string())
}

/// Read one message; anything else (too long, not ours) is `None`.
pub fn parse_message(bytes: &[u8]) -> Option<HookEvent> {
    if bytes.len() > MESSAGE_MAX {
        return None;
    }
    let v: Value = serde_json::from_slice(bytes).ok()?;
    if v.get("v")?.as_u64()? < 1 {
        return None;
    }
    let session = v.get("s")?.as_str()?;
    if session.is_empty() {
        return None;
    }
    let project = v.get("p").and_then(Value::as_str).unwrap_or("");
    let kind = Kind::from_code(v.get("k")?.as_str()?)?;
    let detail = cut(v.get("d").and_then(Value::as_str).unwrap_or(""), DETAIL_MAX);
    let window = v.get("w").and_then(Value::as_u64).unwrap_or(0);
    let process = v.get("o").and_then(Value::as_u64).and_then(|p| u32::try_from(p).ok()).unwrap_or(0);
    let chat = v.get("h").and_then(Value::as_str).map_or(0, chat_of);
    let call = v.get("c").and_then(Value::as_u64).unwrap_or(0);
    Some(HookEvent { session: cut(session, SESSION_MAX), project: cut(project, PROJECT_MAX), kind, detail, window, process, chat, call })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Idle,
    Working,
    Waiting,
    Done,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    pub id: String,
    pub project: String,
    /// The person's last prompt, first line.
    pub task: String,
    /// What it does now (working) or waits for (waiting); empty when done.
    pub action: String,
    /// Its window (`HookEvent::window`); 0 when unknown.
    pub window: u64,
    /// Its Claude Code process (`HookEvent::process`); 0 when unknown.
    pub process: u32,
    /// Its chat in the Claude app (`HookEvent::chat`); 0 when it has none.
    pub chat: u128,
    pub state: State,
    /// When `state` last changed (the tab's "2 min ago").
    pub changed_at: f64,
    /// The last event of any kind (staleness).
    pub seen_at: f64,
}

impl Session {
    /// The state to show: a working session gone quiet for [`IDLE_AFTER`] is idle.
    pub fn shown_state(&self, now: f64) -> State {
        if self.state == State::Working && now - self.seen_at >= IDLE_AFTER {
            State::Idle
        } else {
            self.state
        }
    }
}

/// What an event changed that the person should hear about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    None,
    NowWaiting,
    NowDone,
}

/// The known sessions, the latest event first.
#[derive(Clone, Debug, Default)]
pub struct Sessions {
    list: Vec<Session>,
}

impl Sessions {
    pub fn apply(&mut self, e: HookEvent, now: f64) -> Change {
        let old = self.list.iter().position(|s| s.id == e.session).map(|i| self.list.remove(i));
        let state = match e.kind {
            Kind::End => return Change::None,
            Kind::Start => State::Idle,
            Kind::Prompt | Kind::Doing | Kind::Tool => State::Working,
            Kind::Waiting => State::Waiting,
            Kind::Stop => State::Done,
        };
        let prev = old.as_ref().map(|s| s.state);
        let prev_seen = old.as_ref().map_or(f64::NEG_INFINITY, |s| s.seen_at);
        let mut s = old.unwrap_or(Session { id: e.session, project: String::new(), task: String::new(), action: String::new(), window: 0, process: 0, chat: 0, state, changed_at: now, seen_at: now });
        if !e.project.is_empty() {
            s.project = e.project;
        }
        if e.window != 0 {
            s.window = e.window;
        }
        if e.process != 0 {
            s.process = e.process;
        }
        if e.chat != 0 {
            s.chat = e.chat;
        }
        match e.kind {
            Kind::Prompt => {
                s.task = e.detail;
                s.action.clear();
            }
            Kind::Doing | Kind::Waiting if !e.detail.is_empty() => s.action = e.detail,
            Kind::Stop | Kind::Start => s.action.clear(),
            _ => {}
        }
        if prev != Some(state) {
            s.state = state;
            s.changed_at = now;
        }
        s.seen_at = now;
        self.list.insert(0, s);
        self.list.truncate(MAX_SESSIONS);
        match state {
            State::Waiting if prev != Some(State::Waiting) => Change::NowWaiting,
            // Every turn ends with one Stop, also a turn that began without a
            // prompt (Claude carrying on by itself after a background task):
            // a Stop after a Stop is a new finish unless it comes right after.
            State::Done if prev != Some(State::Done) || now - prev_seen >= STOP_AGAIN_AFTER => Change::NowDone,
            _ => Change::None,
        }
    }

    /// Forget sessions quiet for [`FORGET_AFTER`].
    pub fn prune(&mut self, now: f64) {
        self.list.retain(|s| now - s.seen_at < FORGET_AFTER);
    }

    /// Sessions working (not gone quiet) or waiting: the pill's count.
    pub fn active(&self, now: f64) -> usize {
        self.list.iter().filter(|s| matches!(s.shown_state(now), State::Working | State::Waiting)).count()
    }

    pub fn any_waiting(&self) -> bool {
        self.list.iter().any(|s| s.state == State::Waiting)
    }

    /// The session that waited last (the pill's), and how many wait in all.
    pub fn waiting(&self) -> (Option<&Session>, usize) {
        let mut w = self.list.iter().filter(|s| s.state == State::Waiting);
        let first = w.next();
        (first, first.map_or(0, |_| 1 + w.count()))
    }

    /// The next moment something changes by itself (a working session goes
    /// idle, a session is forgotten); `None` with no sessions.
    pub fn next_deadline(&self, now: f64) -> Option<f64> {
        self.list
            .iter()
            .flat_map(|s| {
                let idle = (s.state == State::Working && now < s.seen_at + IDLE_AFTER).then_some(s.seen_at + IDLE_AFTER);
                [idle, Some(s.seen_at + FORGET_AFTER)]
            })
            .flatten()
            .reduce(f64::min)
    }

    /// The Claude Code processes to follow: those of sessions not finished.
    pub fn processes(&self) -> impl Iterator<Item = u32> + '_ {
        self.list.iter().filter(|s| s.state != State::Done && s.process != 0).map(|s| s.process)
    }

    /// Process `pid` is gone: its unfinished sessions go too, and are given
    /// back. A finished one stays: its row still leads to its chat.
    pub fn process_ended(&mut self, pid: u32) -> Vec<Session> {
        let (gone, left) = std::mem::take(&mut self.list).into_iter().partition(|s| pid != 0 && s.process == pid && s.state != State::Done);
        self.list = left;
        gone
    }

    pub fn list(&self) -> &[Session] {
        &self.list
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    pub fn clear(&mut self) {
        self.list.clear();
    }
}

/// Why Claude Code's settings couldn't be changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HookError {
    /// The file isn't valid JSON.
    NotJson,
    /// It is JSON, but not an object (or its `hooks` isn't one).
    NotObject,
}

impl std::fmt::Display for HookError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            HookError::NotJson => "settings.json is not valid JSON",
            HookError::NotObject => "settings.json has an unexpected shape",
        })
    }
}

/// The hook command for the exe at `exe`: quoted, with forward slashes, so
/// the shell Claude Code uses on Windows (Git Bash) runs it as is.
pub fn hook_command(exe: &str) -> String {
    format!("\"{}\" {HOOK_ARG}", exe.replace('\\', "/"))
}

/// The waiting hook's command for the exe at `exe`.
pub fn ask_command(exe: &str) -> String {
    format!("\"{}\" {ASK_ARG}", exe.replace('\\', "/"))
}

fn is_ours(h: &Value) -> bool {
    h.get("command").and_then(Value::as_str).map(str::trim_end).is_some_and(|c| c.ends_with(HOOK_ARG) || c.ends_with(ASK_ARG))
}

fn parse_root(text: &str) -> Result<Map<String, Value>, HookError> {
    let text = text.trim_start_matches('\u{feff}');
    if text.trim().is_empty() {
        return Ok(Map::new());
    }
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(m)) => Ok(m),
        Ok(_) => Err(HookError::NotObject),
        Err(_) => Err(HookError::NotJson),
    }
}

/// Take our entries out; drop only the groups, event lists and `hooks`
/// object that this emptied, so anything else stays exactly as it was.
fn strip(root: &mut Map<String, Value>) -> Result<(), HookError> {
    let emptied_hooks = match root.get_mut("hooks") {
        None => return Ok(()),
        Some(Value::Object(hooks)) => {
            let before = hooks.len();
            let mut emptied_events = Vec::new();
            for (event, groups) in hooks.iter_mut() {
                let Value::Array(groups) = groups else { continue };
                let n = groups.len();
                groups.retain_mut(|g| match g.get_mut("hooks") {
                    Some(Value::Array(hs)) => {
                        let had = hs.len();
                        hs.retain(|h| !is_ours(h));
                        !(had > 0 && hs.is_empty())
                    }
                    _ => true,
                });
                if n > 0 && groups.is_empty() {
                    emptied_events.push(event.clone());
                }
            }
            hooks.retain(|k, _| !emptied_events.contains(k));
            before > 0 && hooks.is_empty()
        }
        Some(_) => return Err(HookError::NotObject),
    };
    if emptied_hooks {
        root.retain(|k, _| k != "hooks");
    }
    Ok(())
}

fn to_text(root: Map<String, Value>) -> String {
    let mut s = serde_json::to_string_pretty(&Value::Object(root)).unwrap_or_default();
    s.push('\n');
    s
}

/// Claude Code's settings text with the island's hooks (old ones replaced,
/// so a moved exe gets its new path). `ask`: the command of the hook that
/// waits for answers to permission requests, when the person wants it.
pub fn install_hooks(settings: &str, command: &str, ask: Option<&str>) -> Result<String, HookError> {
    let mut root = parse_root(settings)?;
    strip(&mut root)?;
    let Value::Object(hooks) = root.entry("hooks").or_insert_with(|| Value::Object(Map::new())) else { return Err(HookError::NotObject) };
    for event in EVENTS {
        let mut group = json!({"hooks": [{"type": "command", "command": command, "timeout": 5}]});
        if event.ends_with("ToolUse") {
            group["matcher"] = json!("*");
        }
        match hooks.entry(event).or_insert_with(|| Value::Array(Vec::new())) {
            Value::Array(groups) => groups.push(group),
            _ => return Err(HookError::NotObject),
        }
    }
    if let Some(ask) = ask {
        let group = json!({"matcher": "*", "hooks": [{"type": "command", "command": ask, "timeout": ASK_TIMEOUT_S}]});
        match hooks.entry("PermissionRequest").or_insert_with(|| Value::Array(Vec::new())) {
            Value::Array(groups) => groups.push(group),
            _ => return Err(HookError::NotObject),
        }
    }
    Ok(to_text(root))
}

/// Claude Code's settings text without the island's hooks.
pub fn remove_hooks(settings: &str) -> Result<String, HookError> {
    let mut root = parse_root(settings)?;
    strip(&mut root)?;
    Ok(to_text(root))
}

/// Whether the settings text has the island's hooks for `command`, and the
/// waiting one for `ask` (`None`: whether it is absent).
pub fn has_hooks(settings: &str, command: &str, ask: Option<&str>) -> bool {
    let Ok(root) = parse_root(settings) else { return false };
    let Some(Value::Object(hooks)) = root.get("hooks") else { return false };
    let commands = |event: &str| -> Vec<&str> {
        let groups = hooks.get(event).and_then(Value::as_array).into_iter().flatten();
        groups.filter_map(|g| g.get("hooks").and_then(Value::as_array)).flatten().filter_map(|h| h.get("command").and_then(Value::as_str)).collect()
    };
    let asking = commands("PermissionRequest");
    let ask_ok = match ask {
        Some(a) => asking.contains(&a),
        None => !asking.iter().any(|c| c.trim_end().ends_with(ASK_ARG)),
    };
    ask_ok && EVENTS.iter().all(|e| commands(e).contains(&command))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(event: &str, extra: &str) -> Vec<u8> {
        format!(r#"{{"session_id":"abc","cwd":"C:\\Users\\me\\code\\island","hook_event_name":"{event}"{extra}}}"#).into_bytes()
    }

    fn ev(kind: Kind) -> HookEvent {
        HookEvent { session: "abc".into(), project: "island".into(), kind, detail: String::new(), window: 0, process: 0, chat: 0, call: 0 }
    }

    #[test]
    fn reads_hook_input() {
        assert_eq!(from_hook_input(&input("UserPromptSubmit", r#","prompt":"\n  fix the cursor\nand more""#)).unwrap().detail, "fix the cursor");
        assert_eq!(from_hook_input(&input("PostToolUse", r#","tool_name":"Bash""#)).unwrap().kind, Kind::Tool);
        let doing = from_hook_input(&input("PreToolUse", r#","tool_name":"Edit","tool_input":{"file_path":"C:\\x\\app.rs"}"#)).unwrap();
        assert_eq!((doing.kind, doing.detail.as_str()), (Kind::Doing, "Editing app.rs"));
        let wait = from_hook_input(&input("Notification", r#","notification_type":"permission_prompt","message":"Claude needs your permission to use Bash""#)).unwrap();
        assert_eq!(wait.detail, "Claude needs your permission to use Bash");
        assert_eq!(from_hook_input(&input("Stop", "")).unwrap().kind, Kind::Stop);
        assert_eq!(from_hook_input(&input("SessionEnd", "")).unwrap().kind, Kind::End);
        assert_eq!(from_hook_input(&input("SessionStart", "")).unwrap().kind, Kind::Start);
        assert_eq!(from_hook_input(&input("Notification", r#","notification_type":"permission_prompt""#)).unwrap().kind, Kind::Waiting);
        assert_eq!(from_hook_input(&input("Notification", r#","notification_type":"elicitation_dialog""#)).unwrap().kind, Kind::Waiting);
        assert_eq!(from_hook_input(&input("Notification", r#","notification_type":"idle_prompt""#)), None);
        assert_eq!(from_hook_input(&input("Notification", r#","message":"Claude needs your permission to use Bash""#)).unwrap().kind, Kind::Waiting);
        assert_eq!(from_hook_input(&input("Notification", r#","message":"Claude is waiting for your input""#)), None);
        assert_eq!(from_hook_input(&input("PreCompact", "")), None);
        assert_eq!(from_hook_input(b"not json"), None);
        assert_eq!(from_hook_input(br#"{"hook_event_name":"Stop","session_id":""}"#), None);
    }

    #[test]
    fn actions_read_well() {
        let a = |tool: &str, input: Value| action_of(tool, &input);
        assert_eq!(a("Write", json!({"file_path": "/a/b/main.rs"})), "Editing main.rs");
        assert_eq!(a("Read", json!({"file_path": "C:\\x\\lib.rs"})), "Reading lib.rs");
        assert_eq!(a("Bash", json!({"command": "cargo test", "description": "Run the tests"})), "Running: Run the tests");
        assert_eq!(a("Bash", json!({"command": "cargo test\necho hi"})), "Running: cargo test");
        assert_eq!(a("Grep", json!({"pattern": "fn main"})), "Searching: fn main");
        assert_eq!(a("WebFetch", json!({"url": "https://docs.rs/serde/latest"})), "Fetching docs.rs");
        assert_eq!(a("Task", json!({"description": "Find the bug"})), "Running an agent: Find the bug");
        assert_eq!(a("TodoWrite", json!({})), "Updating its plan");
        assert_eq!(a("mcp__github__create_issue", json!({})), "Using create_issue");
        assert_eq!(a("Bash", Value::Null), "Running");
        assert_eq!(a("Bash", json!({"command": "x".repeat(300)})).chars().count(), DETAIL_MAX);
    }

    #[test]
    fn project_is_the_last_folder() {
        assert_eq!(project_name(r"C:\Users\me\code\island\"), "island");
        assert_eq!(project_name("/home/me/app"), "app");
        assert_eq!(project_name(r"C:\Users\me\code\island\.claude\worktrees\elated-babbage-e6e472"), "island");
        assert_eq!(project_name(r"C:\Users\me\AppData\scratch-2026-12-21-5d0c34"), "No project");
        assert_eq!(project_name("/home/me/scratch-notes"), "scratch-notes");
        assert_eq!(project_name(""), "");
        assert_eq!(project_name(&"x".repeat(200)).len(), PROJECT_MAX);
    }

    #[test]
    fn message_round_trip_and_bad_ones() {
        for k in [Kind::Start, Kind::Prompt, Kind::Doing, Kind::Tool, Kind::Waiting, Kind::Stop, Kind::End] {
            assert_eq!(parse_message(&encode(&ev(k))), Some(ev(k)));
        }
        let with = HookEvent { detail: "Editing app.rs".into(), window: 0x1_0042, ..ev(Kind::Doing) };
        assert_eq!(parse_message(&encode(&with)), Some(with));
        let long = HookEvent { session: "é".repeat(500), project: "ж".repeat(500), kind: Kind::Stop, detail: String::new(), window: 0, process: 0, chat: 0, call: 0 };
        let back = parse_message(&encode(&from_hook_input(&serde_json::to_vec(&json!({"session_id": long.session, "cwd": long.project, "hook_event_name": "Stop"})).unwrap()).unwrap())).unwrap();
        assert_eq!((back.session.chars().count(), back.project.chars().count()), (SESSION_MAX, PROJECT_MAX));
        for bad in [&b""[..], b"nope", br#"{"s":"a","k":"stop"}"#, br#"{"v":0,"s":"a","k":"stop"}"#, br#"{"v":1,"s":"","k":"stop"}"#, br#"{"v":1,"s":"a","k":"dance"}"#] {
            assert_eq!(parse_message(bad), None);
        }
        assert_eq!(parse_message(&vec![b' '; MESSAGE_MAX + 1]), None);
    }

    #[test]
    fn a_chat_is_a_number_or_nothing() {
        let name = "local_04ad2113-6e40-4979-bde0-11244608cf55";
        let chat = chat_of(name);
        assert_eq!(chat_link(chat), format!("claude://claude.ai/epitaxy/{name}"));
        assert_eq!(chat_link(0), "claude://");
        for bad in ["", "local_", "04ad2113-6e40-4979-bde0-11244608cf55", "local_../../login?x=1", "local_04ad2113-6e40-4979-bde0-11244608cf5é", "local_04ad21136e404979bde011244608cf55", "local_+4ad2113-6e40-4979-bde0-11244608cf55"] {
            assert_eq!(chat_of(bad), 0, "{bad}");
        }
        let with = HookEvent { chat, ..ev(Kind::Stop) };
        assert_eq!(parse_message(&encode(&with)), Some(with.clone()));
        // Later events without it keep it.
        let mut s = Sessions::default();
        s.apply(with, 0.0);
        s.apply(ev(Kind::Prompt), 1.0);
        assert_eq!(s.list()[0].chat, chat);
    }

    #[test]
    fn a_stopped_process_takes_its_unfinished_sessions() {
        let mut s = Sessions::default();
        let of = |id: &str, kind, process| HookEvent { session: id.into(), process, ..ev(kind) };
        assert_eq!(parse_message(&encode(&of("a", Kind::Prompt, 70))), Some(of("a", Kind::Prompt, 70)));
        s.apply(of("asks", Kind::Prompt, 70), 0.0);
        s.apply(of("asks", Kind::Waiting, 0), 1.0);
        s.apply(of("done", Kind::Prompt, 71), 1.0);
        s.apply(of("done", Kind::Stop, 0), 2.0);
        s.apply(of("other", Kind::Waiting, 72), 2.0);
        s.apply(of("unknown", Kind::Waiting, 0), 2.0);
        assert_eq!(s.processes().collect::<Vec<_>>(), [72, 70], "a finished one isn't followed");
        assert_eq!(s.waiting().1, 3);
        assert_eq!(s.process_ended(70).iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["asks"]);
        assert!(s.process_ended(71).is_empty());
        assert!(s.process_ended(0).is_empty());
        assert_eq!(s.list().iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["unknown", "other", "done"]);
        // Resumed in a new process: the old one's end doesn't touch it.
        s.apply(of("other", Kind::Start, 80), 3.0);
        assert!(s.process_ended(72).is_empty());
    }

    #[test]
    fn sessions_follow_events() {
        let mut s = Sessions::default();
        assert_eq!(s.apply(ev(Kind::Start), 0.0), Change::None);
        assert_eq!((s.active(0.0), s.any_waiting()), (0, false));
        assert_eq!(s.apply(ev(Kind::Prompt), 1.0), Change::None);
        assert_eq!(s.active(1.0), 1);
        assert_eq!(s.apply(ev(Kind::Waiting), 2.0), Change::NowWaiting);
        assert_eq!(s.apply(ev(Kind::Waiting), 2.5), Change::None, "no second notice");
        assert!(s.any_waiting());
        assert_eq!(s.apply(ev(Kind::Tool), 3.0), Change::None);
        assert!(!s.any_waiting());
        assert_eq!(s.list()[0].changed_at, 3.0);
        assert_eq!(s.apply(ev(Kind::Tool), 4.0), Change::None);
        assert_eq!(s.list()[0].changed_at, 3.0, "same state keeps its time");
        assert_eq!(s.waiting().1, 0);
        s.apply(HookEvent { detail: "Running: tests".into(), ..ev(Kind::Doing) }, 4.5);
        assert_eq!(s.list()[0].action, "Running: tests");
        assert_eq!(s.apply(ev(Kind::Stop), 5.0), Change::NowDone);
        assert_eq!(s.apply(ev(Kind::Stop), 5.5), Change::None, "a repeated Stop at once");
        assert_eq!(s.apply(ev(Kind::Stop), 30.0), Change::NowDone, "a turn with no prompt or tool");
        assert_eq!(s.list()[0].action, "", "done: no action");
        assert_eq!(s.active(5.0), 0);
        assert_eq!(s.list()[0].project, "island");
        s.apply(ev(Kind::End), 6.0);
        assert!(s.is_empty());
        // The task is the last prompt; waits name what they wait for.
        s.apply(HookEvent { detail: "fix the cursor".into(), ..ev(Kind::Prompt) }, 7.0);
        s.apply(HookEvent { detail: "Claude needs your permission".into(), ..ev(Kind::Waiting) }, 8.0);
        assert_eq!(s.list()[0].window, 0);
        s.apply(HookEvent { window: 77, detail: "fix the cursor".into(), ..ev(Kind::Prompt) }, 7.5);
        s.apply(HookEvent { detail: "Claude needs your permission".into(), ..ev(Kind::Waiting) }, 8.0);
        assert_eq!(s.list()[0].window, 77, "a later event without a window keeps it");
        let w = s.waiting();
        assert_eq!((w.0.unwrap().task.as_str(), w.0.unwrap().action.as_str(), w.1), ("fix the cursor", "Claude needs your permission", 1));
        s.apply(HookEvent { session: "x".into(), project: "other".into(), kind: Kind::Waiting, detail: String::new(), window: 0, process: 0, chat: 0, call: 0 }, 9.0);
        assert_eq!((s.waiting().0.unwrap().project.as_str(), s.waiting().1), ("other", 2));
    }

    #[test]
    fn latest_first_and_capped() {
        let mut s = Sessions::default();
        for i in 0..(MAX_SESSIONS + 3) {
            s.apply(HookEvent { session: i.to_string(), project: String::new(), kind: Kind::Prompt, detail: String::new(), window: 0, process: 0, chat: 0, call: 0 }, i as f64);
        }
        assert_eq!(s.list().len(), MAX_SESSIONS);
        assert_eq!(s.list()[0].id, (MAX_SESSIONS + 2).to_string());
        s.apply(HookEvent { session: "5".into(), project: String::new(), kind: Kind::Tool, detail: String::new(), window: 0, process: 0, chat: 0, call: 0 }, 100.0);
        assert_eq!(s.list()[0].id, "5");
    }

    #[test]
    fn quiet_sessions_go_idle_then_away() {
        let mut s = Sessions::default();
        s.apply(ev(Kind::Prompt), 0.0);
        assert_eq!(s.next_deadline(0.0), Some(IDLE_AFTER));
        assert_eq!(s.active(IDLE_AFTER - 1.0), 1);
        assert_eq!(s.active(IDLE_AFTER), 0);
        assert_eq!(s.list()[0].shown_state(IDLE_AFTER), State::Idle);
        assert_eq!(s.next_deadline(IDLE_AFTER), Some(FORGET_AFTER));
        s.prune(FORGET_AFTER - 1.0);
        assert!(!s.is_empty());
        s.prune(FORGET_AFTER);
        assert!(s.is_empty());
        assert_eq!(s.next_deadline(0.0), None);
        // Waiting never goes idle by itself.
        s.apply(ev(Kind::Waiting), 0.0);
        assert_eq!(s.active(IDLE_AFTER * 3.0), 1);
    }

    const CMD: &str = r#""C:/apps/dynamic-island.exe" --claude-hook"#;

    #[test]
    fn hook_command_is_quoted_with_forward_slashes() {
        assert_eq!(hook_command(r"C:\apps\dynamic-island.exe"), CMD);
    }

    #[test]
    fn install_into_empty_and_missing_files() {
        for text in ["", "  \n", "{}", "\u{feff}{}"] {
            let out = install_hooks(text, CMD, None).unwrap();
            assert!(has_hooks(&out, CMD, None), "{text:?}");
            let v: Value = serde_json::from_str(&out).unwrap();
            assert_eq!(v["hooks"]["PostToolUse"][0]["matcher"], "*");
            assert_eq!(v["hooks"]["PreToolUse"][0]["matcher"], "*");
            assert_eq!(v["hooks"]["Stop"][0]["hooks"][0]["timeout"], 5);
            assert_eq!(remove_hooks(&out).unwrap(), "{}\n");
        }
    }

    #[test]
    fn the_waiting_hook_has_its_own_switch() {
        const ASK: &str = "\"C:/Programs/dynamic-island.exe\" --claude-ask";
        assert_eq!(ask_command(r"C:\Programs\dynamic-island.exe"), ASK);
        let mine = "{\n  \"hooks\": {\n    \"PermissionRequest\": [\n      {\n        \"hooks\": [\n          {\n            \"type\": \"command\",\n            \"command\": \"mine\"\n          }\n        ]\n      }\n    ]\n  }\n}\n";
        let both = install_hooks(mine, CMD, Some(ASK)).unwrap();
        assert!(has_hooks(&both, CMD, Some(ASK)) && !has_hooks(&both, CMD, None));
        let v: Value = serde_json::from_str(&both).unwrap();
        let asks = v["hooks"]["PermissionRequest"].as_array().unwrap();
        assert_eq!((asks.len(), asks[0]["hooks"][0]["command"].as_str(), asks[1]["hooks"][0]["timeout"].as_u64()), (2, Some("mine"), Some(ASK_TIMEOUT_S)));
        let one = install_hooks(&both, CMD, None).unwrap();
        assert!(has_hooks(&one, CMD, None) && !has_hooks(&one, CMD, Some(ASK)) && one.contains("mine"));
        assert_eq!(remove_hooks(&both).unwrap(), mine);
        assert_eq!(remove_hooks(&one).unwrap(), mine);
    }

    #[test]
    fn a_call_has_the_same_number_when_asked_and_when_it_ran() {
        let call = r#","tool_name":"Bash","tool_input":{"command":"ls","description":"List"}"#;
        let ran = from_hook_input(&input("PostToolUse", call)).unwrap();
        let asked = crate::claude_ask::parse(&input("PermissionRequest", call)).unwrap();
        assert_eq!((ran.call, ran.session.as_str()), (asked.call, asked.session.as_str()));
        assert_eq!(parse_message(&encode(&ran)).unwrap().call, asked.call, "through the message too");
        let other = from_hook_input(&input("PostToolUse", r#","tool_name":"Bash","tool_input":{"command":"ls -a"}"#)).unwrap();
        assert_ne!(other.call, asked.call);
        assert_eq!(from_hook_input(&input("PreToolUse", call)).unwrap().call, 0);
    }

    #[test]
    fn an_ask_message_is_a_token_and_nothing_else() {
        let t = "0123456789abcdefABCDEF0123456789";
        assert_eq!(parse_ask(&encode_ask(t)).as_deref(), Some(t));
        assert_eq!(parse_message(&encode_ask(t)), None);
        for bad in ["", "0123", r"..\..\pipe\other\0123456789012345", "g123456789abcdefABCDEF0123456789"] {
            assert_eq!(parse_ask(&encode_ask(bad)), None, "{bad}");
        }
        assert_eq!(parse_ask(&encode(&ev(Kind::Tool))), None);
    }

    #[test]
    fn keeps_everything_else_and_its_order() {
        let mine = r#"{
  "model": "opus",
  "hooks": {
    "Stop": [
      {
        "hooks": [
          {
            "type": "command",
            "command": "notify-send done"
          }
        ]
      }
    ],
    "PreCompact": []
  },
  "env": {
    "Z": "1",
    "A": "2"
  }
}
"#;
        let on = install_hooks(mine, CMD, None).unwrap();
        assert!(has_hooks(&on, CMD, None));
        let v: Value = serde_json::from_str(&on).unwrap();
        assert_eq!(v["hooks"]["Stop"].as_array().unwrap().len(), 2);
        assert_eq!(v["hooks"]["Stop"][0]["hooks"][0]["command"], "notify-send done");
        let keys: Vec<_> = v.as_object().unwrap().keys().cloned().collect();
        assert_eq!(keys, ["model", "hooks", "env"]);
        assert_eq!(remove_hooks(&on).unwrap(), mine, "off leaves the file as it was");
        // Installing again replaces our entries (a moved exe).
        let moved = r#""D:/new/dynamic-island.exe" --claude-hook"#;
        let again = install_hooks(&on, moved, None).unwrap();
        assert!(has_hooks(&again, moved, None) && !has_hooks(&again, CMD, None));
        assert_eq!(serde_json::from_str::<Value>(&again).unwrap()["hooks"]["Stop"].as_array().unwrap().len(), 2);
        assert_eq!(remove_hooks(&again).unwrap(), mine);
    }

    #[test]
    fn refuses_files_it_cannot_read() {
        assert_eq!(install_hooks("{ nope", CMD, None), Err(HookError::NotJson));
        assert_eq!(install_hooks("[1]", CMD, None), Err(HookError::NotObject));
        assert_eq!(install_hooks(r#"{"hooks": 3}"#, CMD, None), Err(HookError::NotObject));
        assert_eq!(remove_hooks("{ nope"), Err(HookError::NotJson));
        assert!(!has_hooks("{ nope", CMD, None));
    }
}
