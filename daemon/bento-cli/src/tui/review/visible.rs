//! Lo que se ve de cada lista: qué pasa el filtro y cuál está marcada.
//!
//! Aparte porque son las respuestas a "¿qué estoy mirando?" y "¿sobre qué voy a
//! actuar?", y confundirlas fue justo el fallo: con un filtro puesto, la fila

use serde_json::Value;

use bento_review::file_filter;

use super::{FileFilter, ReviewState, SidebarTab};

impl ReviewState {
    /// Lo que va en la lista: los ficheros, y con el árbol puesto la cabecera
    /// de cada carpeta antes de los suyos.
    pub(super) fn listed_files(&self) -> Vec<super::rows::TreeRow<'_>> {
        let files = self.visible_files();
        match self.tree {
            true => super::rows::grouped(&files),
            false => files.into_iter().map(super::rows::TreeRow::File).collect(),
        }
    }

    /// Los ficheros que pasan el filtro de estado (`f`) y la búsqueda (`/`).
    /// El escritorio tiene su "Buscar archivos…" encima de la lista; aquí `/`
    /// filtraba ramas y texto pero no esto, así que con noventa ficheros no
    /// había forma de llegar a uno por su nombre.
    pub(super) fn visible_files(&self) -> Vec<&Value> {
        let searched = self.searched_files();
        let filtered = file_filter::filter(&self.filter_input(&searched), self.file_filter);
        let mut visible = Vec::new();
        for &index in &filtered.shown {
            let Some(file) = searched.get(index as usize) else { continue };
            visible.push(*file);
        }
        visible
    }

    /// The files as the filters see them: their status, and whether a
    /// comment is on them.
    fn filter_input(&self, files: &[&Value]) -> Vec<file_filter::FilterFile> {
        let text = |value: &Value, key: &str| value.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
        let commented: std::collections::HashSet<String> = self.inline_comments.iter().map(|comment| text(comment, "path")).collect();
        let mut input = Vec::new();
        for file in files {
            let commented = commented.contains(&text(file, "path"));
            input.push(file_filter::FilterFile { status: text(file, "status"), commented });
        }
        input
    }

    /// `f`: the next of the filters offered.
    pub(super) fn next_file_filter(&self) -> FileFilter {
        let offered: Vec<FileFilter> = self.filter_counts().into_iter().map(|(filter, _)| filter).collect();
        super::format::next_filter(self.file_filter, &offered)
    }

    /// Los que pasan la búsqueda, sea cual sea su estado.
    fn searched_files(&self) -> Vec<&Value> {
        let needle = self.file_search.to_lowercase();
        let mut searched = Vec::new();
        for file in &self.files {
            let path = file.get("path").and_then(Value::as_str).unwrap_or("");
            let is_found = needle.is_empty() || path.to_lowercase().contains(&needle);
            if !is_found {
                continue;
            }
            searched.push(file);
        }
        searched
    }

    /// Cuántos ficheros hay de cada tipo, para los cuatro filtros que el
    /// escritorio tiene siempre a la vista sobre la lista. Cuenta sobre lo que
    /// pasa la búsqueda: si no, los números no cuadran con la lista de debajo.
    pub(super) fn filter_counts(&self) -> Vec<(FileFilter, usize)> {
        let counts = file_filter::counts(&self.filter_input(&self.searched_files()));
        let count = |filter: FileFilter| match filter {
            FileFilter::All => counts.all,
            FileFilter::Added => counts.added,
            FileFilter::Modified => counts.modified,
            FileFilter::Deleted => counts.deleted,
            FileFilter::Commented => counts.commented,
        };
        file_filter::offered(&counts).into_iter().map(|filter| (filter, count(filter) as usize)).collect()
    }
}

