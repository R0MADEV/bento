//! El panel de archivos visto desde el ratón: en qué chip o en qué fila cayó
//! un clic. El raíl y el cajón ya se manejaban con el ratón; esto es lo que

use ratatui::layout::Rect;

use crossterm::event::{Event, MouseButton, MouseEvent, MouseEventKind};

use super::ReviewState;

/// Dónde cayó un clic dentro del panel de archivos.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum FileClick {
    /// Uno de los cuatro filtros, por su posición en la barra.
    Chip(usize),
    /// Una fila de la lista, contando desde la primera que se ve.
    Row(usize),
}

/// La primera línea de dentro del marco es la barra de filtros; la lista
/// empieza justo debajo.
const BAR_ROW: u16 = 1;

pub(super) fn file_click(review: &ReviewState, column: u16, row: u16, area: Rect) -> Option<FileClick> {
    let inside = column > area.x && column < area.x + area.width - 1;
    if !inside || row < BAR_ROW || row + 1 >= area.y + area.height {
        return None;
    }
    if row == BAR_ROW {
        return chip_at(review, column - area.x - 1).map(FileClick::Chip);
    }
    Some(FileClick::Row(usize::from(row - BAR_ROW - 1)))
}

/// En qué chip cae una columna de la barra. Las etiquetas llevan el recuento,
/// así que su ancho cambia: se miden como se pintan, no con posiciones fijas.
fn chip_at(review: &ReviewState, column: u16) -> Option<usize> {
    for (index, (start, end)) in super::rows::chip_ranges(review).into_iter().enumerate() {
        let is_inside = column >= start && column < end;
        if is_inside {
            return Some(index);
        }
    }
    None
}

/// El alto de la lista dentro del panel: menos los dos bordes del marco, la
/// barra de filtros y, con un PR abierto, su franja. El dibujo y el ratón
/// tienen que contar igual o el clic marca la fila de al lado.
pub(in crate::tui) fn list_height(review: &ReviewState, area: Rect) -> usize {
    let strip = u16::from(!review.pr_summary.is_empty());
    usize::from(area.height.saturating_sub(3).saturating_sub(strip))
}

impl ReviewState {
    /// La primera fila que se ve, con la marcada a media altura: leyendo un
    /// diff lo que importa es lo que hay alrededor de la línea en la que
    /// estás. Al principio y al final se va hasta donde haya, que dejar media
    /// pantalla en blanco para centrarla sería peor.
    pub(in crate::tui) fn scroll_offset(&self, selected: usize, height: usize, rows: usize) -> usize {
        let height = height.max(1);
        let last = rows.saturating_sub(height);
        // Mientras arrastras, la vista se queda quieta: si se recentra, la
        // lista se mueve bajo el ratón y el bloque que estás señalando deja de
        // ser el que sueltas. Sólo la sigue si el cursor se sale.
        if self.drag_anchor.is_some() {
            let current = self.files_offset.get().min(last);
            let visible = selected >= current && selected < current + height;
            if visible {
                return current;
            }
        }
        selected.saturating_sub(height / 2).min(last)
    }
}


impl ReviewState {
    /// El hueco que ocupa el panel de archivos: entre el raíl y el informe.
    /// Lo mismo que reparte `draw_browse`, que si no el clic cae donde no es.
    pub(in crate::tui) fn files_area(&self, total: u16, height: u16, sidebar_width: u16) -> Rect {
        let drawer = if self.drawer_open { self.drawer_width } else { 0 };
        let width = total.saturating_sub(sidebar_width).saturating_sub(drawer);
        // Menos lo que se lleve un cuadro de texto abierto, o el clic caería
        // una fila más abajo de lo que se ve.
        let height = height.saturating_sub(super::draw::input_height(self));
        Rect::new(sidebar_width, 0, width, height)
    }

