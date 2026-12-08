import { invoke } from '@tauri-apps/api/core'
import type { NamedNote } from '../../generated/bindings/NamedNote'
import type { Note } from '../../generated/bindings/Note'
import type { NoteGroup } from '../../generated/bindings/NoteGroup'

export type { NamedNote, Note, NoteGroup }

// What a note says, how the list orders, groups and searches them, and a new
// one's name are decided in Rust (`bento_notes::note`), the rule the CLI
// lists them by too. These only ask.

// Every note, read and in the order the list shows them.
export function loadNotes(): Promise<NamedNote[]> {
  return invoke<NamedNote[]>('notes_listed')
}

// The notes `query` finds, by category (empty: none), each row with the
// index of its note in `notes` and the title it shows.
export function groupNotes(notes: Note[], query: string): Promise<NoteGroup[]> {
  return invoke<NoteGroup[]>('notes_group', { notes, query })
}

// The note as its file.
export function serializeNote(note: Note): Promise<string> {
  return invoke<string>('notes_serialize', { note })
}

export function newNoteName(): Promise<string> {
  return invoke<string>('notes_new_name')
}
