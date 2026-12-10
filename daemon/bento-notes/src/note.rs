//! What a note says, read the same by every client: markdown with an
//! optional frontmatter (`title`, `category`, `tags`), the title it is listed
//! by, the order and groups the list shows, the search over it and the name
//! of a new one. The desktop, the CLI and whatever comes next paint these;
//! none decides them.

use serde::{Deserialize, Serialize};

/// Longest title a list shows.
const TITLE_MAX: usize = 40;
/// The title of a note with nothing in it.
const UNTITLED: &str = "Nota";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
pub struct Note {
    pub title: String,
    pub category: String,
    pub tags: Vec<String>,
    pub body: String,
}

/// A note of a list: its file name and what it says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
pub struct NamedNote {
    pub name: String,
    pub note: Note,
}

/// One row of a list: which note (its index in what was grouped) and the
/// title it shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
pub struct NoteRow {
    pub index: u32,
    pub title: String,
}

/// A category and its notes. An empty category is the notes with none; the
/// client words it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
pub struct NoteGroup {
    pub category: String,
    pub notes: Vec<NoteRow>,
}

/// The frontmatter's fields, if the text opens with one, and the body after
/// it; without one, the whole text is the body.
pub fn parse(markdown: &str) -> Note {
    let fenced = markdown.strip_prefix("---\n").and_then(|rest| rest.split_once("\n---\n"));
    let Some((meta, body)) = fenced else {
        return Note { body: markdown.to_string(), ..Note::default() };
    };
    let mut note = Note { body: body.to_string(), ..Note::default() };
    for line in meta.lines() {
        let Some((key, value)) = line.split_once(':') else { continue };
        let value = value.trim();
        match key.trim() {
            "title" => note.title = value.to_string(),
            "category" => note.category = value.to_string(),
            "tags" => note.tags = tags_of(value),
            _ => {}
        }
    }
    note
}

/// The tags in `text`, separated by commas: "a, b,, c" is a, b and c. The one
/// rule for reading them from a file and from what a client typed.
pub fn tags_of(text: &str) -> Vec<String> {
    let mut tags = Vec::new();
    for raw in text.split(',') {
        let tag = raw.trim();
        if tag.is_empty() {
            continue;
        }
        tags.push(tag.to_string());
    }
    tags
}

/// The note as its file: the frontmatter, then the body. Its tags go through
/// `tags_of`, so a client may hand them over as typed.
pub fn serialize(note: &Note) -> String {
    let tags = tags_of(&note.tags.join(",")).join(", ");
    format!("---\ntitle: {}\ncategory: {}\ntags: {}\n---\n{}", note.title, note.category, tags, note.body)
}

/// The title a list shows: its own, or else the body's first line without
/// its heading marks, cut to fit; "Nota" for an empty one.
pub fn title(note: &Note) -> String {
    let first = || note.body.lines().map(|line| line.trim().trim_start_matches('#').trim()).find(|line| !line.is_empty());
    let title = Some(note.title.trim()).filter(|title| !title.is_empty()).or_else(first).unwrap_or(UNTITLED);
    match title.chars().count() > TITLE_MAX {
        true => format!("{}…", title.chars().take(TITLE_MAX).collect::<String>()),
        false => title.to_string(),
    }
}

/// The note files read as notes, in the order a list shows them: by title.
pub fn listed(files: &[crate::NoteFile]) -> Vec<NamedNote> {
    let mut notes: Vec<NamedNote> = files.iter().map(|file| NamedNote { name: file.name.clone(), note: parse(&file.content) }).collect();
    notes.sort_by_cached_key(|named| title(&named.note).to_lowercase());
    notes
}

/// The notes `query` finds (in their title, category or a tag, any case),
/// grouped by category in the order each first comes.
pub fn group(notes: &[Note], query: &str) -> Vec<NoteGroup> {
    let query = query.trim().to_lowercase();
    let mut groups: Vec<NoteGroup> = Vec::new();
    for (index, note) in notes.iter().enumerate().filter(|(_, note)| matches(note, &query)) {
        let category = note.category.trim().to_string();
        let row = NoteRow { index: index as u32, title: title(note) };
        match groups.iter_mut().find(|group| group.category == category) {
            Some(group) => group.notes.push(row),
            None => groups.push(NoteGroup { category, notes: vec![row] }),
        }
    }
    groups
}

fn matches(note: &Note, query: &str) -> bool {
    let haystack = format!("{} {} {}", title(note), note.category, note.tags.join(" ")).to_lowercase();
    query.is_empty() || haystack.contains(query)
}

