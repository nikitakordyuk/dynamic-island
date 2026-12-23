//! Claude Code's permission requests on the island
//! (`specs/claude-permissions`): what a request asks for, in words the
//! person can check, the answer in Claude Code's own format, and the table of
//! the requests that wait. Pure: no pipes, no windows.
//!
//! The request is the `PermissionRequest` hook's input, byte for byte as
//! Claude Code wrote it. The island only shows it and sends back one of three
//! words ([`Answer`]); the hook process, which kept that input, turns the
//! word into the decision ([`decision`]). So nothing the island does can
//! change what is allowed.

use crate::claude_code::{call_hash, project_name};
use serde_json::{json, Value};

/// The longest input shown; a longer one is left to Claude's own prompt.
pub const INPUT_MAX: usize = 64 * 1024;
/// At most this many requests wait on the island.
pub const MAX_ASKS: usize = 8;
/// A file's contents are shown up to this many lines (they aren't what is
/// asked, the path is); a command is always shown whole.
const FILE_LINES: usize = 40;
/// What Claude hears after Deny.
pub const DENIED: &str = "The user denied this request.";

/// The person's answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Allow,
    /// Allow, and take the lasting permission Claude Code offered with it.
    Always,
    Deny,
}

impl Answer {
    pub fn code(self) -> u8 {
        match self {
            Answer::Allow => b'a',
            Answer::Always => b'A',
            Answer::Deny => b'd',
        }
    }

    pub fn from_code(c: u8) -> Option<Self> {
        [Answer::Allow, Answer::Always, Answer::Deny].into_iter().find(|a| a.code() == c)
    }
}

/// The lasting permission Claude Code offers with a request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Always {
    /// Each rule in full, and whether it covers every use of its tool.
    pub rules: Vec<(String, bool)>,
    /// How far it reaches: "In this project". With a `*` in a rule, also what
    /// it means: Claude Code takes one as "anything", even where it was a
    /// plain part of the command (`print(7*6)`).
    pub reach: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub session: String,
    pub project: String,
    pub tool: String,
    /// "Run a command".
    pub headline: String,
    /// All it would do: the command, the path or the address, then every
    /// other field of the tool's input.
    pub text: String,
    /// Claude's own description of it, which is not what runs.
    pub says: String,
    pub always: Option<Always>,
    /// The same number `PostToolUse` reports for this call.
    pub call: u64,
}

/// Questions and plans need more than yes or no: they are Claude's to ask.
/// So are the tools that ask for access (to the PC's apps, the whole screen,
/// a site): the Claude app waits for an answer in its own window even after
/// a hook allowed the call, so Allow here would do nothing.
pub fn needs_claude(tool: &str) -> bool {
    let of_server = tool.strip_prefix("mcp__").and_then(|t| t.rsplit_once("__")).map(|t| t.1);
    matches!(tool, "AskUserQuestion" | "ExitPlanMode") || matches!(of_server, Some("request_access" | "request_full_control"))
}

/// The tool a hook's input asks for.
pub fn tool_of(raw: &[u8]) -> Option<String> {
    let v: Value = serde_json::from_slice(raw).ok()?;
    (v.get("hook_event_name")?.as_str()? == "PermissionRequest").then_some(())?;
    v.get("tool_name")?.as_str().filter(|t| !t.is_empty()).map(str::to_string)
}

