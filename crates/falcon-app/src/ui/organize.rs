//! The app side of organising: folder and smart folder icons, colours,
//! sorts and passwords, drag reordering in the sidebar trees, nested smart
//! folders, tag groups and saved filters. Decisions live in
//! `crate::organize`; this module draws and queues library changes.

use std::collections::{HashMap, HashSet};

use eframe::egui::{
    self, Align2, Color32, CornerRadius, Key, Pos2, Rect, Response, RichText, Sense, Stroke,
    StrokeKind, TextEdit, Ui, Vec2, vec2,
};
use falcon_library::Library;
use falcon_library::model::Folder;
use falcon_library::smart_draft::{self, ConditionDraft};

use crate::app::navigation::fastrand_seed;
use crate::app::{Action, App, Confirm, DragFolder, DragItems, DragQuick, SmartDraft};
use crate::folder_icons;
use crate::icons as ic;
use crate::locale::{tr, tr_n, trf};
use crate::logic::{self, Scope};
use crate::organize::{self, DropZone};
use crate::theme::{self as t, font};
use crate::ui::filter_bar::filter_chip;
use crate::ui::grid::{GRID_GAP, GRID_PAD_TOP, GRID_PAD_X, tag_flow, tag_margin, tag_toolbar};
use crate::ui::sidebar::{caret_rect, icon_x, sidebar_row_emoji};
use crate::ui::widgets::{chip, galley, icon, icon_button};
use falcon_library::edit::SubfolderSort;
use falcon_library::model::{FolderOrder, SavedFilter};
use falcon_library::search::{OrderBy, TextFilter};
use falcon_library::smart::SmartFolder;
use falcon_library::smart_draft::{Kind, PROPERTIES, RATINGS, RuleDraft, RuleFields, SHAPES};

/// State kept by the organising features.
#[derive(Default)]
pub(crate) struct OrgState {
    /// Locked folders opened with their password this session.
    pub unlocked: HashSet<String>,
    unlock_text: String,
    unlock_error: bool,
    password: Option<PasswordDraft>,
    /// A Touch ID request for a locked folder: its ticket and the folder.
    touch: Option<(u64, String)>,
    /// The last Touch ID request did not unlock.
    touch_failed: bool,
    /// The scope a random folder sort was shuffled for, and its seed.
    seed: Option<(Scope, u64)>,
    /// Tag group being renamed, with the text so far.
    pub(crate) group_rename: Option<(String, String)>,
    /// Tag group waiting for its delete to be confirmed.
    group_delete: Option<String>,
    /// Saved filter name dialog: `None` saves a new one, `Some(i)` renames.
    filter_name: Option<(Option<usize>, String)>,
    /// Open the rename field of the next tag group created.
    rename_new_group: bool,
    /// Smart folder being renamed in the sidebar, with the text so far.
    smart_rename: Option<(String, String)>,
    /// A sort of folders by title waiting for its confirmation: the
    /// parent whose children are sorted (`None`: the top level).
    sort_confirm: Option<(Option<String>, SubfolderSort)>,
    /// Tag group whose description is being edited, with the text so far.
    group_describe: Option<(String, String)>,
    /// The folder settings (auto-tag) dialog.
    auto_tag: Option<AutoTagDraft>,
    /// ⇧⌘R asked for the open folder's settings; opened once the library
    /// is at hand.
    pub settings_request: Option<String>,
    /// An Edit ▸ Folder Password command for this folder, run once the
    /// library is at hand.
    pub password_request: Option<(String, crate::shortcuts::Command)>,
    /// Tags picked on the All Tags page, the last one clicked, and the
    /// chips in the order drawn (this frame, and the last one's for ⇧).
    pub tag_sel: Vec<String>,
    pub tag_anchor: Option<String>,
    pub tag_order: Vec<String>,
    pub tag_order_shown: Vec<String>,
    /// The list the All Tags page shows (its sidebar, `tag_view.rs`).
    pub tag_view: crate::tag_view::TagView,
    /// Where the All Tags page's sidebar was drawn last frame, for the
    /// "tags" focus zone; `None` when it isn't shown.
    pub tag_sidebar: Option<Rect>,
    /// Scroll the open list's sidebar row into view (after an arrow key).
    pub tag_reveal: bool,
    /// The page's chips as drawn this frame, for the rubber band.
    pub tag_rects: Vec<(String, Rect)>,
    /// Where a rubber band on the page started, in the list's scrolled
    /// coordinates (screen position minus the list's top-left, plus the
    /// scroll offset).
    pub tag_band: Option<egui::Vec2>,
    /// A scroll offset for the page's list next frame (the band scrolling
    /// at an edge).
    pub tag_scroll: Option<f32>,
    /// The merge dialog: the tags and the name typed so far.
    pub merge: Option<(Vec<String>, String)>,
    /// Items dropped onto a locked folder, waiting for its password
    /// (`ui/drop_unlock.rs`).
    pub drop_unlock: Option<crate::ui::drop_unlock::DropUnlock>,
}

impl OrgState {
    /// Whether one of the folder, tag and saved filter dialogs is up.
    pub(crate) fn dialog_open(&self) -> bool {
        self.password.is_some()
            || self.group_delete.is_some()
            || self.filter_name.is_some()
            || self.sort_confirm.is_some()
            || self.auto_tag.is_some()
            || self.merge.is_some()
            || self.drop_unlock.is_some()
    }

    /// Forgets the random folder sort's seed, so it shuffles again.
    pub(crate) fn reshuffle(&mut self) {
        self.seed = None;
    }

    /// Opens the next new tag group's name for typing (and its list).
    pub(crate) fn rename_new_group(&mut self) {
        self.rename_new_group = true;
    }
}

/// The folder settings dialog: the folder's name and auto-tags as edited
/// so far, and the text in the tag field.
struct AutoTagDraft {
    id: String,
    name: String,
    tags: Vec<String>,
    typed: String,
}

/// Tags dragged on the All Tags page (the picked ones, or the one
/// dragged when it isn't picked).
#[derive(Clone)]
pub(crate) struct DragTag(pub Vec<String>);

/// A tag group heading dragged on the All Tags page.
#[derive(Clone)]
pub(crate) struct DragGroup(pub String);

/// A smart folder dragged in the sidebar.
#[derive(Clone)]
pub(crate) struct DragSmart(String);

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum PasswordMode {
    New,
    Change,
    Remove,
}

struct PasswordDraft {
    id: String,
    mode: PasswordMode,
    old: String,
    new: String,
    again: String,
    hint: String,
    error: Option<&'static str>,
}

/// Library changes queued by the organising features.
pub(crate) enum OrgAction {
    FolderOrder(String, Option<(FolderOrder, bool)>),
    SmartOrder(String, Option<(FolderOrder, bool)>),
    FolderIcon(String, Option<String>, Option<String>),
    SmartIcon(String, Option<String>, Option<String>),
    ReorderFolder(String, Option<String>, usize),
    MoveSmart(String, Option<String>, usize),
    FolderPassword(String, Option<(String, String)>),
    CreateSmart {
        parent: Option<String>,
        name: String,
        conditions: Vec<serde_json::Value>,
        icon: Option<String>,
        color: Option<String>,
    },
    CreateGroup(Vec<String>),
    RenameGroup(String, String),
    GroupColor(String, Option<String>),
    DeleteGroup(String),
    AddToGroup(String, Vec<String>),
    /// Eagle's Add to Group: the tags stay in their other groups too.
    AddToGroupToo(String, Vec<String>),
    RemoveFromGroup(String, Vec<String>),
    SaveFilter(String, serde_json::Value),
    RenameFilter(usize, String),
    DeleteFilter(usize),
    MoveFilter(usize, usize),
    /// Items dropped at a new place in a folder's hand-made order:
    /// folder, items, and the item they now sit before (`None`: the end).
    MoveManual(String, Vec<String>, Option<String>),
    /// A new smart folder group, "Untitled", in a parent or at the top.
    CreateSmartGroup(Option<String>),
    RenameSmart(String, String),
    /// Sorts the children of a folder (`None`: the top level) by title.
    SortFolders(Option<String>, SubfolderSort),
    /// Moves a tag group to an index (counted without it).
    MoveGroup(String, usize),
    GroupDescription(String, String),
    /// The folder settings dialog's Save: folder, name, auto-tags.
    FolderSettings(String, String, Vec<String>),
}

/// Which stored sort the toolbar's sort menu edits.
#[derive(Clone)]
pub(crate) enum OrderTarget {
    Folder(String),
    Smart(String),
}

pub(crate) fn org(a: OrgAction) -> Action {
    Action::Organize(a)
}

// ---------------------------------------------------------------------------
// Small widgets

/// Eagle's colour row: a "no colour" ring, then the eight colours. Returns
/// the pick (`Some(None)` clears the colour).
pub(crate) fn color_row(ui: &mut Ui, current: Option<&str>) -> Option<Option<String>> {
    let mut pick = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let swatches = std::iter::once((None, t::p().icon_none))
            .chain(folder_icons::colors().map(|(n, c)| (Some(n), c)));
        for (name, c) in swatches {
            let (rect, resp) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
            resp.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::Role::RadioButton,
                    true,
                    name == current,
                    name.map_or(tr("No colour"), folder_icons::color_label),
                )
            });
            let p = ui.painter();
            if name.is_some() {
                p.circle_filled(rect.center(), 7.0, c);
            } else {
                p.circle_stroke(rect.center(), 6.5, Stroke::new(1.5, c));
            }
            if name == current {
                p.circle_stroke(rect.center(), 9.5, Stroke::new(1.5, t::p().primary));
            } else if resp.hovered() {
                p.circle_stroke(rect.center(), 9.5, Stroke::new(1.0, t::p().text_muted));
            }
            if resp.clicked() {
                pick = Some(name.map(str::to_string));
            }
            resp.on_hover_text(name.unwrap_or(tr("No colour")));
        }
    });
    pick
}

/// The icon picker: the default icon, then every icon Eagle offers, in a
/// scrolling grid drawn in the current colour. Returns the pick
/// (`Some(None)` is the default icon).
///
/// Inside a searchable menu that is filtering, the icons are instead one
/// button each, labelled with the glyph and the icon's name, so the
/// search finds them by name (and nothing sits out of sight in a
/// scrolled area, where egui would not paint the labels it reads).
pub(crate) fn icon_grid(
    ui: &mut Ui,
    current: Option<&str>,
    tint: Color32,
    smart: bool,
) -> Option<Option<String>> {
    let mut pick = None;
    let default = if smart { ic::FOLDER_STAR } else { ic::FOLDER };
    if crate::ui::menus::search::filtering(ui) {
        for (name, g) in
            std::iter::once((None, default)).chain(folder_icons::all().map(|(n, g)| (Some(n), g)))
        {
            let label = icon_search_label(name, g);
            if ui.button(label).clicked() {
                pick = Some(name.map(str::to_string));
            }
        }
        return pick;
    }
    egui::ScrollArea::vertical()
        .id_salt("icon-grid")
        .max_height(320.0)
        .show(ui, |ui| {
            ui.set_width(10.0 * 28.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                for (name, g) in std::iter::once((None, default))
                    .chain(folder_icons::all().map(|(n, g)| (Some(n), g)))
                {
                    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                    if name == current {
                        ui.painter()
                            .rect_filled(rect, t::RADIUS, t::p().row_selected);
                    } else if resp.hovered() {
                        ui.painter().rect_filled(rect, t::RADIUS, t::p().row_hover);
                    }
                    let size = if folder_icons::is_text(g) { 11.0 } else { 17.0 };
                    icon(ui, rect.center(), g, size, tint);
                    if resp.clicked() {
                        pick = Some(name.map(str::to_string));
                    }
                    resp.on_hover_text(name.unwrap_or(tr("Default")));
                }
            });
        });
    pick
}

/// An icon's entry in a filtered menu: its glyph and its name ("Default"
/// for the default icon). Icons drawn as plain digits show the name only.
fn icon_search_label(name: Option<&str>, glyph: &str) -> String {
    let name = name.unwrap_or(tr("Default"));
    if folder_icons::is_text(glyph) {
        name.to_string()
    } else {
        format!("{glyph}  {name}")
    }
}

/// The item sort entries for a folder or smart folder: "Global Settings"
/// (no own sort), the keys, then the direction. Returns the new setting.
pub(crate) fn sort_entries(
    ui: &mut Ui,
    current: Option<(FolderOrder, bool)>,
    manual: bool,
    global: (OrderBy, bool),
) -> Option<Option<(FolderOrder, bool)>> {
    let mut pick = None;
    let mark = |on: bool| if on { ic::CHECK } else { " " };
    if ui
        .button(format!(
            "{}  {}",
            mark(current.is_none()),
            tr("Global Settings")
        ))
        .clicked()
    {
        pick = Some(None);
    }
    let keys = organize::FOLDER_ORDERS
        .into_iter()
        .chain(manual.then_some(FolderOrder::Manual));
    for k in keys {
        if ui
            .button(format!(
                "{}  {}",
                mark(current.is_some_and(|c| c.0 == k)),
                organize::order_label(k)
            ))
            .clicked()
        {
            pick = Some(Some((k, current.is_none_or(|c| c.1))));
        }
    }
    ui.separator();
    let shown = current.unwrap_or((FolderOrder::By(global.0), global.1));
    let labels = organize::direction_labels(shown.0);
    for (inc, label) in [(true, labels[0]), (false, labels[1])] {
        if ui
            .add_enabled(
                current.is_some(),
                egui::Button::new(format!(
                    "{}  {label}",
                    mark(current.is_some() && shown.1 == inc)
                )),
            )
            .clicked()
        {
            pick = Some(Some((shown.0, inc)));
        }
    }
    pick
}

