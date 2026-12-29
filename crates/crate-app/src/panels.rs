//! Kate's tool views: the panels beside the side bar and above the bottom bar.

use crate::commands::Cmd;
use crate::i18n::t;
use crate::icons::{icon, Icon};
use crate::menu::MenuId;
use crate::theme::BreezePalette;
use crate::ui::{border, doc_title, fill, flat, hline, label, vscroll, DISABLED, UI_SIZE};
use crate::{App, BottomTab, LeftTab, Message};
use crate_core::find::find_in_str;
use crate_core::plugin::DiagnosticSeverity;
use crate_core::search::SearchMatch;
use iced::advanced::text::Shaping;
use iced::widget::{button, column, container, horizontal_space, row, stack, text, text_input, Space};
use iced::{Alignment, Color, Element, Length, Padding};
use std::path::PathBuf;

/// Height of a left panel's tool bar.
const HEADER_H: f32 = 28.0;
pub const BOTTOM_PANEL_H: f32 = 200.8;
pub const LEFT_PANEL_W: f32 = 200.0;
const EDITOR_FONT: iced::Font = crate::ui::EDITOR_FONT;

/// Where Search in Files looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SearchPlace {
    #[default]
    OpenFiles,
    CurrentFile,
    Folder,
}

pub const SEARCH_PLACES: [(SearchPlace, &str); 3] =
    [(SearchPlace::OpenFiles, "In Open Files"), (SearchPlace::CurrentFile, "In Current File"), (SearchPlace::Folder, "In Folder")];

/// A toolbar button that is only a picture; greyed without an action.
fn tool<'a>(p: BreezePalette, which: Icon, width: f32, msg: Option<Message>) -> Element<'a, Message> {
    let color = if msg.is_some() { p.fg } else { Color { a: DISABLED, ..p.fg } };
    button(container(icon(which, 16.0, color)).center(Length::Fill))
        .width(width)
        .height(26)
        .padding(0)
        .style(flat(p, false))
        .on_press_maybe(msg)
        .into()
}

/// A raised button with a picture and text, greyed without an action.
fn raised<'a>(p: BreezePalette, which: Option<Icon>, name: Option<&'static str>, width: f32, height: f32, on: bool, msg: Option<Message>) -> button::Button<'a, Message> {
    let enabled = msg.is_some();
    let color = if enabled { p.fg } else { Color { a: DISABLED, ..p.fg } };
    let mut content = row![].spacing(6).align_y(Alignment::Center);
    if let Some(which) = which {
        content = content.push(icon(which, 16.0, color));
    }
    if let Some(name) = name {
        content = content.push(label(t(name), color));
    }
    button(container(content).center(Length::Fill))
        .width(width)
        .height(height)
        .padding(0)
        .style(move |_, status| {
            let lit = matches!(status, button::Status::Hovered | button::Status::Pressed);
            let fill = if !enabled { p.button_off } else if on { p.pressed_bg } else { p.button_bg };
            button::Style {
                background: Some(fill.into()),
                text_color: color,
                border: border(if lit && enabled { p.accent } else if enabled { p.header_line } else { p.button_off_edge }, 4.0),
                ..Default::default()
            }
        })
        .on_press_maybe(msg)
}

/// A field with a grey hint; `tail` is room left for what is drawn inside its right end.
fn field<'a>(p: BreezePalette, id: &'static str, hint: &'static str, value: &str, height: f32, tail: f32) -> text_input::TextInput<'a, Message> {
    let pad = (height - UI_SIZE * 1.3) / 2.0;
    text_input(t(hint), value)
        .id(text_input::Id::new(id))
        .size(UI_SIZE)
        .padding(Padding { top: pad, bottom: pad, left: 7.0, right: 7.0 + tail })
        .style(move |_, status| text_input::Style {
            background: p.view_bg.into(),
            border: border(if matches!(status, text_input::Status::Focused) { p.accent } else { p.border }, 5.0),
            icon: p.fg_muted,
            placeholder: p.fg_muted,
            value: p.fg,
            selection: p.accent,
        })
}

/// Pictures drawn inside the right end of a field.
fn inside<'a>(field: text_input::TextInput<'a, Message>, pictures: Vec<Element<'a, Message>>, height: f32) -> Element<'a, Message> {
    let mut over = row![horizontal_space()].spacing(8).align_y(Alignment::Center);
    for picture in pictures {
        over = over.push(picture);
    }
    let over = container(over).height(Length::Fill).align_y(Alignment::Center).padding(Padding { right: 8.0, ..Padding::ZERO });
    stack![field, over].width(Length::Fill).height(height).into()
}