    /// La tecla que pide un clic en los botones del PR, si cayó en uno. Se
    /// miden como se pintan: si no, un clic manda la acción del de al lado, y
    /// una de ellas es aprobar un PR.
    pub(in crate::tui) fn button_key_at(&self, mouse: MouseEvent, _total: u16, height: u16) -> Option<char> {
        if !matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left)) || self.current_pr.is_none() {
            return None;
        }
        if mouse.row + 1 != height {
            return None;
        }
        for (start, end, key) in super::rows::button_ranges() {
            let is_inside = mouse.column >= start && mouse.column < end;
            if is_inside {
                return Some(key);
            }
        }
        None
    }

    /// La tecla que pide un clic sobre las opciones del raíl, si cayó en una.
    pub(in crate::tui) fn header_key_at(&self, mouse: MouseEvent, sidebar_width: u16) -> Option<crossterm::event::KeyCode> {
        if !matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left)) || mouse.column >= sidebar_width {
            return None;
        }
        // El divisor pisa la última columna del raíl y gana: un arrastre leído
        // como opción cambiaría de agente cada vez que se estrecha el panel.
        // Plegado no se pinta la cabecera, así que tampoco responde.
        let collapsed = sidebar_width <= crate::tui::sidebar::COLLAPSED_WIDTH;
        if collapsed || crate::tui::sidebar::grabs_divider(mouse.column, sidebar_width) {
            return None;
        }
        // Row 0 and column 0 are the frame's border; the header starts inside.
        let line = usize::from(mouse.row.checked_sub(1)?);
        let column = mouse.column.checked_sub(1)?;
        super::rail_header::key_at(self, line, column, sidebar_width.saturating_sub(2))
    }

    /// The name of the rail's button the pointer rests on, under the head's
    /// buttons or over the foot's; none once it moves off, or clicks.
    pub(in crate::tui) fn hover(&mut self, mouse: MouseEvent, sidebar_width: u16, height: u16) {
        let is_rest = mouse.kind == MouseEventKind::Moved;
        self.hover = self.tip_at(mouse, sidebar_width, height).filter(|_| is_rest);
    }

    fn tip_at(&self, mouse: MouseEvent, sidebar_width: u16, height: u16) -> Option<super::rail_header::Tip> {
        use super::rail_header::{footer_tip_at, tip_at, Tip, BUTTON_LINES};
        let is_drawn = sidebar_width > crate::tui::sidebar::COLLAPSED_WIDTH;
        let is_on_rail = mouse.column < sidebar_width && !crate::tui::sidebar::grabs_divider(mouse.column, sidebar_width);
        if !(is_drawn && is_on_rail) {
            return None;
        }
        let (column, inner) = (mouse.column.checked_sub(1)?, sidebar_width.saturating_sub(2));
        let head = tip_at(self, usize::from(mouse.row.checked_sub(1)?), column, inner).map(|text| (text, 1 + BUTTON_LINES as u16));
        let foot_top = height.checked_sub(5)?;
        let has_foot = self.sidebar_tab != super::SidebarTab::Projects;
        let foot = || footer_tip_at(usize::from(mouse.row.checked_sub(foot_top)?), column, inner).filter(|_| has_foot).map(|text| (text, foot_top - 1));
        let (text, row) = head.or_else(foot)?;
        Some(Tip { text, column: mouse.column, row })
    }

    /// The key a click on the foot's buttons presses: they sit on the lines
    /// over the count, which is over the rail's bottom border. None picking
    /// a project, when the foot is not drawn.
    pub(in crate::tui) fn footer_key_at(&self, mouse: MouseEvent, sidebar_width: u16, height: u16) -> Option<crossterm::event::KeyCode> {
        let is_click = matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left));
        let is_drawn = self.sidebar_tab != super::SidebarTab::Projects && sidebar_width > crate::tui::sidebar::COLLAPSED_WIDTH;
        let is_on_rail = mouse.column < sidebar_width && !crate::tui::sidebar::grabs_divider(mouse.column, sidebar_width);
        if !(is_click && is_drawn && is_on_rail) {
            return None;
        }
        // The foot's four lines sit over the rail's bottom border.
        let line = usize::from(mouse.row.checked_sub(height.checked_sub(5)?)?);
        super::rail_header::footer_key_at(line, mouse.column.checked_sub(1)?, sidebar_width.saturating_sub(2))
    }

    /// Atiende un clic en el panel de archivos: dice si era suyo. El filtro
    /// que se pulsó, o la fila que se marcó — y si es la de un fichero,
    /// además despliega o cierra su diff.
    pub(in crate::tui) async fn handle_files_mouse(&mut self, mouse: MouseEvent, area: Rect) -> bool {
        // Soltar tras arrastrar abre el comentario del bloque, como GitHub:
        // seleccionar y luego buscar qué tecla lo abre no es seleccionar para
        // comentar. Sin bloque, soltar es sólo soltar.
        if matches!(mouse.kind, MouseEventKind::Up(MouseButton::Left)) {
            let selected = self.comment_range().is_some();
            if selected {
                self.start_inline_comment();
            }
            // Soltar cierra el arrastre en cualquier caso: el ancla sólo vive
            // mientras tienes el botón pulsado.
            self.drag_anchor = None;
            return selected;
        }
        let dragging = matches!(mouse.kind, MouseEventKind::Drag(MouseButton::Left));
        if !matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left)) && !dragging {
            return false;
        }
        let Some(click) = file_click(self, mouse.column, mouse.row, area) else { return false };
        // Arrastrando sólo se estira la selección: abrir el diff de cada
        // fichero por el que pasas no es lo que estás pidiendo.
        if dragging {
            let FileClick::Row(row) = click else { return false };
            self.select_row(row);
            return true;
        }
        // El `+` del margen es el botón de GitHub: un clic ahí comenta esa
        // línea, sin arrastrar nada y sin marcarla antes.
        let on_marker = mouse.column <= area.x + 2;
        if let (true, FileClick::Row(row)) = (on_marker, &click) {
            self.select_row(*row);
            self.drag_anchor = None;
            if self.selected_diff_line().is_some() {
                self.start_inline_comment();
                return true;
            }
        }
        // Un clic marca la fila y deja el ancla por si viene un arrastre;
        // soltar sin arrastrar la retira.
        self.apply_file_click(click).await;
        self.drag_anchor = Some(self.files_selected);
        true
    }

    /// Mueve el cursor a una fila de las que se ven, sin tocar el ancla.
    fn select_row(&mut self, row: usize) {
        let index = self.files_offset.get() + row;
        if index < self.pane_rows_len() {
            self.files_selected = index;
        }
    }

    async fn apply_file_click(&mut self, click: FileClick) {
        self.focus = super::Focus::Files;
        match click {
            FileClick::Chip(index) => {
                let Some((filter, _)) = self.filter_counts().get(index).copied() else { return };
                self.file_filter = filter;
                self.files_selected = 0;
                self.drag_anchor = None;
            }
            FileClick::Row(row) => {
                // La lista puede estar desplazada: la fila de arriba no es la
                // primera del listado.
                let rows = self.pane_rows_len();
                let index = self.files_offset.get() + row;
                if index >= rows {
                    return;
                }
                let on_file = matches!(self.pane_rows().get(index), Some(super::visible::PaneRow::File(_)));
                self.files_selected = index;
                // Pulsar el fichero abre su diff y vuelve a cerrarlo, igual
                // que el desplegable del escritorio. Sobre una línea del diff,
                // el clic sólo la marca: es la que recibe el comentario.
                if on_file {
                    if let Some(path) = self.selected_path() {
                        self.toggle_file(path).await;
                    }
                }
            }
        }
    }
}