/// Draws where a dragged tree row would land on the row `resp` and
/// returns the zone, while a `P` payload from another row hovers it.
fn tree_drop_feedback<P: Clone + Send + Sync + 'static>(
    ui: &Ui,
    resp: &Response,
    depth: usize,
    can_nest: bool,
    is_self: impl Fn(&P) -> bool,
) -> Option<DropZone> {
    let payload = resp.dnd_hover_payload::<P>()?;
    if is_self(&payload) {
        return None;
    }
    let y = ui.ctx().pointer_latest_pos()?.y;
    let r = resp.rect;
    let zone = organize::drop_zone(r.top(), r.height(), y, can_nest);
    let x0 = r.left() + icon_x(depth) - 14.0;
    let p = ui.painter();
    match zone {
        DropZone::Into => {
            let bg = Rect::from_min_max(
                Pos2::new(x0, r.top() + 0.5),
                Pos2::new(r.right() - 11.0, r.bottom() - 0.5),
            );
            p.rect_filled(bg, t::RADIUS, t::p().primary.gamma_multiply(0.3));
            p.rect_stroke(
                bg,
                t::RADIUS,
                Stroke::new(1.0, t::p().primary),
                StrokeKind::Inside,
            );
        }
        DropZone::Before | DropZone::After => {
            let y = if zone == DropZone::Before {
                r.top() + 0.5
            } else {
                r.bottom() - 0.5
            };
            p.hline(x0..=r.right() - 11.0, y, Stroke::new(1.5, t::p().primary));
            p.circle_stroke(Pos2::new(x0, y), 2.5, Stroke::new(1.5, t::p().primary));
        }
    }
    Some(zone)
}

/// A lock on a sidebar row of a folder with a password: closed while
/// locked, open once unlocked this session.
pub(crate) fn lock_badge(ui: &Ui, row: Rect, shut: bool, has_count: bool) {
    let x = row.right() - if has_count { 52.0 } else { 24.0 };
    let glyph = if shut {
        ic::LOCK_SIMPLE
    } else {
        ic::LOCK_SIMPLE_OPEN
    };
    icon(
        ui,
        Pos2::new(x, row.center().y),
        glyph,
        13.0,
        t::p().text_muted,
    );
}

/// A smart folder's sidebar glyph: its own icon, else the grid for a group
/// (Eagle gives new groups the `grid` icon) or the smart folder icon.
pub(crate) fn smart_look(sf: &SmartFolder) -> &'static str {
    folder_icons::smart_glyph(organize::smart_icon(sf))
}

// ---------------------------------------------------------------------------
// Folder rows

impl App {
    /// The folder's icon glyph and tint for its sidebar row.
    pub(crate) fn folder_look(f: &Folder, open: bool) -> (&'static str, Color32) {
        (
            folder_icons::glyph(f.icon.as_deref(), open),
            folder_icons::color(f.icon_color.as_deref()).unwrap_or(t::p().text),
        )
    }

    /// Reorder and nest by dragging a folder row: an insertion line in the
    /// top or bottom quarter, a highlight in the middle. Queues the move on
    /// release.
    pub(crate) fn folder_drop(
        &mut self,
        ui: &Ui,
        lib: &Library,
        resp: &Response,
        f: &Folder,
        depth: usize,
    ) {
        let roots = &lib.metadata.folders;
        let zone = tree_drop_feedback::<DragFolder>(ui, resp, depth, true, |d| {
            organize::drop_refused(roots, &d.ids, &f.id)
        });
        if let (Some(zone), Some(d)) = (zone, resp.dnd_release_payload::<DragFolder>()) {
            match organize::folder_drop(roots, &d.ids, &f.id, zone) {
                Some(organize::FolderDrop::One(id, parent, index)) => {
                    if let Some(p) = &parent {
                        self.ws.collapsed.remove(p);
                    }
                    self.ws
                        .actions
                        .push(org(OrgAction::ReorderFolder(id, parent, index)));
                }
                Some(organize::FolderDrop::Many(ids, target, place)) => {
                    if place == falcon_library::edit::FolderPlace::Into {
                        self.ws.collapsed.remove(&target);
                    }
                    self.ws.actions.push(Action::Folders(
                        crate::ui::sidebar::folders::FolderAction::Move(ids, target, place),
                    ));
                }
                None => {}
            }
        }
    }

    /// The expand and collapse entries of a tree row's menu (and the whole
    /// menu of its caret): the row and its children, its level, or all.
    pub(crate) fn expand_menu<T: organize::Node>(&mut self, ui: &mut Ui, roots: &[T], id: &str) {
        ui.set_min_width(180.0);
        if ui
            .button(tr("Expand or Collapse This One"))
            .on_hover_text(tr(
                "This item and the ones directly inside it (⌥-click the arrow)",
            ))
            .clicked()
        {
            organize::toggle_with_children(roots, id, &mut self.ws.collapsed);
        }
        if ui
            .button(tr("Expand or Collapse This Level"))
            .on_hover_text(tr("Everything beside it (⌘-click the arrow)"))
            .clicked()
        {
            organize::toggle_level(roots, id, &mut self.ws.collapsed);
        }
        let keys = self.shortcut_text(ui.ctx(), crate::shortcuts::Command::ToggleFolders);
        if ui
            .add(egui::Button::new(tr("Expand or Collapse All")).shortcut_text(keys))
            .on_hover_text(tr("Every item in the tree (⌥⌘-click the arrow)"))
            .clicked()
        {
            organize::toggle_all(roots, Some(id), &mut self.ws.collapsed);
        }
    }

    /// A click on a row's arrow: ⌥⌘ does all, ⌘ the level, ⌥ the row and
    /// its children, and a plain click just the row.
    pub(crate) fn caret_click<T: organize::Node>(&mut self, ui: &Ui, roots: &[T], id: &str) {
        let m = ui.input(|i| i.modifiers);
        match (m.command, m.alt) {
            (true, true) => organize::toggle_all(roots, Some(id), &mut self.ws.collapsed),
            (true, false) => organize::toggle_level(roots, id, &mut self.ws.collapsed),
            (false, true) => organize::toggle_with_children(roots, id, &mut self.ws.collapsed),
            (false, false) => {
                if !self.ws.collapsed.remove(id) {
                    self.ws.collapsed.insert(id.to_string());
                }
            }
        }
    }

    /// Whether a right-click on the row landed on its arrow, remembered
    /// while the menu stays open.
    pub(crate) fn caret_menu(ui: &Ui, resp: &Response, on_caret: bool) -> bool {
        let key = resp.id.with("caret-menu");
        if resp.secondary_clicked() {
            ui.data_mut(|d| d.insert_temp(key, on_caret));
        }
        ui.data(|d| d.get_temp::<bool>(key)).unwrap_or(false)
    }

    /// Drops onto a Quick Access row, as Eagle does: another pinned row, a
    /// folder or a smart folder lands above the row when released over its
    /// top half and below it over the bottom half, with an insertion line.
    pub(crate) fn quick_drop(&mut self, ui: &Ui, lib: &Library, resp: &Response, target: &str) {
        let moved = tree_drop_feedback::<DragQuick>(ui, resp, 0, false, |d| d.0 == target)
            .zip(resp.dnd_release_payload::<DragQuick>())
            .map(|(z, d)| (z, d.0.clone(), None))
            .or_else(|| {
                // The row the drag began on, as Eagle's `draggedQuickAccess`.
                tree_drop_feedback::<DragFolder>(ui, resp, 0, false, |d| d.grabbed == target)
                    .zip(resp.dnd_release_payload::<DragFolder>())
                    .map(|(z, d)| (z, d.grabbed.clone(), Some("folder")))
            })
            .or_else(|| {
                tree_drop_feedback::<DragSmart>(ui, resp, 0, false, |d| d.0 == target)
                    .zip(resp.dnd_release_payload::<DragSmart>())
                    .map(|(z, d)| (z, d.0.clone(), Some("smartFolder")))
            });
        let Some((zone, id, kind)) = moved else {
            return;
        };
        // A pinned row keeps its own kind.
        let pinned = lib
            .metadata
            .quick_access
            .iter()
            .find(|q| q.get("id").and_then(|v| v.as_str()) == Some(&id));
        let kind = kind.unwrap_or(
            if pinned.is_some_and(|q| q.get("type").and_then(|v| v.as_str()) == Some("smartFolder"))
            {
                "smartFolder"
            } else {
                "folder"
            },
        );
        self.ws.actions.push(Action::PlaceQuick(
            kind,
            id,
            target.to_string(),
            zone == DropZone::After,
        ));
    }

    /// The Password submenu of a folder's context menu, in the sidebar and
    /// on a subfolder card.
    /// Opens the password dialog for `f`.
    pub(crate) fn open_password(&mut self, f: &Folder, mode: PasswordMode) {
        self.ws.org.password = Some(PasswordDraft {
            id: f.id.clone(),
            mode,
            old: String::new(),
            new: String::new(),
            again: String::new(),
            hint: if mode == PasswordMode::Change {
                f.password_tips.clone()
            } else {
                String::new()
            },
            error: None,
        });
    }

    pub(crate) fn folder_password_menu(&mut self, ui: &mut Ui, f: &Folder) {
        let shut = organize::is_shut(f, &self.ws.org.unlocked);
        crate::ui::menus::search::submenu(ui, tr("Password"), |ui| {
            let mut open = |mode| self.open_password(f, mode);
            if !f.is_locked() {
                if ui.button(tr("Create Password…")).clicked() {
                    open(PasswordMode::New);
                }
            } else {
                if ui.button(tr("Change Password…")).clicked() {
                    open(PasswordMode::Change);
                }
                if ui.button(tr("Remove Password…")).clicked() {
                    open(PasswordMode::Remove);
                }
                let keys = self.shortcut_text(ui.ctx(), crate::shortcuts::Command::LockFolder);
                if ui
                    .add_enabled(!shut, egui::Button::new(tr("Lock Now")).shortcut_text(keys))
                    .clicked()
                {
                    self.ws.org.unlocked.remove(&f.id);
                }
            }
        });
    }

    /// The folder context menu entries falcon adds: password, item sort,
    /// icon and colour.
    pub(crate) fn folder_menu_extras(&mut self, ui: &mut Ui, lib: &Library, f: &Folder) {
        let shut = organize::is_shut(f, &self.ws.org.unlocked);
        // Eagle disables its auto-tag entry while the folder is locked.
        if ui
            .add_enabled(!shut, egui::Button::new(tr("Auto-Tags…")))
            .on_hover_text(tr("Name and auto-tags (⇧⌘R)"))
            .clicked()
        {
            self.open_folder_settings(f);
        }
        self.folder_password_menu(ui, f);
        self.reset_cover_entry(ui, f, shut);
        let parent = organize::locate(&lib.metadata.folders, &f.id)
            .and_then(|(p, _)| p)
            .map(str::to_string);
        self.folder_title_sort_menu(ui, parent.as_deref());
        crate::ui::menus::search::submenu(ui, tr("Sort Items By"), |ui| {
            ui.set_min_width(180.0);
            let cur = organize::own_order(f.order_by.as_deref(), f.sort_increase);
            if let Some(v) = sort_entries(ui, cur, true, (self.ws.sort, self.ws.increase)) {
                self.ws
                    .actions
                    .push(org(OrgAction::FolderOrder(f.id.clone(), v)));
            }
        });
        ui.separator();
        let tint = folder_icons::color(f.icon_color.as_deref()).unwrap_or(t::p().text);
        crate::ui::menus::search::submenu(ui, tr("Change Icon"), |ui| {
            if let Some(icon) = icon_grid(ui, f.icon.as_deref(), tint, false) {
                self.ws.actions.push(org(OrgAction::FolderIcon(
                    f.id.clone(),
                    icon,
                    f.icon_color.clone(),
                )));
                self.folder_emoji.store.clear(&f.id);
                ui.close();
            }
        });
        self.emoji_submenu(ui, std::slice::from_ref(&f.id));
        if let Some(color) = color_row(ui, f.icon_color.as_deref()) {
            self.ws.actions.push(org(OrgAction::FolderIcon(
                f.id.clone(),
                f.icon.clone(),
                color,
            )));
            ui.close();
        }
    }
}

impl App {
    /// The Sort By submenu that orders folders by title, for a folder whose
    /// parent is `parent` (`None`: on the top level, or the Folders
    /// heading). Asks first, as Eagle does.
    pub(crate) fn folder_title_sort_menu(&mut self, ui: &mut Ui, parent: Option<&str>) {
        crate::ui::menus::search::submenu(ui, tr("Sort By"), |ui| {
            ui.set_min_width(200.0);
            for (label, sort) in organize::FOLDER_TITLE_SORTS {
                if ui.button(tr(label)).clicked() {
                    self.ws.org.sort_confirm = Some((
                        organize::title_sort_parent(parent, sort).map(str::to_string),
                        sort,
                    ));
                }
            }
        });
    }
}

// ---------------------------------------------------------------------------
// Smart folder tree

