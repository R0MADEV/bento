//! The keys of each place, said twice: a few on the pane's top edge, short
//! enough not to be cut off there, and all of them on `?`, grouped, filling
//! the pane. A key only on the edge was a key nobody found once it was long.

use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

/// Where the keyboard is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Place {
    TaskList,
    TaskCode,
    Docker,
    Notes,
    Review,
    Jira,
}

/// What a group of keys is about, and each key with what it does.
type Sheet = &'static [(&'static str, &'static [(&'static str, &'static str)])];

/// The few keys on the pane's top edge: the way to all of them first, then
/// the most used.
pub(super) fn hint(place: Place) -> &'static str {
    match place {
        Place::TaskList => "? atajos · → ficheros · n nueva · d eliminar",
        Place::TaskCode => "? atajos · / buscar · ← tareas · → terminal",
        Place::Docker => "? atajos · x arrancar/parar · R reiniciar",
        Place::Notes => "? atajos · n nueva · e editar · d borrar · /",
        Place::Review => "? atajos · ↵ diff · espacio revisado · r review",
        Place::Jira => "? atajos · ↵ abrir · m mover · B tablero",
    }
}

const GENERAL: (&str, &[(&str, &str)]) = (
    "General",
    &[("b", "plegar o desplegar la lista"), ("Tab ⇧Tab", "cambiar de pestaña"), ("? o Esc", "cerrar esta ayuda"), ("q", "salir")],
);

fn sheet(place: Place) -> Sheet {
    match place {
        Place::TaskList => &[
            ("Moverse", &[("↑ ↓", "elegir tarea"), ("→ ↵", "ver sus ficheros"), ("/", "filtrar tareas")]),
            ("Tareas", &[("n", "nueva tarea"), ("a", "añadir proyecto"), ("d", "eliminar tarea"), ("u", "actualizar")]),
            ("Terminal de la tarea", &[("t", "abrir su terminal o entrar en ella"), ("T", "plegar o desplegar la terminal"), ("F12", "volver de la terminal (o un clic fuera)")]),
            GENERAL,
        ],
        Place::TaskCode => &[
            ("Moverse", &[("↑ ↓", "elegir fichero"), ("↵ espacio", "abrir o cerrar el fichero"), ("←", "volver a las tareas"), ("→", "entrar en la terminal")]),
            ("Código", &[("v", "una o dos columnas"), ("⇧← ⇧→", "desplazar a los lados"), ("arrastrar", "seleccionar y copiar código")]),
            ("Buscar en toda la tarea", &[("/ o Ctrl+F", "buscar"), ("↵ ↓", "siguiente resultado"), ("↑", "resultado anterior"), ("Esc", "cerrar la búsqueda")]),
            GENERAL,
        ],
        Place::Docker => &[
            ("Contenedores", &[("↑ ↓", "elegir contenedor"), ("x", "arrancar o parar"), ("R", "reiniciar"), ("u", "actualizar")]),
            GENERAL,
        ],
        Place::Notes => &[
            ("Notas", &[("↑ ↓", "elegir nota"), ("/", "buscar por título, categoría o etiqueta"), ("u", "actualizar")]),
            ("Escribir", &[("n", "nueva nota"), ("e ↵", "editar en tu $EDITOR"), ("d", "eliminar nota")]),
            GENERAL,
        ],
        Place::Review => REVIEW,
        Place::Jira => JIRA,
    }
}

const JIRA: Sheet = &[
    ("Tablero", &[("← → ↑ ↓", "moverse por las tarjetas"), ("↵ o clic", "abrir la tarjeta"), ("Esc ←", "volver al tablero o a las cuentas"), ("⇧← ⇧→", "pasar la tarjeta a otra columna"), ("u", "actualizar")]),
    ("Qué se ve", &[("B", "elegir tablero (busca en Jira)"), ("i", "las mías (en el tablero, con sus columnas)"), ("/", "buscar con JQL"), ("f", "filtrar por persona")]),
    ("La tarjeta", &[("m", "moverla de estado"), ("c", "comentar en tu $EDITOR"), ("e", "editar la descripción"), ("E", "poner la estimación"), ("o", "abrirla en el navegador"), ("r", "abrir su épica, subtareas o enlazadas")]),
    ("Crear", &[("n", "nueva issue en tu $EDITOR"), ("N", "varias, una por línea")]),
    ("Cuentas", &[("a", "añadir cuenta"), ("d", "eliminar la cuenta (en la lista)")]),
    GENERAL,
];