/// Todo el ratón de la review, con lo que comparte con la lista de terminales
/// prestado en vez de copiado: el raíl es el mismo componente en las dos
/// pestañas y tiene que plegarse y arrastrarse igual.
pub(in crate::tui) struct ReviewMouse<'a> {
    pub(in crate::tui) width: &'a mut u16,
    pub(in crate::tui) restored: &'a mut u16,
    pub(in crate::tui) dragging_rail: &'a mut bool,
    pub(in crate::tui) dragging_drawer: &'a mut bool,
    pub(in crate::tui) total: u16,
    pub(in crate::tui) height: u16,
}

impl ReviewMouse<'_> {
    pub(in crate::tui) async fn handle(mut self, review: &mut ReviewState, mouse: MouseEvent) {
        review.hover(mouse, *self.width, self.height);
        // La rueda no llega aquí: el bucle junta la ráfaga entera antes de
        // repintar, que si no un gesto de trackpad son treinta repintados.
        if self.drawer(review, mouse) {
            return;
        }
        // While the rail's edge is held, every move is the rail's: dragged
        // fast, the pointer is over the files before the edge catches up, and
        // they took the move as a code selection.
        if *self.dragging_rail {
            return self.rail(review, mouse);
        }
        if let Some(key) = review.button_key_at(mouse, self.total, self.height) {
            // "Enviar comentario" is the PR's, even while the drawer shows a
            // review, where its key `a` asks the review instead.
            match key {
                'a' => review.start_pr_comment(),
                key => {
                    review.handle_event(Event::Key(crossterm::event::KeyCode::Char(key).into())).await;
                }
            }
            return;
        }
        // Las opciones del raíl llevan su tecla escrita ("Agente: claude (g)"):
        // un clic manda esa misma tecla, así que hacen lo mismo por las dos vías.
        let pressed = review.header_key_at(mouse, *self.width).or_else(|| review.footer_key_at(mouse, *self.width, self.height));
        if let Some(key) = pressed {
            // Tocar el raíl es mirar el raíl: si no, una `c` pulsada ahí
            // comentaría la línea del diff que quedara marcada en el panel.
            review.focus = super::Focus::Sidebar;
            review.handle_event(Event::Key(key.into())).await;
            return;
        }
        let files = review.files_area(self.total, self.height, *self.width);
        if review.handle_files_mouse(mouse, files).await {
            return;
        }
        self.rail(review, mouse);
    }

    /// The rail: its edge, its chevron and its rows.
    fn rail(self, review: &mut ReviewState, mouse: MouseEvent) {
        let (_, items, _) = super::draw::sidebar_rows(review);
        let layout = crate::tui::sidebar::slots(&items, &[]);
        let rail = crate::tui::rail::RailMouse {
            width: self.width,
            restored: self.restored,
            dragging: self.dragging_rail,
            total: self.total,
            height: self.height,
            rows: review.sidebar_len(),
            header_lines: review.header_lines(),
            // Branches take one line each, PRs two: the rows laid out as drawn.
            layout: Some(&layout),
            window: crate::tui::sidebar::painted(),
        };
        match rail.handle(mouse) {
            Some(crate::tui::rail::RailClick::Select(index)) => review.select_sidebar(index),
            Some(crate::tui::rail::RailClick::Action) => review.toggle_run(),
            Some(crate::tui::rail::RailClick::Group(_)) | None => {}
        }
    }

    /// Whether the pointer is on the drawer's ask box.
    fn on_ask_box(&self, review: &ReviewState, mouse: MouseEvent, (left, width): (u16, u16)) -> bool {
        let height = self.height.saturating_sub(super::draw::input_height(review));
        let area = crate::tui::drawer::ask_area(Rect::new(left, 0, width, height));
        area.contains(ratatui::layout::Position::new(mouse.column, mouse.row))
    }

    /// El borde y el galón del informe, mirados antes que nada: están a la
    /// derecha de todo lo que es del raíl. Dice si el clic era suyo.
    fn drawer(&mut self, review: &mut ReviewState, mouse: MouseEvent) -> bool {
        use crate::tui::drawer;

        // El ancho que de verdad ocupa: cerrado no ocupa ninguno. Se miraba el
        // configurado, así que con el cajón cerrado quedaba una columna
        // invisible que se tragaba los clics y arrastraba un cajón que no se
        // ve — y con ella, la selección de líneas del diff.
        let width = match review.drawer_open {
            true => review.drawer_width,
            false => 0,
        };
        if width == 0 {
            return false;
        }
        let left = self.total.saturating_sub(width);
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) if review.asks_review() && self.on_ask_box(review, mouse, (left, width)) => {
                review.start_asking();
                true
            }
            MouseEventKind::Down(MouseButton::Left) if drawer::grabs_chevron(mouse.column, mouse.row, left) => {
                review.toggle_drawer();
                true
            }
            MouseEventKind::Down(MouseButton::Left) if drawer::grabs_divider(mouse.column, left) => {
                *self.dragging_drawer = true;
                true
            }
            MouseEventKind::Drag(MouseButton::Left) if *self.dragging_drawer => {
                review.drawer_width = drawer::width_after_drag(mouse.column, self.total);
                true
            }
            MouseEventKind::Up(MouseButton::Left) if *self.dragging_drawer => {
                *self.dragging_drawer = false;
                true
            }
            // Con el historial abierto, sus filas son el sentido de la columna:
            // alcanzables con el ratón como cualquier otra lista del panel.
            MouseEventKind::Down(MouseButton::Left) if review.showing_history && mouse.column > left => {
                if let Some(index) = drawer::history_row_at(mouse.row, review.checkpoints_len()) {
                    review.select_checkpoint(index);
                }
                true
            }
            _ => false,
        }
    }
}