impl App {
    /// One smart folder row and, unless collapsed, its children.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn smart_row(
        &mut self,
        ui: &mut Ui,
        lib: &Library,
        roots: &[SmartFolder],
        sf: &SmartFolder,
        depth: usize,
        quick: &HashSet<String>,
        filter: &str,
    ) -> Option<Rect> {
        if !filter.is_empty() && !crate::ui::sidebar::smart_subtree_matches(sf, filter) {
            return None;
        }
        let has_children = !sf.children.is_empty();
        let open = has_children && (!filter.is_empty() || !self.ws.collapsed.contains(&sf.id));
        let group = sf.is_group();
        // A group shows no count, as in Eagle.
        let count = if group || !self.prefs.sidebar_counts {
            0
        } else {
            lib.smart_folder_items(&sf.id).len()
        };
        let active = self.tree_active(crate::ui::sidebar::folders::Tree::Smart, &sf.id);
        self.ws
            .folders
            .row(crate::ui::sidebar::folders::Tree::Smart, &sf.id);
        let glyph = smart_look(sf);
        let tint = folder_icons::color(sf.icon_color.as_deref()).unwrap_or(t::p().text);
        let renaming = self
            .ws
            .org
            .smart_rename
            .as_ref()
            .is_some_and(|(id, _)| *id == sf.id);
        let label = if renaming { "" } else { sf.name.as_str() };
        let emoji = self.folder_emoji.for_folder(ui.ctx(), &sf.id);
        let resp = sidebar_row_emoji(
            ui,
            depth,
            glyph,
            tint,
            emoji.as_ref(),
            label,
            self.badge(count),
            active,
            has_children.then_some(open),
        );
        self.side_row(Scope::Smart(sf.id.clone()), &resp);
        let row = resp.rect;
        if renaming {
            self.smart_rename_field(ui, row, depth, sf);
        }
        if resp.drag_started() {
            resp.dnd_set_drag_payload(DragSmart(sf.id.clone()));
        }
        let zone = tree_drop_feedback::<DragSmart>(ui, &resp, depth, true, |d| d.0 == sf.id);
        if let (Some(zone), Some(d)) = (zone, resp.dnd_release_payload::<DragSmart>())
            && let Some((parent, index)) = organize::tree_drop(roots, &d.0, &sf.id, zone)
        {
            if let Some(p) = &parent {
                self.ws.collapsed.remove(p);
            }
            self.ws
                .actions
                .push(org(OrgAction::MoveSmart(d.0.clone(), parent, index)));
        }
        let pinned = quick.contains(&sf.id);
        let on_caret = has_children
            && resp
                .interact_pointer_pos()
                .is_some_and(|p| caret_rect(row, depth).contains(p));
        let caret_menu = Self::caret_menu(ui, &resp, on_caret);
        resp.context_menu(|ui| {
            if caret_menu {
                self.expand_menu(ui, roots, &sf.id);
                return;
            }
            // The caret's Expand menu has no search box, as in Eagle.
            crate::ui::menus::search::show(ui, |ui| {
                if self.ws.folders.smart.is_multi() && self.ws.folders.smart.contains(&sf.id) {
                    self.multi_smart_menu(ui, lib, pinned);
                    return;
                }
                ui.set_min_width(180.0);
                if ui.button(tr("New Subfolder…")).clicked() {
                    // A group's children start with the folder icon, not the grid.
                    let (icon, color) = if group {
                        (None, None)
                    } else {
                        (sf.icon.clone(), sf.icon_color.clone())
                    };
                    self.ws.smart_dialog = Some(SmartDraft {
                        parent: Some(sf.id.clone()),
                        orig_parent: Some(sf.id.clone()),
                        icon,
                        color,
                        ..Default::default()
                    });
                }
                if ui.button(tr("Rename")).clicked() {
                    self.ws.org.smart_rename = Some((sf.id.clone(), sf.name.clone()));
                }
                if !group && ui.button(tr("Copy Link")).clicked() {
                    ui.ctx()
                        .copy_text(crate::links::api_smart_link(self.api_link_port(), &sf.id));
                    self.flash_brief(tr("Link copied"));
                }
                if !group {
                    crate::ui::menus::search::submenu(ui, tr("Copy"), |ui| {
                        if ui.button(tr("Eagle Link")).clicked() {
                            ui.ctx().copy_text(crate::links::smart_link(&sf.id));
                            self.flash_brief(tr("Link copied"));
                            ui.close();
                        }
                    });
                }
                // Reloads the library from disk and shows the fresh count; a
                // group has no count.
                if !group && ui.button(tr("Refresh")).clicked() {
                    self.refresh_smart = Some(sf.id.clone());
                    ui.close();
                }
                // A group has no rules to edit.
                if !group && ui.button(tr("Edit Rules…")).clicked() {
                    let parent = organize::locate(roots, &sf.id)
                        .and_then(|(p, _)| p)
                        .map(str::to_string);
                    let mut d = SmartDraft::from_folder(sf);
                    d.parent.clone_from(&parent);
                    d.orig_parent = parent;
                    self.ws.smart_dialog = Some(d);
                }
                if pinned {
                    if ui.button(tr("Remove from Quick Access")).clicked() {
                        self.ws.actions.push(Action::QuickRemove(sf.id.clone()));
                    }
                } else if ui.button(tr("Add to Quick Access")).clicked() {
                    self.ws
                        .actions
                        .push(Action::QuickAdd("smartFolder", sf.id.clone()));
                }
                if depth > 0 && ui.button(tr("Move to Top Level")).clicked() {
                    self.ws.actions.push(org(OrgAction::MoveSmart(
                        sf.id.clone(),
                        None,
                        usize::MAX,
                    )));
                }
                crate::ui::menus::search::submenu(ui, tr("Sort Items By"), |ui| {
                    ui.set_min_width(180.0);
                    let cur = organize::own_order(sf.order_by.as_deref(), sf.sort_increase);
                    if let Some(v) = sort_entries(ui, cur, false, (self.ws.sort, self.ws.increase))
                    {
                        self.ws
                            .actions
                            .push(org(OrgAction::SmartOrder(sf.id.clone(), v)));
                    }
                });
                if ui.button(tr("Duplicate")).clicked() {
                    self.ws.actions.push(Action::Folders(
                        crate::ui::sidebar::folders::FolderAction::DuplicateSmart(sf.id.clone()),
                    ));
                }
                self.tree_export_menu(
                    ui,
                    crate::ui::dialogs::export::Target::Smart(sf.id.clone()),
                    true,
                );
                self.add_to_library_menu(
                    ui,
                    crate::ui::dialogs::add_to_library::AddWhat::Smart(sf.id.clone()),
                );
                ui.separator();
                self.expand_menu(ui, roots, &sf.id);
                ui.separator();
                crate::ui::menus::search::submenu(ui, tr("Change Icon"), |ui| {
                    if let Some(icon) = icon_grid(ui, sf.icon.as_deref(), tint, true) {
                        self.ws.actions.push(org(OrgAction::SmartIcon(
                            sf.id.clone(),
                            icon,
                            sf.icon_color.clone(),
                        )));
                        self.folder_emoji.store.clear(&sf.id);
                        ui.close();
                    }
                });
                self.emoji_submenu(ui, std::slice::from_ref(&sf.id));
                if let Some(color) = color_row(ui, sf.icon_color.as_deref()) {
                    self.ws.actions.push(org(OrgAction::SmartIcon(
                        sf.id.clone(),
                        sf.icon.clone(),
                        color,
                    )));
                    ui.close();
                }
                ui.separator();
                let delete = if group {
                    tr("Delete Smart Folder Group")
                } else {
                    tr("Delete Smart Folder")
                };
                if ui
                    .button(RichText::new(delete).color(t::p().icon_red))
                    .clicked()
                {
                    self.ws.actions.push(Action::DeleteSmart(sf.id.clone()));
                }
            })
        });
        if resp.clicked() {
            let caret = caret_rect(row, depth);
            if has_children
                && resp
                    .interact_pointer_pos()
                    .is_some_and(|p| caret.contains(p))
            {
                self.caret_click(ui, roots, &sf.id);
            } else if !self.tree_click(
                crate::ui::sidebar::folders::Tree::Smart,
                &sf.id,
                ui.input(|i| i.modifiers),
            ) {
                self.go(Scope::Smart(sf.id.clone()));
            }
        }
        if resp.double_clicked() {
            let toggles = resp.interact_pointer_pos().is_some_and(|p| {
                crate::ui::sidebar::double_click_toggles(row, depth, p, self.badge(count).is_some())
            });
            if !toggles
                && self.prefs.sidebar_double_click == crate::prefs::SidebarDoubleClick::Rename
            {
                self.ws.org.smart_rename = Some((sf.id.clone(), sf.name.clone()));
            } else if has_children && !self.ws.collapsed.remove(&sf.id) {
                self.ws.collapsed.insert(sf.id.clone());
            }
        }
        if open {
            let mut last = None;
            for c in &sf.children {
                if let Some(r) = self.smart_row(ui, lib, roots, c, depth + 1, quick, filter) {
                    last = Some(r.center().y);
                }
            }
            if let Some(end) = last {
                let x = row.left() + icon_x(depth);
                let p = ui.painter();
                p.line_segment(
                    [Pos2::new(x, row.bottom() - 3.0), Pos2::new(x, end - 5.0)],
                    Stroke::new(1.0, t::p().guide),
                );
                p.line_segment(
                    [Pos2::new(x, end - 5.0), Pos2::new(x + 5.0, end)],
                    Stroke::new(1.0, t::p().guide),
                );
            }
        }
        Some(row)
    }

    /// The inline rename field over a smart folder's sidebar row. Enter or
    /// leaving the field saves, Escape cancels.
    fn smart_rename_field(&mut self, ui: &mut Ui, row: Rect, depth: usize, sf: &SmartFolder) {
        let r = Rect::from_min_max(
            Pos2::new(row.left() + icon_x(depth) + 12.0, row.top() + 3.0),
            Pos2::new(row.right() - 14.0, row.bottom() - 3.0),
        );
        ui.painter()
            .rect_filled(r, CornerRadius::same(4), t::p().field);
        ui.painter().rect_stroke(
            r,
            CornerRadius::same(4),
            Stroke::new(1.0, t::p().primary),
            StrokeKind::Inside,
        );
        let Some((_, buf)) = self.ws.org.smart_rename.as_mut() else {
            return;
        };
        let te = ui.put(
            r.shrink2(vec2(4.0, 0.0)),
            TextEdit::singleline(buf)
                .id_salt(("smart-rename", &sf.id))
                .frame(egui::Frame::NONE)
                .margin(egui::Margin::ZERO)
                .font(font(13.5))
                .align(Align2::LEFT_CENTER),
        );
        if !te.has_focus() && !te.lost_focus() {
            te.request_focus();
        }
        let cancel = ui.input(|i| i.key_pressed(Key::Escape));
        if (te.lost_focus() || cancel)
            && let Some((id, name)) = self.ws.org.smart_rename.take()
        {
            let name = name.trim().to_string();
            if !cancel && !name.is_empty() && name != sf.name {
                self.ws.actions.push(org(OrgAction::RenameSmart(id, name)));
            }
        }
    }

    /// The Smart Folders heading. Its + button (shown on hover) opens
    /// Eagle's menu: a new smart folder, or a new smart folder group.
    /// Returns whether the title was clicked, which folds the section; a
    /// click on the + button does not count.
    pub(crate) fn smart_section(&mut self, ui: &mut Ui, title: &str, folded: bool) -> bool {
        let resp = crate::ui::sidebar::section(ui, title, folded);
        let rect = resp.rect;
        let menu_id = ui.make_persistent_id("smart-add-menu");
        let menu_open = egui::Popup::is_id_open(ui.ctx(), menu_id);
        if !(menu_open || resp.hovered() || ui.rect_contains_pointer(rect)) {
            return resp.clicked();
        }
        let btn = icon_button(
            ui,
            Pos2::new(rect.right() - 24.0, rect.center().y),
            ic::PLUS,
            15.0,
            true,
            tr("New Smart Folder"),
        );
        let on_btn = btn.rect.contains(
            ui.input(|i| i.pointer.interact_pos())
                .unwrap_or(Pos2::new(f32::MIN, f32::MIN)),
        );
        let toggled = resp.clicked() && !btn.clicked() && !on_btn;
        egui::Popup::menu(&btn).id(menu_id).show(|ui| {
            ui.set_min_width(200.0);
            if ui
                .button(format!("{}  {}", ic::FOLDER_STAR, tr("New Smart Folder…")))
                .clicked()
            {
                self.ws.smart_dialog = Some(SmartDraft::default());
            }
            if ui
                .button(format!(
                    "{}  {}",
                    folder_icons::glyph(Some("grid"), false),
                    tr("New Smart Folder Group")
                ))
                .clicked()
            {
                self.ws.actions.push(org(OrgAction::CreateSmartGroup(None)));
            }
        });
        toggled
    }

    /// The smart folder dialog's parent, icon and colour rows.
    pub(crate) fn smart_dialog_extras(ui: &mut Ui, d: &mut SmartDraft, lib: &Library) {
        let roots = lib.smart_folders();
        let choices = organize::flatten(&roots, d.editing.as_deref());
        ui.horizontal(|ui| {
            ui.label(tr("Inside"));
            let current = d
                .parent
                .as_deref()
                .and_then(|p| organize::find(&roots, p))
                .map_or(tr("Top level").to_string(), |f| f.name.clone());
            egui::ComboBox::from_id_salt("smart-parent")
                .selected_text(current)
                .width(220.0)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(d.parent.is_none(), tr("Top level"))
                        .clicked()
                    {
                        d.parent = None;
                    }
                    for (f, depth) in &choices {
                        let label =
                            format!("{}{}  {}", "    ".repeat(*depth), smart_look(f), f.name);
                        if ui
                            .selectable_label(d.parent.as_deref() == Some(f.id.as_str()), label)
                            .clicked()
                        {
                            d.parent = Some(f.id.clone());
                        }
                    }
                });
        });
        ui.horizontal(|ui| {
            ui.label(tr("Icon"));
            let tint = folder_icons::color(d.color.as_deref()).unwrap_or(t::p().text);
            let glyph = folder_icons::smart_glyph(d.icon.as_deref());
            ui.menu_button(RichText::new(glyph).size(16.0).color(tint), |ui| {
                if let Some(icon) = icon_grid(ui, d.icon.as_deref(), tint, true) {
                    d.icon = icon;
                    d.icon_picked = true;
                    ui.close();
                }
            });
            ui.add_space(8.0);
            if let Some(c) = color_row(ui, d.color.as_deref()) {
                d.color = c;
            }
        });
    }

    /// Queues the dialog's save: a new smart folder in its parent, or the
    /// edit plus any icon and parent change.
    pub(crate) fn save_smart_draft(
        &mut self,
        d: &SmartDraft,
        name: String,
        conditions: Vec<serde_json::Value>,
    ) {
        match d.editing.clone() {
            Some(id) => {
                self.ws
                    .actions
                    .push(Action::UpdateSmart(id.clone(), name, conditions));
                self.ws.actions.push(org(OrgAction::SmartIcon(
                    id.clone(),
                    d.icon.clone(),
                    d.color.clone(),
                )));
                if d.icon_picked {
                    self.folder_emoji.store.clear(&id);
                }
                if d.parent != d.orig_parent {
                    self.ws.actions.push(org(OrgAction::MoveSmart(
                        id,
                        d.parent.clone(),
                        usize::MAX,
                    )));
                }
            }
            None if d.parent.is_none() && d.icon.is_none() && d.color.is_none() => {
                self.ws.actions.push(Action::CreateSmart(name, conditions))
            }
            None => self.ws.actions.push(org(OrgAction::CreateSmart {
                parent: d.parent.clone(),
                name,
                conditions,
                icon: d.icon.clone(),
                color: d.color.clone(),
            })),
        }
    }
}

