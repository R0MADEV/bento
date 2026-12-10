//! A file in conflict, hunk by hunk: what each side wrote, so one can be
//! chosen per hunk, and the file put back together from those choices.

use serde::{Deserialize, Serialize};

/// Which side a hunk keeps; none yet leaves it out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
pub enum ConflictChoice {
    Ours,
    Theirs,
    Both,
}

/// A stretch of the file: lines both sides agree on, or a hunk where they don't.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
pub enum ConflictSegment {
    Context { lines: Vec<String> },
    Hunk { ours: Vec<String>, theirs: Vec<String>, label: String, choice: Option<ConflictChoice> },
}

/// The file's text cut at git's conflict markers.
pub fn parse_hunks(content: &str) -> Vec<ConflictSegment> {
    let mut segments = Vec::new();
    let mut context: Vec<String> = Vec::new();
    let mut lines = content.split('\n');
    while let Some(line) = lines.next() {
        let Some(label) = line.strip_prefix("<<<<<<<") else {
            context.push(line.to_string());
            continue;
        };
        if !context.is_empty() {
            segments.push(ConflictSegment::Context { lines: std::mem::take(&mut context) });
        }
        segments.push(hunk(label.trim(), &mut lines));
    }
    if !context.is_empty() {
        segments.push(ConflictSegment::Context { lines: context });
    }
    segments
}

/// A hunk after its `<<<<<<<` line: ours up to `|||||||` (diff3's base, which
/// is no side) or `=======`, theirs up to `>>>>>>>`.
fn hunk<'a>(label: &str, lines: &mut impl Iterator<Item = &'a str>) -> ConflictSegment {
    let mut ours = Vec::new();
    let mut theirs = Vec::new();
    let mut in_base = false;
    let mut in_theirs = false;
    for line in lines.by_ref() {
        if line.starts_with(">>>>>>>") {
            break;
        }
        if line.starts_with("=======") {
            in_theirs = true;
            continue;
        }
        if !in_theirs && line.starts_with("|||||||") {
            in_base = true;
            continue;
        }
        if in_theirs {
            theirs.push(line.to_string());
            continue;
        }
        if !in_base {
            ours.push(line.to_string());
        }
    }
    ConflictSegment::Hunk { ours, theirs, label: label.to_string(), choice: None }
}

/// The file with each hunk replaced by the side(s) chosen; an unchosen hunk
/// is left out.
pub fn rebuild(segments: &[ConflictSegment]) -> String {
    let mut parts: Vec<String> = Vec::new();
    for segment in segments {
        parts.push(resolved(segment));
    }
    parts.join("\n")
}

fn resolved(segment: &ConflictSegment) -> String {
    let (ours, theirs, choice) = match segment {
        ConflictSegment::Context { lines } => return lines.join("\n"),
        ConflictSegment::Hunk { ours, theirs, choice, .. } => (ours, theirs, choice),
    };
    match choice {
        Some(ConflictChoice::Ours) => ours.join("\n"),
        Some(ConflictChoice::Theirs) => theirs.join("\n"),
        Some(ConflictChoice::Both) => [ours.as_slice(), theirs.as_slice()].concat().join("\n"),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choose(segments: &mut [ConflictSegment], chosen: ConflictChoice) {
        for segment in segments.iter_mut() {
            if let ConflictSegment::Hunk { choice, .. } = segment {
                *choice = Some(chosen);
            }
        }
    }

    #[test]
    fn a_hunk_is_put_back_with_the_sides_chosen() {
        let mut segments = parse_hunks("before\n<<<<<<< HEAD\ncurrent\n=======\nincoming\n>>>>>>> change\nafter");
        choose(&mut segments, ConflictChoice::Both);
        assert_eq!(rebuild(&segments), "before\ncurrent\nincoming\nafter");
        choose(&mut segments, ConflictChoice::Theirs);
        assert_eq!(rebuild(&segments), "before\nincoming\nafter");
    }

    /// `merge.conflictStyle=diff3` adds the common base between the sides: it
    /// is neither side, and keeping "ours" must not bring it along.
    #[test]
    fn the_base_section_of_a_diff3_conflict_belongs_to_no_side() {
        let mut segments = parse_hunks("<<<<<<< HEAD\nmine\n||||||| base\noriginal\n=======\nyours\n>>>>>>> b");
        choose(&mut segments, ConflictChoice::Ours);
        assert_eq!(rebuild(&segments), "mine");
        assert!(matches!(&segments[0], ConflictSegment::Hunk { label, .. } if label == "HEAD"));
    }
}