const REVIEW: Sheet = &[
    ("Moverse", &[("← →", "raíl, ficheros e informe"), ("↑ ↓", "elegir"), ("o b p", "repos, ramas o PRs"), ("F3 o /", "buscar")]),
    (
        "Ficheros",
        &[
            ("↵", "abrir o cerrar su diff"),
            ("espacio", "marcar como revisado"),
            ("f", "filtrar por estado"),
            ("z", "expandir o colapsar todo"),
            ("l", "vista árbol o lista"),
            ("2", "una o dos columnas"),
            (", .", "comentario anterior o siguiente"),
        ],
    ),
    (
        "Comentar y copiar",
        &[("c", "comentar la línea del diff"), ("A", "comentar el fichero"), ("E", "abrir en el editor"), ("C", "copiar el diff"), ("R", "copiar la ruta")],
    ),
    (
        "Review",
        &[
            ("r", "lanzar AI Review"),
            ("c", "parar mientras corre; si no, el contexto"),
            ("a", "preguntar a la review"),
            ("h", "historial de reviews"),
            ("w", "mostrar u ocultar el informe"),
            ("g G t", "agente, secundario y terciario"),
            ("x", "comparar agentes"),
            ("u", "auto-actualizar"),
            ("F5", "actualizar"),
        ],
    ),
    ("Con un PR abierto", &[("P", "ver su review o su descripción"), ("a", "comentar en el PR"), ("y", "aprobar"), ("n", "pedir cambios"), ("m", "comentar la review")]),
    ("General", &[("Tab ⇧Tab", "cambiar de pestaña"), ("? o Esc", "cerrar esta ayuda"), ("q", "salir")]),
];

/// How wide the keys' column is, so what they do lines up.
const KEY_WIDTH: usize = 12;

/// Every key of `place`, grouped, for the pane.
pub(super) fn lines(place: Place) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    for (index, (title, keys)) in sheet(place).iter().enumerate() {
        if index > 0 {
            lines.push(Line::raw(""));
        }
        lines.push(Line::from(Span::styled(*title, Style::new().add_modifier(Modifier::BOLD))));
        for (key, does) in *keys {
            let key = Span::styled(format!("  {key:<KEY_WIDTH$}"), Style::new().fg(Color::Indexed(4)));
            lines.push(Line::from(vec![key, Span::raw(*does)]));
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLACES: [Place; 6] = [Place::TaskList, Place::TaskCode, Place::Docker, Place::Notes, Place::Review, Place::Jira];

    #[test]
    fn the_edge_holds_few_enough_keys_to_be_read_whole() {
        for place in PLACES {
            let hint = hint(place);
            assert!(hint.chars().count() <= 48, "{place:?}: {hint}");
            // First, so a narrow pane cuts anything but the way to the rest.
            assert!(hint.starts_with("? atajos"), "{place:?}: {hint}");
        }
    }

    /// Whether a line of `place`'s sheet gives `key` and says `does`.
    fn says(place: Place, key: &str, does: &str) -> bool {
        lines(place).iter().map(|line| line.to_string()).any(|line| line.trim_start().starts_with(key) && line.contains(does))
    }

    #[test]
    fn the_sheet_has_every_key_of_the_task_list() {
        for (key, does) in [("d", "eliminar tarea"), ("n", "nueva tarea"), ("a", "añadir proyecto"), ("t", "terminal"), ("/", "filtrar"), ("q", "salir")] {
            assert!(says(Place::TaskList, key, does), "{key} {does}");
        }
    }

    #[test]
    fn the_sheet_of_the_code_has_its_search_and_ways_out() {
        for (key, does) in [("/", "buscar"), ("←", "tareas"), ("→", "terminal"), ("v", "columnas"), ("↵", "siguiente")] {
            assert!(says(Place::TaskCode, key, does), "{key} {does}");
        }
    }

    #[test]
    fn the_sheet_of_the_review_has_its_files_run_and_pr() {
        let keys = [("↵", "diff"), ("espacio", "revisado"), ("r", "AI Review"), ("a", "preguntar"), ("h", "historial"), ("P", "descripción"), ("y", "aprobar"), ("F5", "actualizar"), ("q", "salir")];
        for (key, does) in keys {
            assert!(says(Place::Review, key, does), "{key} {does}");
        }
    }

    #[test]
    fn the_sheet_of_the_notes_has_writing_them() {
        for (key, does) in [("n", "nueva nota"), ("e", "editar"), ("d", "eliminar"), ("/", "buscar")] {
            assert!(says(Place::Notes, key, does), "{key} {does}");
        }
    }

    #[test]
    fn the_sheet_of_jira_has_every_key_of_the_tab() {
        let keys = [("↵", "abrir"), ("⇧←", "otra columna"), ("i", "las mías"), ("/", "JQL"), ("B", "tablero"), ("f", "persona"), ("m", "mover"), ("c", "comentar"), ("e", "descripción"), ("E", "estimación"), ("o", "navegador"), ("r", "épica"), ("n", "nueva issue"), ("N", "varias"), ("a", "añadir cuenta"), ("d", "eliminar")];
        for (key, does) in keys {
            assert!(says(Place::Jira, key, does), "{key} {does}");
        }
    }

    #[test]
    fn every_place_says_how_to_close_it() {
        for place in PLACES {
            assert!(says(place, "? o Esc", "cerrar esta ayuda"), "{place:?}");
        }
    }
}
