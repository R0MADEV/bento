//! The keys of each place, said twice: a few on the pane's top edge, short
//! enough not to be cut off there, and all of them on `?`, grouped, filling
//! the pane. A key only on the edge was a key nobody found once it was long.

use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

use crate::i18n::{n_, t};

/// Where the keyboard is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Place {
    TaskList,
    TaskCode,
    Docker,
    Notes,
    Review,
    Jira,
    Rules,
}

/// What a group of keys is about, and each key with what it does.
type Sheet = &'static [(&'static str, &'static [(&'static str, &'static str)])];

/// The few keys on the pane's top edge: the way to all of them first, then
/// the most used.
pub(super) fn hint(place: Place) -> &'static str {
    let hint = match place {
        Place::TaskList => n_("? atajos · → ficheros · t terminal · n nueva"),
        Place::TaskCode => n_("? atajos · / buscar · ← tareas · → terminal"),
        Place::Docker => n_("? atajos · x arrancar/parar · R reiniciar"),
        Place::Notes => n_("? atajos · n nueva · e editar · d borrar · /"),
        Place::Review => n_("? atajos · ↵ diff · espacio revisado · r review"),
        Place::Jira => n_("? atajos · ↵ abrir · m mover · B tablero"),
        Place::Rules => n_("? atajos · e editar · t/r usar · n nueva"),
    };
    t(hint)
}

const GENERAL: (&str, &[(&str, &str)]) = (
    n_("General"),
    &[("b", n_("plegar o desplegar la lista")), ("Tab ⇧Tab", n_("cambiar de pestaña")), (n_("? o Esc"), n_("cerrar esta ayuda")), ("q", n_("salir"))],
);

fn sheet(place: Place) -> Sheet {
    match place {
        Place::TaskList => TASK_LIST,
        Place::TaskCode => TASK_CODE,
        Place::Docker => DOCKER,
        Place::Notes => NOTES,
        Place::Review => REVIEW,
        Place::Jira => JIRA,
        Place::Rules => RULES,
    }
}

/// The task's terminal, from the task list or from its files alike.
const TASK_TERMINAL: (&str, &[(&str, &str)]) = (
    n_("Terminal de la tarea"),
    &[("t", n_("abrir su terminal o entrar en ella")), ("T", n_("plegar o desplegar la terminal")), ("+", n_("abrir otra terminal en la tarea")), ("[ ]", n_("pasar a otra terminal de la tarea")), ("F12", n_("volver de la terminal (o un clic fuera)"))],
);

const TASK_LIST: Sheet = &[
    (n_("Moverse"), &[("↑ ↓", n_("elegir tarea")), ("→ ↵", n_("ver sus ficheros")), ("/", n_("filtrar tareas"))]),
    (n_("Tareas"), &[("n", n_("nueva tarea")), ("a", n_("añadir proyecto")), ("d", n_("eliminar tarea")), ("u", n_("actualizar"))]),
    TASK_TERMINAL,
    GENERAL,
];

const TASK_CODE: Sheet = &[
    (n_("Moverse"), &[("↑ ↓", n_("elegir fichero")), (n_("↵ espacio"), n_("abrir o cerrar el fichero")), ("←", n_("volver a las tareas")), ("→", n_("entrar en la terminal"))]),
    (n_("Código"), &[("v", n_("una o dos columnas")), ("⇧← ⇧→", n_("desplazar a los lados")), (n_("arrastrar"), n_("seleccionar y copiar código"))]),
    (n_("Buscar en toda la tarea"), &[(n_("/ o Ctrl+F"), n_("buscar")), ("↵ ↓", n_("siguiente resultado")), ("↑", n_("resultado anterior")), ("Esc", n_("cerrar la búsqueda"))]),
    TASK_TERMINAL,
    GENERAL,
];

const DOCKER: Sheet = &[
    (n_("Contenedores"), &[("↑ ↓", n_("elegir contenedor")), ("x", n_("arrancar o parar")), ("R", n_("reiniciar")), ("f", n_("seguir el log en vivo")), ("e", n_("solo los errores del log")), ("u", n_("actualizar"))]),
    GENERAL,
];

const NOTES: Sheet = &[
    (n_("Notas"), &[("↑ ↓", n_("elegir nota")), ("/", n_("buscar por título, categoría o etiqueta")), ("u", n_("actualizar"))]),
    (n_("Escribir"), &[("n", n_("nueva nota")), ("e ↵", n_("editar en tu $EDITOR")), ("d", n_("eliminar nota"))]),
    GENERAL,
];