/// Una fila de lo que se ve en el panel: un fichero, o una línea del diff de
/// uno desplegado. El escritorio despliega el diff bajo su fichero y lo navegas
/// todo junto; esta es esa misma lista.
pub(super) enum PaneRow<'a> {
    File(&'a Value),
    /// La cabecera de una carpeta, con el árbol puesto.
    Dir(String),
    Diff { path: String, row: super::format::DiffRow },
    Split { path: String, row: super::format::SplitRow },
    /// Un comentario ya puesto, bajo la línea de la que habla.
    Comment(&'a Value),
}

impl ReviewState {
    /// Los ficheros que se ven, con el diff de los abiertos bajo cada uno.
    pub(super) fn pane_rows(&self) -> Vec<PaneRow<'_>> {
        self.pane_rows_window(0, usize::MAX)
    }

    /// Sólo las filas que caben en pantalla. Armarlas copia cada línea de cada
    /// diff abierto, y con veintiocho ficheros de mil líneas eran veintiocho
    /// mil copias por frame para enseñar cuarenta: el desplazamiento se
    /// arrastraba, y tanto más cuanto menos filtrada estaba la lista.
    ///
    /// Los ficheros que quedan fuera de la ventana sólo se cuentan; el que la
    /// cruza se arma entero, que es lo que cuesta menos de razonar y ya deja
    /// el trabajo en un fichero en vez de en todos.
    pub(super) fn pane_rows_window(&self, first: usize, count: usize) -> Vec<PaneRow<'_>> {
        self.reparse_if_needed();
        let parsed = self.parsed.borrow();
        let mut out: Vec<PaneRow<'_>> = Vec::new();
        let mut at = 0;
        for row in self.listed_files() {
            if out.len() >= count {
                break;
            }
            // La cabecera de una carpeta es una fila más, y no despliega nada.
            let file = match row {
                super::rows::TreeRow::Dir(dir) => {
                    if at >= first && out.len() < count {
                        out.push(PaneRow::Dir(dir));
                    }
                    at += 1;
                    continue;
                }
                super::rows::TreeRow::File(file) => file,
            };
            let path = file.get("path").and_then(Value::as_str).unwrap_or("");
            let diff = parsed.rows.get(path);
            let block = 1 + diff.map(|rows| self.rows_of(path, rows)).unwrap_or(0);
            // Fuera de la ventana: basta con saber cuánto ocupa.
            if at + block <= first {
                at += block;
                continue;
            }
            let mut rows = vec![PaneRow::File(file)];
            if let Some(diff) = diff {
                for row in super::rows::pane_rows_of(self, path, diff) {
                    let line = row_line(&row);
                    rows.push(row);
                    // Los de esa línea van justo debajo, que es donde se leen.
                    for comment in self.comments_on(path, line) {
                        rows.push(PaneRow::Comment(comment));
                    }
                }
            }
            for (offset, row) in rows.into_iter().enumerate() {
                if at + offset >= first && out.len() < count {
                    out.push(row);
                }
            }
            at += block;
        }
        out
    }

    /// Cuántas filas aporta el diff de un fichero, con sus comentarios.
    fn rows_of(&self, path: &str, diff: &[super::format::DiffRow]) -> usize {
        let lines = match self.split {
            // Partido, un borrado y el añadido que lo sustituye son una fila.
            true => super::format::split_rows(diff.to_vec()).len(),
            false => diff.len(),
        };
        lines + self.comments_in(path, diff)
    }

    /// Cuántos comentarios caen dentro de este diff. Se preguntaba por cada
    /// línea, o sea todas las líneas por todos los comentarios: veintiocho mil
    /// por siete para contar unas filas. Casi ningún fichero tiene
    /// comentarios, así que primero se mira eso.
    fn comments_in(&self, path: &str, diff: &[super::format::DiffRow]) -> usize {
        let mut mine: Vec<&Value> = Vec::new();
        for comment in &self.inline_comments {
            if comment.get("path").and_then(Value::as_str) != Some(path) {
                continue;
            }
            mine.push(comment);
        }
        if mine.is_empty() {
            return 0;
        }
        let mut lines = std::collections::HashSet::new();
        for row in diff {
            let Some(line) = row.new_no else { continue };
            lines.insert(line);
        }
        let mut count = 0;
        for comment in mine {
            let Some(line) = bento_review::pr::comment_line(comment) else { continue };
            if lines.contains(&line) {
                count += 1;
            }
        }
        count
    }

    /// Cuántas filas hay, sin armarlas. Armarlas copia cada línea de cada
    /// diff abierto, y moverse por la lista sólo necesita el número: con un
    /// gesto de trackpad eran treinta copias de todo para bajar quince filas.
    pub(in crate::tui) fn pane_rows_len(&self) -> usize {
        self.reparse_if_needed();
        if let Some(len) = self.parsed.borrow().len {
            return len;
        }
        let total = self.count_rows();
        self.parsed.borrow_mut().len = Some(total);
        total
    }

    fn count_rows(&self) -> usize {
        let parsed = self.parsed.borrow();
        let mut total = 0;
        for row in self.listed_files() {
            total += 1;
            let super::rows::TreeRow::File(file) = row else { continue };
            let Some(path) = file.get("path").and_then(Value::as_str) else { continue };
            let Some(diff) = parsed.rows.get(path) else { continue };
            total += self.rows_of(path, diff);
        }
        total
    }

    /// Vuelve a partir los diffs sólo si cambió lo que se ve. Partirlos es lo
    /// caro —tres cuartas partes de lo que cuesta pintar— y entre un frame y
    /// el siguiente casi nunca cambia nada.
    fn reparse_if_needed(&self) {
        let mark = self.parse_mark();
        if self.parsed.borrow().mark == mark {
            return;
        }
        let mut parsed = self.parsed.borrow_mut();
        // El total se cuenta con esto, así que caduca con esto.
        parsed.len = None;
        parsed.rows = self
            .expanded
            .iter()
            .map(|(path, diff)| (path.clone(), super::format::diff_rows(&self.filtered(diff))))
            .collect();
        parsed.parses += 1;
        parsed.mark = mark;
    }

    /// La seña de lo guardado: qué ficheros están desplegados, con qué diff, y
    /// con qué búsqueda se partieron.
    fn parse_mark(&self) -> String {
        let mut open: Vec<String> = self
            .expanded
            .iter()
            .map(|(path, diff)| format!("{path}:{}", diff.len()))
            .collect();
        open.sort();
        // El filtro, las dos columnas y los comentarios no cambian cómo se
        // parte un diff, pero sí cuántas filas salen, y el total se guarda con
        // esto mismo.
        format!(
            "{}|{}|{:?}|{}|{}|{}",
            open.join(","),
            self.file_search,
            self.file_filter,
            self.split,
            self.tree,
            self.inline_comments.len(),
        )
    }

    /// Cuántas veces se han partido los diffs, para las pruebas.
    #[cfg(test)]
    pub(in crate::tui::review) fn diffs_parsed(&self) -> usize {
        self.parsed.borrow().parses
    }

    /// La rueda mueve lo que haya bajo el puntero: el informe si está sobre
    /// el cajón, y si no la lista de esa zona. La TUI captura el ratón, así
    /// que la rueda no la atiende el terminal — sin esto no hace nada.
    pub(in crate::tui) fn scroll_wheel(&mut self, column: u16, sidebar_width: u16, total: u16, step: i16) {
        // Cerrado no ocupa nada: mirando el ancho configurado, la rueda sobre
        // la derecha del panel movía un informe que no está en pantalla.
        let drawer = match self.drawer_open {
            true => self.drawer_width,
            false => 0,
        };
        let on_drawer = drawer > 0 && column >= total.saturating_sub(drawer);
        if on_drawer {
            self.scroll_drawer(step);
            return;
        }
        match column < sidebar_width {
            true => self.select_sidebar_by(step),
            // Desplazarse se lleva la fila marcada: es la que se comenta y
            // la que dice por dónde vas. La vista la sigue centrándola.
            false => self.select_file_by(step),
        }
    }

    /// Mueve el cursor del panel de archivos sin salirse de la lista.
    pub(in crate::tui) fn select_file_by(&mut self, delta: i16) {
        let last = self.pane_rows_len().saturating_sub(1);
        self.files_selected = self.files_selected.saturating_add_signed(delta as isize).min(last);
        // Moverse no es seleccionar: el ancla del arrastre se quedaba puesta
        // desde el clic anterior y desplazarse iba marcando todo lo que
        // quedaba en medio, como si estuvieras eligiendo líneas que comentar.
        self.drag_anchor = None;
    }

    /// Lo mismo para la lista del raíl, sea cual sea la pestaña abierta.
    pub(in crate::tui) fn select_sidebar_by(&mut self, delta: i16) {
        let current = match self.sidebar_tab {
            SidebarTab::Projects => self.projects_selected,
            SidebarTab::Branches => self.branches_selected,
            SidebarTab::Prs => self.prs_selected,
        };
        let last = self.sidebar_len().saturating_sub(1);
        self.select_sidebar(current.saturating_add_signed(delta as isize).min(last));
    }

    /// Las filas que llevan un comentario, en orden. Es lo que hace falta
    /// para ir al siguiente sin bajar línea a línea: en un PR de sesenta
    /// ficheros, encontrarlos a mano no es encontrarlos.
    pub(in crate::tui) fn comment_rows(&self) -> Vec<usize> {
        let mut rows = Vec::new();
        for (index, row) in self.pane_rows().iter().enumerate() {
            if !matches!(row, PaneRow::Comment(_)) {
                continue;
            }
            rows.push(index);
        }
        rows
    }

    /// Si el diff de un fichero está desplegado bajo su fila.
    pub(super) fn is_expanded(&self, path: &str) -> bool {
        self.expanded.contains_key(path)
    }

    /// Los comentarios puestos en una línea de un fichero.
    fn comments_on(&self, path: &str, line: Option<u64>) -> Vec<&Value> {
        let mut found = Vec::new();
        if line.is_none() {
            return found;
        }
        for comment in &self.inline_comments {
            let same_file = comment.get("path").and_then(Value::as_str) == Some(path);
            // `line` viene a null cuando la línea ya no está en la versión
            // nueva; GitHub guarda entonces la que tenía al comentarse.
            let is_on_the_line = same_file && bento_review::pr::comment_line(comment) == line;
            if !is_on_the_line {
                continue;
            }
            found.push(comment);
        }
        found
    }

    /// Si el hilo de un comentario está resuelto en GitHub.
    pub(super) fn is_resolved(&self, id: u64) -> bool {
        bento_review::threads::resolved_comment_ids(&self.threads).contains(&id)
    }

    /// El comentario de la fila marcada, para contestarlo o retirarlo.
    pub(in crate::tui) fn selected_comment(&self) -> Option<u64> {
        comment_id_at(&self.row_at(self.files_selected), 0)
    }

    /// Una fila suelta, sin armar las de arriba: lo que necesitan las
    /// preguntas de "¿sobre qué estoy?".
    pub(super) fn row_at(&self, index: usize) -> Vec<PaneRow<'_>> {
        self.pane_rows_window(index, 1)
    }

    /// El fichero de la fila marcada, esté marcada su fila o una de su diff.
    pub(super) fn selected_path(&self) -> Option<String> {
        match self.row_at(self.files_selected).first()? {
            PaneRow::File(file) => file.get("path").and_then(Value::as_str).map(String::from),
            PaneRow::Diff { path, .. } | PaneRow::Split { path, .. } => Some(path.clone()),
            PaneRow::Comment(c) => c.get("path").and_then(Value::as_str).map(String::from),
            PaneRow::Dir(_) => None,
        }
    }

    /// Las líneas que abarca la selección, si abarca más de una. GitHub las
    /// quiere en orden —la primera antes que la última—, y arrastrar hacia
    /// arriba las da al revés.
    pub(in crate::tui) fn comment_range(&self) -> Option<(u64, u64)> {
        let anchor = self.drag_anchor?;
        let from = row_line(self.row_at(anchor).first()?)?;
        let to = row_line(self.row_at(self.files_selected).first()?)?;
        let (first, last) = match from <= to {
            true => (from, to),
            false => (to, from),
        };
        (first != last).then_some((first, last))
    }



    /// La línea del fichero nuevo bajo el cursor, si está sobre una del diff.
    pub(super) fn selected_diff_line(&self) -> Option<u64> {
        row_line(self.row_at(self.files_selected).first()?)
    }

    /// Fire-and-forget: guarda la lista de revisados para este proyecto+base.
    pub(in crate::tui) fn header_lines(&self) -> u16 {
        // The width only affects how the project path is shortened, never how
        // many lines there are.
        super::rail_header::header(self, 22).len() as u16
    }

    /// How many rows the rail is showing for the tab that is open. The click
    /// handler needs it to reject clicks past the end of the list.
    pub(in crate::tui) fn sidebar_len(&self) -> usize {
        match self.sidebar_tab {
            SidebarTab::Projects => self.browse_dirs.len(),
            SidebarTab::Branches => self.visible_branches().len(),
            SidebarTab::Prs => self.prs.len(),
        }
    }

    /// How many saved reviews the history is showing, for the same reason.
    pub(in crate::tui) fn checkpoints_len(&self) -> usize {
        self.checkpoints.len()
    }

    /// Picks one of them, ignoring a row that is not there.
    pub(in crate::tui) fn select_checkpoint(&mut self, index: usize) {
        if index < self.checkpoints.len() {
            self.checkpoints_selected = index;
        }
    }

    /// Moves the selection of the open tab, ignoring a row that is not there.
    /// Each tab keeps its own cursor, so switching back finds it where it was.
    pub(in crate::tui) fn select_sidebar(&mut self, index: usize) {
        if index >= self.sidebar_len() {
            return;
        }
        match self.sidebar_tab {
            SidebarTab::Projects => self.projects_selected = index,
            SidebarTab::Branches => self.branches_selected = index,
            SidebarTab::Prs => self.prs_selected = index,
        }
    }

    /// La rama marcada: la de la lista que se está viendo, no la de la lista
    /// entera. Con un filtro puesto, la fila 0 de lo que ves no es la fila 0 de
    /// todas — se elegía otra rama, y los ficheros eran los de esa otra.
    pub(super) fn selected_branch(&self) -> Option<String> {
        self.visible_branches().get(self.branches_selected).map(|b| (*b).clone())
    }

    /// Las ramas que pasan el filtro escrito con `/`.
    pub(super) fn visible_branches(&self) -> Vec<&String> {
        let needle = self.search.to_lowercase();
        let mut visible = Vec::new();
        for branch in &self.branches {
            let is_found = needle.is_empty() || branch.to_lowercase().contains(&needle);
            if !is_found {
                continue;
            }
            visible.push(branch);
        }
        visible
    }

    /// El texto con solo las líneas que contienen la búsqueda. Se aplica al
    /// diff de un archivo, al de un PR y a la salida de la review.
    pub(super) fn filtered(&self, text: &str) -> String {
        if self.file_search.is_empty() {
            return text.to_string();
        }
        let needle = self.file_search.to_lowercase();
        let mut kept: Vec<&str> = Vec::new();
        for line in text.lines() {
            if !line.to_lowercase().contains(&needle) {
                continue;
            }
            kept.push(line);
        }
        kept.join("\n")
    }
}

