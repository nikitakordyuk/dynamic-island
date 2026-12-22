//! The automatic sound output rule (`specs/auto-output`): a pure state
//! machine fed with each device report of the audio worker
//! (`AppEvent::Outputs`), which says which device to make the default, if
//! any. It keeps no timer: times are only compared when a report comes, and
//! reports come from Windows' own device notifications.
//!
//! - At start, sound goes to the first connected device of the order.
//! - When the default disconnects, too, whatever Windows picked instead.
//! - When Windows makes a device outside the order the default by itself as
//!   it connects (a Bluetooth speaker), the previous default comes back.
//! - A device picked by hand stays; if it goes away and comes back within
//!   [`HOLD`], it gets the sound back.

use crate::services::audio::Output;
use poni_core::settings::AutoOutput;
use std::time::{Duration, Instant};

/// A default change this soon after its device appeared is Windows' own
/// switch on connect, not the person's. Not a wait: the rule answers as soon
/// as the report comes.
pub const ARRIVAL_WINDOW: Duration = Duration::from_secs(3);
/// How long a device picked by hand is remembered while it is away.
pub const HOLD: Duration = Duration::from_secs(10 * 60);
/// How long a switch the island asked for may take to show in a report.
const EXPECT_WINDOW: Duration = Duration::from_secs(3);
/// Loop guard: at most this many switches within [`GUARD_WINDOW`].
const GUARD_MAX: usize = 3;
const GUARD_WINDOW: Duration = Duration::from_secs(10);

/// Per entry of `order`, the connected device that stands for it: the one
/// with its id, else one with the same name and device that no entry names
/// by id (a USB dongle in another port gets a new id).
pub fn matches(order: &[AutoOutput], list: &[Output]) -> Vec<Option<String>> {
    let mut taken: Vec<&str> = Vec::new();
    let mut out = Vec::with_capacity(order.len());
    for e in order {
        let by_id = list.iter().find(|o| o.id == e.id);
        let by_name = || {
            list.iter().find(|o| {
                !(e.name.is_empty() && e.device.is_empty())
                    && o.name == e.name
                    && o.device == e.device
                    && !order.iter().any(|x| x.id == o.id)
                    && !taken.contains(&o.id.as_str())
            })
        };
        let hit = by_id
            .or_else(by_name)
            .filter(|o| !taken.contains(&o.id.as_str()));
        if let Some(o) = hit {
            taken.push(&o.id);
        }
        out.push(hit.map(|o| o.id.clone()));
    }
    out
}

/// The device picked by hand, and since when it is away.
#[derive(Debug)]
struct Held {
    id: String,
    gone_since: Option<Instant>,
}

/// What the rule remembers between two reports.
#[derive(Debug, Default)]
pub struct AutoWatch {
    started: bool,
    ids: Vec<String>,
    default: Option<String>,
    /// Devices that appeared within [`ARRIVAL_WINDOW`].
    arrived: Vec<(String, Instant)>,
    /// The last switch the island asked for: id, by hand, when.
    expect: Option<(String, bool, Instant)>,
    held: Option<Held>,
    /// The rule's switches within [`GUARD_WINDOW`].
    switches: Vec<Instant>,
}

impl AutoWatch {
    /// The island asked Windows to make `id` the default: by hand (the music
    /// page's list) or by this rule.
    pub fn expect(&mut self, id: &str, manual: bool, now: Instant) {
        self.expect = Some((id.to_string(), manual, now));
    }

