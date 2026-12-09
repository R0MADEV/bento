//! Key handling for the Review tab, one handler per view. Every handler

use crossterm::event::{Event, KeyCode, KeyEventKind};
use serde_json::{json, Value};

use super::format::{next_agent, next_optional_agent};
use super::{Focus, InputPurpose, ReviewState, SidebarTab};
use crate::i18n::{t, tf};

impl ReviewState {
    /// Abre el buscador con lo que ya hubiera escrito, para poder afinarlo.
    /// Abre el filtro de donde estés: el raíl filtra ramas, la derecha filtra
    /// ficheros y líneas. Dos cosas distintas, como los dos campos del panel
    /// del escritorio.
    fn start_search(&mut self) {
        let on_files = !matches!(self.focus, Focus::Sidebar);
        self.input_purpose = Some(match on_files {
            true => InputPurpose::FileSearch,
            false => InputPurpose::Search,
        });
        self.input = match on_files { true => self.file_search.clone(), false => self.search.clone() };
    }

    /// Handles one input event. Returns `true` if the panel should switch
    /// back to the terminals list.
    pub(crate) async fn handle_event(&mut self, event: Event) -> bool {
        // A paste goes into the open box, whole; with none open it is not a
        // string of shortcuts.
        if let Event::Paste(text) = &event {
            if self.input_purpose.is_some() {
                self.input.push_str(&crate::tui::rail::pasted_line(text));
            }
            return false;
        }
        let Event::Key(key) = event else { return false };
        if key.kind != KeyEventKind::Press {
            return false;
        }
        if self.input_purpose.is_some() {
            self.handle_text_input(key.code).await;
            return false;
        }
        // `?` opens every key, `?` or Esc close them; while they show, other
        // keys wait, as in the other tabs.
        if self.help {
            self.help = !matches!(key.code, KeyCode::Char('?') | KeyCode::Esc);
            return false;
        }
        if key.code == KeyCode::Char('?') {
            self.help = true;
            return false;
        }
        self.handle_browse_key(key.code).await
    }