/// Eagle's limits on conditions per smart folder and rules per condition.
const MAX_CONDITIONS: usize = 30;
const MAX_RULES: usize = 30;

/// The smart folder dialog's property names, which the library gives in
/// English, in the current language.
fn tr_property(label: &str) -> &str {
    match label {
        "Name" => tr("Name"),
        "Type" => tr("Type"),
        "Tags" => tr("Tags"),
        "Folders" => tr("Folders"),
        "Folder name" => tr("Folder name"),
        "Colour" => tr("Colour"),
        "Date added" => tr("Date added"),
        "Date modified" => tr("Date modified"),
        "Date created" => tr("Date created"),
        "Notes" => tr("Notes"),
        "Width" => tr("Width"),
        "Height" => tr("Height"),
        "File size" => tr("File size"),
        "Shape" => tr("Shape"),
        "Rating" => tr("Rating"),
        "Comments" => tr("Comments"),
        "Duration" => tr("Duration"),
        "Font" => tr("Font"),
        "Camera" => tr("Camera"),
        "Aperture (f/)" => tr("Aperture (f/)"),
        "Focal length (mm)" => tr("Focal length (mm)"),
        "Shutter (1/x s)" => tr("Shutter (1/x s)"),
        "Date taken" => tr("Date taken"),
        _ => label,
    }
}

/// The wording of a rule's method (from `smart_draft::method_label`) in the
/// current language.
fn tr_method(label: &str) -> &str {
    match label {
        "contains" => tr("contains"),
        "doesn't contain" => tr("doesn't contain"),
        "starts with" => tr("starts with"),
        "ends with" => tr("ends with"),
        "are exactly" => tr("are exactly"),
        "is" => tr("is"),
        "is not" => tr("is not"),
        "is empty" => tr("is empty"),
        "isn't empty" => tr("isn't empty"),
        "matches regex" => tr("matches regex"),
        "between" => tr("between"),
        "before" => tr("before"),
        "after" => tr("after"),
        "on" => tr("on"),
        "in the last" => tr("in the last"),
        "include all of" => tr("include all of"),
        "include any of" => tr("include any of"),
        "include none of" => tr("include none of"),
        "similar to" => tr("similar to"),
        "very close to" => tr("very close to"),
        "is greyscale" => tr("is greyscale"),
        "is installed" => tr("is installed"),
        "isn't installed" => tr("isn't installed"),
        "is one of" => tr("is one of"),
        _ => label,
    }
}

/// A shape choice's name (from `smart_draft::SHAPES`) in the current language.
fn tr_shape(label: &str) -> &str {
    match label {
        "Landscape" => tr("Landscape"),
        "Portrait" => tr("Portrait"),
        "Square" => tr("Square"),
        "Wide landscape" => tr("Wide landscape"),
        "Tall portrait" => tr("Tall portrait"),
        "Ratio W:H" => tr("Ratio W:H"),
        _ => label,
    }
}

/// A rating choice's name (from `smart_draft::RATINGS`) in the current language.
fn rating_text(label: &str) -> String {
    if label == "Unrated" {
        return tr("Unrated").to_string();
    }
    match label
        .split(' ')
        .next()
        .and_then(|n| n.parse::<usize>().ok())
    {
        Some(n) => tr_n(n, "{n} star", "{n} stars"),
        None => label.to_string(),
    }
}

/// The library's message about a rule value that can't be stored
/// (`smart_draft::conditions`), in the current language.
pub(crate) fn smart_error(message: &str) -> String {
    if let Some(property) = message.strip_suffix(" needs a number") {
        return trf(
            "{property} needs a number",
            &[("property", &tr_property(property))],
        );
    }
    if let Some(property) = message.strip_suffix(" needs a date as YYYY-MM-DD") {
        return trf(
            "{property} needs a date as YYYY-MM-DD",
            &[("property", &tr_property(property))],
        );
    }
    if message == "Colour needs a value like #FF0000" {
        return tr("Colour needs a value like #FF0000").to_string();
    }
    message.to_string()
}

/// Every folder as `(id, name)`, in tree order, for the folders rule.
pub(crate) fn folder_choices(roots: &[Folder]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for r in roots {
        r.walk(&mut |f| out.push((f.id.clone(), f.name.clone())));
    }
    out
}

/// The smart folder dialog's conditions: each with its must/must-not and
/// all/any choice and its rules, AND-ed together.
pub(crate) fn smart_conditions_ui(
    ui: &mut Ui,
    conditions: &mut Vec<ConditionDraft>,
    folders: &[(String, String)],
) {
    let mut remove = None;
    let count = conditions.len();
    for (ci, c) in conditions.iter_mut().enumerate() {
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(if ci == 0 {
                    tr("Items")
                } else {
                    tr("And items")
                });
                egui::ComboBox::from_id_salt(("smart-negate", ci))
                    .selected_text(if c.negate {
                        tr("must not match")
                    } else {
                        tr("must match")
                    })
                    .width(120.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut c.negate, false, tr("must match"));
                        ui.selectable_value(&mut c.negate, true, tr("must not match"));
                    });
                egui::ComboBox::from_id_salt(("smart-any", ci))
                    .selected_text(if c.any { tr("any") } else { tr("all") })
                    .width(60.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut c.any, false, tr("all"));
                        ui.selectable_value(&mut c.any, true, tr("any"));
                    });
                ui.label(tr("of these rules"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if count > 1
                        && ui
                            .button(ic::X)
                            .on_hover_text(tr("Remove this condition"))
                            .clicked()
                    {
                        remove = Some(ci);
                    }
                });
            });
            let mut gone = None;
            let only = c.rules.len() == 1;
            for (ri, r) in c.rules.iter_mut().enumerate() {
                if smart_rule_ui(ui, (ci, ri), r, folders, !only) {
                    gone = Some(ri);
                }
            }
            if let Some(ri) = gone {
                c.rules.remove(ri);
            }
            if c.rules.len() < MAX_RULES
                && ui
                    .button(format!("{}  {}", ic::PLUS, tr("Add Rule")))
                    .clicked()
            {
                c.rules.push(RuleDraft::default());
            }
        });
        ui.add_space(4.0);
    }
    if let Some(ci) = remove {
        conditions.remove(ci);
    }
    if conditions.len() < MAX_CONDITIONS
        && ui
            .button(format!("{}  {}", ic::PLUS, tr("Add Condition")))
            .on_hover_text(tr("Items must also pass every other condition"))
            .clicked()
    {
        conditions.push(ConditionDraft::default());
    }
}

/// One rule row; returns whether its remove button was clicked.
fn smart_rule_ui(
    ui: &mut Ui,
    salt: (usize, usize),
    rule: &mut RuleDraft,
    folders: &[(String, String)],
    removable: bool,
) -> bool {
    let mut remove = false;
    ui.horizontal(|ui| {
        match rule {
            RuleDraft::Unsupported(v) => {
                let text = v.to_string();
                let short: String = if text.chars().count() > 60 { text.chars().take(59).chain(['…']).collect() } else { text.clone() };
                ui.label(RichText::new(tr("Unsupported rule")).italics().color(t::p().text_muted))
                    .on_hover_text(tr("Falcon can't show or edit this rule. Saving keeps it exactly as it is; remove it to drop it."));
                ui.label(RichText::new(short).monospace().small().color(t::p().text_muted)).on_hover_text(text);
            }
            RuleDraft::Edit { fields, .. } => rule_fields_ui(ui, salt, fields, folders),
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add_enabled(removable, egui::Button::new(ic::X)).on_hover_text(tr("Remove this rule")).clicked() {
                remove = true;
            }
        });
    });
    remove
}