const RULES: Sheet = &[
    (n_("Reglas"), &[("↑ ↓", n_("elegir regla")), ("e ↵", n_("leer y editar en tu $EDITOR")), ("u", n_("actualizar"))]),
    (n_("Del proyecto"), &[("t", n_("usarla o no en tareas (features y bugs)")), ("r", n_("usarla o no en Tech Review")), ("a", n_("escribirlas en sus tareas abiertas"))]),
    (n_("Escribir"), &[("n", n_("nueva regla donde está el cursor")), ("d", n_("eliminar regla"))]),
    GENERAL,
];

const JIRA: Sheet = &[
    (n_("Tablero"), &[("← → ↑ ↓", n_("moverse por las tarjetas")), (n_("↵ o clic"), n_("abrir la tarjeta")), ("Esc ←", n_("volver al tablero o a las cuentas")), ("⇧← ⇧→", n_("pasar la tarjeta a otra columna")), ("u", n_("actualizar"))]),
    (n_("Qué se ve"), &[("B", n_("elegir tablero (busca en Jira)")), ("i", n_("las mías (en el tablero, con sus columnas)")), ("/", n_("buscar con JQL")), ("f", n_("filtrar por persona"))]),
    (n_("La tarjeta"), &[("m", n_("moverla de estado")), ("c", n_("comentar en tu $EDITOR")), ("e", n_("editar la descripción")), ("E", n_("poner la estimación")), ("o", n_("abrirla en el navegador")), ("r", n_("abrir su épica, subtareas o enlazadas"))]),
    (n_("Crear"), &[("n", n_("nueva issue en tu $EDITOR")), ("N", n_("varias, una por línea"))]),
    (n_("Cuentas"), &[("a", n_("añadir cuenta")), ("d", n_("eliminar la cuenta (en la lista)"))]),
    GENERAL,
];