/// One entry of a panel's list.
fn entry<'a>(p: BreezePalette, content: iced::widget::Row<'a, Message>, ink: Color, back: Option<Color>, msg: Message) -> Element<'a, Message> {
    button(content.height(Length::Fill).align_y(Alignment::Center))
        .width(Length::Fill)
        .height(24)
        .padding(0)
        .clip(true)
        .style(move |_, status| {
            let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: back.or(hovered.then_some(p.accent_soft)).map(Into::into),
                text_color: ink,
                ..Default::default()
            }
        })
        .on_press(msg)
        .into()
}

fn matches_filter(filter: &str, text: &str) -> bool {
    filter.is_empty() || text.to_lowercase().contains(&filter.to_lowercase())
}

impl App {
    // ------------------------------------------------------------ beside the side bar

    pub(crate) fn left_panel(&self, tab: LeftTab) -> Element<'_, Message> {
        let p = self.colors();
        let filter = &self.left_filter;
        let rule = || container(fill(Space::new(1, 22), p.header_line)).width(8).center_x(8).into();
        let mut list = column![].width(Length::Fill);
        let header: Element<'_, Message> = match tab {
            LeftTab::Documents => {
                self.list_documents(&mut list);
                let tools: Vec<Element<'_, Message>> = vec![
                    Space::with_width(2).into(),
                    tool(p, Icon::New, 26.0, Some(Message::NewDoc)),
                    Space::with_width(2).into(),
                    tool(p, Icon::Open, 26.0, Some(Message::OpenFileDialog)),
                    tool(p, Icon::Down, 20.0, Some(Message::OpenMenu(Some(MenuId::Recent)))),
                    rule(),
                    Space::with_width(3).into(),
                    tool(p, Icon::Save, 26.0, self.active_doc_id().map(|_| Message::SaveDoc)),
                    Space::with_width(2).into(),
                    tool(p, Icon::SaveAs, 26.0, self.active_doc_id().map(|_| Message::SaveDocAs)),
                    Space::with_width(5).into(),
                    rule(),
                    horizontal_space().into(),
                    tool(p, Icon::Right, 22.0, None),
                    Space::with_width(1).into(),
                ];
                row(tools).align_y(Alignment::Center).into()
            }
            LeftTab::Project => {
                let shown = self.project.is_some() || self.folder_opened;
                if shown {
                    self.list_files(&mut list);
                }
                row![
                    horizontal_space(),
                    tool(p, Icon::Down, 26.0, None),
                    Space::with_width(7),
                    tool(p, Icon::Refresh, 26.0, Some(Message::ReloadProject)),
                    Space::with_width(7),
                    tool(p, Icon::TabClose, 26.0, self.project.as_ref().map(|_| Cmd::CloseProject.into())),
                    Space::with_width(1),
                ]
                .align_y(Alignment::Center)
                .into()
            }
            LeftTab::Git => {
                self.list_changes(&mut list);
                row![
                    Space::with_width(6),
                    icon(Icon::Commit, 16.0, Color { a: DISABLED, ..p.fg }),
                    Space::with_width(6),
                    label(t("Commit"), Color { a: DISABLED, ..p.fg }),
                    horizontal_space(),
                    tool(p, Icon::Push, 26.0, None),
                    tool(p, Icon::Pull, 26.0, None),
                    Space::with_width(1),
                    tool(p, Icon::Refresh, 26.0, Some(Message::ReloadProject)),
                    Space::with_width(2),
                    tool(p, Icon::Hamburger, 26.0, None),
                    Space::with_width(1),
                ]
                .align_y(Alignment::Center)
                .into()
            }
            LeftTab::Symbols => {
                self.list_symbols(&mut list);
                let title = container(label(t("Symbols"), p.fg)).center_x(Length::Fill).center_y(Length::Fill);
                let menu = row![Space::with_width(2), tool(p, Icon::Hamburger, 22.0, None), horizontal_space()].align_y(Alignment::Center);
                stack![title, container(menu).height(Length::Fill).align_y(Alignment::Center)].into()
            }
        };
        let header_bg = if tab == LeftTab::Symbols { p.header_bg } else { p.window_bg };
        let projects_empty = tab == LeftTab::Project && self.project.is_none() && !self.folder_opened;
        let body_bg = if projects_empty { p.window_bg } else { p.view_bg };
        let body = fill(vscroll(p, list).height(Length::Fill), body_bg).width(Length::Fill).height(Length::Fill);
        let mut panel = column![fill(header, header_bg).width(Length::Fill).height(HEADER_H), hline(p.header_line), body].width(LEFT_PANEL_W);
        if tab != LeftTab::Project {
            let hint = "Filter...";
            let search = field(p, "panel-filter", hint, filter, 28.0, 0.0).on_input(Message::PanelFilter);
            panel = panel.push(hline(p.border)).push(container(search).padding(1));
        }
        panel.into()
    }

    /// The open documents under the folders they are in.
    fn list_documents(&self, list: &mut iced::widget::Column<'_, Message>) {
        let p = self.colors();
        let active = self.active_doc_id();
        let mut folders: Vec<(Option<PathBuf>, Vec<&crate_core::workspace::Document>)> = Vec::new();
        for doc in self.docs.docs().iter().filter(|d| matches_filter(&self.left_filter, &d.title)) {
            let folder = doc.path.as_ref().and_then(|p| p.parent().map(PathBuf::from));
            match folders.iter_mut().find(|f| f.0 == folder) {
                Some(found) => found.1.push(doc),
                None => folders.push((folder, vec![doc])),
            }
        }
        let mut column = std::mem::replace(list, column![]);
        for (folder, docs) in folders {
            if let Some(folder) = &folder {
                let name = folder.file_name().map_or_else(|| folder.display().to_string(), |n| n.to_string_lossy().into_owned());
                let line = row![
                    Space::with_width(1),
                    icon(Icon::Down, 12.0, p.fg),
                    Space::with_width(5),
                    icon(Icon::Folder, 16.0, p.fg),
                    Space::with_width(7),
                    label(name, p.fg),
                ];
                column = column.push(entry(p, line, p.fg, None, Message::Wake));
            }
            for doc in docs {
                let which = if doc.buffer.modified { Icon::Save } else { Icon::for_file(&doc.title) };
                let current = active == Some(doc.id);
                let ink = if current { p.view_bg } else { p.fg };
                let name = row![Space::with_width(5.6), icon(which, 16.0, ink), Space::with_width(8), label(doc_title(doc), ink)]
                    .height(Length::Fill)
                    .align_y(Alignment::Center);
                let name = fill(name, if current { p.current_document } else { Color::TRANSPARENT }).width(Length::Fill).height(Length::Fill);
                let mut line = row![];
                if folder.is_some() {
                    // The branch of the tree that leads to the document.
                    let down = row![Space::with_width(8), fill(Space::new(1, 12), p.border)];
                    let across = row![Space::with_width(8), fill(Space::new(9, 1), p.border)];
                    line = line.push(column![down, across].width(24));
                }
                column = column.push(entry(p, line.push(name), ink, None, Message::SelectDoc(doc.id)));
            }
        }
        *list = column;
    }

    fn list_files(&self, list: &mut iced::widget::Column<'_, Message>) {
        let p = self.colors();
        let mut column = std::mem::replace(list, column![]);
        for r in &self.tree_rows {
            let name = r.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let (which, msg) = if r.is_dir {
                (Icon::Folder, Message::ToggleTreeDir(r.path.clone()))
            } else {
                (Icon::for_file(&name), Message::OpenSearchHit(r.path.clone(), 0, 0))
            };
            let mut line = row![Space::with_width(1.0 + r.depth as f32 * 18.0)];
            if r.is_dir {
                let open = self.tree_expanded.contains(&r.path);
                line = line.push(icon(if open { Icon::Down } else { Icon::Right }, 12.0, p.fg));
            } else {
                line = line.push(Space::with_width(12));
            }
            line = line.push(Space::with_width(5)).push(icon(which, 16.0, p.fg)).push(Space::with_width(7)).push(label(name, p.fg));
            column = column.push(entry(p, line, p.fg, None, msg));
        }
        *list = column;
    }

    fn list_changes(&self, list: &mut iced::widget::Column<'_, Message>) {
        let p = self.colors();
        let bold = |s: String| text(s).size(UI_SIZE).color(p.fg).shaping(Shaping::Advanced).font(iced::Font { weight: iced::font::Weight::Bold, ..crate::ui::UI_FONT });
        let mut column = std::mem::replace(list, column![]);
        let files = self.git_status.as_ref().map_or(&[][..], |s| &s.files[..]);
        // Kate lists what is staged first, then what changed, then what Git does not know yet.
        let groups: [(&str, fn(&str) -> bool); 3] = [
            ("Staged", |state| matches!(state, "A" | "D" | "R" | "C" | "M ")),
            ("Modified", |state| !matches!(state, "A" | "D" | "R" | "C" | "M " | "??")),
            ("Untracked", |state| state == "??"),
        ];
        for (title, belongs) in groups {
            let found: Vec<_> = files.iter().filter(|(state, _)| belongs(state)).collect();
            if found.is_empty() && title != "Staged" {
                continue;
            }
            let head = row![bold(t(title).to_owned()), horizontal_space(), bold(found.len().to_string()), Space::with_width(4)];
            column = column.push(container(head).height(24).align_y(Alignment::Center).padding(Padding { left: 3.0, ..Padding::ZERO }));
            for (state, path) in found {
                let name = path.strip_prefix(&self.workspace_root).unwrap_or(path).display().to_string();
                if !matches_filter(&self.left_filter, &name) {
                    continue;
                }
                let line = row![Space::with_width(12), label(format!("{state}  {name}"), p.fg)];
                column = column.push(entry(p, line, p.fg, None, Message::OpenSearchHit(path.clone(), 0, 0)));
            }
        }
        *list = column;
    }

    fn list_symbols(&self, list: &mut iced::widget::Column<'_, Message>) {
        let p = self.colors();
        let symbols = self.symbols.as_ref().filter(|(id, ..)| Some(*id) == self.active_doc_id());
        let mut column = std::mem::replace(list, column![]);
        for (line, name) in symbols.map_or(&[][..], |(_, _, s)| &s[..]) {
            if matches_filter(&self.left_filter, name) {
                let row = row![Space::with_width(12), label(name.clone(), p.fg)];
                column = column.push(entry(p, row, p.fg, None, Message::JumpToLine(*line)));
            }
        }
        *list = column;
    }

    // ------------------------------------------------------------ above the bottom bar

    pub(crate) fn bottom_panel(&self, tab: BottomTab) -> Element<'_, Message> {
        let p = self.colors();
        let body: Element<'_, Message> = match tab {
            BottomTab::Output => self.output_panel(),
            BottomTab::Diagnostics => self.diagnostics_panel(),
            BottomTab::Search => self.search_panel(),
            BottomTab::Project => {
                let mut col = column![].padding(8).spacing(6);
                if let Some((file, project)) = &self.project {
                    col = col.push(text(project.display_name(file)).shaping(Shaping::Advanced).size(15).color(p.fg));
                    col = col.push(label(file.display().to_string(), p.fg_muted));
                }
                fill(col, p.window_bg).width(Length::Fill).height(Length::Fill).into()
            }
            BottomTab::Terminal => self.terminal_panel(),
        };
        column![hline(p.border), body].width(Length::Fill).height(BOTTOM_PANEL_H).into()
    }

    /// Lines in the editor's font, on the editor's background, kept at their end.
    fn log<'a>(&self, lines: impl Iterator<Item = &'a String>) -> Element<'a, Message> {
        let p = self.colors();
        let mono = |s: &String| text(s.clone()).font(EDITOR_FONT).size(UI_SIZE).color(p.fg).shaping(Shaping::Advanced).into();
        let col = column(lines.map(mono)).padding(6).width(Length::Fill);
        fill(vscroll(p, col).anchor_bottom().height(Length::Fill), p.editor_bg).width(Length::Fill).height(Length::Fill).into()
    }

    fn output_panel(&self) -> Element<'_, Message> {
        let p = self.colors();
        let filter = field(p, "output-filter", "Search...", &self.output_filter, 28.8, 0.0).on_input(Message::OutputFilter);
        let shown = || self.output.iter().filter(|l| matches_filter(&self.output_filter, l));
        let bar = row![
            filter,
            raised(p, Some(Icon::Copy), None, 30.4, 29.6, false, Some(Message::CopyOutput)),
            raised(p, Some(Icon::ClearAll), None, 30.4, 29.6, false, Some(Message::ClearOutput)),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        let bar = container(bar).height(43.8).padding(Padding { left: 6.4, right: 7.0, ..Padding::ZERO }).align_y(Alignment::Center);
        column![bar, hline(p.border), self.log(shown())].into()
    }

    fn diagnostics_panel(&self) -> Element<'_, Message> {
        let p = self.colors();
        let filter = field(p, "diagnostics-filter", "Filter...", &self.diag_filter, 28.8, 0.0).on_input(Message::DiagnosticsFilter);
        let all = raised(p, None, None, 60.8, 29.6, false, None);
        let all = stack![all, container(row![label(t("All"), p.fg), horizontal_space(), icon(Icon::Down, 12.0, p.fg)].align_y(Alignment::Center)).padding([0, 6]).height(29.6).align_y(Alignment::Center)].width(60.8);
        let bar = row![
            all,
            raised(p, Some(Icon::Error), Some("Errors"), 76.8, 29.6, !self.hide_errors, Some(Message::ToggleErrors)),
            raised(p, Some(Icon::Diagnostics), Some("Warnings"), 108.0, 29.6, !self.hide_warnings, Some(Message::ToggleWarnings)),
            filter,
            raised(p, Some(Icon::ClearAll), None, 30.4, 29.6, false, Some(Message::ClearDiagnostics)),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        let bar = container(bar).height(43.8).padding(Padding { left: 7.0, right: 7.0, ..Padding::ZERO }).align_y(Alignment::Center);
        let mut col = column![];
        for (url, d) in self.lsp_diagnostics.iter().flat_map(|(url, list)| list.iter().map(move |d| (url, d))) {
            let error = d.severity == DiagnosticSeverity::Error;
            let path = crate::UrlInfo::parse(url).url;
            let file = path.rsplit(['/', '\\']).next().unwrap_or_default().to_owned();
            let text = format!("{file}:{}:{}  {}", d.line + 1, d.col + 1, d.message.lines().next().unwrap_or_default());
            if (error && self.hide_errors) || (!error && self.hide_warnings) || !matches_filter(&self.diag_filter, &text) {
                continue;
            }
            let target = self.docs.docs().iter().find(|doc| doc.url.as_ref() == Some(url)).and_then(|doc| doc.path.clone()).unwrap_or_else(|| PathBuf::from(path));
            let which = if error { Icon::Error } else { Icon::Diagnostics };
            let line = row![Space::with_width(6), icon(which, 16.0, p.fg), Space::with_width(6), label(text, p.fg)];
            col = col.push(entry(p, line, p.fg, None, Message::OpenSearchHit(target, d.line, d.col)));
        }
        let list = fill(vscroll(p, col.width(Length::Fill)).height(Length::Fill), p.view_bg).width(Length::Fill).height(Length::Fill);
        column![bar, hline(p.border), list].into()
    }

    fn search_panel(&self) -> Element<'_, Message> {
        let p = self.colors();
        let run = (!self.search_query.is_empty()).then_some(Message::RunSearch);
        let next = (!self.search_results.is_empty()).then(|| Message::from(Cmd::NextHit(true)));
        let chevron = |a: f32| -> Element<'_, Message> { icon(Icon::Down, 12.0, Color { a, ..p.fg }).into() };
        let query = field(p, crate::SEARCH_INPUT_ID, "Search", &self.search_query, 31.2, 22.0)
            .on_input(Message::SearchQueryChanged)
            .on_submit(Message::RunSearch);
        let replace = field(p, "search-replace", "Replace", &self.search_replace, 31.2, 44.0).on_input(Message::SearchReplaceChanged);
        let place = SEARCH_PLACES.iter().find(|s| s.0 == self.search_place).map_or("In Open Files", |s| s.1);
        let place = button(row![label(t(place), p.fg), horizontal_space(), icon(Icon::Down, 12.0, p.fg)].spacing(6).align_y(Alignment::Center).height(Length::Fill))
            .width(178.4)
            .height(31.2)
            .padding([0, 8])
            .style(crate::ui::push_style(p))
            .on_press(Message::OpenMenu(Some(MenuId::SearchPlace)));
        let first = row![
            inside(query, vec![chevron(1.0)], 31.2),
            Space::with_width(7),
            raised(p, Some(Icon::Find), Some("Search"), 81.6, 31.2, false, run),
            Space::with_width(8),
            raised(p, Some(Icon::Down), Some("Next"), 112.0, 31.2, false, next),
            Space::with_width(8),
            place,
            Space::with_width(8),
            raised(p, Some(Icon::Refresh), None, 30.4, 31.2, false, (!self.search_query.is_empty()).then_some(Message::RunSearch)),
        ]
        .align_y(Alignment::Center);
        let framed = |which: Icon, on: bool, msg: Option<Message>| raised(p, Some(which), None, 30.0, 30.0, on, msg);
        let second = row![
            inside(replace, vec![icon(Icon::InsertText, 16.0, p.fg).into(), chevron(1.0)], 31.2),
            Space::with_width(7),
            raised(p, None, Some("Replace"), 81.6, 31.2, false, None),
            Space::with_width(8),
            raised(p, None, Some("Replace Checked"), 112.0, 31.2, false, None),
            Space::with_width(8),
            tool_on(p, Icon::Superscript, self.search_case, Message::ToggleSearchCase),
            Space::with_width(5),
            tool_on(p, Icon::Context, self.search_regex, Message::ToggleSearchRegex),
            Space::with_width(11),
            tool(p, Icon::Tree, 30.0, None),
            Space::with_width(6),
            framed(Icon::Filter, false, None),
            Space::with_width(7),
            framed(Icon::TabNew, false, None),
            Space::with_width(8),
            framed(Icon::Options, false, None),
        ]
        .align_y(Alignment::Center);
        let bars = column![first, Space::with_height(7.2), second];
        let bars = container(bars).height(80.0).padding(Padding { top: 5.4, left: 6.4, right: 7.0, bottom: 0.0 });
        const MAX_SHOWN: usize = 300;
        let mut col = column![];
        for h in self.search_results.iter().take(MAX_SHOWN) {
            let file = h.path.strip_prefix(&self.workspace_root).unwrap_or(&h.path).display();
            let shown: String = h.line_text.trim().chars().take(200).collect();
            let line = row![Space::with_width(6), label(format!("{file}:{}: {shown}", h.line + 1), p.fg)];
            col = col.push(entry(p, line, p.fg, None, Message::OpenSearchHit(h.path.clone(), h.line, h.col)));
        }
        let results = fill(vscroll(p, col.width(Length::Fill)).height(Length::Fill), p.editor_bg).width(Length::Fill).height(Length::Fill);
        column![bars, hline(p.border), fill(Space::new(Length::Fill, 1), p.header_line), results].into()
    }

    fn terminal_panel(&self) -> Element<'_, Message> {
        const MAX_SHOWN: usize = 400;
        let p = self.colors();
        let skip = self.terminal.lines.len().saturating_sub(MAX_SHOWN);
        let entry = field(p, crate::TERMINAL_INPUT_ID, "Run a shell command", &self.terminal.input, 28.0, 0.0)
            .font(EDITOR_FONT)
            .on_input(Message::TermInputChanged)
            .on_submit(Message::TermRun);
        let mut line = row![entry].spacing(6).align_y(Alignment::Center);
        if self.terminal.is_running() {
            line = line.push(raised(p, Some(Icon::Stop), None, 30.4, 28.0, false, Some(Message::TermKill)));
        }
        column![self.log(self.terminal.lines.iter().skip(skip)), fill(container(line).padding(4), p.editor_bg)].into()
    }

    /// Runs Search in Files over the open documents or the current one.
    pub(crate) fn search_documents(&self) -> Result<Vec<SearchMatch>, String> {
        const MOST: usize = 500;
        let current = self.active_doc_id();
        let mut found = Vec::new();
        for doc in self.docs.docs() {
            if self.search_place == SearchPlace::CurrentFile && current != Some(doc.id) {
                continue;
            }
            let path = doc.path.clone().unwrap_or_else(|| PathBuf::from(doc_title(doc)));
            let text = doc.buffer.text();
            for (start, _) in find_in_str(&text, &self.search_query, self.search_case, self.search_regex)? {
                if found.len() == MOST {
                    return Ok(found);
                }
                let at = doc.buffer.byte_to_cursor(start);
                found.push(SearchMatch { path: path.clone(), line: at.line, col: at.col, line_text: doc.buffer.line_text(at.line) });
            }
        }
        Ok(found)
    }
}

/// A picture that stays pressed.
fn tool_on<'a>(p: BreezePalette, which: Icon, on: bool, msg: Message) -> Element<'a, Message> {
    button(container(icon(which, 16.0, p.fg)).center(Length::Fill))
        .width(30)
        .height(30)
        .padding(0)
        .style(move |theme, status| {
            let mut style = flat(p, false)(theme, status);
            if on {
                style.background = Some(p.pressed_bg.into());
                style.border = border(p.border, 4.0);
            }
            style
        })
        .on_press(msg)
        .into()
}