/// A new note's file name: the time in base 36, as the app always named them.
pub fn new_name(millis: u128) -> String {
    const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut digits = Vec::new();
    let mut left = millis;
    loop {
        digits.push(DIGITS[(left % 36) as usize]);
        left /= 36;
        if left == 0 {
            break;
        }
    }
    digits.reverse();
    format!("{}.md", String::from_utf8(digits).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    /// The tags are split once, here, however a client typed them.
    #[test]
    fn tags_typed_as_one_text_are_saved_one_by_one() {
        let note = Note { tags: vec!["a, b,, c ".into()], ..Note::default() };
        assert!(serialize(&note).contains("tags: a, b, c\n"), "{}", serialize(&note));
        assert_eq!(parse(&serialize(&note)).tags, ["a", "b", "c"]);
    }

    use super::*;

    const WITH_META: &str = "---\ntitle: varias cuentas\ncategory: Ia\ntags: claude, cuentas\n---\nQuiero **dos** cuentas.\n";

    fn note(title: &str, category: &str, tags: &[&str]) -> Note {
        Note { title: title.into(), category: category.into(), tags: tags.iter().map(|tag| tag.to_string()).collect(), body: String::new() }
    }

    #[test]
    fn the_frontmatter_is_read_apart_from_the_body() {
        let note = parse(WITH_META);
        assert_eq!((note.title.as_str(), note.category.as_str()), ("varias cuentas", "Ia"));
        assert_eq!(note.tags, ["claude", "cuentas"]);
        assert_eq!(note.body, "Quiero **dos** cuentas.\n");
    }

    #[test]
    fn without_frontmatter_the_whole_text_is_the_body() {
        assert_eq!(parse("# Plan\nuno\n"), Note { body: "# Plan\nuno\n".into(), ..Note::default() });
        assert_eq!(parse("---\nsin cierre"), Note { body: "---\nsin cierre".into(), ..Note::default() });
    }

    #[test]
    fn a_note_written_reads_back_the_same() {
        let note = parse(WITH_META);
        assert_eq!(parse(&serialize(&note)), note);
        assert_eq!(serialize(&Note::default()), "---\ntitle: \ncategory: \ntags: \n---\n", "a new note's fields, empty");
    }

    #[test]
    fn the_title_is_its_own_or_the_first_line() {
        assert_eq!(title(&parse(WITH_META)), "varias cuentas");
        assert_eq!(title(&parse("\n# Plan\nuno")), "Plan", "without the heading marks");
        assert_eq!(title(&parse("")), "Nota");
        assert_eq!(title(&parse(&"a".repeat(50))).chars().count(), TITLE_MAX + 1, "cut, with an ellipsis");
    }

    #[test]
    fn a_list_is_by_title_and_its_groups_by_first_category() {
        let files = [("b.md", "---\ntitle: zeta\ncategory: Ia\ntags: \n---\n"), ("a.md", "# Compra"), ("c.md", "---\ntitle: alfa\ncategory: Ia\ntags: \n---\n")];
        let files: Vec<crate::NoteFile> = files.iter().map(|(name, content)| crate::NoteFile { name: name.to_string(), content: content.to_string() }).collect();
        let listed = listed(&files);
        let names: Vec<&str> = listed.iter().map(|named| named.name.as_str()).collect();
        assert_eq!(names, ["c.md", "a.md", "b.md"], "alfa, Compra, zeta");
        let notes: Vec<Note> = listed.into_iter().map(|named| named.note).collect();
        let groups = group(&notes, "");
        let shown: Vec<(&str, Vec<&str>)> = groups.iter().map(|g| (g.category.as_str(), g.notes.iter().map(|row| row.title.as_str()).collect())).collect();
        assert_eq!(shown, [("Ia", vec!["alfa", "zeta"]), ("", vec!["Compra"])]);
        assert_eq!(groups[0].notes[1].index, 2, "rows point back into what was grouped");
    }

    #[test]
    fn the_search_looks_in_title_category_and_tags() {
        let notes = [note("zeta", "Ia", &["claude"]), note("compra", "", &[]), note("", "", &[])];
        let found = |query: &str| group(&notes, query).iter().flat_map(|g| g.notes.iter().map(|row| row.index)).collect::<Vec<_>>();
        assert_eq!(found("CLAUDE"), [0], "a tag, any case");
        assert_eq!(found("ia"), [0], "the category");
        assert_eq!(found("compra"), [1]);
        assert_eq!(found("nota"), [2], "the title it shows");
        assert!(found("nada").is_empty());
    }

    #[test]
    fn a_new_note_is_named_by_the_time_in_base_36() {
        assert_eq!(new_name(0), "0.md");
        assert_eq!(new_name(36), "10.md");
        assert_eq!(new_name(1_796_762_888_338), "mxf68djm.md");
    }
}