fn rule_fields_ui(
    ui: &mut Ui,
    salt: (usize, usize),
    f: &mut RuleFields,
    folders: &[(String, String)],
) {
    let kind = f.kind();
    let label = tr_property(
        PROPERTIES
            .iter()
            .find(|p| p.key == f.property)
            .map_or(f.property, |p| p.label),
    );
    egui::ComboBox::from_id_salt(("smart-prop", salt))
        .selected_text(label)
        .width(130.0)
        .height(400.0)
        .show_ui(ui, |ui| {
            for p in PROPERTIES {
                if ui
                    .selectable_label(f.property == p.key, tr_property(p.label))
                    .clicked()
                {
                    f.set_property(p.key);
                }
            }
        });
    let kind_now = f.kind();
    let methods = PROPERTIES
        .iter()
        .find(|p| p.key == f.property)
        .map_or(&[][..], |p| p.methods);
    egui::ComboBox::from_id_salt(("smart-method", salt))
        .selected_text(tr_method(smart_draft::method_label(kind_now, f.method)))
        .width(110.0)
        .show_ui(ui, |ui| {
            for m in methods {
                if ui
                    .selectable_label(
                        f.method == *m,
                        tr_method(smart_draft::method_label(kind_now, m)),
                    )
                    .clicked()
                {
                    f.set_method(m);
                }
            }
        });
    if kind != kind_now || smart_draft::no_value(kind_now, f.method) {
        return;
    }
    let field = |ui: &mut Ui, s: &mut String, hint: &str, w: f32| {
        ui.add(TextEdit::singleline(s).hint_text(hint).desired_width(w));
    };
    let between = f.method == "between";
    match kind {
        Kind::Text => field(
            ui,
            &mut f.value,
            if f.method == "regex" {
                tr("pattern")
            } else {
                tr("text")
            },
            220.0,
        ),
        Kind::Type => field(ui, &mut f.value, "png, video, font…", 220.0),
        Kind::Tags => field(ui, &mut f.value, tr("tag, tag"), 220.0),
        Kind::Number | Kind::Size | Kind::Duration => {
            field(ui, &mut f.value, tr("number"), 64.0);
            if between {
                ui.label(tr("and"));
                field(ui, &mut f.value2, tr("number"), 64.0);
            }
            let units = smart_draft::units(kind);
            if !units.is_empty() {
                let name = |u: &str| match u {
                    "mb" => "MB",
                    "kb" => "KB",
                    "s" => tr("seconds"),
                    "m" => tr("minutes"),
                    "h" => tr("hours"),
                    _ => "?",
                };
                egui::ComboBox::from_id_salt(("smart-unit", salt))
                    .selected_text(name(f.unit))
                    .width(80.0)
                    .show_ui(ui, |ui| {
                        for u in units {
                            if ui.selectable_label(f.unit == *u, name(u)).clicked() {
                                f.unit = u;
                            }
                        }
                    });
            }
        }
        Kind::Date if f.method == "within" => {
            field(ui, &mut f.value, tr("number"), 64.0);
            ui.label(tr("days"));
        }
        Kind::Date => {
            field(ui, &mut f.value, "YYYY-MM-DD", 96.0);
            crate::ui::date_picker::date_button(
                ui,
                ui.scope_id().with(("date", salt, 1)),
                &mut f.value,
            );
            if between {
                ui.label(tr("and"));
                field(ui, &mut f.value2, "YYYY-MM-DD", 96.0);
                crate::ui::date_picker::date_button(
                    ui,
                    ui.scope_id().with(("date", salt, 2)),
                    &mut f.value2,
                );
            }
        }
        Kind::Folders => {
            let mut ids: Vec<String> = f
                .value
                .split(',')
                .map(|x| x.trim().to_string())
                .filter(|x| !x.is_empty())
                .collect();
            let names: Vec<&str> = ids
                .iter()
                .map(|id| {
                    folders
                        .iter()
                        .find(|(i, _)| i == id)
                        .map_or(id.as_str(), |(_, n)| n.as_str())
                })
                .collect();
            let shown = if names.is_empty() {
                tr("Choose folders…").to_string()
            } else {
                names.join(", ")
            };
            let mut changed = false;
            ui.menu_button(shown, |ui| {
                egui::ScrollArea::vertical()
                    .max_height(320.0)
                    .show(ui, |ui| {
                        for (id, name) in folders {
                            let mut on = ids.contains(id);
                            if ui.checkbox(&mut on, name).changed() {
                                if on {
                                    ids.push(id.clone());
                                } else {
                                    ids.retain(|x| x != id);
                                }
                                changed = true;
                            }
                        }
                    });
            });
            if changed {
                f.value = ids.join(", ");
            }
        }
        Kind::Rating if f.method == "contain" => {
            field(ui, &mut f.value, tr("stars, e.g. 35"), 120.0)
        }
        Kind::Rating => {
            let shown = rating_text(
                RATINGS
                    .iter()
                    .find(|r| r.0 == f.value)
                    .map_or(f.value.as_str(), |r| r.1),
            );
            egui::ComboBox::from_id_salt(("smart-rating", salt))
                .selected_text(shown)
                .width(100.0)
                .show_ui(ui, |ui| {
                    for (v, name) in RATINGS {
                        if ui
                            .selectable_label(f.value == *v, rating_text(name))
                            .clicked()
                        {
                            f.value = v.to_string();
                        }
                    }
                });
        }
        Kind::Shape => {
            let shown = tr_shape(
                SHAPES
                    .iter()
                    .find(|s| s.0 == f.value)
                    .map_or(f.value.as_str(), |s| s.1),
            )
            .to_string();
            egui::ComboBox::from_id_salt(("smart-shape", salt))
                .selected_text(shown)
                .width(120.0)
                .show_ui(ui, |ui| {
                    for (v, name) in SHAPES {
                        if ui.selectable_label(f.value == *v, tr_shape(name)).clicked() {
                            f.value = v.to_string();
                        }
                    }
                });
            if f.value == "custom" {
                field(ui, &mut f.width, "W", 40.0);
                ui.label(":");
                field(ui, &mut f.height, "H", 40.0);
            }
        }
        Kind::Color => {
            field(ui, &mut f.value, "#FF0000", 80.0);
            let hex = f.value.trim().trim_start_matches('#');
            let mut rgb = u32::from_str_radix(hex, 16)
                .ok()
                .filter(|_| hex.len() == 6)
                .map_or([0, 0, 0], |v| [(v >> 16) as u8, (v >> 8) as u8, v as u8]);
            if ui.color_edit_button_srgb(&mut rgb).changed() {
                f.value = format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]);
            }
        }
        Kind::Font => {}
    }
}

// ---------------------------------------------------------------------------
// Sorting and locks in the grid

impl App {
    /// The view's own sort target and setting, when browsing a folder or
    /// smart folder (which then owns the sort menu, as in Eagle).
    pub(crate) fn own_sort(
        &self,
        lib: &Library,
    ) -> Option<(OrderTarget, Option<(FolderOrder, bool)>)> {
        // Several picked folders follow the global sort, as in Eagle.
        if self.ws.folders.combined() {
            return None;
        }
        match &self.ws.scope {
            Scope::Folder(id) => {
                let f = logic::find_folder(&lib.metadata.folders, id)?;
                Some((
                    OrderTarget::Folder(id.clone()),
                    organize::own_order(f.order_by.as_deref(), f.sort_increase),
                ))
            }
            Scope::Smart(id) => {
                let roots = lib.smart_folders();
                let f = organize::find(&roots, id)?;
                Some((
                    OrderTarget::Smart(id.clone()),
                    organize::own_order(f.order_by.as_deref(), f.sort_increase),
                ))
            }
            _ => None,
        }
    }

    /// Visible item indices for the grid: the scope, search and filter in
    /// the view's own sort (or the global one), without items in locked
    /// folders.
    pub(crate) fn grid_order(
        &mut self,
        lib: &Library,
        only: Option<&HashSet<String>>,
    ) -> Vec<usize> {
        let own = self.own_sort(lib).and_then(|o| o.1);
        let (key, inc) = organize::base_key(own, (self.ws.sort, self.ws.increase));
        // The global Random sort is finished like a folder's own.
        let finish = own.or((self.ws.sort == falcon_library::search::OrderBy::Random)
            .then_some((FolderOrder::Random, self.ws.increase)));
        // Picked folders show their items together: everything the caller's
        // `only` set lets through. With Show Subfolder Content one open
        // folder lists its members, those of its subfolders included.
        let members = match &self.ws.scope {
            Scope::Folder(id) if self.display.subfolders && !self.ws.folders.combined() => Some(
                logic::folder_members(lib.items(), &lib.metadata.folders, id, true),
            ),
            _ => None,
        };
        let scope = if self.ws.folders.combined() || members.is_some() {
            Scope::All
        } else {
            self.ws.scope.clone()
        };
        let only = members.as_ref().or(only);
        let mut order = logic::visible_in(
            lib.items(),
            &lib.metadata.folders,
            &scope,
            &self.ws.query,
            &self.search.scope,
            self.prefs.typo_search,
            &self.ws.filter,
            key,
            inc,
            only,
        );
        // Random and duration re-sort only a plain listing (no search or
        // colour ranking to keep).
        if self.ws.query.trim().is_empty() && self.ws.filter.color.is_none() {
            let seed = match &self.ws.org.seed {
                Some((s, seed)) if *s == self.ws.scope => *seed,
                _ => {
                    let seed = fastrand_seed();
                    self.ws.org.seed = Some((self.ws.scope.clone(), seed));
                    seed
                }
            };
            let folder = if let Scope::Folder(id) = &scope {
                Some(id.as_str())
            } else {
                None
            };
            organize::finish_order(&mut order, lib.items(), finish, folder, seed);
        }
        // Eagle puts items pinned in the open folder first, unless the
        // folder is sorted at random.
        if let Scope::Folder(id) = &self.ws.scope
            && !matches!(own, Some((falcon_library::model::FolderOrder::Random, _)))
        {
            falcon_library::item_ops::pinned_first(&mut order, lib.items(), id);
        }
        // Recently Used keeps the order things were opened in, newest
        // first, whatever the sort, as Eagle does.
        if self.ws.scope == Scope::Recent && !self.ws.folders.combined() {
            let live = self.recent_items.list(lib.root());
            let shown = match &self.recent_shown {
                Some((root, ids)) if root == lib.root() => ids.as_slice(),
                _ => live,
            };
            let pos: HashMap<&str, usize> = shown
                .iter()
                .enumerate()
                .map(|(n, id)| (id.as_str(), n))
                .collect();
            order.sort_by_key(|&i| {
                pos.get(lib.items()[i].id.as_str())
                    .copied()
                    .unwrap_or(usize::MAX)
            });
        }
        let hidden = organize::hidden_folders(&lib.metadata.folders, &self.ws.org.unlocked);
        organize::without_hidden(order, lib.items(), &hidden)
    }

    /// The folder whose items can be dragged into a new order right now
    /// (see [`organize::manual_sortable`]).
    pub(crate) fn manual_folder(&self, lib: &Library) -> Option<String> {
        let Scope::Folder(id) = &self.ws.scope else {
            return None;
        };
        // Items from subfolders have no place in this folder's order.
        if self.ws.folders.combined() || self.display.subfolders {
            return None;
        }
        let own = self.own_sort(lib).and_then(|o| o.1);
        organize::manual_sortable(
            true,
            own,
            self.ws.sort,
            self.ws.filter.is_active(),
            !self.ws.query.trim().is_empty(),
        )
        .then(|| id.clone())
    }

    /// While grid items are dragged over the grid of a hand-sortable
    /// folder: shows where they would land, as Eagle's drop strip beside a
    /// card (a bar between list rows), and queues the move on release.
    /// `places` are the cards in content space; `origin` is the content's
    /// top-left on screen.
    pub(crate) fn manual_drag(
        &mut self,
        ui: &Ui,
        folder: &str,
        places: &[logic::Place],
        caption: f32,
        origin: Pos2,
    ) {
        let Some(d) = egui::DragAndDrop::payload::<DragItems>(ui.ctx()) else {
            return;
        };
        let Some(pos) = ui
            .ctx()
            .pointer_latest_pos()
            .filter(|p| ui.clip_rect().contains(*p))
        else {
            return;
        };
        let order = &self.ws.order;
        let moving: Vec<String> =
            d.0.iter()
                .filter(|id| order.contains(id))
                .cloned()
                .collect();
        if moving.is_empty() {
            return;
        }
        let base = origin + vec2(GRID_PAD_X, GRID_PAD_TOP);
        let skip = |n: usize| order.get(n).is_none_or(|id| moving.contains(id));
        let Some(hit) = logic::manual_drop(
            self.ws.layout,
            places,
            caption,
            GRID_GAP,
            skip,
            pos.x - base.x,
            pos.y - base.y,
        ) else {
            return;
        };
        let [x, y, w, h] = hit.bar;
        let bar = Rect::from_min_size(base + vec2(x, y), vec2(w, h));
        let p = ui.painter();
        p.rect_filled(
            bar,
            CornerRadius::same(3),
            t::p().primary.gamma_multiply(0.3),
        );
        p.rect_stroke(
            bar,
            CornerRadius::same(3),
            Stroke::new(2.0, t::p().primary),
            StrokeKind::Inside,
        );
        if ui.input(|i| i.pointer.any_released()) {
            egui::DragAndDrop::clear_payload(ui.ctx());
            let before = organize::manual_before(order, &moving, hit.target, hit.after);
            if !organize::manual_noop(order, &moving, before.as_deref()) {
                self.ws.actions.push(org(OrgAction::MoveManual(
                    folder.to_string(),
                    moving,
                    before,
                )));
            }
        }
    }

    /// The sort part of the toolbar's layout menu while a folder or smart
    /// folder owns the sort: changes go to it. With "Global Settings" the
    /// direction still changes the global sort.
    pub(crate) fn own_sort_menu(
        &mut self,
        ui: &mut Ui,
        target: OrderTarget,
        cur: Option<(FolderOrder, bool)>,
    ) {
        ui.label(
            RichText::new(tr("Sort by (this folder)"))
                .color(t::p().text_muted)
                .size(12.0),
        );
        let manual = matches!(target, OrderTarget::Folder(_));
        let pick = sort_entries(ui, cur, manual, (self.ws.sort, self.ws.increase));
        if cur.is_none() {
            let labels = if self.ws.sort.is_time() {
                [tr("Newest First"), tr("Oldest First")]
            } else {
                [tr("Ascending"), tr("Descending")]
            };
            ui.label(
                RichText::new(trf(
                    "Global: {sort}",
                    &[("sort", &tr(self.ws.sort.label()))],
                ))
                .color(t::p().text_muted)
                .size(12.0),
            );
            for (inc, label) in [(true, labels[0]), (false, labels[1])] {
                let mark = if inc == self.ws.increase {
                    ic::CHECK
                } else {
                    " "
                };
                if ui.button(format!("{mark}  {label}")).clicked() {
                    self.ws.increase = inc;
                }
            }
        }
        if let Some(v) = pick {
            self.ws.actions.push(org(match target {
                OrderTarget::Folder(id) => OrgAction::FolderOrder(id, v),
                OrderTarget::Smart(id) => OrgAction::SmartOrder(id, v),
            }));
        }
    }