/// La línea del fichero nuevo de una fila, que en la vista partida es la de la
/// columna derecha: es a la que GitHub ancla los comentarios.
pub(super) fn row_line(row: &PaneRow<'_>) -> Option<u64> {
    match row {
        PaneRow::Diff { row, .. } => row.new_no,
        PaneRow::Split { row, .. } => row.right.as_ref().and_then(|r| r.new_no),
        PaneRow::File(_) | PaneRow::Comment(_) | PaneRow::Dir(_) => None,
    }
}

/// El id del comentario de una fila, si esa fila es un comentario.
pub(super) fn comment_id_at(rows: &[PaneRow<'_>], index: usize) -> Option<u64> {
    match rows.get(index)? {
        PaneRow::Comment(c) => c.get("id").and_then(Value::as_u64),
        _ => None,
    }
}

impl ReviewState {
    /// Vuelve a pedir lo que se ve ahora mismo: los archivos y la pestaña
    /// activa del sidebar. Sin esto, un commit o un `git add` hechos en otra
    /// terminal no aparecían hasta salir y volver a entrar.
    pub(in crate::tui) fn request_refresh(&mut self) {
        self.request_files();
        let tab = std::mem::replace(&mut self.sidebar_tab, super::SidebarTab::Branches);
        self.request_sidebar_tab(tab);
    }
}
