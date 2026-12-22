//! Which programs use a microphone or a camera, for the marks on the island
//! (`specs/clipboard-notifications-privacy`). Windows' side is
//! `services::capture_use`; drawing is `marks`.

/// The programs using a microphone and a camera now, by the names shown.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InUse {
    pub mic: Vec<String>,
    pub cam: Vec<String>,
}

impl InUse {
    /// How many marks show: one for each kind of device in use.
    pub fn marks(&self) -> usize {
        usize::from(!self.mic.is_empty()) + usize::from(!self.cam.is_empty())
    }
}

/// The names to show for `pids`, the processes using a device: each program
/// once, in alphabetical order, the island itself (`own`) left out. `name`
/// looks a process up; one Windows won't name still counts.
pub fn names(pids: &[u32], own: u32, name: impl Fn(u32) -> Option<String>) -> Vec<String> {
    let mut pids: Vec<u32> = pids.iter().copied().filter(|&p| p != own).collect();
    pids.sort_unstable();
    pids.dedup();
    let mut out: Vec<String> = Vec::new();
    for p in pids {
        // Windows' own services share one program whose description says
        // nothing ("Host Process for Windows Services"); 0 and 4 are Windows too.
        let n = match name(p) {
            _ if p <= 4 => "Windows".to_string(),
            Some(n) if n.starts_with("Host Process for Windows") => "Windows".to_string(),
            Some(n) => n,
            None => "A program".to_string(),
        };
        if !out.contains(&n) {
            out.push(n);
        }
    }
    out.sort_by_key(|n| n.to_lowercase());
    out
}

/// The programs on one line: "Chrome, Discord", past three "Chrome, Discord
/// and 2 more".
pub fn line(names: &[String]) -> String {
    match names {
        [a, b, rest @ ..] if rest.len() > 1 => format!("{a}, {b} and {} more", rest.len()),
        _ => names.join(", "),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mark_for_each_kind_of_device() {
        let mut u = InUse::default();
        assert_eq!(u.marks(), 0);
        u.mic = vec!["Discord".into(), "Chrome".into()];
        assert_eq!(u.marks(), 1);
        u.cam = vec!["Chrome".into()];
        assert_eq!(u.marks(), 2);
    }

    #[test]
    fn each_program_once_and_never_the_island() {
        let name = |p: u32| match p {
            10 | 11 => Some("Google Chrome".to_string()),
            12 => Some("Discord".to_string()),
            20 => Some("Host Process for Windows Services".to_string()),
            99 => Some("Dynamic Island".to_string()),
            _ => None,
        };
        assert_eq!(names(&[11, 10, 12, 10, 99], 99, name), ["Discord", "Google Chrome"]);
        assert_eq!(names(&[99], 99, name), Vec::<String>::new());
        assert_eq!(names(&[20, 0, 50], 99, name), ["A program", "Windows"]);
    }

    #[test]
    fn the_line_stays_short() {
        let n = |k: usize| ["A", "B", "C", "D", "E"][..k].iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(line(&n(0)), "");
        assert_eq!(line(&n(1)), "A");
        assert_eq!(line(&n(3)), "A, B, C");
        assert_eq!(line(&n(5)), "A, B and 3 more");
    }
}