    /// The locked folder that must be opened before the current scope
    /// shows anything.
    pub(crate) fn scope_gate<'a>(&self, lib: &'a Library) -> Option<&'a Folder> {
        match &self.ws.scope {
            Scope::Folder(id) => {
                organize::lock_gate(&lib.metadata.folders, id, &self.ws.org.unlocked)
            }
            _ => None,
        }
    }

    /// Eagle's unlock screen, shown in place of a locked folder's items.
    pub(crate) fn unlock_screen(&mut self, ui: &mut Ui, gate: &Folder, lib: &Library) {
        let area = ui.max_rect();
        let c = area.center() - vec2(0.0, 60.0);
        icon(ui, c, ic::LOCK_SIMPLE, 48.0, t::p().text_muted);
        ui.painter().text(
            c + vec2(0.0, 48.0),
            Align2::CENTER_CENTER,
            tr("Unlock to view contents"),
            font(16.0),
            t::p().text,
        );
        let mut y = c.y + 74.0;
        if !gate.password_tips.is_empty() {
            ui.painter().text(
                Pos2::new(c.x, y),
                Align2::CENTER_CENTER,
                trf("Hint: {hint}", &[("hint", &gate.password_tips)]),
                font(13.0),
                t::p().text_muted,
            );
            y += 24.0;
        }
        let r = Rect::from_center_size(Pos2::new(c.x, y + 14.0), vec2(220.0, 30.0));
        let border = if self.ws.org.unlock_error {
            t::p().icon_red
        } else {
            t::p().field_border
        };
        ui.painter().rect_filled(r, t::FIELD_RADIUS, t::p().field);
        ui.painter().rect_stroke(
            r,
            t::FIELD_RADIUS,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );
        let te = ui.put(
            r.shrink2(vec2(10.0, 0.0)),
            TextEdit::singleline(&mut self.ws.org.unlock_text)
                .id_salt(("unlock", &gate.id))
                .password(true)
                .frame(egui::Frame::NONE)
                .margin(egui::Margin::ZERO)
                .hint_text(RichText::new(tr("Enter password")).color(t::p().text_muted))
                .font(font(14.0))
                .align(Align2::LEFT_CENTER),
        );
        if te.changed() {
            self.ws.org.unlock_error = false;
        }
        if te.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            if lib.verify_folder_password(&gate.id, &self.ws.org.unlock_text) {
                self.ws.org.unlocked.insert(gate.id.clone());
                self.ws.org.unlock_error = false;
            } else {
                self.ws.org.unlock_error = true;
                te.request_focus();
            }
            self.ws.org.unlock_text.clear();
        }
        // Touch ID is offered whenever this Mac can use it.
        if crate::touch_id::available() {
            let br = Rect::from_center_size(Pos2::new(c.x, r.bottom() + 22.0), vec2(220.0, 26.0));
            let label = RichText::new(format!(
                "{}  {}",
                ic::LOCK_SIMPLE_OPEN,
                tr("Unlock with Touch ID")
            ))
            .color(t::p().text);
            if ui
                .put(br, egui::Button::new(label).min_size(br.size()))
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                // A new request replaces one still waiting (also one the
                // app lock started, whose answer would never come here).
                self.ws.org.touch_failed = false;
                let reason = trf("unlock the folder “{name}”", &[("name", &gate.name)]);
                self.ws.org.touch =
                    crate::touch_id::start(&reason, ui.ctx()).map(|t| (t, gate.id.clone()));
                self.ws.org.touch_failed = self.ws.org.touch.is_none();
            }
            if self.ws.org.touch_failed {
                ui.painter().text(
                    Pos2::new(c.x, br.bottom() + 12.0),
                    Align2::CENTER_CENTER,
                    tr("Touch ID didn't unlock the folder"),
                    font(12.0),
                    t::p().icon_red,
                );
            }
        }
    }

    /// Takes a Touch ID answer for a locked folder, whichever folder is
    /// open by now; only the folder it was asked for is unlocked.
    pub(crate) fn poll_folder_touch_id(&mut self) {
        let Some((ticket, id)) = self.ws.org.touch.clone() else {
            return;
        };
        let Some(ok) = crate::touch_id::poll(ticket) else {
            return;
        };
        self.ws.org.touch = None;
        self.ws.org.touch_failed = !organize::touch_unlock(&id, ok, &mut self.ws.org.unlocked);
    }
}

// ---------------------------------------------------------------------------
// Tag groups

impl App {
    /// The All Tags page's toolbar (`tag_toolbar`) and what its buttons do.
    pub(crate) fn tag_page_toolbar(&mut self, ui: &mut Ui, count: usize, all: bool) {
        let pressed = tag_toolbar(ui, &mut self.ws.tag_filter, count, all, &mut self.tag_look);
        if pressed.new_group {
            self.ws.org.rename_new_group = true;
            self.ws
                .actions
                .push(org(OrgAction::CreateGroup(Vec::new())));
        }
        if pressed.clear_history {
            self.ws.confirm = Some(Confirm::ClearTagHistory);
        }
    }

    /// Whether the page shows tag groups.
    pub(crate) fn tags_by_group(&self) -> bool {
        self.tag_look.by_group
    }

    /// The All Tags page in tag-group mode: one section per group, then
    /// the tags in no group.
    pub(crate) fn tag_groups_page(&mut self, ui: &mut Ui, lib: &Library, filter: &str) {
        // The sort orders the ungrouped tags; groups keep their own order.
        let mut counts = logic::tag_counts(lib.items());
        self.tag_look.sort.apply(&mut counts);
        let (sections, rest) = organize::tag_sections(&counts, &lib.metadata.tags_groups, filter);
        for sec in &sections {
            self.tag_group_header(ui, lib, Some(sec), sec.tags.len());
            self.tag_chips(ui, lib, &sec.tags);
        }
        self.tag_group_header(ui, lib, None, rest.len());
        if rest.is_empty() && filter.is_empty() && !counts.is_empty() {
            let area = Rect::from_min_max(
                Pos2::new(ui.max_rect().left(), ui.cursor().top()),
                ui.max_rect().right_bottom(),
            );
            self.empty_tags_filed(ui, area);
            return;
        }
        self.tag_chips(ui, lib, &rest);
    }

    pub(crate) fn tag_chips(&mut self, ui: &mut Ui, lib: &Library, tags: &[(String, usize)]) {
        ui.add_space(2.0);
        tag_flow(ui, |ui| {
            for (tag, n) in tags {
                self.tag_chip(ui, lib, tag, *n);
            }
        });
        ui.add_space(16.0);
    }

    /// A group's heading: colour dot, name and count, a drop target for
    /// dragged tags, and a menu to rename, recolour or delete it. `None`
    /// is the ungrouped section; dropping there takes a tag out of its group.
    pub(crate) fn tag_group_header(
        &mut self,
        ui: &mut Ui,
        lib: &Library,
        sec: Option<&organize::TagSection>,
        n: usize,
    ) {
        let sense = if sec.is_some() {
            Sense::click_and_drag()
        } else {
            Sense::click()
        };
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), sense);
        let x = rect.left() + GRID_PAD_X + 2.0;
        let cy = rect.center().y;
        let dot = sec
            .and_then(|s| folder_icons::color(s.color.as_deref()))
            .unwrap_or(t::p().icon_none);
        if sec.is_some() {
            ui.painter().circle_filled(Pos2::new(x + 5.0, cy), 5.0, dot);
        }
        let tx = if sec.is_some() { x + 18.0 } else { x };
        // Renaming happens in the page's sidebar row (`tag_sidebar.rs`).
        let title = sec.map_or(tr("Ungrouped"), |s| s.name.as_str());
        let heading = galley(
            ui,
            &format!("{title}  ({n})"),
            font(14.0),
            t::p().text_muted,
            rect.right() - GRID_PAD_X - tx,
        );
        ui.painter().galley(
            Pos2::new(tx, cy - heading.size().y / 2.0),
            heading,
            t::p().text_muted,
        );
        if resp.dnd_hover_payload::<DragTag>().is_some() {
            ui.painter().rect_stroke(
                rect.shrink2(vec2(GRID_PAD_X - 6.0, 0.0)),
                t::RADIUS,
                Stroke::new(1.5, t::p().primary),
                StrokeKind::Inside,
            );
        }
        if let Some(d) = resp.dnd_release_payload::<DragTag>() {
            match sec {
                // As on the sidebar's group rows, ⌥ files them in the group
                // as well instead of moving them.
                Some(s) if ui.input(|i| i.modifiers.alt) => self
                    .ws
                    .actions
                    .push(org(OrgAction::AddToGroupToo(s.id.clone(), d.0.clone()))),
                Some(s) => self
                    .ws
                    .actions
                    .push(org(OrgAction::AddToGroup(s.id.clone(), d.0.clone()))),
                None => {
                    for g in lib
                        .metadata
                        .tags_groups
                        .iter()
                        .filter(|g| d.0.iter().any(|t| g.tags.contains(t)))
                    {
                        self.ws
                            .actions
                            .push(org(OrgAction::RemoveFromGroup(g.id.clone(), d.0.clone())));
                    }
                }
            }
        }
        let Some(s) = sec else { return };
        self.group_heading_drag(ui, lib, &resp, s);
        self.group_description(ui, s);
        if resp.double_clicked() {
            self.ws.org.group_rename = Some((s.id.clone(), s.name.clone()));
        }
        resp.context_menu(|ui| self.tag_group_context_menu(ui, lib, &s.id));
    }

    /// A tag group's menu (its heading on the page and its sidebar row):
    /// find its items, rename, describe, move, colour, delete.
    pub(crate) fn tag_group_context_menu(&mut self, ui: &mut Ui, lib: &Library, id: &str) {
        let groups = &lib.metadata.tags_groups;
        let Some(pos) = groups.iter().position(|g| g.id == id) else {
            return;
        };
        let g = &groups[pos];
        let description = g.description.clone().unwrap_or_default();
        crate::ui::menus::search::show(ui, |ui| {
            ui.set_min_width(200.0);
            if ui
                .add_enabled(
                    !g.tags.is_empty(),
                    egui::Button::new(tr("Find Items with These Tags")),
                )
                .clicked()
            {
                self.filter_any_tags(g.tags.clone());
            }
            ui.separator();
            if ui.button(tr("Rename")).clicked() {
                self.ws.org.group_rename = Some((g.id.clone(), g.name.clone()));
            }
            let label = if description.is_empty() {
                tr("Add Description…")
            } else {
                tr("Edit Description…")
            };
            if ui.button(label).clicked() {
                self.ws.org.group_describe = Some((g.id.clone(), description));
            }
            if ui
                .add_enabled(pos > 0, egui::Button::new(tr("Move Up")))
                .clicked()
            {
                self.ws
                    .actions
                    .push(org(OrgAction::MoveGroup(g.id.clone(), pos - 1)));
            }
            if ui
                .add_enabled(pos + 1 < groups.len(), egui::Button::new(tr("Move Down")))
                .clicked()
            {
                self.ws
                    .actions
                    .push(org(OrgAction::MoveGroup(g.id.clone(), pos + 1)));
            }
            self.add_to_library_menu(
                ui,
                crate::ui::dialogs::add_to_library::AddWhat::TagGroup(g.id.clone()),
            );
            if let Some(c) = color_row(ui, g.color.as_deref()) {
                self.ws
                    .actions
                    .push(org(OrgAction::GroupColor(g.id.clone(), c)));
                ui.close();
            }
            ui.separator();
            if ui
                .button(RichText::new(tr("Delete Group")).color(t::p().icon_red))
                .clicked()
            {
                self.ask_delete_tag_group(lib, id);
            }
        });
    }

    /// Deletes a tag group, asking first when it holds tags.
    pub(crate) fn ask_delete_tag_group(&mut self, lib: &Library, id: &str) {
        let Some(g) = lib.metadata.tags_groups.iter().find(|g| g.id == id) else {
            return;
        };
        if g.tags.is_empty() {
            self.ws
                .actions
                .push(org(OrgAction::DeleteGroup(g.id.clone())));
        } else {
            self.ws.org.group_delete = Some(g.id.clone());
        }
    }

    /// Reorders groups by dragging their headings: the top half of another
    /// heading drops before it, the bottom half after, shown by a line.
    fn group_heading_drag(
        &mut self,
        ui: &Ui,
        lib: &Library,
        resp: &Response,
        s: &organize::TagSection,
    ) {
        if resp.drag_started() {
            resp.dnd_set_drag_payload(DragGroup(s.id.clone()));
        }
        let Some(d) = resp
            .dnd_hover_payload::<DragGroup>()
            .filter(|d| d.0 != s.id)
        else {
            return;
        };
        let Some(y) = ui.ctx().pointer_latest_pos().map(|p| p.y) else {
            return;
        };
        let r = resp.rect;
        let after = organize::drop_zone(r.top(), r.height(), y, false) == DropZone::After;
        let line_y = if after {
            r.bottom() - 0.5
        } else {
            r.top() + 0.5
        };
        let x0 = r.left() + GRID_PAD_X;
        ui.painter().hline(
            x0..=r.right() - GRID_PAD_X,
            line_y,
            Stroke::new(1.5, t::p().primary),
        );
        ui.painter()
            .circle_stroke(Pos2::new(x0, line_y), 2.5, Stroke::new(1.5, t::p().primary));
        if resp.dnd_release_payload::<DragGroup>().is_some()
            && let Some(index) = organize::group_drop(&lib.metadata.tags_groups, &d.0, &s.id, after)
        {
            self.ws
                .actions
                .push(org(OrgAction::MoveGroup(d.0.clone(), index)));
        }
    }

    /// A group's description under its heading in muted text, or the field
    /// editing it. Leaving the field saves a changed text; Escape cancels.
    /// Double-click the text to edit it.
    fn group_description(&mut self, ui: &mut Ui, s: &organize::TagSection) {
        let editing = self
            .ws
            .org
            .group_describe
            .as_ref()
            .is_some_and(|(id, _)| *id == s.id);
        if !editing && s.description.is_empty() {
            return;
        }
        tag_margin(ui, 20.0, |ui| {
            let width = ui.available_width();
            if let (true, Some((_, buf))) = (editing, self.ws.org.group_describe.as_mut()) {
                let te = ui.add(
                    TextEdit::multiline(buf)
                        .id_salt(("group-describe", &s.id))
                        .hint_text(tr("Add a description"))
                        .desired_rows(2)
                        .desired_width(width)
                        .font(font(13.0)),
                );
                if !te.has_focus() && !te.lost_focus() {
                    te.request_focus();
                }
                let cancel = ui.input(|i| i.key_pressed(Key::Escape));
                if (te.lost_focus() || cancel)
                    && let Some((id, text)) = self.ws.org.group_describe.take()
                {
                    let text = organize::clean_description(&text);
                    if !cancel && text != s.description {
                        self.ws
                            .actions
                            .push(org(OrgAction::GroupDescription(id, text)));
                    }
                }
            } else {
                let label = ui.add(
                    egui::Label::new(
                        RichText::new(&s.description)
                            .size(13.0)
                            .color(t::p().text_muted),
                    )
                    .wrap()
                    .sense(Sense::click()),
                );
                if label.double_clicked() {
                    self.ws.org.group_describe = Some((s.id.clone(), s.description.clone()));
                }
            }
        });
        ui.add_space(2.0);
    }

    /// Lets a tag chip be dragged onto a group heading or a sidebar row:
    /// the picked tags go when it is one of them, else it alone (and it
    /// becomes the pick), as in Eagle.
    pub(crate) fn tag_chip_drag(&mut self, resp: &Response, tag: &str) {
        if resp.drag_started() {
            let tags = crate::tag_view::dragged(&self.ws.org.tag_sel, tag);
            if !self.ws.org.tag_sel.iter().any(|t| t == tag) {
                self.ws.org.tag_sel = tags.clone();
                self.ws.org.tag_anchor = Some(tag.to_string());
            }
            resp.dnd_set_drag_payload(DragTag(tags));
        }
    }

    /// The colour dot of a tag filed in a group (grey for an uncoloured group).
    pub(crate) fn tag_dot(lib: &Library, tag: &str) -> Option<Color32> {
        organize::group_of(&lib.metadata.tags_groups, tag)
            .map(|g| folder_icons::color(g.color.as_deref()).unwrap_or(t::p().icon_none))
    }

    /// The tag menu's group entries for the picked `tags`: Add to Group
    /// (they also stay in their other groups), Move to Group (they leave
    /// them), New Group… and Remove from Group.
    pub(crate) fn tag_group_menu(&mut self, ui: &mut Ui, lib: &Library, tags: &[String]) {
        let groups = &lib.metadata.tags_groups;
        let in_all = |g: &falcon_library::model::TagGroup| tags.iter().all(|t| g.tags.contains(t));
        ui.add_enabled_ui(!groups.is_empty(), |ui| {
            crate::ui::menus::search::submenu(ui, tr("Add to Group"), |ui| {
                ui.set_min_width(180.0);
                for g in groups {
                    let all = in_all(g);
                    let mark = if all { ic::CHECK } else { " " };
                    if ui
                        .add_enabled(!all, egui::Button::new(format!("{mark}  {}", g.name)))
                        .clicked()
                    {
                        self.ws
                            .actions
                            .push(org(OrgAction::AddToGroupToo(g.id.clone(), tags.to_vec())));
                    }
                }
            });
        });
        crate::ui::menus::search::submenu(ui, tr("Move to Group"), |ui| {
            ui.set_min_width(180.0);
            for g in groups {
                let mark = if in_all(g) { ic::CHECK } else { " " };
                if ui.button(format!("{mark}  {}", g.name)).clicked() {
                    self.ws
                        .actions
                        .push(org(OrgAction::AddToGroup(g.id.clone(), tags.to_vec())));
                }
            }
            if !groups.is_empty() {
                ui.separator();
            }
            if ui.button(tr("New Group…")).clicked() {
                self.tag_look.by_group = true;
                self.ws.org.rename_new_group = true;
                self.ws
                    .actions
                    .push(org(OrgAction::CreateGroup(tags.to_vec())));
            }
        });
        let holding: Vec<&falcon_library::model::TagGroup> = groups
            .iter()
            .filter(|g| tags.iter().any(|t| g.tags.contains(t)))
            .collect();
        if ui
            .add_enabled(
                !holding.is_empty(),
                egui::Button::new(tr("Remove from Group")),
            )
            .clicked()
        {
            for g in holding {
                self.push_bulk(
                    tags.len(),
                    org(OrgAction::RemoveFromGroup(g.id.clone(), tags.to_vec())),
                );
            }
        }
    }

    /// Eagle's merge dialog: the picked tags become one, named in a field
    /// that starts with the first tag's name.
    pub(crate) fn merge_dialog(&mut self, ctx: &egui::Context) {
        let Some((tags, mut name)) = self.ws.org.merge.take() else {
            return;
        };
        let mut keep = true;
        let modal = egui::Modal::new(egui::Id::unique("merge-tags")).show(ctx, |ui| {
            ui.set_width(340.0);
            ui.label(RichText::new(tr_n(tags.len(), "Merge {n} tag", "Merge {n} tags")).size(15.0));
            ui.add_space(4.0);
            ui.label(RichText::new(tags.join(", ")).color(t::p().text_muted));
            ui.label(
                RichText::new(tr("Items with any of them get this tag instead:"))
                    .color(t::p().text_muted),
            );
            ui.add_space(6.0);
            let te = ui.add(
                TextEdit::singleline(&mut name)
                    .id_salt("merge-name")
                    .hint_text(tr("Tag name"))
                    .desired_width(f32::INFINITY),
            );
            if ui.memory(|m| m.focused().is_none()) {
                te.request_focus();
            }
            let enter = te.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            ui.add_space(10.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let ok = ui.add_enabled(!name.trim().is_empty(), egui::Button::new(tr("Merge")));
                if (ok.clicked() || enter) && !name.trim().is_empty() {
                    self.ws
                        .actions
                        .push(Action::MergeTags(tags.clone(), name.trim().to_string()));
                    keep = false;
                }
                if ui.button(tr("Cancel")).clicked() {
                    keep = false;
                }
            });
        });
        if modal.should_close() {
            keep = false;
        }
        if keep {
            self.ws.org.merge = Some((tags, name));
        }
    }
}

