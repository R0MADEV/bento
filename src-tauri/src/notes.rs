//! Los comandos de notas. El almacén y las reglas de una nota (sus campos, su
//! título, el orden y los grupos de la lista, la búsqueda, el nombre de una
//! nueva) viven en `bento_notes`, que comparten el desktop, el daemon y el CLI.

use bento_notes::note::{self, NamedNote, Note, NoteGroup};
pub use bento_notes::NoteFile;

#[tauri::command]
pub fn notes_list() -> Result<Vec<NoteFile>, String> {
    bento_notes::list()
}

/// Every note read, in the order the list shows them.
#[tauri::command]
pub fn notes_listed() -> Result<Vec<NamedNote>, String> {
    bento_notes::list().map(|files| note::listed(&files))
}

/// The notes `query` finds, grouped by category, each row with its title.
#[tauri::command]
pub fn notes_group(notes: Vec<Note>, query: String) -> Vec<NoteGroup> {
    note::group(&notes, &query)
}

#[tauri::command]
pub fn notes_serialize(note: Note) -> String {
    note::serialize(&note)
}

#[tauri::command]
pub fn notes_new_name() -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    note::new_name(now.as_millis())
}

#[tauri::command]
pub fn notes_write(name: String, content: String) -> Result<(), String> {
    bento_notes::write(&name, &content)
}

#[tauri::command]
pub fn notes_delete(name: String) -> Result<(), String> {
    bento_notes::delete(&name)
}