    async fn handle_browse_key(&mut self, code: KeyCode) -> bool {
        match code {
            KeyCode::Left => { self.focus_left(); false }
            KeyCode::Right => { self.focus_right(); false }
            KeyCode::Char('r') => { self.start_run(); false }
            KeyCode::Char('g') => { self.agent = next_agent(&self.agent); false }
            // The extra passes only mean anything while comparing, so picking
            // one turns compare on rather than silently doing nothing.
            KeyCode::Char('G') => {
                self.secondary = next_optional_agent(self.secondary.as_deref());
                self.compare = true;
                false
            }
            KeyCode::Char('t') => {
                self.tertiary = next_optional_agent(self.tertiary.as_deref());
                self.compare = true;
                false
            }
            KeyCode::F(5) => { self.request_refresh(); false }
            // F3 además de `/`: en un teclado español la barra es Shift+7 y en
            // algunas distribuciones no llega, así que la búsqueda se quedaba
            // sin tecla. F3 es la misma que busca en la pestaña de terminales.
            KeyCode::F(3) | KeyCode::Char('/') => { self.start_search(); false }
            KeyCode::Char('x') => { self.compare = !self.compare; false }
            KeyCode::Char('w') => { self.toggle_drawer(); false }
            // Al comentario siguiente y al anterior, como las flechas del
            // escritorio: en un PR grande no se encuentran a mano.
            KeyCode::Char('.') => { self.jump_to_comment(true).await; false }
            KeyCode::Char(',') => { self.jump_to_comment(false).await; false }
            // Las acciones del PR, donde se lee el PR. Sólo con uno abierto:
            // sin él, `a` sigue siendo preguntarle a la review.
            KeyCode::Char('y') if self.current_pr.is_some() => {
                self.input_purpose = Some(InputPurpose::PrReview("APPROVE"));
                self.input.clear();
                false
            }
            KeyCode::Char('n') if self.current_pr.is_some() => {
                self.input_purpose = Some(InputPurpose::PrReview("REQUEST_CHANGES"));
                self.input.clear();
                false
            }
            KeyCode::Char('m') if self.current_pr.is_some() => {
                self.input_purpose = Some(InputPurpose::PrReview("COMMENT"));
                self.input.clear();
                false
            }
            // `a` acts on what the drawer shows: a review shown over the PR is
            // asked (below), the PR shown is commented on.
            KeyCode::Char('a') if self.current_pr.is_some() && !self.asks_review() => { self.start_pr_comment(); false }
            // Dos columnas: lo que había y lo que hay, una al lado de la otra.
            // Al portapapeles, como los dos botones del escritorio. En
            // mayúscula: `c` es el contexto y `r` corre la review.
            KeyCode::Char('C') => { self.copy_from_file(super::Copy::Diff); false }
            // En el editor, como el botón del escritorio.
            KeyCode::Char('E') => { self.open_in_editor(); false }
            // Comentario al fichero entero, el otro botón de su cabecera.
            KeyCode::Char('A') => { self.start_file_comment(); false }
            KeyCode::Char('R') => { self.copy_from_file(super::Copy::Path); false }
            // Releer sola, como el ojo del escritorio.
            KeyCode::Char('u') => {
                self.auto_refresh = !self.auto_refresh;
                self.last_refresh = None;
                false
            }
            // Agrupados por carpeta, como el botón de árbol del escritorio.
            KeyCode::Char('l') => {
                self.tree = !self.tree;
                self.files_selected = 0;
                self.drag_anchor = None;
                false
            }
            KeyCode::Char('2') => {
                self.split = !self.split;
                // Partida, una sustitución es una fila y no dos: el cursor se
                // quedaba apuntando más abajo del final de la lista.
                self.select_file_by(0);
                false
            }
            // The saved reviews, in the drawer where their reports live. The
            // rail had a second copy of this list whose Enter ignored the run
            // id, so it opened the newest review of that branch rather than
            // the one you picked.
            KeyCode::Char('h') => { self.toggle_history(); false }
            KeyCode::Char('P') => { self.toggle_pr_view(); false }
            // Asking about the report used to belong to the full-screen view;
            // the report is in the drawer now, so the key lives here.
            KeyCode::Char('a') if !self.running && !self.output.is_empty() => { self.start_asking(); false }
            KeyCode::Char('c') if self.running => { self.cancel_run(); false }
            // Sobre una línea del diff, `c` la comenta; el contexto de la
            // review se sigue escribiendo con `c` desde cualquier otro sitio.
            KeyCode::Char('c') if matches!(self.focus, Focus::Files) && self.selected_diff_line().is_some() => {
                self.start_inline_comment();
                false
            }
            KeyCode::Char('c') => {
                self.input_purpose = Some(InputPurpose::Context);
                self.input = self.context.clone();
                false
            }
            KeyCode::Char('o') => { self.request_sidebar_tab(SidebarTab::Projects); false }
            KeyCode::Char('b') => { self.request_sidebar_tab(SidebarTab::Branches); false }
            KeyCode::Char('p') => { self.request_sidebar_tab(SidebarTab::Prs); false }
            KeyCode::Up | KeyCode::Down | KeyCode::Enter | KeyCode::Char(' ') | KeyCode::Char('f') | KeyCode::Char('d') | KeyCode::Char('v') | KeyCode::Char('z') | KeyCode::Char('e') | KeyCode::PageUp | KeyCode::PageDown => {
                match self.focus {
                    Focus::Sidebar => self.handle_sidebar_key(code).await,
                    Focus::Files => self.handle_files_key(code).await,
                    // Arrows scroll the report; there is nothing to select in
                    // it, and everything else belongs to the panel.
                    // Listing past reviews, the arrows move a selection and
                    // Enter opens one; showing a report, they scroll it.
                    Focus::Drawer if self.showing_history => {
                        match code {
                            KeyCode::Up => self.checkpoints_selected = self.checkpoints_selected.saturating_sub(1),
                            KeyCode::Down => {
                                if self.checkpoints_selected + 1 < self.checkpoints.len() {
                                    self.checkpoints_selected += 1;
                                }
                            }
                            KeyCode::Enter => self.open_selected_review().await,
                            KeyCode::Char('d') => self.delete_selected_review().await,
                            _ => {}
                        }
                        false
                    }
                    Focus::Drawer => {
                        match code {
                            KeyCode::Up => self.scroll_drawer(-1),
                            KeyCode::Down => self.scroll_drawer(1),
                            KeyCode::PageUp => self.scroll_drawer(-10),
                            KeyCode::PageDown => self.scroll_drawer(10),
                            _ => {}
                        }
                        false
                    }
                }
            }
            KeyCode::Tab | KeyCode::Char('q') | KeyCode::Esc => true,
            _ => false,
        }
    }