// ---------------------------------------------------------------------------
// Saved filters

impl App {
    /// The filter bar's saved filter menu: save the current filter, then
    /// the saved ones to apply, rename, move or delete.
    pub(crate) fn saved_filters_menu(&mut self, ui: &mut Ui, lib: &Library) {
        let n = lib.saved_filters.len();
        let resp = filter_chip(ui, &format!("{}  {}", ic::FLOPPY_DISK, tr("Saved")), None);
        egui::Popup::menu(&resp).show(|ui| {
            crate::ui::menus::search::show(ui, |ui| {
                ui.set_min_width(220.0);
                let can_save = self.ws.filter.is_active()
                    || !self.ws.query.trim().is_empty()
                    || self.ws.ai.rules.is_active();
                if ui
                    .add_enabled(can_save, egui::Button::new(tr("Save This Filter…")))
                    .clicked()
                {
                    let name = organize::fresh_name(
                        "Filter",
                        lib.saved_filters.iter().map(|f| f.name.as_str()),
                    );
                    self.ws.org.filter_name = Some((None, name));
                }
                if n > 0 {
                    ui.separator();
                }
                for (i, sf) in lib.saved_filters.iter().enumerate() {
                    ui.horizontal(|ui| {
                        if ui
                            .add(
                                egui::Button::new(&sf.name)
                                    .frame(false)
                                    .min_size(vec2(160.0, 0.0)),
                            )
                            .clicked()
                        {
                            self.apply_saved_filter(sf, lib);
                        }
                        if !crate::ui::menus::search::filtering(ui) {
                            crate::ui::menus::search::submenu(ui, "⋯", |ui| {
                                if ui.button(tr("Rename…")).clicked() {
                                    self.ws.org.filter_name = Some((Some(i), sf.name.clone()));
                                }
                                if ui
                                    .add_enabled(i > 0, egui::Button::new(tr("Move Up")))
                                    .clicked()
                                {
                                    self.ws.actions.push(org(OrgAction::MoveFilter(i, i - 1)));
                                }
                                if ui
                                    .add_enabled(i + 1 < n, egui::Button::new(tr("Move Down")))
                                    .clicked()
                                {
                                    self.ws.actions.push(org(OrgAction::MoveFilter(i, i + 1)));
                                }
                                if ui
                                    .button(RichText::new(tr("Remove")).color(t::p().icon_red))
                                    .clicked()
                                {
                                    self.ws.actions.push(org(OrgAction::DeleteFilter(i)));
                                }
                            });
                        }
                    });
                }
            });
        });
    }

    /// Replaces the filter and search with a saved filter, as Eagle does.
    /// Its AI rules go to AI Search, which says if they can't apply yet.
    fn apply_saved_filter(&mut self, sf: &SavedFilter, lib: &Library) {
        let q = sf.to_filter();
        let words = |t: &TextFilter| {
            if let TextFilter::Keywords(k) = t {
                k.join(", ")
            } else {
                String::new()
            }
        };
        self.ws.note_text = words(&q.filter.note);
        self.ws.url_text = words(&q.filter.url);
        self.ws.color_text = q
            .filter
            .color
            .map(|c| logic::hex(c.rgb))
            .unwrap_or_default();
        self.ws.filter = q.filter;
        self.sync_media_filter_text();
        self.ws.set_query(q.keyword.unwrap_or_default());
        self.ws.show_filter = true;
        self.ai_restore(q.ai, lib);
        self.flash(trf("Applied “{name}”", &[("name", &sf.name)]));
    }
}

// ---------------------------------------------------------------------------
// Dialogs

impl App {
    /// The password, saved filter name and group delete dialogs.
    pub(crate) fn open_folder_settings(&mut self, f: &Folder) {
        self.ws.org.auto_tag = Some(AutoTagDraft {
            id: f.id.clone(),
            name: f.name.clone(),
            tags: f.tags.clone(),
            typed: String::new(),
        });
    }