/// `s` with nothing hidden in it: line breaks and tabs stay as they are, any
/// other control, zero-width or direction-changing character is written out.
pub fn visible_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\r' if it.peek() == Some(&'\n') => {}
            '\n' => out.push('\n'),
            '\t' => out.push_str("    "),
            c if hidden(c) => out.push_str(&format!("[U+{:04X}]", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn hidden(c: char) -> bool {
    c.is_control()
        || matches!(c as u32,
            0x00AD | 0x034F | 0x061C | 0x115F | 0x1160 | 0x17B4 | 0x17B5 | 0x180B..=0x180F | 0x3164 | 0xFEFF | 0xFFA0
            | 0x200B..=0x200F | 0x2028..=0x202E | 0x2060..=0x206F | 0xFE00..=0xFE0F | 0xFFF0..=0xFFFB
            | 0xE0000..=0xE0FFF)
        // Spaces that aren't the space: they part words a shell reads as one.
        || (c != ' ' && c.is_whitespace())
}

/// The first line of `s`, visible, for one line of the card.
fn one_line(s: &str) -> String {
    visible_text(s).lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").chars().take(200).collect()
}

fn value_text(v: &Value) -> String {
    match v {
        Value::String(s) => visible_text(s),
        v => visible_text(&v.to_string()),
    }
}

/// A file's contents, cut after [`FILE_LINES`] lines, saying so.
fn contents(s: &str) -> String {
    let n = s.lines().count();
    if n <= FILE_LINES {
        return s.to_string();
    }
    let kept: Vec<&str> = s.lines().take(FILE_LINES).collect();
    format!("{}\n[{} more lines, see them in Claude]", kept.join("\n"), n - FILE_LINES)
}

/// Read a `PermissionRequest` hook's input. `None`: not one, too long, or
/// one only Claude can ask ([`needs_claude`]).
pub fn parse(raw: &[u8]) -> Option<Request> {
    if raw.len() > INPUT_MAX {
        return None;
    }
    let tool = tool_of(raw).filter(|t| !needs_claude(t))?;
    let v: Value = serde_json::from_slice(raw).ok()?;
    let session = v.get("session_id")?.as_str().filter(|s| !s.is_empty())?.to_string();
    let project = v.get("cwd").and_then(Value::as_str).map(project_name).map(|p| one_line(&p)).unwrap_or_default();
    let null = Value::Null;
    let input = v.get("tool_input").unwrap_or(&null);
    // What it is, and the field that says it best.
    let (headline, main): (String, Option<&str>) = match tool.as_str() {
        "Bash" | "PowerShell" => ("Run a command".into(), Some("command")),
        "Edit" | "MultiEdit" => ("Edit a file".into(), Some("file_path")),
        "Write" => ("Write a file".into(), Some("file_path")),
        "NotebookEdit" => ("Edit a notebook".into(), Some("notebook_path")),
        "Read" => ("Read a file".into(), Some("file_path")),
        "WebFetch" => ("Open a web page".into(), Some("url")),
        "WebSearch" => ("Search the web".into(), Some("query")),
        t => match t.strip_prefix("mcp__").and_then(|r| r.split_once("__")) {
            Some((server, name)) => (format!("Use {} from {}", one_line(name), one_line(server)), None),
            None => (format!("Use {}", one_line(t)), None),
        },
    };
    let file = matches!(tool.as_str(), "Edit" | "MultiEdit" | "Write" | "NotebookEdit");
    let main_text = main.and_then(|k| input.get(k)).map(value_text).filter(|s| !s.trim().is_empty());
    // A known tool without the field that says what it does can't be shown.
    if main.is_some() && main_text.is_none() {
        return None;
    }
    let mut parts: Vec<String> = main_text.into_iter().collect();
    // Claude's own words are the description, where the tool has one.
    let says_key = matches!(tool.as_str(), "Bash" | "PowerShell").then_some("description");
    if let Value::Object(fields) = input {
        for (k, x) in fields {
            if Some(k.as_str()) == main || Some(k.as_str()) == says_key || matches!(x, Value::Null) {
                continue;
            }
            let t = value_text(x);
            let t = if file { contents(&t) } else { t };
            let k = one_line(k);
            parts.push(if t.contains('\n') { format!("{k}:\n{t}") } else { format!("{k}: {t}") });
        }
    } else if !input.is_null() {
        parts.push(value_text(input));
    }
    Some(Request {
        session,
        project,
        headline,
        text: parts.join("\n"),
        says: says_key.and_then(|k| input.get(k)).and_then(Value::as_str).map(one_line).unwrap_or_default(),
        always: v.get("permission_suggestions").and_then(always),
        call: call_hash(&tool, input),
        tool,
    })
}

/// The lasting permission in words; `None` unless every entry is of a kind
/// the island understands, so nothing is granted that wasn't shown.
fn always(suggestions: &Value) -> Option<Always> {
    let list = suggestions.as_array().filter(|l| !l.is_empty())?;
    let mut rules: Vec<(String, bool, &str)> = Vec::new();
    for s in list {
        let reach = match s.get("destination")?.as_str()? {
            "session" => "Until this session ends",
            "localSettings" => "In this project",
            "projectSettings" => "In this project, shared through its repository",
            "userSettings" => "In all your projects",
            _ => return None,
        };
        match s.get("type")?.as_str()? {
            "addRules" if s.get("behavior")?.as_str()? == "allow" => {
                for r in s.get("rules")?.as_array().filter(|r| !r.is_empty())? {
                    let tool = r.get("toolName")?.as_str().filter(|t| !t.trim().is_empty())?;
                    let content = match r.get("ruleContent") {
                        None | Some(Value::Null) => "",
                        Some(c) => c.as_str()?,
                    };
                    let any = matches!(content.trim(), "" | "*" | ":*" | "**");
                    rules.push(if any { (format!("Any use of {}", visible_text(tool)), true, reach) } else { (format!("{}({})", visible_text(tool), visible_text(content)), false, reach) });
                }
            }
            // Never a mode that checks less than this one.
            "setMode" if s.get("mode")?.as_str()? == "acceptEdits" => rules.push(("Accept all file edits".into(), true, reach)),
            "addDirectories" => {
                for d in s.get("directories")?.as_array().filter(|d| !d.is_empty())? {
                    rules.push((format!("Also work in {}", visible_text(d.as_str()?)), false, reach));
                }
            }
            _ => return None,
        }
    }
    let first = rules.first()?.2;
    let star = if rules.iter().any(|r| !r.1 && r.0.contains('*')) { " \u{b7} * stands for anything" } else { "" };
    if rules.iter().all(|r| r.2 == first) {
        return Some(Always { rules: rules.into_iter().map(|r| (r.0, r.1)).collect(), reach: format!("{first}{star}") });
    }
    // Different reaches: each rule says its own.
    Some(Always { rules: rules.into_iter().map(|r| (format!("{}\n    {}", r.0, r.2), r.1)).collect(), reach: format!("Each as written above{star}") })
}

/// What the hook prints for `answer` to the request `raw`. `Always` passes
/// on Claude Code's own entries, untouched.
pub fn decision(raw: &[u8], answer: Answer) -> Option<String> {
    let d = match answer {
        Answer::Allow => json!({"behavior": "allow"}),
        Answer::Deny => json!({"behavior": "deny", "message": DENIED}),
        Answer::Always => {
            let v: Value = serde_json::from_slice(raw).ok()?;
            let s = v.get("permission_suggestions")?;
            always(s)?;
            json!({"behavior": "allow", "updatedPermissions": s})
        }
    };
    Some(json!({"hookSpecificOutput": {"hookEventName": "PermissionRequest", "decision": d}}).to_string())
}

/// A request that waits on the island.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    pub id: u64,
    pub req: Request,
    /// It came up on the island once already.
    pub raised: bool,
}

/// The requests that wait, the oldest first.
#[derive(Clone, Debug, Default)]
pub struct Asks {
    list: Vec<Ask>,
}

impl Asks {
    /// False when the table is full: Claude's own prompt has to do.
    pub fn push(&mut self, id: u64, req: Request) -> bool {
        if self.list.len() >= MAX_ASKS || self.get(id).is_some() {
            return false;
        }
        self.list.push(Ask { id, req, raised: false });
        true
    }

    pub fn get(&self, id: u64) -> Option<&Ask> {
        self.list.iter().find(|a| a.id == id)
    }

    pub fn list(&self) -> &[Ask] {
        &self.list
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    pub fn remove(&mut self, id: u64) -> Option<Ask> {
        let i = self.list.iter().position(|a| a.id == id)?;
        Some(self.list.remove(i))
    }

    /// The oldest request that hasn't come up yet; it counts as raised now.
    pub fn raise_next(&mut self) -> Option<u64> {
        let a = self.list.iter_mut().find(|a| !a.raised)?;
        a.raised = true;
        Some(a.id)
    }

    /// The oldest request of `session`.
    pub fn of_session(&self, session: &str) -> Option<&Ask> {
        self.list.iter().find(|a| a.req.session == session)
    }

    /// The tool call `call` of `session` ran: its request is settled (one of
    /// them, should the same call have been asked twice). Its id.
    pub fn tool_ran(&mut self, session: &str, call: u64) -> Option<u64> {
        let id = self.list.iter().find(|a| a.req.session == session && a.req.call == call)?.id;
        self.remove(id).map(|a| a.id)
    }

    /// The turn or the session ended: none of its requests waits. Their ids.
    pub fn session_moved_on(&mut self, session: &str) -> Vec<u64> {
        let gone = self.list.iter().filter(|a| a.req.session == session).map(|a| a.id).collect();
        self.list.retain(|a| a.req.session != session);
        gone
    }

    pub fn clear(&mut self) {
        self.list.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(tool: &str, input: Value, suggestions: Option<Value>) -> Vec<u8> {
        let mut v = json!({"session_id": "s1", "cwd": "C:\\code\\island", "hook_event_name": "PermissionRequest", "tool_name": tool, "tool_input": input});
        if let Some(s) = suggestions {
            v["permission_suggestions"] = s;
        }
        v.to_string().into_bytes()
    }

    #[test]
    fn a_command_is_shown_whole_with_every_other_field() {
        let long = (0..200).map(|i| format!("echo {i}")).collect::<Vec<_>>().join("\n");
        let r = parse(&raw("Bash", json!({"command": long, "description": "Say numbers", "run_in_background": true, "timeout": 5000}), None)).unwrap();
        assert_eq!((r.project.as_str(), r.headline.as_str(), r.says.as_str()), ("island", "Run a command", "Say numbers"));
        assert!(r.text.starts_with("echo 0\necho 1\n") && r.text.contains("\necho 199\n"));
        assert!(r.text.ends_with("run_in_background: true\ntimeout: 5000"), "{}", r.text);
        assert!(!r.text.contains("Say numbers"), "Claude's words apart from what runs");
    }

    #[test]
    fn each_tool_says_what_it_would_do() {
        let show = |tool: &str, input: Value| parse(&raw(tool, input, None)).map(|r| (r.headline, r.text)).unwrap();
        assert_eq!(show("Write", json!({"file_path": "C:\\a\\b.txt", "content": "hi"})), ("Write a file".into(), "C:\\a\\b.txt\ncontent: hi".into()));
        assert_eq!(show("Edit", json!({"file_path": "a.rs", "old_string": "x\ny", "new_string": "z"})), ("Edit a file".into(), "a.rs\nold_string:\nx\ny\nnew_string: z".into()));
        assert_eq!(show("WebFetch", json!({"url": "https://example.com/a?b=c", "prompt": "Title"})), ("Open a web page".into(), "https://example.com/a?b=c\nprompt: Title".into()));
        assert_eq!(show("mcp__mail__send", json!({"to": "a@b.c", "description": "hidden?"})), ("Use send from mail".into(), "to: a@b.c\ndescription: hidden?".into()));
        assert_eq!(show("NewTool", json!({"deep": {"a": [1, 2]}})), ("Use NewTool".into(), "deep: {\"a\":[1,2]}".into()));
        let big = (0..100).map(|i| i.to_string()).collect::<Vec<_>>().join("\n");
        assert!(show("Write", json!({"file_path": "a", "content": big})).1.ends_with("\n39\n[60 more lines, see them in Claude]"));
    }

    #[test]
    fn what_cannot_be_shown_is_left_to_claude() {
        assert_eq!(parse(&raw("Bash", json!({"cmd": "rm -rf /"}), None)), None, "no command in a known tool");
        assert_eq!(parse(&raw("Bash", json!({"command": "  "}), None)), None);
        assert_eq!(parse(&raw("AskUserQuestion", json!({"questions": []}), None)), None);
        for access in ["mcp__computer-use__request_access", "mcp__computer-use__request_full_control", "mcp__Claude_Browser__request_access"] {
            assert_eq!(parse(&raw(access, json!({"reason": "x"}), None)), None, "{access}");
        }
        for plain in ["mcp__computer-use__screenshot", "mcp__github__request_access_log", "request_access"] {
            assert!(parse(&raw(plain, json!({}), None)).is_some(), "{plain}");
        }
        assert_eq!(parse(&raw("ExitPlanMode", json!({"plan": "x"}), None)), None);
        assert_eq!(parse(&raw("Bash", json!({"command": "x".repeat(INPUT_MAX)}), None)), None);
        assert_eq!(parse(b"{}"), None);
        assert_eq!(parse(b"not json"), None);
        assert_eq!(parse(br#"{"session_id":"s","hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":"ls"}}"#), None, "another event");
    }

    #[test]
    fn nothing_hides_in_the_text() {
        assert_eq!(visible_text("a\r\nb\tc"), "a\nb    c");
        assert_eq!(visible_text("ls\u{202E}fdp.exe"), "ls[U+202E]fdp.exe");
        assert_eq!(visible_text("a\u{200B}b\u{0}c\u{1b}[2Kd\re"), "a[U+200B]b[U+0000]c[U+001B][2Kd[U+000D]e");
        assert_eq!(visible_text("rm\u{A0}-rf\u{3000}/"), "rm[U+00A0]-rf[U+3000]/");
        assert_eq!(visible_text("\u{E0041}"), "[U+E0041]");
        assert_eq!(visible_text("Привіт, 世界 é"), "Привіт, 世界 é");
        let r = parse(&raw("Bash", json!({"command": "ls", "description": "ok\u{202E}\nsecond line"}), None)).unwrap();
        assert_eq!(r.says, "ok[U+202E]");
    }

    #[test]
    fn always_shows_every_rule_and_its_reach() {
        let of = |s: Value| parse(&raw("Bash", json!({"command": "ls"}), Some(s))).unwrap().always;
        let two = json!([{"type": "addRules", "behavior": "allow", "destination": "localSettings", "rules": [{"toolName": "Bash", "ruleContent": "npm run test:*"}, {"toolName": "Bash", "ruleContent": "mkdir -p sub"}]}]);
        assert_eq!(of(two), Some(Always { rules: vec![("Bash(npm run test:*)".into(), false), ("Bash(mkdir -p sub)".into(), false)], reach: "In this project \u{b7} * stands for anything".into() }));
        let plain = json!([{"type": "addRules", "behavior": "allow", "destination": "localSettings", "rules": [{"toolName": "Bash", "ruleContent": "ls"}]}]);
        assert_eq!(of(plain).unwrap().reach, "In this project");
        for content in [json!(null), json!("*"), json!("")] {
            let any = json!([{"type": "addRules", "behavior": "allow", "destination": "userSettings", "rules": [{"toolName": "Bash", "ruleContent": content}]}]);
            assert_eq!(of(any), Some(Always { rules: vec![("Any use of Bash".into(), true)], reach: "In all your projects".into() }));
        }
        let edits = json!([{"type": "addDirectories", "directories": ["C:\\x"], "destination": "session"}, {"type": "setMode", "mode": "acceptEdits", "destination": "session"}]);
        assert_eq!(of(edits), Some(Always { rules: vec![("Also work in C:\\x".into(), false), ("Accept all file edits".into(), true)], reach: "Until this session ends".into() }));
        let mixed = json!([{"type": "addDirectories", "directories": ["C:\\x"], "destination": "localSettings"}, {"type": "setMode", "mode": "acceptEdits", "destination": "session"}]);
        let mixed = of(mixed).unwrap();
        assert!(mixed.rules[0].0.ends_with("In this project") && mixed.rules[1].0.ends_with("Until this session ends"));
    }

    #[test]
    fn always_is_not_offered_when_any_part_is_not_understood() {
        let good = json!({"type": "addRules", "behavior": "allow", "destination": "localSettings", "rules": [{"toolName": "Bash", "ruleContent": "ls"}]});
        for bad in [
            json!({"type": "setMode", "mode": "bypassPermissions", "destination": "session"}),
            json!({"type": "setMode", "mode": "auto", "destination": "session"}),
            json!({"type": "addRules", "behavior": "deny", "destination": "session", "rules": [{"toolName": "Bash"}]}),
            json!({"type": "replaceRules", "behavior": "allow", "destination": "session", "rules": [{"toolName": "Bash"}]}),
            json!({"type": "removeRules", "behavior": "deny", "destination": "session", "rules": [{"toolName": "Bash"}]}),
            json!({"type": "addRules", "behavior": "allow", "destination": "everywhere", "rules": [{"toolName": "Bash"}]}),
            json!({"type": "addRules", "behavior": "allow", "destination": "session", "rules": []}),
            json!({"type": "addRules", "behavior": "allow", "destination": "session", "rules": [{"toolName": "Bash", "ruleContent": 5}]}),
            json!({}),
        ] {
            let r = raw("Bash", json!({"command": "ls"}), Some(json!([good.clone(), bad.clone()])));
            assert_eq!(parse(&r).unwrap().always, None, "{bad}");
            assert_eq!(decision(&r, Answer::Always), None, "and can't be granted: {bad}");
        }
        assert_eq!(parse(&raw("Bash", json!({"command": "ls"}), Some(json!([])))).unwrap().always, None);
    }

    #[test]
    fn the_decision_is_claude_codes_own_format() {
        let s = json!([{"type": "addRules", "rules": [{"toolName": "Bash", "ruleContent": "ls"}], "behavior": "allow", "destination": "localSettings"}]);
        let r = raw("Bash", json!({"command": "ls"}), Some(s.clone()));
        assert_eq!(decision(&r, Answer::Allow).unwrap(), r#"{"hookSpecificOutput":{"hookEventName":"PermissionRequest","decision":{"behavior":"allow"}}}"#);
        assert_eq!(decision(&r, Answer::Deny).unwrap(), r#"{"hookSpecificOutput":{"hookEventName":"PermissionRequest","decision":{"behavior":"deny","message":"The user denied this request."}}}"#);
        assert_eq!(decision(&r, Answer::Always).unwrap(), format!(r#"{{"hookSpecificOutput":{{"hookEventName":"PermissionRequest","decision":{{"behavior":"allow","updatedPermissions":{s}}}}}}}"#));
        for a in [Answer::Allow, Answer::Always, Answer::Deny] {
            assert_eq!(Answer::from_code(a.code()), Some(a));
        }
        assert_eq!(Answer::from_code(b'x'), None);
    }

    #[test]
    fn requests_wait_in_order_and_settle_one_by_one() {
        let req = |session: &str, cmd: &str| {
            let mut r = parse(&raw("Bash", json!({"command": cmd}), None)).unwrap();
            r.session = session.into();
            r
        };
        let mut a = Asks::default();
        for (id, s, c) in [(1, "x", "one"), (2, "x", "two"), (3, "y", "one")] {
            assert!(a.push(id, req(s, c)));
        }
        assert!(!a.push(3, req("z", "again")), "an id is used once");
        assert_eq!((a.raise_next(), a.raise_next()), (Some(1), Some(2)));
        assert_eq!(a.tool_ran("x", req("x", "nope").call), None);
        assert_eq!(a.tool_ran("x", req("x", "one").call), Some(1), "that session's, not y's");
        assert_eq!(a.of_session("x").map(|a| a.id), Some(2));
        assert_eq!(a.session_moved_on("x"), [2]);
        assert_eq!((a.list().len(), a.raise_next(), a.raise_next()), (1, Some(3), None));
        for id in 10..30 {
            a.push(id, req("z", "n"));
        }
        assert_eq!(a.list().len(), MAX_ASKS);
    }
}