    async fn handle_sidebar_key(&mut self, code: KeyCode) -> bool {
        // Una página son diez filas en cualquiera de las tres pestañas: con
        // cuarenta y cinco ramas, ir de una en una no es forma de llegar.
        if matches!(code, KeyCode::PageUp | KeyCode::PageDown) {
            self.select_sidebar_by(if code == KeyCode::PageUp { -10 } else { 10 });
            return false;
        }
        match self.sidebar_tab {
            SidebarTab::Projects => match code {
                KeyCode::Up => { self.projects_selected = self.projects_selected.saturating_sub(1); false }
                KeyCode::Down => {
                    if self.projects_selected + 1 < self.browse_dirs.len() { self.projects_selected += 1; }
                    false
                }
                // Enter entra en la carpeta; espacio se queda con la que estás
                // mirando. Es el mismo gesto que el navegador del móvil.
                KeyCode::Enter => {
                    if let Some(name) = self.browse_dirs.get(self.projects_selected).cloned() {
                        self.browse_path = match name.as_str() {
                            ".." => self.browse_path.parent().map(std::path::Path::to_path_buf).unwrap_or_else(|| self.browse_path.clone()),
                            name => self.browse_path.join(name),
                        };
                        self.refresh_browse();
                    }
                    false
                }
                // Espacio elige la carpeta marcada, que es lo que hace un
                // selector: entrar en ella para luego elegirla era un paso de
                // más, y no se adivina.
                KeyCode::Char(' ') => {
                    let chosen = match self.browse_dirs.get(self.projects_selected).map(String::as_str) {
                        Some("..") => self.browse_path.parent().map(std::path::Path::to_path_buf),
                        Some(name) => Some(self.browse_path.join(name)),
                        None => Some(self.browse_path.clone()),
                    };
                    let Some(chosen) = chosen else { return false };
                    // Sin repositorio no hay nada que revisar, y git contestaría
                    // con su propio error pegado en el panel.
                    if !bento_review::branches::has_git_folder(&chosen) {
                        self.status = tf("{folder} no es un repositorio git", &[("folder", &chosen.display())]);
                        return false;
                    }
                    self.open_project(chosen.display().to_string());
                    false
                }
                _ => false,
            },
            SidebarTab::Branches => match code {
                KeyCode::Up => { self.branches_selected = self.branches_selected.saturating_sub(1); false }
                KeyCode::Down => {
                    // Contra las que se ven: con filtro, bajar más allá dejaba
                    // el cursor fuera de la lista.
                    if self.branches_selected + 1 < self.visible_branches().len() {
                        self.branches_selected += 1;
                    }
                    false
                }
                // Enter revisa esa rama contra la base, que es lo que hace la
                // lista del escritorio. Antes la ponía como base, así que la
                // misma fila hacía cosas distintas en cada cliente.
                KeyCode::Enter => {
                    if let Some(b) = self.selected_branch() {
                        self.branch = Some(b);
                        self.request_files();
                        self.focus = Focus::Sidebar;
                    }
                    false
                }
                // Y espacio la usa de base, que es el otro gesto que hace falta
                // y en el escritorio es el campo de arriba.
                KeyCode::Char(' ') => {
                    if let Some(b) = self.selected_branch() {
                        self.base = b;
                        self.branch = None;
                        self.request_files();
                    }
                    false
                }
                KeyCode::Char('v') => {
                    // Volver al árbol de trabajo: sin rama, la lista son tus
                    // cambios sin commitear contra la base.
                    if let Some(b) = self.selected_branch() {
                        self.branch = if self.branch.as_deref() == Some(b.as_str()) { None } else { Some(b) };
                        self.request_files();
                    }
                    false
                }
                _ => false,
            },
            SidebarTab::Prs => match code {
                KeyCode::Up => { self.prs_selected = self.prs_selected.saturating_sub(1); false }
                KeyCode::Down => {
                    if self.prs_selected + 1 < self.prs.len() { self.prs_selected += 1; }
                    false
                }
                KeyCode::Enter => {
                    let Some(entry) = self.prs.get(self.prs_selected).cloned() else { return false };
                    // Abrir un PR deja la review puesta en su rama y en su
                    // base, como en el escritorio: si no, mirabas el PR y la
                    // lista de ficheros seguía siendo la de antes.
                    //
                    // Por su rama de git, no por el nombre que trae el PR: esa
                    // es la de quien lo abrió y en tu copia no existe, así que
                    // el diff salía sin un solo fichero.
                    let field = |key: &str| entry.get(key).and_then(Value::as_str).map(String::from);
                    if let Some(base) = field("baseRefName") {
                        self.base = self.pr_branch(&base);
                    }
                    if let Some(head) = field("headRefName") {
                        self.branch = Some(self.pr_branch(&head));
                        self.request_files();
                    }
                    if let Some(pr) = entry.get("number").and_then(Value::as_u64) {
                        self.request_pr_detail(pr);
                    }
                    false
                }
                _ => false,
            },
        }
    }