const REVIEW: Sheet = &[
    (n_("Moverse"), &[("← →", n_("raíl, ficheros e informe")), ("↑ ↓", n_("elegir")), ("o b p", n_("repos, ramas o PRs")), ("i", n_("las reviews en marcha y recientes")), (n_("F3 o /"), n_("buscar"))]),
    (
        n_("En la lista de reviews"),
        &[("↵", n_("su terminal si sigue; si no, su informe")), ("t", n_("ir a su terminal, para hablar con el agente")), ("d", n_("parar la que corre o quitar la terminada")), ("r", n_("relanzar la fallida, parada o interrumpida"))],
    ),
    (
        n_("Ficheros"),
        &[
            ("↵", n_("abrir o cerrar su diff")),
            (n_("espacio"), n_("marcar como revisado")),
            ("f", n_("filtrar por estado")),
            ("z", n_("expandir o colapsar todo")),
            ("l", n_("vista árbol o lista")),
            ("2", n_("una o dos columnas")),
            (", .", n_("comentario anterior o siguiente")),
        ],
    ),
    (
        n_("Comentar y copiar"),
        &[("c", n_("comentar la línea del diff")), ("A", n_("comentar el fichero")), ("E", n_("abrir en el editor")), ("C", n_("copiar el diff")), ("R", n_("copiar la ruta"))],
    ),
    (
        n_("Review"),
        &[
            (n_("r o n"), n_("abrir una AI Review en una terminal de su tarea")),
            ("c", n_("parar mientras corre; si no, el contexto")),
            ("a", n_("preguntar a la review")),
            ("h", n_("historial de reviews")),
            ("w", n_("mostrar u ocultar el informe")),
            ("S", n_("ajustes del agente: agente, base y comparar")),
            ("D", n_("borrar el informe, tras confirmar")),
            ("g G t", n_("agente, secundario y terciario")),
            ("x", n_("comparar agentes")),
            (n_("u o F5"), n_("actualizar")),
            ("U", n_("auto-actualizar")),
        ],
    ),
    (
        n_("Terminal de la review"),
        &[("t", n_("entrar en la terminal del agente")), ("w", n_("plegar el informe sobre la terminal")), ("F12", n_("volver de la terminal"))],
    ),
    (n_("Con un PR abierto"), &[("P", n_("ver su review o su descripción")), ("a", n_("comentar en el PR")), ("y", n_("aprobar")), ("X", n_("pedir cambios")), ("m", n_("comentar la review"))]),
    (n_("General"), &[("Tab ⇧Tab", n_("cambiar de pestaña")), (n_("? o Esc"), n_("cerrar esta ayuda")), ("q", n_("salir"))]),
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
        lines.push(Line::from(Span::styled(t(title), Style::new().add_modifier(Modifier::BOLD))));
        for (key, does) in *keys {
            let key = Span::styled(format!("  {:<KEY_WIDTH$}", t(key)), Style::new().fg(Color::Indexed(4)));
            lines.push(Line::from(vec![key, Span::raw(t(does))]));
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLACES: [Place; 7] = [Place::TaskList, Place::TaskCode, Place::Docker, Place::Notes, Place::Review, Place::Jira, Place::Rules];

    #[test]
    fn the_edge_holds_few_enough_keys_to_be_read_whole() {
        for place in PLACES {
            let hint = hint(place);
            assert!(hint.chars().count() <= 48, "{place:?}: {hint}");
            // First, so a narrow pane cuts anything but the way to the rest.
            assert!(hint.starts_with("? atajos"), "{place:?}: {hint}");
            let english = crate::i18n::t_in(bento_core::locale::Locale::En, hint);
            assert!(english.chars().count() <= 48, "{place:?}: {english}");
        }
    }

    /// Whether a line of `place`'s sheet gives `key` and says `does`.
    fn says(place: Place, key: &str, does: &str) -> bool {
        for line in lines(place) {
            let line = line.to_string();
            let gives_it = line.trim_start().starts_with(key) && line.contains(does);
            if gives_it {
                return true;
            }
        }
        false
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

    /// From the task list nothing said how to reach the terminal.
    #[test]
    fn the_task_list_s_edge_says_how_to_reach_the_terminal() {
        assert!(hint(Place::TaskList).contains("t terminal"), "{}", hint(Place::TaskList));
    }

    /// The terminal's keys work from the files too: their sheet gave none.
    #[test]
    fn the_sheet_of_the_code_has_the_task_s_terminal_keys() {
        for (key, does) in [("t", "terminal"), ("+", "otra terminal"), ("[ ]", "otra terminal"), ("F12", "volver")] {
            assert!(says(Place::TaskCode, key, does), "{key} {does}");
        }
    }

    #[test]
    fn the_sheet_of_the_review_has_its_files_run_and_pr() {
        let keys = [("↵", "diff"), ("espacio", "revisado"), ("r", "AI Review"), ("a", "preguntar"), ("h", "historial"), ("P", "descripción"), ("y", "aprobar"), ("u", "actualizar"), ("U", "auto-actualizar"), ("X", "pedir cambios"), ("q", "salir")];
        for (key, does) in keys {
            assert!(says(Place::Review, key, does), "{key} {does}");
        }
    }

    /// Several reviews run at once now, listed like the tasks.
    #[test]
    fn the_sheet_of_the_review_says_how_to_reach_and_handle_its_reviews() {
        for (key, does) in [("i", "reviews en marcha"), ("↵", "su terminal"), ("t", "hablar con el agente"), ("d", "parar la que corre"), ("r", "relanzar")] {
            assert!(says(Place::Review, key, does), "{key} {does}");
        }
    }

    /// A review in a terminal, as on the desktop: its settings folded, its
    /// report above its agent, the report deletable.
    #[test]
    fn the_sheet_of_the_review_has_its_terminal_its_report_and_its_settings() {
        for (key, does) in [("S", "ajustes del agente"), ("D", "borrar el informe"), ("w", "plegar el informe"), ("F12", "volver de la terminal")] {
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
    fn the_sheet_of_docker_has_its_log_live_and_filtered() {
        for (key, does) in [("f", "en vivo"), ("e", "errores"), ("x", "parar"), ("R", "reiniciar")] {
            assert!(says(Place::Docker, key, does), "{key} {does}");
        }
    }

    /// What a letter does in `place`'s sheet, if it is there.
    fn doing(place: Place, wanted: &str) -> Vec<&'static str> {
        let mut found = Vec::new();
        for (_, keys) in sheet(place) {
            for (key, does) in *keys {
                if *key == wanted {
                    found.push(*does);
                }
            }
        }
        found
    }

    /// Going from tab to tab, a letter does the same kind of thing: `n`
    /// makes something new, `u` rereads, `d` removes, `/` looks for.
    #[test]
    fn the_same_letter_does_the_same_in_every_tab() {
        let meanings: [(&str, &[&str]); 4] = [("n", &["nuev"]), ("u", &["actualizar"]), ("d", &["eliminar", "borrar", "quitar"]), ("/", &["buscar", "filtrar"])];
        for place in PLACES {
            for (key, words) in meanings {
                for does in doing(place, key) {
                    let mut agrees = false;
                    for word in words {
                        agrees = agrees || does.contains(word);
                    }
                    let is_the_reread = key != "u" || does == "actualizar";
                    assert!(agrees && is_the_reread, "{place:?}: {key} {does}");
                }
            }
        }
    }

    #[test]
    fn every_place_says_how_to_close_it() {
        for place in PLACES {
            assert!(says(place, "? o Esc", "cerrar esta ayuda"), "{place:?}");
        }
    }
}
