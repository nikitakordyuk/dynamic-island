//! Which programs use a microphone or a camera, for the marks on the island
//! (`specs/clipboard-notifications-privacy`). Windows' side is
//! `services::capture_use`; drawing is `marks`.

/// The programs using a microphone and a camera now, by the names shown.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InUse {
    pub mic: Vec<String>,
    pub cam: Vec<String>,
    /// The microphone gives nothing: switched off in Windows, or by a button
    /// of its own while a program listens ([`Silence`]).
    pub muted: bool,
}

impl InUse {
    /// How many marks show: one for each kind of device in use, and the
    /// microphone's also while it is muted.
    pub fn marks(&self) -> usize {
        usize::from(self.mic_mark()) + usize::from(!self.cam.is_empty())
    }

    pub fn mic_mark(&self) -> bool {
        self.muted || !self.mic.is_empty()
    }

    /// The words beside the microphone's mark on the open island.
    pub fn mic_line(&self) -> String {
        match (self.muted, self.mic.is_empty()) {
            (true, true) => "Microphone muted".into(),
            (true, false) => format!("Muted · {}", line(&self.mic)),
            _ => line(&self.mic),
        }
    }
}

/// Tells a muted microphone by its level. A headset's own button often tells
/// Windows nothing, but the signal becomes exact zeros; a live microphone in
/// a quiet room still gives noise.
#[derive(Debug, Default)]
pub struct Silence {
    heard: bool,
    since: Option<u64>,
}

impl Silence {
    /// Zeros for this long are a mute, not a gap.
    const MUTE_MS: u64 = 300;
    /// A microphone just opened gives zeros until it runs.
    const WAKE_MS: u64 = 1000;

    /// The level now, `ms` on any clock that only goes forward. True: muted.
    pub fn read(&mut self, peak: f32, ms: u64) -> bool {
        if peak != 0.0 {
            *self = Self { heard: true, since: None };
            return false;
        }
        let since = *self.since.get_or_insert(ms);
        ms.saturating_sub(since) >= if self.heard { Self::MUTE_MS } else { Self::WAKE_MS }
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
    fn a_muted_microphone_has_its_mark_without_a_program_too() {
        let mut u = InUse { muted: true, ..Default::default() };
        assert_eq!((u.marks(), u.mic_line().as_str()), (1, "Microphone muted"));
        u.mic = vec!["Discord".into()];
        assert_eq!((u.marks(), u.mic_line().as_str()), (1, "Muted · Discord"));
        u.muted = false;
        assert_eq!((u.marks(), u.mic_line().as_str()), (1, "Discord"));
    }

    #[test]
    fn only_lasting_exact_silence_is_a_mute() {
        let mut s = Silence::default();
        // Just opened: zeros until the microphone runs.
        assert!(!s.read(0.0, 0) && !s.read(0.0, 900));
        // The faintest noise is a live microphone.
        assert!(!s.read(0.000031, 950));
        // A gap, then a mute, then live again at once.
        assert!(!s.read(0.0, 1000) && !s.read(0.0, 1200) && !s.read(0.01, 1250));
        assert!(!s.read(0.0, 1300) && s.read(0.0, 1600) && s.read(0.0, 9000));
        assert!(!s.read(0.000031, 9100));
        // Muted before the program began to listen.
        let mut s = Silence::default();
        assert!(!s.read(0.0, 0) && s.read(0.0, 1000));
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