    /// Take a device report; returns the device to make the default, if any.
    pub fn update(
        &mut self,
        list: &[Output],
        default: Option<&str>,
        order: &[AutoOutput],
        now: Instant,
    ) -> Option<String> {
        let ids: Vec<String> = list.iter().map(|o| o.id.clone()).collect();
        let first_report = !self.started;

        if !first_report {
            for id in ids.iter().filter(|i| !self.ids.contains(i)) {
                self.arrived.retain(|(a, _)| a != id);
                self.arrived.push((id.clone(), now));
            }
        }
        self.arrived.retain(|(id, t)| {
            ids.contains(id) && now.saturating_duration_since(*t) <= ARRIVAL_WINDOW
        });
        if self
            .expect
            .as_ref()
            .is_some_and(|(_, _, t)| now.saturating_duration_since(*t) > EXPECT_WINDOW)
        {
            self.expect = None;
        }

        // The held device: stamp when it goes, forget it after HOLD away.
        let mut held_back = false;
        if let Some(h) = &mut self.held {
            let connected = ids.contains(&h.id);
            match h.gone_since {
                None if !connected => h.gone_since = Some(now),
                Some(t) if now.saturating_duration_since(t) > HOLD => self.held = None,
                Some(_) if connected => {
                    held_back = true;
                    h.gone_since = None;
                }
                _ => {}
            }
        }

        let last_default = self.default.take();
        let decision = self.decide(
            &ids,
            list,
            default,
            last_default.as_deref(),
            order,
            first_report,
            held_back,
        );

        self.ids = ids;
        // No default for a moment (between a device going and Windows'
        // pick): keep the last one, so the next report still sees it gone.
        self.default = default.map(str::to_string).or(last_default);
        self.started = true;

        let target = decision.filter(|_| !order.is_empty())?;
        self.switches
            .retain(|t| now.saturating_duration_since(*t) <= GUARD_WINDOW);
        if self.switches.len() >= GUARD_MAX {
            crate::pwarn!(
                "audio: automatic output switched {GUARD_MAX} times in {GUARD_WINDOW:?}; skipping"
            );
            return None;
        }
        self.switches.push(now);
        Some(target)
    }