    pub(crate) fn organize_dialogs(&mut self, ctx: &egui::Context, lib: &Library) {
        self.merge_dialog(ctx);
        self.poll_folder_touch_id();
        if let Some(id) = self.ws.org.settings_request.take()
            && let Some(f) = logic::find_folder(&lib.metadata.folders, &id)
            && !organize::is_shut(f, &self.ws.org.unlocked)
        {
            self.open_folder_settings(f);
        }
        if let Some((id, cmd)) = self.ws.org.password_request.take()
            && let Some(f) = logic::find_folder(&lib.metadata.folders, &id)
        {
            use crate::shortcuts::Command as C;
            match (cmd, f.is_locked()) {
                (C::LockFolder, true) => {
                    self.ws.org.unlocked.remove(&id);
                }
                (C::FolderPasswordNew, false) => self.open_password(f, PasswordMode::New),
                (C::FolderPasswordChange, true) => self.open_password(f, PasswordMode::Change),
                (C::FolderPasswordRemove, true) => self.open_password(f, PasswordMode::Remove),
                _ => {}
            }
        }
        self.auto_tag_dialog(ctx, lib);
        self.password_dialog(ctx, lib);
        self.drop_unlock_dialog(ctx, lib);
        self.filter_name_dialog(ctx, lib);
        if let Some((parent, sort)) = self.ws.org.sort_confirm.clone() {
            let question = match (&parent, sort.all_levels) {
                (_, true) => tr("Sort every folder by title?").to_string(),
                (None, false) => tr("Sort the top-level folders by title?").to_string(),
                (Some(p), false) => trf(
                    "Sort the folders in “{name}” by title?",
                    &[(
                        "name",
                        &logic::find_folder(&lib.metadata.folders, p)
                            .map_or("", |f| f.name.as_str()),
                    )],
                ),
            };
            let modal = egui::Modal::new(egui::Id::unique("sort-folders")).show(ctx, |ui| {
                ui.set_width(320.0);
                ui.label(RichText::new(&question).size(15.0));
                ui.add_space(4.0);
                ui.label(
                    RichText::new(tr("Their hand-made order is replaced."))
                        .color(t::p().text_muted),
                );
                ui.add_space(10.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(tr("Sort by Title")).clicked() {
                        self.ws
                            .actions
                            .push(org(OrgAction::SortFolders(parent.clone(), sort)));
                        self.ws.org.sort_confirm = None;
                    }
                    if ui.button(tr("Cancel")).clicked() {
                        self.ws.org.sort_confirm = None;
                    }
                });
            });
            if modal.should_close() {
                self.ws.org.sort_confirm = None;
            }
        }
        if let Some(id) = self.ws.org.group_delete.clone() {
            let name = lib
                .metadata
                .tags_groups
                .iter()
                .find(|g| g.id == id)
                .map_or_else(String::new, |g| g.name.clone());
            let modal = egui::Modal::new(egui::Id::unique("group-delete")).show(ctx, |ui| {
                ui.set_width(320.0);
                ui.label(
                    RichText::new(trf("Delete the group “{name}”?", &[("name", &name)])).size(15.0),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(tr("Its tags stay on their items.")).color(t::p().text_muted),
                );
                ui.add_space(10.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .button(RichText::new(tr("Delete Group")).color(t::p().icon_red))
                        .clicked()
                    {
                        self.ws
                            .actions
                            .push(org(OrgAction::DeleteGroup(id.clone())));
                        self.ws.org.group_delete = None;
                    }
                    if ui.button(tr("Cancel")).clicked() {
                        self.ws.org.group_delete = None;
                    }
                });
            });
            if modal.should_close() {
                self.ws.org.group_delete = None;
            }
        }
    }

    fn password_dialog(&mut self, ctx: &egui::Context, lib: &Library) {
        let Some(mut d) = self.ws.org.password.take() else {
            return;
        };
        let mut keep = true;
        let name = logic::find_folder(&lib.metadata.folders, &d.id)
            .map_or_else(String::new, |f| f.name.clone());
        let modal = egui::Modal::new(egui::Id::unique("folder-password")).show(ctx, |ui| {
            ui.set_width(340.0);
            let title = match d.mode {
                PasswordMode::New => trf("Create Password for “{name}”", &[("name", &name)]),
                PasswordMode::Change => trf("Change Password for “{name}”", &[("name", &name)]),
                PasswordMode::Remove => trf("Remove Password for “{name}”", &[("name", &name)]),
            };
            ui.label(RichText::new(title).size(15.0));
            ui.add_space(6.0);
            let pw = |ui: &mut Ui, v: &mut String, hint: &str| {
                ui.add(
                    TextEdit::singleline(v)
                        .password(true)
                        .hint_text(hint)
                        .desired_width(f32::INFINITY),
                );
            };
            match d.mode {
                PasswordMode::New => {
                    pw(ui, &mut d.new, tr("Password"));
                    pw(ui, &mut d.again, tr("Enter the password again"));
                }
                PasswordMode::Change => {
                    pw(ui, &mut d.old, tr("Old password"));
                    pw(ui, &mut d.new, tr("New password"));
                    pw(ui, &mut d.again, tr("Enter the new password again"));
                }
                PasswordMode::Remove => pw(ui, &mut d.old, tr("Current password")),
            }
            if d.mode != PasswordMode::Remove {
                ui.add(
                    TextEdit::multiline(&mut d.hint)
                        .hint_text(tr("Password hint"))
                        .desired_rows(2)
                        .desired_width(f32::INFINITY),
                );
            }
            if let Some(e) = d.error {
                ui.label(RichText::new(e).color(t::p().icon_red));
            }
            ui.add_space(8.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = match d.mode {
                    PasswordMode::New => tr("Save Password"),
                    PasswordMode::Change => tr("Change Password"),
                    PasswordMode::Remove => tr("Remove Password"),
                };
                if ui.button(label).clicked() {
                    match organize::check_password_form(
                        d.mode == PasswordMode::New,
                        d.mode == PasswordMode::Remove,
                        &d.new,
                        &d.again,
                        || lib.verify_folder_password(&d.id, &d.old),
                    ) {
                        Err(e) => d.error = Some(e),
                        Ok(()) => {
                            if d.mode == PasswordMode::Remove {
                                self.ws.org.unlocked.remove(&d.id);
                                self.ws
                                    .actions
                                    .push(org(OrgAction::FolderPassword(d.id.clone(), None)));
                            } else {
                                // The folder stays open until Lock Now or the next launch.
                                self.ws.org.unlocked.insert(d.id.clone());
                                self.ws.actions.push(org(OrgAction::FolderPassword(
                                    d.id.clone(),
                                    Some((d.new.clone(), d.hint.trim().to_string())),
                                )));
                            }
                            keep = false;
                        }
                    }
                }
                if ui.button(tr("Cancel")).clicked() {
                    keep = false;
                }
            });
        });
        if modal.should_close() {
            keep = false;
        }
        if keep {
            self.ws.org.password = Some(d);
        }
    }

    /// Folder settings, after Eagle's auto-tag dialog: the folder's name and
    /// the tags added to items put into it. Saving a changed list also adds
    /// the folder's tags to the items already in it or in its subfolders.
    fn auto_tag_dialog(&mut self, ctx: &egui::Context, lib: &Library) {
        let Some(mut d) = self.ws.org.auto_tag.take() else {
            return;
        };
        let Some(folder) = logic::find_folder(&lib.metadata.folders, &d.id) else {
            return;
        };
        let inherited: Vec<String> =
            falcon_library::autotag::folder_auto_tags(&lib.metadata.folders, &d.id)
                .into_iter()
                .filter(|t| !folder.tags.contains(t))
                .collect();
        let mut keep = true;
        let modal = egui::Modal::new(egui::Id::unique("folder-settings")).show(ctx, |ui| {
            ui.set_width(360.0);
            ui.label(RichText::new(tr("Folder Settings")).size(15.0));
            ui.add_space(6.0);
            ui.label(RichText::new(tr("Name")).size(12.0).color(t::p().text_muted));
            let name = ui.add(TextEdit::singleline(&mut d.name).char_limit(1024).desired_width(f32::INFINITY));
            let save_key = |ui: &Ui| ui.input(|i| i.modifiers.command && i.key_pressed(Key::Enter));
            let mut save = name.has_focus() && save_key(ui);
            ui.add_space(8.0);
            ui.label(RichText::new(tr("Tags added to items put in this folder")).size(12.0).color(t::p().text_muted));
            let mut remove = None;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                for (n, tag) in d.tags.iter().enumerate() {
                    if chip(ui, tag, true).clicked() {
                        remove = Some(n);
                    }
                }
            });
            if let Some(n) = remove {
                d.tags.remove(n);
            }
            let field = ui.add(TextEdit::singleline(&mut d.typed).hint_text(tr("Add a tag (Return or comma)")).desired_width(f32::INFINITY));
            if field.has_focus() && save_key(ui) {
                save = true;
            }
            if d.typed.contains(',') || (field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))) {
                organize::add_typed_tags(&mut d.tags, &d.typed);
                d.typed.clear();
                if !save {
                    field.request_focus();
                }
            }
            if !inherited.is_empty() {
                ui.add_space(4.0);
                ui.label(RichText::new(trf("Also added from the folders above: {tags}", &[("tags", &inherited.join(", "))])).size(11.0).color(t::p().text_muted));
            }
            ui.add_space(4.0);
            ui.label(RichText::new(tr("Saving a changed list adds these tags to the items already in the folder and its subfolders. Tags you remove stay on those items.")).size(11.0).color(t::p().text_muted));
            ui.add_space(8.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(tr("Save")).clicked() || save {
                    organize::add_typed_tags(&mut d.tags, &d.typed);
                    let name = if d.name.trim().is_empty() { folder.name.clone() } else { d.name.clone() };
                    if name != folder.name || d.tags != folder.tags {
                        self.ws.actions.push(org(OrgAction::FolderSettings(d.id.clone(), name, d.tags.clone())));
                    }
                    keep = false;
                }
                if ui.button(tr("Cancel")).clicked() {
                    keep = false;
                }
            });
        });
        if modal.should_close() {
            keep = false;
        }
        if keep {
            self.ws.org.auto_tag = Some(d);
        }
    }

    fn filter_name_dialog(&mut self, ctx: &egui::Context, lib: &Library) {
        let Some((index, mut name)) = self.ws.org.filter_name.take() else {
            return;
        };
        let mut keep = true;
        let modal = egui::Modal::new(egui::Id::unique("filter-name")).show(ctx, |ui| {
            ui.set_width(300.0);
            ui.label(
                RichText::new(if index.is_some() {
                    tr("Rename Saved Filter")
                } else {
                    tr("Save This Filter")
                })
                .size(15.0),
            );
            ui.add_space(6.0);
            let te = ui.add(
                TextEdit::singleline(&mut name)
                    .hint_text(tr("Name"))
                    .desired_width(f32::INFINITY),
            );
            let enter = te.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            ui.add_space(8.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let ok = !name.trim().is_empty();
                if (ui.add_enabled(ok, egui::Button::new(tr("Save"))).clicked() || (enter && ok))
                    && keep
                {
                    let n = name.trim().to_string();
                    self.ws.actions.push(org(match index {
                        Some(i) => OrgAction::RenameFilter(i, n),
                        None => {
                            let keyword = Some(self.ws.query.trim()).filter(|q| !q.is_empty());
                            let mut rule =
                                SavedFilter::rule_from_filter(&self.ws.filter, keyword, |id| {
                                    logic::find_folder(&lib.metadata.folders, id)
                                        .map(|f| f.name.clone())
                                });
                            self.ws.ai.rules.write_to(&mut rule);
                            OrgAction::SaveFilter(n, rule)
                        }
                    }));
                    keep = false;
                }
                if ui.button(tr("Cancel")).clicked() {
                    keep = false;
                }
            });
        });
        if modal.should_close() {
            keep = false;
        }
        if keep {
            self.ws.org.filter_name = Some((index, name));
        }
    }
}

// ---------------------------------------------------------------------------
// Applying changes

impl App {
    pub(crate) fn apply_organize(
        &mut self,
        lib: &mut Library,
        a: OrgAction,
    ) -> falcon_library::Result<()> {
        match a {
            OrgAction::FolderOrder(id, v) => lib.set_folder_order(&id, v.map(|x| x.0), v.is_none_or(|x| x.1)),
            OrgAction::SmartOrder(id, v) => lib.set_smart_folder_order(&id, v.map(|x| x.0), v.is_none_or(|x| x.1)),
            OrgAction::FolderIcon(id, icon, color) => lib.set_folder_icon(&id, icon.as_deref(), color.as_deref()),
            OrgAction::SmartIcon(id, icon, color) => lib.set_smart_folder_icon(&id, icon.as_deref(), color.as_deref()),
            OrgAction::ReorderFolder(id, parent, index) => lib.reorder_folder(&id, parent.as_deref(), index),
            OrgAction::MoveSmart(id, parent, index) => lib.move_smart_folder(&id, parent.as_deref(), index),
            OrgAction::FolderPassword(id, pw) => lib.set_folder_password(&id, pw.as_ref().map(|(p, h)| (p.as_str(), h.as_str()))),
            OrgAction::CreateSmart { parent, name, conditions, icon, color } => {
                let id = lib.create_smart_folder_in(parent.as_deref(), &name, conditions)?;
                if icon.is_some() || color.is_some() {
                    lib.set_smart_folder_icon(&id, icon.as_deref(), color.as_deref())?;
                }
                if let Some(p) = parent {
                    self.ws.collapsed.remove(&p);
                }
                self.ws.scope = Scope::Smart(id);
                self.ws.selected.clear();
                Ok(())
            }
            OrgAction::CreateGroup(tags) => {
                let name = organize::fresh_name(tr("tag_group::Untitled"), lib.metadata.tags_groups.iter().map(|g| g.name.as_str()));
                let id = lib.create_tag_group(&name, &[], None)?;
                if !tags.is_empty() {
                    // Filed tags move out of any other group, as a drag does.
                    lib.add_tags_to_group(&id, &tags)?;
                }
                if std::mem::take(&mut self.ws.org.rename_new_group) {
                    // As Eagle's New Group: the page opens the new group,
                    // with its name ready to type.
                    self.ws.org.tag_view = crate::tag_view::TagView::Group(id.clone());
                    self.ws.org.tag_sel.clear();
                    self.ws.org.group_rename = Some((id, name));
                }
                Ok(())
            }
            OrgAction::RenameGroup(id, name) => lib.rename_tag_group(&id, &name),
            OrgAction::GroupColor(id, color) => lib.set_tag_group_color(&id, color.as_deref()),
            OrgAction::DeleteGroup(id) => lib.delete_tag_group(&id, false),
            OrgAction::AddToGroup(id, tags) => lib.add_tags_to_group(&id, &tags),
            OrgAction::AddToGroupToo(id, tags) => lib.add_tags_to_group_too(&id, &tags),
            OrgAction::RemoveFromGroup(id, tags) => lib.remove_tags_from_group(&id, &tags),
            OrgAction::SaveFilter(name, rule) => lib.create_saved_filter(&name, rule).map(|_| {
                if self.ws.ai.picture_not_saved() {
                    self.flash(trf("Saved “{name}”, without the picture: only a search by an item in this library can be saved", &[("name", &name)]));
                } else {
                    self.flash(trf("Saved “{name}”", &[("name", &name)]));
                }
            }),
            OrgAction::RenameFilter(i, name) => lib.rename_saved_filter(i, &name),
            OrgAction::DeleteFilter(i) => lib.delete_saved_filter(i),
            OrgAction::MoveFilter(i, to) => lib.reorder_saved_filter(i, to),
            OrgAction::MoveManual(folder, ids, before) => lib.move_items_manually(&folder, &ids, before.as_deref()),
            OrgAction::CreateSmartGroup(parent) => {
                // Eagle names it "Untitled" in the UI language, opens it and starts a rename.
                let id = lib.create_smart_folder_group(parent.as_deref(), tr("Untitled"))?;
                if let Some(p) = parent {
                    self.ws.collapsed.remove(&p);
                }
                self.ws.org.smart_rename = Some((id.clone(), tr("Untitled").into()));
                self.ws.scope = Scope::Smart(id);
                self.ws.selected.clear();
                Ok(())
            }
            OrgAction::RenameSmart(id, name) => lib.rename_smart_folder(&id, &name),
            OrgAction::SortFolders(parent, sort) => lib.sort_subfolders(parent.as_deref(), sort),
            OrgAction::MoveGroup(id, index) => lib.reorder_tag_group(&id, index),
            OrgAction::GroupDescription(id, text) => lib.set_tag_group_description(&id, &text),
            OrgAction::FolderSettings(id, name, tags) => {
                if logic::find_folder(&lib.metadata.folders, &id).is_some_and(|f| f.name != name) {
                    lib.rename_folder(&id, &name)?;
                }
                let n = lib.set_folder_auto_tags(&id, &tags)?;
                if n > 0 {
                    self.flash(tr_n(n, "Added the folder's tags to {n} item", "Added the folder's tags to {n} items"));
                }
                Ok(())
            }
        }
    }
}
