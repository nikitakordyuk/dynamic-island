//! What a Logitech headset says of its own mute button, over the USB channel
//! its makers call Centurion (HID usage page FFA0, report 0x50). The button
//! changes nothing Windows shows, but the headset tells of each press and
//! answers whether it is muted, with no microphone open. Worked out from a
//! PRO X3 LIGHTSPEED (its frames are in the tests) and the public notes of
//! Solaar and OpenLogi. The device side is `services::headset`.
//!
//! Only questions are asked here. Nothing in this file changes a setting of
//! the headset, and nothing may.
//!
//! A frame: report, address, length, flags, then the message: feature index,
//! function and asker, data. The USB receiver answers for itself; its bridge
//! feature carries messages to the headset and back, each wrapped in one more
//! header: bridge index, 0x10, length (2 bytes), 0, then feature index,
//! function and asker, data.

/// Usage page of the channel, and its report.
pub const USAGE_PAGE: u16 = 0xFFA0;
pub const REPORT: u8 = 0x50;
pub const LEN: usize = 64;
/// Logitech's USB vendor id.
pub const VENDOR: u16 = 0x046D;
/// The address the headsets seen so far answer at.
pub const USUAL_ADDRESS: u8 = 0x23;

pub type Frame = [u8; LEN];

/// Marks our questions, so other programs' answers aren't taken for ours.
const ASKER: u8 = 0x0A;
const BRIDGE: u16 = 0x0003;
const MIC_MUTE: u16 = 0x0601;
/// The bridge's functions: send, and the headset's word coming back.
const SEND: u8 = 0x10;

fn frame(address: u8, message: &[u8]) -> Frame {
    let mut f = [0; LEN];
    f[..4].copy_from_slice(&[REPORT, address, message.len() as u8 + 1, 0]);
    f[4..4 + message.len()].copy_from_slice(message);
    f
}

fn to_headset(address: u8, bridge: u8, message: &[u8]) -> Frame {
    let mut m = vec![bridge, SEND | ASKER, 0, message.len() as u8 + 1, 0];
    m.extend_from_slice(message);
    frame(address, &m)
}

/// "Which version are you?", for finding the address: a wrong one is ignored.
pub fn hello(address: u8) -> Frame {
    frame(address, &[0, 0x10 | ASKER, 0, 0, 0])
}

/// "Where is your bridge to the headset?"
pub fn find_bridge(address: u8) -> Frame {
    let [hi, lo] = BRIDGE.to_be_bytes();
    frame(address, &[0, ASKER, hi, lo])
}

/// "Headset, where is your mute feature?"
pub fn find_mute(address: u8, bridge: u8) -> Frame {
    let [hi, lo] = MIC_MUTE.to_be_bytes();
    to_headset(address, bridge, &[0, ASKER, hi, lo])
}

/// "Are you muted?" (Function 0. Function 2 would set it: never sent.)
pub fn is_muted(address: u8, bridge: u8, mute: u8) -> Frame {
    to_headset(address, bridge, &[mute, ASKER])
}

/// The message in a frame, without its header.
fn message(f: &[u8]) -> Option<&[u8]> {
    let n = usize::from(*f.get(2)?);
    (f[0] == REPORT && n > 0).then(|| f.get(4..3 + n)).flatten()
}

/// The headset's message in the bridge's.
fn from_headset(f: &[u8], bridge: u8) -> Option<&[u8]> {
    match message(f)? {
        [b, SEND, _, _, 0, m @ ..] if *b == bridge => Some(m),
        _ => None,
    }
}

/// The address `f` came from, if it is a frame of the channel.
pub fn address(f: &[u8]) -> Option<u8> {
    message(f).map(|_| f[1])
}

/// The answer to [`find_bridge`]; 0: it has none.
pub fn bridge(f: &[u8]) -> Option<u8> {
    match message(f)? {
        [0, ASKER, index, ..] => Some(*index),
        [0xFF, 0, ASKER, ..] => Some(0),
        _ => None,
    }
}

