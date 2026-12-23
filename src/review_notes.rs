//! Timecoded review notes, shared by both shells. Notes stay in memory
//! until the viewer exports them; nothing is written on its own.
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Serialize, Deserialize, Debug)]
pub struct Note {
    pub at: f64,
    pub text: String,
}
pub fn stamp(seconds: f64, millis: bool) -> String {
    let ticks = (seconds.max(0.) * 1000.).round() as u64;
    let (ms, s, m, h) = (
        ticks % 1000,
        ticks / 1000 % 60,
        ticks / 60000 % 60,
        ticks / 3600000,
    );
    let mut text = if h != 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    };
    if millis {
        text.push_str(&format!(".{ms:03}"));
    }
    text
}
/// `title` names the film, without its folder.
pub fn export_notes(title: &str, notes: &[Note]) -> String {
    let mut sorted = notes.to_vec();
    sorted.sort_by(|a, b| a.at.total_cmp(&b.at));
    let mut output = if title.is_empty() {
        String::from("# Fio review notes\n\n")
    } else {
        format!(
            "# Fio review notes: {}\n\n",
            title.replace(['\n', '\r'], " ")
        )
    };
    for n in sorted {
        output.push_str(&format!(
            "- {}  {}\n",
            stamp(n.at, true),
            n.text.replace(['\n', '\r'], " ")
        ));
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exports_sorted_single_line_markdown() {
        let notes = [
            Note {
                at: 75.5,
                text: "B is darker".into(),
            },
            Note {
                at: 3723.004,
                text: "two\nlines".into(),
            },
            Note {
                at: 1.,
                text: "start".into(),
            },
        ];
        assert_eq!(
            export_notes("", &notes),
            "# Fio review notes\n\n- 00:01.000  start\n- 01:15.500  B is darker\n- 1:02:03.004  two lines\n"
        );
        assert!(export_notes("Film", &notes).starts_with("# Fio review notes: Film\n\n- "));
    }
}