    #[allow(clippy::too_many_arguments)]
    fn decide(
        &mut self,
        ids: &[String],
        list: &[Output],
        default: Option<&str>,
        last_default: Option<&str>,
        order: &[AutoOutput],
        first_report: bool,
        held_back: bool,
    ) -> Option<String> {
        let resolved: Vec<String> = matches(order, list).into_iter().flatten().collect();
        let first = resolved.first().map(String::as_str);
        let want =
            |target: Option<&str>| target.filter(|t| Some(*t) != default).map(str::to_string);

        if first_report {
            return want(first);
        }
        if held_back {
            return want(self.held.as_ref().map(|h| h.id.as_str()));
        }
        // The output in use went away: the order's first, whatever Windows picked.
        if last_default.is_some_and(|l| !ids.iter().any(|i| i == l)) {
            return want(first);
        }
        if default == last_default {
            return None;
        }
        let d = default?;
        if let Some((e, manual, _)) = &self.expect {
            if e == d {
                if *manual {
                    self.held = Some(Held {
                        id: d.to_string(),
                        gone_since: None,
                    });
                }
                self.expect = None;
                return None;
            }
        }
        if self.held.as_ref().is_some_and(|h| h.id == d) {
            return None;
        }
        let arrived = self.arrived.iter().any(|(a, _)| a == d);
        let in_order = resolved.iter().any(|r| r == d);
        if arrived && !in_order {
            // Windows grabbed a device outside the order as it connected.
            let back = last_default.filter(|l| ids.iter().any(|i| i == l));
            return want(back.or(first));
        }
        if !arrived {
            // Changed in Windows' settings: the person's pick.
            self.held = Some(Held {
                id: d.to_string(),
                gone_since: None,
            });
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HP: &str = "hp";
    const RT: &str = "rt";
    const DELL: &str = "dell";
    const JBL: &str = "jbl";

    fn out(id: &str) -> Output {
        let (name, device) = match id {
            HP => ("Headphones", "PRO X3 LIGHTSPEED"),
            RT => ("Digital Output", "Realtek(R) Audio"),
            DELL => ("DELL AW2723DF", "NVIDIA High Definition Audio"),
            JBL => ("Speakers", "JBL Flip 7"),
            _ => ("Other", "Other"),
        };
        Output {
            id: id.into(),
            name: name.into(),
            device: device.into(),
        }
    }

    fn list(ids: &[&str]) -> Vec<Output> {
        ids.iter().map(|i| out(i)).collect()
    }

    fn order() -> Vec<AutoOutput> {
        [HP, RT, DELL]
            .iter()
            .map(|i| {
                let o = out(i);
                AutoOutput {
                    id: o.id,
                    name: o.name,
                    device: o.device,
                }
            })
            .collect()
    }

    /// A watch fed with a start report, and a clock.
    struct T {
        w: AutoWatch,
        now: Instant,
        order: Vec<AutoOutput>,
    }

    impl T {
        fn new() -> Self {
            Self {
                w: AutoWatch::default(),
                now: Instant::now(),
                order: order(),
            }
        }
        fn at(&mut self, secs: u64) -> &mut Self {
            self.now += Duration::from_secs(secs);
            self
        }
        fn report(&mut self, ids: &[&str], default: &str) -> Option<String> {
            let d = (!default.is_empty()).then_some(default);
            let r = self.w.update(&list(ids), d, &self.order, self.now);
            if let Some(id) = &r {
                self.w.expect(id, false, self.now);
            }
            r
        }
        fn pick(&mut self, id: &str) {
            self.w.expect(id, true, self.now);
        }
    }

    fn some(id: &str) -> Option<String> {
        Some(id.to_string())
    }

    #[test]
    fn start_picks_the_first_connected_one() {
        assert_eq!(T::new().report(&[HP, RT, DELL, JBL], JBL), some(HP));
        assert_eq!(T::new().report(&[RT, DELL, JBL], JBL), some(RT));
        assert_eq!(T::new().report(&[DELL, JBL], JBL), some(DELL));
        // Already there, or nothing of the order connected.
        assert_eq!(T::new().report(&[HP, RT], HP), None);
        assert_eq!(T::new().report(&[JBL], JBL), None);
    }

    #[test]
    fn an_empty_order_does_nothing() {
        let mut t = T::new();
        t.order.clear();
        assert_eq!(t.report(&[HP, JBL], JBL), None);
        assert_eq!(t.at(1).report(&[JBL], JBL), None);
    }

    #[test]
    fn unplugged_headphones_go_to_realtek_whatever_windows_chose() {
        let mut t = T::new();
        t.report(&[HP, RT, DELL, JBL], HP);
        assert_eq!(t.at(60).report(&[RT, DELL, JBL], JBL), some(RT));
        assert_eq!(t.report(&[RT, DELL, JBL], RT), None);

        let mut t = T::new();
        t.report(&[HP, RT, DELL], HP);
        assert_eq!(t.at(60).report(&[RT, DELL], DELL), some(RT));
    }

    #[test]
    fn a_split_burst_ends_on_the_same_device() {
        // The list first (the default not decided yet), then Windows' pick.
        let mut t = T::new();
        t.report(&[HP, RT, JBL], HP);
        assert_eq!(t.at(60).report(&[RT, JBL], ""), some(RT));
        // Windows picks the speaker before our switch lands: Realtek again.
        assert_eq!(t.report(&[RT, JBL], JBL), some(RT));
        assert_eq!(t.report(&[RT, JBL], RT), None);
    }

    #[test]
    fn the_speaker_grabbing_the_sound_as_it_connects_is_undone() {
        let mut t = T::new();
        t.report(&[HP, RT], HP);
        // One report...
        assert_eq!(t.at(60).report(&[HP, RT, JBL], JBL), some(HP));
        // ...or two: it appears, then Windows switches to it.
        let mut t = T::new();
        t.report(&[RT, DELL], RT);
        assert_eq!(t.at(60).report(&[RT, DELL, JBL], RT), None);
        assert_eq!(t.report(&[RT, DELL, JBL], JBL), some(RT));
    }

    #[test]
    fn the_speaker_picked_in_windows_later_is_kept() {
        let mut t = T::new();
        t.report(&[HP, RT], HP);
        assert_eq!(t.at(60).report(&[HP, RT, JBL], HP), None);
        assert_eq!(t.at(30).report(&[HP, RT, JBL], JBL), None);
    }

    #[test]
    fn returning_headphones_dont_take_the_sound() {
        let mut t = T::new();
        t.report(&[HP, RT], HP);
        assert_eq!(t.at(60).report(&[RT], RT), None);
        assert_eq!(t.at(60).report(&[HP, RT], RT), None);
        // Windows switching to them by itself is kept too.
        assert_eq!(t.report(&[HP, RT], HP), None);
    }

    #[test]
    fn a_hand_picked_speaker_stays_and_comes_back_within_the_hold() {
        let mut t = T::new();
        t.report(&[HP, RT, JBL], HP);
        t.at(60).pick(JBL);
        assert_eq!(t.report(&[HP, RT, JBL], JBL), None);
        // Switched off: the order's first (Windows picked it already).
        assert_eq!(t.at(60).report(&[HP, RT], HP), None);
        assert_eq!(t.report(&[HP, RT], HP), None);
        // Back on five minutes later: the speaker again, and Windows' own
        // switch to it isn't undone.
        assert_eq!(t.at(300).report(&[HP, RT, JBL], HP), some(JBL));
        assert_eq!(t.report(&[HP, RT, JBL], JBL), None);
        // Off and on again, Windows switching first this time.
        assert_eq!(t.at(60).report(&[HP, RT], RT), some(HP));
        t.report(&[HP, RT], HP);
        assert_eq!(t.at(60).report(&[HP, RT, JBL], JBL), None);
    }

    #[test]
    fn a_speaker_picked_in_windows_is_held_too() {
        let mut t = T::new();
        t.report(&[HP, RT, JBL], HP);
        assert_eq!(t.at(60).report(&[HP, RT, JBL], JBL), None);
        assert_eq!(t.at(60).report(&[HP, RT], HP), None);
        assert_eq!(t.at(120).report(&[HP, RT, JBL], JBL), None);
    }

    #[test]
    fn the_hold_ends_after_ten_minutes_away() {
        let mut t = T::new();
        t.report(&[HP, RT, JBL], HP);
        t.at(60).pick(JBL);
        t.report(&[HP, RT, JBL], JBL);
        t.at(60).report(&[HP, RT], HP);
        t.report(&[HP, RT], HP);
        assert_eq!(t.at(11 * 60).report(&[HP, RT, JBL], JBL), some(HP));
    }

    #[test]
    fn another_pick_ends_the_hold() {
        let mut t = T::new();
        t.report(&[HP, RT, JBL], HP);
        t.at(60).pick(JBL);
        t.report(&[HP, RT, JBL], JBL);
        t.at(60).pick(RT);
        t.report(&[HP, RT, JBL], RT);
        assert_eq!(t.at(60).report(&[HP, RT], RT), None);
        assert_eq!(t.at(60).report(&[HP, RT, JBL], JBL), some(RT));
    }

    #[test]
    fn a_new_id_with_the_same_name_takes_the_entry() {
        let mut t = T::new();
        let mut moved = list(&[RT, JBL]);
        moved.push(Output {
            id: "hp-other-port".into(),
            ..out(HP)
        });
        assert_eq!(
            t.w.update(&moved, Some(JBL), &t.order, t.now),
            some("hp-other-port")
        );
        assert_eq!(
            matches(&t.order, &moved),
            vec![some("hp-other-port"), some(RT), None]
        );
    }

    #[test]
    fn the_loop_guard_stops_a_flapping_device() {
        let mut t = T::new();
        t.report(&[HP, RT], HP);
        // The speaker keeps connecting and dropping, Windows grabbing it each time.
        for _ in 0..3 {
            assert_eq!(t.at(1).report(&[HP, RT, JBL], JBL), some(HP));
            assert_eq!(t.report(&[HP, RT], HP), None);
        }
        assert_eq!(
            t.at(1).report(&[HP, RT, JBL], JBL),
            None,
            "a fourth switch within 10 s"
        );
        t.report(&[HP, RT], HP);
        assert_eq!(t.at(10).report(&[HP, RT, JBL], JBL), some(HP));
    }
}