    async fn handle_files_key(&mut self, code: KeyCode) -> bool {
        // Se navega por una sola lista: los ficheros y, bajo cada uno abierto,
        // las líneas de su diff.
        match code {
            // Por el mismo sitio que la rueda: moverse retira el ancla del
            // arrastre, que si no se va marcando lo que queda en medio.
            KeyCode::Up => { self.select_file_by(-1); false }
            KeyCode::Down => { self.select_file_by(1); false }
            KeyCode::PageUp => { self.select_file_by(-10); false }
            KeyCode::PageDown => { self.select_file_by(10); false }
            KeyCode::Char(' ') => {
                // Sobre un comentario, el mismo gesto lo da por resuelto.
                if let Some(id) = self.selected_comment() {
                    self.toggle_resolved(id).await;
                    return false;
                }
                if let Some(path) = self.selected_path() {
                    if !self.reviewed.remove(&path) { self.reviewed.insert(path); }
                    self.save_reviewed();
                }
                false
            }
            KeyCode::Char('f') => {
                self.file_filter = self.next_file_filter();
                self.files_selected = 0;
                // Otro filtro son otras filas: el bloque señalado deja de ser
                // el que era.
                self.drag_anchor = None;
                false
            }
            // Colapsar todo de una: con varios diffs abiertos, la lista de
            // ficheros se pierde de vista. El escritorio tiene sus dos botones
            // de expandir y colapsar todo.
            KeyCode::Char('z') => {
                self.toggle_all_files().await;
                false
            }
            KeyCode::Enter => {
                // Sobre un comentario, Enter lo contesta; sobre un fichero,
                // abre su diff.
                if let Some(id) = self.selected_comment() {
                    self.input_purpose = Some(InputPurpose::CommentReply(id));
                    self.input.clear();
                    return false;
                }
                if let Some(path) = self.selected_path() {
                    self.toggle_file(path).await;
                }
                false
            }
            KeyCode::Char('e') if self.selected_comment().is_some() => {
                self.start_comment_edit();
                false
            }
            KeyCode::Char('d') if self.selected_comment().is_some() => {
                self.delete_selected_comment().await;
                false
            }
            _ => false,
        }
    }