/// The answer to [`find_mute`]; 0: it has none.
pub fn mute(f: &[u8], bridge: u8) -> Option<u8> {
    match from_headset(f, bridge)? {
        [0, ASKER, index, ..] => Some(*index),
        [0xFF, 0, ASKER, ..] => Some(0),
        _ => None,
    }
}

/// What the headset or its receiver says by itself, or when asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Word {
    Muted(bool),
    /// The headset was switched on or off (its receiver tells).
    Connected(bool),
}

pub fn word(f: &[u8], bridge: u8, mute: u8) -> Option<Word> {
    if let [b, 0, _, on, ..] = message(f)? {
        if *b == bridge {
            return Some(Word::Connected(*on != 0));
        }
    }
    match from_headset(f, bridge)? {
        // Function 0, whoever asked: a press has no asker, an answer has one.
        [i, 0..=0x0F, v @ (0 | 1), ..] if *i == mute => Some(Word::Muted(*v == 1)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A frame as the headset sent it, padded as it comes.
    fn got(hex: &str) -> Frame {
        let mut f = [0; LEN];
        for (i, b) in hex.split('-').enumerate() {
            f[i] = u8::from_str_radix(b, 16).unwrap();
        }
        f
    }

    #[test]
    fn questions_are_the_ones_the_headset_answered() {
        assert_eq!(hello(0x23)[..9], got("50-23-06-00-00-1A-00-00-00")[..9]);
        assert_eq!(find_bridge(0x23)[..8], got("50-23-05-00-00-0A-00-03")[..8]);
        assert_eq!(find_mute(0x23, 3), got("50-23-0A-00-03-1A-00-05-00-00-0A-06-01"));
        assert_eq!(is_muted(0x23, 3, 0x12), got("50-23-08-00-03-1A-00-03-00-12-0A"));
    }

    #[test]
    fn answers_are_read() {
        assert_eq!(address(&got("50-23-06-00-00-1A-01-08-00")), Some(0x23));
        assert_eq!(bridge(&got("50-23-06-00-00-0A-03-00-01")), Some(3));
        // The receiver itself has no mute feature: an error.
        assert_eq!(bridge(&got("50-23-05-00-FF-00-0A-05")), Some(0));
        assert_eq!(mute(&got("50-23-0B-00-03-10-00-06-00-00-0A-12-00-02"), 3), Some(0x12));
        assert_eq!(word(&got("50-23-09-00-03-10-00-04-00-12-0A-00"), 3, 0x12), Some(Word::Muted(false)));
    }

    #[test]
    fn a_press_of_the_button_is_heard() {
        assert_eq!(word(&got("50-23-09-00-03-10-00-04-00-12-00-01"), 3, 0x12), Some(Word::Muted(true)));
        assert_eq!(word(&got("50-23-09-00-03-10-00-04-00-12-00-00"), 3, 0x12), Some(Word::Muted(false)));
        assert_eq!(word(&got("50-23-05-00-03-00-00-01"), 3, 0x12), Some(Word::Connected(true)));
        assert_eq!(word(&got("50-23-05-00-03-00-00-00"), 3, 0x12), Some(Word::Connected(false)));
    }

    #[test]
    fn everything_else_is_left_alone() {
        for f in [
            "50-23-03-00-03-1A",                      // the bridge took a question
            "50-23-0A-00-03-10-00-05-00-FF-12-1A-03", // an error about the mute feature
            "50-23-09-00-03-10-00-04-00-11-00-01",    // another feature
            "50-23-09-00-03-10-00-04-00-12-1A-01",    // another function
            "50-23-FF-00-03-10",                      // a length past the frame
            "07-23-09-00-03-10-00-04-00-12-00-01",    // another report
            "00",
        ] {
            assert_eq!(word(&got(f), 3, 0x12), None, "{f}");
        }
        assert_eq!(word(&[], 3, 0x12), None);
    }
}