    /// Cierra todos los diffs abiertos, o abre los de los ficheros que se
    /// ven si no había ninguno.
    async fn toggle_all_files(&mut self) {
        if !self.expanded.is_empty() {
            self.expanded.clear();
            self.files_selected = 0;
            return;
        }
        // Cada fichero es una petición al daemon, así que hay un tope: con mil
        // seiscientos, esto se quedaba veinte segundos pidiendo diffs que no
        // caben en la pantalla ni se van a leer de una sentada.
        const AT_MOST: usize = 100;
        let all: Vec<String> = self
            .visible_files()
            .iter()
            .filter_map(|f| f.get("path").and_then(Value::as_str).map(String::from))
            .collect();
        let total = all.len();
        for path in all.into_iter().take(AT_MOST) {
            self.toggle_file(path).await;
        }
        self.status = match total > AT_MOST {
            true => tf("abiertos {open} de {total}: los demás, uno a uno con Enter", &[("open", &AT_MOST), ("total", &total)]),
            false => String::new(),
        };
    }

    /// Abre el diff de un fichero bajo su fila, o lo cierra si ya lo estaba.
    /// El escritorio deja tener varios abiertos a la vez; por eso es un mapa y
    /// no un fichero "actual".
    pub(super) async fn toggle_file(&mut self, path: String) {
        // Desplegar o cerrar mueve todas las filas de sitio, así que un bloque
        // señalado deja de ser el que era: quedaba una selección de otro
        // fichero, con sus números, sobre el que acabas de abrir.
        self.drag_anchor = None;
        if self.expanded.remove(&path).is_some() {
            return;
        }
        let mut body = json!({
            "id": "1", "cmd": "review.file", "cwd": self.cwd, "base": self.base, "path": path,
        });
        // Con rama elegida, el diff es el suyo; sin ella, el del árbol de
        // trabajo. Sin mandarla se abría el segundo.
        if let Some(branch) = &self.branch {
            body["branch"] = json!(branch);
        }
        let data = crate::request_data(body).await;
        let diff = data.ok().and_then(|v| v.as_str().map(String::from))
            .unwrap_or_else(|| t("(no se pudo cargar el diff)").to_string());
        self.expanded.insert(path, diff);
    }

    async fn handle_text_input(&mut self, code: KeyCode) {
        match code {
            KeyCode::Char(c) => self.input.push(c),
            KeyCode::Backspace => { self.input.pop(); }
            KeyCode::Esc => {
                self.input_purpose = None;
                self.input.clear();
            }
            KeyCode::Enter => {
                match self.input_purpose.take() {
                    Some(InputPurpose::Ask) => {
                        if !self.input.trim().is_empty() { self.start_ask(); }
                    }
                    Some(InputPurpose::PrComment) => self.submit_pr_comment().await,
                    Some(InputPurpose::FileComment) => self.submit_file_comment().await,
                    Some(InputPurpose::InlineComment(line)) => self.submit_inline_comment(line).await,
                    Some(InputPurpose::CommentReply(id)) => self.submit_comment_reply(id).await,
                    Some(InputPurpose::CommentEdit(id)) => self.submit_comment_edit(id).await,
                    Some(InputPurpose::PrReview(event)) => self.submit_pr_review(event).await,
                    Some(InputPurpose::Context) => self.context = std::mem::take(&mut self.input),
                    Some(InputPurpose::Search) => {
                        self.search = std::mem::take(&mut self.input);
                        self.branches_selected = 0;
                    }
                    Some(InputPurpose::FileSearch) => {
                        self.file_search = std::mem::take(&mut self.input);
                        self.files_selected = 0;
                    }
                    None => {}
                }
            }
            _ => {}
        }
    }

}

impl ReviewState {
    /// Opens the drawer's ask box, the drawer with it if it was folded.
    pub(super) fn start_asking(&mut self) {
        self.input_purpose = Some(InputPurpose::Ask);
        self.input.clear();
        self.open_drawer();
    }

    pub(super) fn start_pr_comment(&mut self) {
        self.input_purpose = Some(InputPurpose::PrComment);
        self.input.clear();
    }

    /// Switches to the repo at `cwd` and loads it whole, with its own base:
    /// `enter` only loads once, so the old project's files and rail stayed.
    pub(super) fn open_project(&mut self, cwd: String) {
        self.base = bento_review::branches::review_base(&cwd);
        (self.cwd, self.branch, self.entered) = (cwd, None, true);
        self.files.clear();
        self.request_files();
        self.request_sidebar_tab(SidebarTab::Branches);
    }
}
