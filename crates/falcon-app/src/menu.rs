//! The menu bar: what each command needs to act, the menus themselves
//! (a tree of [`Entry`]), and the menu built from them: AppKit's on macOS,
//! drawn in the window elsewhere.
//!
//! A key press and a menu click both go through `App::run_command`, which
//! asks [`enabled`] first, so a command does the same thing (or nothing)
//! however it was given. The menu items show the live chords from the
//! shortcut table, but keys stay with egui: each menu has a delegate that
//! tells AppKit it has no key equivalents, so a key press never fires an
//! item and egui (text fields included) gets it as before. Should AppKit
//! fire an item from a key anyway, the app hands the key back to egui
//! instead of running the item (see `Click::by_key`).

use eframe::egui::{Key, KeyboardShortcut, Modifiers};

use crate::colorspace::ColorSpace;
use crate::logic::Layout;
use crate::search_state::FilterKind;
use crate::shortcuts::{Command, Page, Scroll, Shortcuts};

/// What kind of view is open.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ScopeKind {
    #[default]
    Other,
    Folder,
    Smart,
    Trash,
    Random,
}

/// The app's state as far as commands care. Built each frame by
/// `App::menu_state`.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct State {
    /// A library is open.
    pub library: bool,
    /// Preferences is open.
    pub modal: bool,
    /// A text field has keyboard focus.
    pub text: bool,
    pub viewer: bool,
    pub selected: usize,
    pub scope: ScopeKind,
    /// The sidebar page that is open, if one is.
    pub page: Option<Page>,
    pub back: bool,
    pub forward: bool,
    /// The open folder or smart folder has a parent.
    pub parent: bool,
    /// Folders, or smart folders, picked together in the sidebar.
    pub picked_folders: usize,
    pub picked_smart: usize,
    pub undo: bool,
    pub redo: bool,
    pub layout: Layout,
    pub sidebar: bool,
    pub inspector: bool,
    pub filter: bool,
    /// The layout panel's name, info and comment count switches.
    pub show_name: bool,
    pub show_info: bool,
    pub show_comments: bool,
    /// Show Subfolder Content is on.
    pub subfolders: bool,
    pub fullscreen: bool,
    /// Open libraries.
    pub libraries: usize,
    /// Some of the items acted on can be flipped or rotated; the one item
    /// acted on can be cropped.
    pub flippable: bool,
    /// The open folder or smart folder is sorted at random by its own setting.
    pub random_sorted: bool,
    /// The Space preference scrolls a page, which needs no selection.
    pub space_scrolls: bool,
    pub rotatable: bool,
    pub croppable: bool,
    /// Two or more of the items acted on are images falcon can combine.
    pub combinable: bool,
    /// The item acted on has a custom thumbnail.
    pub has_custom_thumb: bool,
    /// The book in `docs/` is on this machine.
    pub docs: bool,
    /// An app password is set, so falcon can be locked.
    pub lockable: bool,
    /// Tags have been copied (Copy Tags), so Paste Tags can act.
    pub tag_clipboard: bool,
    /// Presentation mode is on.
    pub presenting: bool,
    /// The main window floats above other apps' windows.
    pub on_top: bool,
    /// The grayscale preview is on.
    pub grayscale: bool,
    /// The image viewer's navigator shows when zoomed in.
    pub navigator: bool,
    /// The chosen Color Space.
    pub color_space: crate::colorspace::ColorSpace,
    /// A folder has been used for Add to Last Used Folder.
    pub last_folder: bool,
    /// The open folder has a password, and it is unlocked for now.
    pub folder_password: bool,
    pub folder_unlocked: bool,
}

impl State {
    /// A library is open and the grid shows (no viewer over it).
    fn grid(&self) -> bool {
        self.library && !self.viewer
    }
}

/// Whether `cmd` can act in state `s`.
/// Commands that still run behind a modal dialog: the window's own
/// (minimise, full screen, zoom, always on top), and the clipboard and undo
/// commands, which serve a focused text field in the dialog.
fn allowed_behind_modal(cmd: Command, s: &State) -> bool {
    use Command as C;
    match cmd {
        C::Minimize | C::FullScreen | C::WindowZoom | C::AlwaysOnTop => true,
        C::SelectAll | C::Copy | C::Paste | C::Cut | C::Undo | C::Redo => s.text,
        _ => false,
    }
}

pub fn enabled(cmd: Command, s: &State) -> bool {
    use Command as C;
    if s.modal && !allowed_behind_modal(cmd, s) {
        return false;
    }
    let grid = s.grid();
    let any = s.library && s.selected > 0;
    match cmd {
        C::Viewer => s.library && (s.viewer || s.selected > 0 || s.space_scrolls),
        // The clipboard commands and undo also serve a focused text field.
        C::SelectAll => s.text || s.library,
        C::Copy => s.text || (grid && s.selected > 0),
        C::Paste => s.text || grid,
        C::Cut => s.text,
        C::Undo => s.text || (s.library && s.undo),
        C::Redo => s.text || (s.library && s.redo),
        C::Trash => any,
        C::RemoveFromFolder | C::SetFolderCover => any && s.scope == ScopeKind::Folder,
        C::OpenDefault
        | C::OpenWithOther
        | C::OpenLink
        | C::RevealInFinder
        | C::RevealAlt
        | C::RefreshThumbnail
        | C::Duplicate
        | C::DuplicateAlt => any || (s.library && s.viewer),
        C::Rename => grid && s.selected > 0,
        C::Back => s.viewer || (s.library && s.back),
        C::Forward => grid && s.forward,
        C::Find
        | C::ToggleFilter
        | C::SearchAll
        | C::FilterSidebar
        | C::ResetFilter
        | C::OpenFilter(_)
        | C::OpenModifiedFilter
        | C::VisualMatch
        | C::AddFilterMenu
        | C::QuickSwitch
        | C::QuickSwitchKey
        | C::NewFolder
        | C::NewSmartFolder => grid,
        C::NewSubfolder => grid && s.scope == ScopeKind::Folder,
        C::NewTextFile | C::NewMenu => s.library,
        // The panels can be toggled anywhere, the viewer included.
        C::ToggleSidebar | C::ToggleInspector | C::ToggleAll => true,
        // In the viewer they zoom the image, else the grid.
        C::ZoomIn | C::ZoomOut => s.library,
        C::ZoomActual | C::ZoomFit => s.library && s.viewer,
        C::FolderSettings => grid && s.scope == ScopeKind::Folder,
        C::ExportComputer | C::ExportPack | C::ExportFormat => any,
        C::CopyPath
        | C::CopyFolderPath
        | C::CopyName
        | C::CopyEagleLink
        | C::CopySourceUrl
        | C::CopyThumbnail
        | C::CopyBase64 => any,
        // The selection, or else every item shown.
        C::ExportCsv => s.library,
        C::LayoutGrid | C::LayoutJustified | C::LayoutWaterfall | C::LayoutList => grid,
        // As in Eagle, not while several folders are picked.
        C::FolderUp | C::FolderDown | C::FolderTop | C::FolderBottom => {
            grid && matches!(s.scope, ScopeKind::Folder | ScopeKind::Smart)
                && s.picked_folders < 2
                && s.picked_smart < 2
        }
        C::MoveFolder => grid && (s.scope == ScopeKind::Folder || s.picked_folders > 0),
        C::MergeLibrary | C::EmptyCacheReload | C::ImportPack | C::ImportInboard => s.library,
        C::LockApp => s.lockable,
        C::NewLibrary
        | C::LoadLibrary
        | C::ClearLibraryHistory
        | C::SwitchLibrary
        | C::CollectWindow
        | C::NotificationCenter
        | C::Preferences
        | C::CloseWindow
        | C::Minimize
        | C::FullScreen
        | C::WindowZoom => true,
        C::NextLibrary | C::PreviousLibrary => s.libraries > 1,
        C::Page(_) | C::Import | C::ImportFolders | C::ImportLinks | C::FindDuplicates => s.library,
        C::Scroll(_) | C::SelectFirst | C::SelectLast | C::ToggleFolders => grid,
        C::ParentFolder => grid && s.parent,
        C::Reshuffle => grid && (s.scope == ScopeKind::Random || s.random_sorted),
        C::Rate(_) => any || (s.library && s.viewer),
        C::AddTags | C::TagPanel | C::CopyTags | C::ClearTags => any,
        C::PasteTags => any && s.tag_clipboard,
        C::CustomThumbnail | C::ClipboardThumbnail => s.library && (s.viewer || s.selected == 1),
        C::ResetThumbnail => s.library && (s.viewer || s.selected == 1) && s.has_custom_thumb,
        C::AddToLastFolder => (any || (s.library && s.viewer)) && s.last_folder,
        C::AddToFolders | C::AddToFolder | C::FolderPanel => any || (s.library && s.viewer),
        // Eagle hides the Actions button on the All Tags page.
        C::ActionsPanel => s.library && s.page != Some(Page::AllTags),
        C::FolderPasswordNew => grid && s.scope == ScopeKind::Folder && !s.folder_password,
        C::FolderPasswordChange | C::FolderPasswordRemove => {
            grid && s.scope == ScopeKind::Folder && s.folder_password
        }
        C::LockFolder => {
            grid && s.scope == ScopeKind::Folder && s.folder_password && s.folder_unlocked
        }
        C::FlipHorizontal => s.library && s.flippable,
        C::RotateLeft => s.library && s.rotatable,
        C::Crop => s.library && s.croppable,
        C::CombineImages => s.library && s.combinable,
        C::Documentation => s.docs,
        C::ShowTips | C::ErrorLogs | C::About | C::DebugReport | C::ColorSpace(_) => true,
        C::ToggleName | C::ToggleInfo | C::ToggleComments | C::ToggleSubfolders => s.library,
        C::AlwaysOnTop => true,
        C::Grayscale | C::Navigator => s.library,
        C::OpenNewWindow => s.library && (s.viewer || s.selected > 0),
        C::Presentation => s.library && (s.viewer || s.selected > 0 || s.presenting),
        C::Player(_) => false,
        // The menu bar icon and the global keys: a capture needs a
        // library to go into.
        C::ShowFalcon | C::ShowSearch => true,
        C::Capture(_) => s.library,
    }
}

/// An action of the open library, as the Actions menu lists it.
#[derive(Clone, PartialEq, Debug)]
pub struct ActionEntry {
    pub id: String,
    pub name: String,
    pub chord: Option<KeyboardShortcut>,
    /// Falcon can run it (it was not written by another program).
    pub runnable: bool,
}

/// Whether an action can run now: on the selection (or the item in the
/// viewer), outside the Trash.
pub fn action_enabled(a: &ActionEntry, s: &State) -> bool {
    a.runnable && !s.modal && s.library && s.selected > 0 && s.scope != ScopeKind::Trash
}

/// What puts a checkmark on an item.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Check {
    None,
    Layout(Layout),
    Page(Page),
    Sidebar,
    Inspector,
    Filter,
    Viewer,
    FullScreen,
    Name,
    Info,
    Comments,
    Subfolders,
    Presentation,
    AlwaysOnTop,
    Grayscale,
    Navigator,
    ColorSpace(crate::colorspace::ColorSpace),
}

impl Check {
    pub fn on(self, s: &State) -> bool {
        match self {
            Check::None => false,
            Check::Layout(l) => s.library && s.layout == l,
            Check::Page(p) => s.library && s.page == Some(p),
            Check::Sidebar => s.sidebar,
            Check::Inspector => s.inspector,
            Check::Filter => s.filter,
            Check::Viewer => s.viewer,
            Check::FullScreen => s.fullscreen,
            Check::Name => s.show_name,
            Check::Info => s.show_info,
            Check::Comments => s.show_comments,
            Check::Subfolders => s.subfolders,
            Check::Presentation => s.presenting,
            Check::AlwaysOnTop => s.on_top,
            Check::Grayscale => s.grayscale,
            Check::Navigator => s.navigator,
            Check::ColorSpace(c) => s.color_space == c,
        }
    }
}

/// One menu item.
#[derive(Clone, Copy, Debug)]
pub struct Item {
    pub label: &'static str,
    pub cmd: Command,
    pub check: Check,
}

/// An entry of a menu.
pub enum Entry {
    Item(Item),
    Sub(&'static str, &'static [Entry]),
    Separator,
}

const fn item(label: &'static str, cmd: Command) -> Entry {
    Entry::Item(Item {
        label,
        cmd,
        check: Check::None,
    })
}

const fn checked(label: &'static str, cmd: Command, check: Check) -> Entry {
    Entry::Item(Item { label, cmd, check })
}

const SEP: Entry = Entry::Separator;

/// Replaces winit's stock About item, first in the application menu.
pub static ABOUT: &[Entry] = &[item("About Falcon", Command::About)];

/// Added to the application menu, after About.
pub static APP: &[Entry] = &[
    item("Preferences…", Command::Preferences),
    Entry::Sub(
        "Color Space",
        &[
            checked(
                "sRGB",
                Command::ColorSpace(ColorSpace::Srgb),
                Check::ColorSpace(ColorSpace::Srgb),
            ),
            checked(
                "Display P3",
                Command::ColorSpace(ColorSpace::DisplayP3),
                Check::ColorSpace(ColorSpace::DisplayP3),
            ),
            checked(
                "Unmanaged",
                Command::ColorSpace(ColorSpace::Unmanaged),
                Check::ColorSpace(ColorSpace::Unmanaged),
            ),
        ],
    ),
    item("Lock Falcon", Command::LockApp),
];

/// The menus after the application menu, after Eagle's, with only what
/// falcon can do. Eagle's Actions menu, which lists the library's
/// actions, goes before Window while there are any (`ActionEntry`).
pub static MENUS: &[(&str, &[Entry])] = &[
    (
        "File",
        &[
            item("New…", Command::NewMenu),
            SEP,
            item("New Folder", Command::NewFolder),
            item("New Subfolder", Command::NewSubfolder),
            item("New Smart Folder…", Command::NewSmartFolder),
            item("New Text File", Command::NewTextFile),
            SEP,
            item("Import Folders…", Command::ImportFolders),
            item("Import Links…", Command::ImportLinks),
            item("Import Files…", Command::Import),
            Entry::Sub(
                "Import",
                &[
                    item("Eagle Package…", Command::ImportPack),
                    item("Inboard Backup…", Command::ImportInboard),
                ],
            ),
            Entry::Sub(
                "Export",
                &[
                    item("To Computer…", Command::ExportComputer),
                    item("As .eaglepack…", Command::ExportPack),
                    item("In Another Format…", Command::ExportFormat),
                    item("To CSV…", Command::ExportCsv),
                ],
            ),
            SEP,
            item("Close Window", Command::CloseWindow),
        ],
    ),
    (
        "Library",
        &[
            item("New Library…", Command::NewLibrary),
            item("Open Library…", Command::SwitchLibrary),
            item("Merge Library…", Command::MergeLibrary),
            SEP,
            item("Clear Library History…", Command::ClearLibraryHistory),
            item("Empty Cache and Reload…", Command::EmptyCacheReload),
        ],
    ),
    (
        "Edit",
        &[
            item("Undo", Command::Undo),
            item("Redo", Command::Redo),
            SEP,
            item("Cut", Command::Cut),
            item("Copy", Command::Copy),
            item("Paste", Command::Paste),
            item("Select All", Command::SelectAll),
            SEP,
            item("Rename", Command::Rename),
            item("Duplicate", Command::Duplicate),
            Entry::Sub(
                "Copy Details",
                &[
                    item("File Paths", Command::CopyPath),
                    item("Folder Paths", Command::CopyFolderPath),
                    item("Names", Command::CopyName),
                    item("Eagle Links", Command::CopyEagleLink),
                    item("Source URLs", Command::CopySourceUrl),
                    item("Thumbnail", Command::CopyThumbnail),
                    item("Base64", Command::CopyBase64),
                ],
            ),
            item("Refresh Thumbnail", Command::RefreshThumbnail),
            Entry::Sub(
                "Custom Thumbnail",
                &[
                    item("From a File…", Command::CustomThumbnail),
                    item("From the Clipboard", Command::ClipboardThumbnail),
                    item("Reset", Command::ResetThumbnail),
                ],
            ),
            SEP,
            Entry::Sub(
                "Move Folder",
                &[
                    item("Up", Command::FolderUp),
                    item("Down", Command::FolderDown),
                    SEP,
                    item("To the Top", Command::FolderTop),
                    item("To the Bottom", Command::FolderBottom),
                ],
            ),
            Entry::Sub(
                "Edit Image",
                &[
                    item("Flip Horizontally", Command::FlipHorizontal),
                    item("Rotate Left", Command::RotateLeft),
                    item("Crop…", Command::Crop),
                    item("Combine Images…", Command::CombineImages),
                ],
            ),
            item("Folder Settings…", Command::FolderSettings),
            item("Set as Folder Cover", Command::SetFolderCover),
            Entry::Sub(
                "Folder Password",
                &[
                    item("Create…", Command::FolderPasswordNew),
                    item("Change…", Command::FolderPasswordChange),
                    item("Remove…", Command::FolderPasswordRemove),
                    SEP,
                    item("Lock Now", Command::LockFolder),
                ],
            ),
            item("Move Folder…", Command::MoveFolder),
            SEP,
            item("Remove from Folder", Command::RemoveFromFolder),
            item("Move to Trash", Command::Trash),
        ],
    ),
    (
        "Find",
        &[
            item("Search", Command::Find),
            item("Search All", Command::SearchAll),
            item("Filter Sidebar", Command::FilterSidebar),
            item("Go to Folder…", Command::QuickSwitch),
            item("Add to Folders…", Command::AddToFolders),
            SEP,
            checked("Filter Bar", Command::ToggleFilter, Check::Filter),
            item("Clear Filter", Command::ResetFilter),
            Entry::Sub(
                "Open Filter",
                &[
                    item("Color", Command::OpenFilter(FilterKind::Color)),
                    item("Tags", Command::OpenFilter(FilterKind::Tags)),
                    item("Folders", Command::OpenFilter(FilterKind::Folders)),
                    item("Shape", Command::OpenFilter(FilterKind::Shape)),
                    item("Rating", Command::OpenFilter(FilterKind::Rating)),
                    item("Type", Command::OpenFilter(FilterKind::Types)),
                    item("Date", Command::OpenFilter(FilterKind::Date)),
                    item("Date Modified", Command::OpenModifiedFilter),
                    item("Dimensions", Command::OpenFilter(FilterKind::Dimensions)),
                    item("Size", Command::OpenFilter(FilterKind::Size)),
                    item("Duration", Command::OpenFilter(FilterKind::Duration)),
                    item("Comment", Command::OpenFilter(FilterKind::Comment)),
                    item("Notes", Command::OpenFilter(FilterKind::Note)),
                    item("URL", Command::OpenFilter(FilterKind::Url)),
                    item("Font", Command::OpenFilter(FilterKind::Font)),
                    item("BPM", Command::OpenFilter(FilterKind::Bpm)),
                    item("Camera", Command::OpenFilter(FilterKind::Camera)),
                    SEP,
                    item("More Filters", Command::AddFilterMenu),
                ],
            ),
            SEP,
            item("Find Duplicates", Command::FindDuplicates),
        ],
    ),
    (
        "Organize",
        &[
            item("Add Tags…", Command::AddTags),
            item("Add to Last Used Folder", Command::AddToLastFolder),
            SEP,
            item("No Rating", Command::Rate(0)),
            item("1 Star", Command::Rate(1)),
            item("2 Stars", Command::Rate(2)),
            item("3 Stars", Command::Rate(3)),
            item("4 Stars", Command::Rate(4)),
            item("5 Stars", Command::Rate(5)),
            SEP,
            item("Copy Tags", Command::CopyTags),
            item("Paste Tags", Command::PasteTags),
            item("Clear Tags", Command::ClearTags),
        ],
    ),
    (
        "View",
        &[
            checked("Always on Top", Command::AlwaysOnTop, Check::AlwaysOnTop),
            SEP,
            checked(
                "All Items",
                Command::Page(Page::All),
                Check::Page(Page::All),
            ),
            checked(
                "Uncategorized",
                Command::Page(Page::Uncategorized),
                Check::Page(Page::Uncategorized),
            ),
            checked(
                "Untagged",
                Command::Page(Page::Untagged),
                Check::Page(Page::Untagged),
            ),
            checked(
                "Recently Used",
                Command::Page(Page::Recent),
                Check::Page(Page::Recent),
            ),
            checked(
                "Random",
                Command::Page(Page::Random),
                Check::Page(Page::Random),
            ),
            checked(
                "All Tags",
                Command::Page(Page::AllTags),
                Check::Page(Page::AllTags),
            ),
            checked(
                "Trash",
                Command::Page(Page::Trash),
                Check::Page(Page::Trash),
            ),
            SEP,
            checked(
                "Waterfall",
                Command::LayoutWaterfall,
                Check::Layout(Layout::Waterfall),
            ),
            checked(
                "Justified",
                Command::LayoutJustified,
                Check::Layout(Layout::Justified),
            ),
            checked("Grid", Command::LayoutGrid, Check::Layout(Layout::Grid)),
            checked("List", Command::LayoutList, Check::Layout(Layout::List)),
            SEP,
            checked("Show Name", Command::ToggleName, Check::Name),
            checked("Show Item Info", Command::ToggleInfo, Check::Info),
            checked(
                "Show Comment Count",
                Command::ToggleComments,
                Check::Comments,
            ),
            checked(
                "Show Subfolder Content",
                Command::ToggleSubfolders,
                Check::Subfolders,
            ),
            SEP,
            item("Scroll to Top", Command::Scroll(Scroll::Top)),
            item("Scroll to Bottom", Command::Scroll(Scroll::Bottom)),
            item("Page Up", Command::Scroll(Scroll::PageUp)),
            item("Page Down", Command::Scroll(Scroll::PageDown)),
            item("First Item", Command::SelectFirst),
            item("Last Item", Command::SelectLast),
            SEP,
            item("Zoom In", Command::ZoomIn),
            item("Zoom Out", Command::ZoomOut),
            item("Actual Size", Command::ZoomActual),
            item("Zoom to Fit", Command::ZoomFit),
            checked("Grayscale", Command::Grayscale, Check::Grayscale),
            checked("Navigator", Command::Navigator, Check::Navigator),
            SEP,
            checked("Viewer", Command::Viewer, Check::Viewer),
            item("Open in New Window", Command::OpenNewWindow),
            item("Open With Default App", Command::OpenDefault),
            item("Open With Another App…", Command::OpenWithOther),
            item("Reveal in Finder", Command::RevealInFinder),
            item("Open Link in Browser", Command::OpenLink),
            SEP,
            checked("Sidebar", Command::ToggleSidebar, Check::Sidebar),
            checked("Inspector", Command::ToggleInspector, Check::Inspector),
            item("Show or Hide Both Panels", Command::ToggleAll),
            checked(
                "Presentation Mode",
                Command::Presentation,
                Check::Presentation,
            ),
            SEP,
            item("Back", Command::Back),
            item("Forward", Command::Forward),
            item("Parent Folder", Command::ParentFolder),
            item("Shuffle Again", Command::Reshuffle),
            item("Expand or Collapse All Folders", Command::ToggleFolders),
        ],
    ),
    (
        "Window",
        &[
            item("Minimize", Command::Minimize),
            item("Zoom", Command::WindowZoom),
            checked("Full Screen", Command::FullScreen, Check::FullScreen),
            SEP,
            item("Collect Window", Command::CollectWindow),
            item("Notification Center", Command::NotificationCenter),
            item("Next Library", Command::NextLibrary),
            item("Previous Library", Command::PreviousLibrary),
            SEP,
            item("Close Window", Command::CloseWindow),
        ],
    ),
    (
        "Help",
        &[
            item("Falcon Documentation", Command::Documentation),
            item("Show Tips", Command::ShowTips),
            SEP,
            item("Error Logs", Command::ErrorLogs),
            SEP,
            item("Export Debug Report…", Command::DebugReport),
        ],
    ),
];

/// Every item, About first, in menu order. An item's
/// index here (found by address, which is why the menus are statics)
/// gives its tag in the AppKit menu.
pub fn items() -> &'static [&'static Item] {
    fn walk(entries: &'static [Entry], out: &mut Vec<&'static Item>) {
        for e in entries {
            match e {
                Entry::Item(i) => out.push(i),
                Entry::Sub(_, sub) => walk(sub, out),
                Entry::Separator => {}
            }
        }
    }
    static ITEMS: std::sync::OnceLock<Vec<&'static Item>> = std::sync::OnceLock::new();
    ITEMS.get_or_init(|| {
        let mut out = Vec::new();
        walk(ABOUT, &mut out);
        walk(APP, &mut out);
        for (_, entries) in MENUS {
            walk(entries, &mut out);
        }
        out
    })
}

/// The chord an item shows: the live binding, or the fixed keys of the
/// commands egui handles itself.
pub fn chord(cmd: Command, keys: &Shortcuts) -> Option<KeyboardShortcut> {
    let cmd_shift = Modifiers {
        shift: true,
        ..Modifiers::COMMAND
    };
    match cmd {
        Command::Undo => Some(KeyboardShortcut::new(Modifiers::COMMAND, Key::Z)),
        Command::Redo => Some(KeyboardShortcut::new(cmd_shift, Key::Z)),
        Command::Cut => Some(KeyboardShortcut::new(Modifiers::COMMAND, Key::X)),
        _ => keys.binding(cmd),
    }
}

/// A chord as an `NSMenuItem` key equivalent: the key's character
/// (lowercase for letters, AppKit's function-key characters for arrows
/// and the like) and the modifier keys.
#[derive(Clone, PartialEq, Debug)]
pub struct KeyEquivalent {
    pub key: String,
    pub command: bool,
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
}

/// The key equivalent for `c`, or `None` for a key a menu can't show.
pub fn key_equivalent(c: &KeyboardShortcut) -> Option<KeyEquivalent> {
    let name = c.logical_key.name();
    let key: String = match c.logical_key {
        Key::Enter => "\r".into(),
        Key::Tab => "\t".into(),
        Key::Space => " ".into(),
        Key::Backspace => "\u{8}".into(),
        Key::Delete => "\u{7f}".into(),
        Key::Escape => "\u{1b}".into(),
        Key::ArrowUp => "\u{f700}".into(),
        Key::ArrowDown => "\u{f701}".into(),
        Key::ArrowLeft => "\u{f702}".into(),
        Key::ArrowRight => "\u{f703}".into(),
        Key::Home => "\u{f729}".into(),
        Key::End => "\u{f72b}".into(),
        Key::PageUp => "\u{f72c}".into(),
        Key::PageDown => "\u{f72d}".into(),
        Key::Equals => "=".into(),
        Key::Plus => "+".into(),
        Key::Minus => "-".into(),
        Key::OpenBracket => "[".into(),
        Key::CloseBracket => "]".into(),
        Key::OpenCurlyBracket => "{".into(),
        Key::CloseCurlyBracket => "}".into(),
        Key::Comma => ",".into(),
        Key::Period => ".".into(),
        Key::Slash => "/".into(),
        Key::Backslash => "\\".into(),
        Key::Semicolon => ";".into(),
        Key::Quote => "'".into(),
        Key::Backtick => "`".into(),
        // F1 is U+F704, and so on.
        _ if name.len() > 1
            && name.starts_with('F')
            && name[1..]
                .parse::<u32>()
                .is_ok_and(|n| (1..=35).contains(&n)) =>
        {
            char::from_u32(0xf703 + name[1..].parse::<u32>().ok()?)?.to_string()
        }
        // Letters and digits.
        _ if name.len() == 1 && name.chars().all(|ch| ch.is_ascii_alphanumeric()) => {
            name.to_ascii_lowercase()
        }
        _ => return None,
    };
    let m = c.modifiers;
    Some(KeyEquivalent {
        key,
        command: m.command || m.mac_cmd,
        shift: m.shift,
        alt: m.alt,
        ctrl: m.ctrl,
    })
}

/// An action chosen in the Actions menu, by id; `by_key` as for [`Click`].
#[derive(Clone, PartialEq, Debug)]
pub struct ActionClick {
    pub id: String,
    pub by_key: bool,
}

/// A menu item chosen. `by_key` means AppKit matched a key press to the
/// item despite the delegate; the key then goes back to egui.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Click {
    pub cmd: Command,
    pub by_key: bool,
}

/// The menu bar as last built and refreshed.
#[derive(Default)]
pub struct Bar {
    /// The bindings, language and actions the menus were last built with.
    built: Option<(Shortcuts, crate::locale::Lang, Vec<ActionEntry>)>,
    state: Option<State>,
}

impl Bar {
    /// Builds the menus on the first call and again when the bindings
    /// or the language change, and hands the state to the items' validation when it
    /// changes. Call on the main thread.
    pub fn sync(
        &mut self,
        ctx: &eframe::egui::Context,
        keys: &Shortcuts,
        state: &State,
        actions: &[ActionEntry],
    ) {
        let lang = crate::locale::current();
        if self
            .built
            .as_ref()
            .is_none_or(|(k, l, a)| k != keys || *l != lang || a != actions)
        {
            mac::build(ctx, keys, actions);
            self.built = Some((keys.clone(), lang, actions.to_vec()));
        }
        if self.state.as_ref() != Some(state) {
            mac::set_state(state.clone());
            self.state = Some(state.clone());
        }
    }
}

/// The items chosen since the last call, oldest first.
pub fn take_clicks() -> Vec<Click> {
    mac::take_clicks()
}

/// The actions chosen in the Actions menu since the last call.
pub fn take_action_clicks() -> Vec<ActionClick> {
    mac::take_action_clicks()
}

/// Whether the app menu's Quit (⌘Q) was chosen since the last call. It
/// comes to the app instead of ending the process, so it can ask first.
pub fn take_quit_request() -> bool {
    mac::take_quit_request()
}

#[cfg(not(target_os = "macos"))]
mod mac {
    use std::cell::{Cell, RefCell};

    use eframe::egui::{self, containers::menu::MenuBar};

    use super::{
        ABOUT, APP, ActionClick, ActionEntry, Bar, Click, Entry, MENUS, State, action_enabled,
        chord, enabled,
    };
    use crate::locale::tr;
    use crate::shortcuts::Shortcuts;

    thread_local! {
        static CLICKS: RefCell<Vec<Click>> = const { RefCell::new(Vec::new()) };
        static ACTION_CLICKS: RefCell<Vec<ActionClick>> = const { RefCell::new(Vec::new()) };
        static QUIT: Cell<bool> = const { Cell::new(false) };
    }

    pub fn build(_ctx: &egui::Context, _keys: &Shortcuts, _actions: &[ActionEntry]) {}
    pub fn set_state(_state: State) {}
    pub fn take_clicks() -> Vec<Click> {
        CLICKS.take()
    }
    pub fn take_action_clicks() -> Vec<ActionClick> {
        ACTION_CLICKS.take()
    }
    pub fn take_quit_request() -> bool {
        QUIT.take()
    }

    fn button(
        ui: &mut egui::Ui,
        label: &str,
        on: bool,
        active: bool,
        chord: Option<egui::KeyboardShortcut>,
    ) -> bool {
        let text = chord
            .map(|c| crate::shortcuts::display(ui.ctx(), &c))
            .unwrap_or_default();
        let clicked = ui
            .add_enabled(
                active,
                egui::Button::new(label).selected(on).shortcut_text(text),
            )
            .clicked();
        if clicked {
            ui.close();
        }
        clicked
    }

    /// A menu's items, scrolling when the window is too short for them.
    fn entries(ui: &mut egui::Ui, list: &'static [Entry], keys: &Shortcuts, state: &State) {
        // As native menus do, the menu widens to its longest item rather than wrapping
        // it onto a second line, which the scroll area below would cut off.
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        let height = ui.ctx().content_rect().height() - 48.0;
        egui::ScrollArea::vertical()
            .max_height(height)
            .show(ui, |ui| rows(ui, list, keys, state));
    }

    fn rows(ui: &mut egui::Ui, list: &'static [Entry], keys: &Shortcuts, state: &State) {
        for e in list {
            match e {
                Entry::Item(i) => {
                    if button(
                        ui,
                        tr(i.label),
                        i.check.on(state),
                        enabled(i.cmd, state),
                        chord(i.cmd, keys),
                    ) {
                        CLICKS.with_borrow_mut(|c| {
                            c.push(Click {
                                cmd: i.cmd,
                                by_key: false,
                            })
                        });
                    }
                }
                Entry::Sub(title, sub) => {
                    ui.menu_button(tr(title), |ui| entries(ui, sub, keys, state));
                }
                Entry::Separator => {
                    ui.separator();
                }
            }
        }
    }

    impl Bar {
        /// The menus inside the window, where macOS has them on the screen's
        /// menu bar: the same tree, enabling and checkmarks, and the clicks
        /// reach the app the same way.
        pub fn show(&self, ui: &mut egui::Ui) {
            let (Some((keys, _, actions)), Some(state)) = (&self.built, &self.state) else {
                return;
            };
            let quit = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::Q);
            if ui.ctx().input_mut(|i| i.consume_shortcut(&quit)) {
                QUIT.set(true);
            }
            egui::Panel::top("menu_bar").show(ui, |ui| {
                MenuBar::new().ui(ui, |ui| {
                    ui.menu_button("Falcon", |ui| {
                        entries(ui, ABOUT, keys, state);
                        entries(ui, APP, keys, state);
                        ui.separator();
                        if button(ui, tr("Quit Falcon"), false, true, Some(quit)) {
                            QUIT.set(true);
                        }
                    });
                    for (title, list) in MENUS {
                        // As on macOS, Actions comes before Window while there are any.
                        if *title == "Window" && !actions.is_empty() {
                            ui.menu_button(tr("Actions"), |ui| {
                                for a in actions {
                                    if button(ui, &a.name, false, action_enabled(a, state), a.chord)
                                    {
                                        ACTION_CLICKS.with_borrow_mut(|c| {
                                            c.push(ActionClick {
                                                id: a.id.clone(),
                                                by_key: false,
                                            })
                                        });
                                    }
                                }
                            });
                        }
                        ui.menu_button(tr(title), |ui| entries(ui, list, keys, state));
                    }
                });
            });
        }
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use std::cell::RefCell;
    use std::ffi::c_void;
    use std::sync::{Mutex, OnceLock};

    use objc2::rc::Retained;
    use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
    use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
    use objc2_app_kit::{
        NSApplication, NSControlStateValueOff, NSControlStateValueOn, NSEvent,
        NSEventModifierFlags, NSEventType, NSMenu, NSMenuDelegate, NSMenuItem,
        NSMenuItemValidation,
    };
    use objc2_foundation::{NSString, NSUserDefaults};

    use super::{ActionClick, ActionEntry, Click, Entry, State, items, key_equivalent};
    use crate::locale::tr;
    use crate::shortcuts::Shortcuts;

    /// Item tags are this plus the item's index in `items()`.
    const TAG_BASE: isize = 1000;
    /// The separator falcon puts before Preferences in the app menu.
    const TAG_SEPARATOR: isize = 999;
    /// Falcon's Quit item, which replaces winit's (that one ends the process).
    const TAG_QUIT: isize = 998;
    /// Actions menu items are this plus the action's index.
    const TAG_ACTION: isize = 100_000;

    static CLICKS: Mutex<Vec<Click>> = Mutex::new(Vec::new());
    static ACTION_CLICKS: Mutex<Vec<ActionClick>> = Mutex::new(Vec::new());
    /// The actions the Actions menu was last built from.
    static ACTIONS: Mutex<Vec<ActionEntry>> = Mutex::new(Vec::new());
    static QUIT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    static STATE: Mutex<Option<State>> = Mutex::new(None);
    static REPAINT: OnceLock<eframe::egui::Context> = OnceLock::new();

    thread_local! {
        static TARGET: RefCell<Option<Retained<Target>>> = const { RefCell::new(None) };
    }

    define_class!(
        // SAFETY: NSObject has no subclassing requirements and Target has
        // no Drop.
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "FalconMenuTarget"]
        pub(super) struct Target;

        impl Target {
            #[unsafe(method(falconMenuItem:))]
            fn clicked(&self, item: &NSMenuItem) {
                clicked(self.mtm(), item);
            }

            #[unsafe(method(falconAction:))]
            fn action(&self, item: &NSMenuItem) {
                action_clicked(self.mtm(), item);
            }

            #[unsafe(method(falconQuit:))]
            fn quit(&self, _item: &NSMenuItem) {
                QUIT.store(true, std::sync::atomic::Ordering::Relaxed);
                if let Some(ctx) = REPAINT.get() {
                    ctx.request_repaint();
                }
            }

            /// NSMenuDelegate: no key equivalents, so key presses reach
            /// the window (and egui) instead of the menu.
            #[unsafe(method(menuHasKeyEquivalent:forEvent:target:action:))]
            fn has_key_equivalent(&self, _menu: &NSMenu, _event: &NSEvent, _target: *mut c_void, _action: *mut c_void) -> bool {
                false
            }
        }

        unsafe impl NSObjectProtocol for Target {}

        unsafe impl NSMenuDelegate for Target {}

        unsafe impl NSMenuItemValidation for Target {
            #[unsafe(method(validateMenuItem:))]
            fn validate_menu_item(&self, item: &NSMenuItem) -> bool {
                validate(item)
            }
        }
    );

    /// The model item behind a menu item, by its tag.
    fn model(item: &NSMenuItem) -> Option<&'static super::Item> {
        usize::try_from(item.tag() - TAG_BASE)
            .ok()
            .and_then(|i| items().get(i).copied())
    }

    fn clicked(mtm: MainThreadMarker, item: &NSMenuItem) {
        let Some(it) = model(item) else { return };
        let by_key = NSApplication::sharedApplication(mtm)
            .currentEvent()
            .is_some_and(|e| e.r#type() == NSEventType::KeyDown);
        CLICKS
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push(Click {
                cmd: it.cmd,
                by_key,
            });
        if let Some(ctx) = REPAINT.get() {
            ctx.request_repaint();
        }
    }

    fn action_of(item: &NSMenuItem) -> Option<ActionEntry> {
        let i = usize::try_from(item.tag() - TAG_ACTION).ok()?;
        ACTIONS
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(i)
            .cloned()
    }

    fn action_clicked(mtm: MainThreadMarker, item: &NSMenuItem) {
        let Some(a) = action_of(item) else { return };
        let by_key = NSApplication::sharedApplication(mtm)
            .currentEvent()
            .is_some_and(|e| e.r#type() == NSEventType::KeyDown);
        ACTION_CLICKS
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push(ActionClick { id: a.id, by_key });
        if let Some(ctx) = REPAINT.get() {
            ctx.request_repaint();
        }
    }

    /// Enables the item and sets its checkmark from the last state.
    fn validate(item: &NSMenuItem) -> bool {
        let state = STATE
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
            .unwrap_or_default();
        if item.tag() >= TAG_ACTION {
            return action_of(item).is_some_and(|a| super::action_enabled(&a, &state));
        }
        let Some(it) = model(item) else { return true };
        item.setState(if it.check.on(&state) {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        super::enabled(it.cmd, &state)
    }

    impl Target {
        fn new(mtm: MainThreadMarker) -> Retained<Self> {
            let this = Self::alloc(mtm).set_ivars(());
            unsafe { msg_send![super(this), init] }
        }
    }

    pub fn set_state(state: State) {
        *STATE.lock().unwrap_or_else(|p| p.into_inner()) = Some(state);
    }

    pub fn take_quit_request() -> bool {
        QUIT.swap(false, std::sync::atomic::Ordering::Relaxed)
    }

    pub fn take_action_clicks() -> Vec<ActionClick> {
        std::mem::take(&mut *ACTION_CLICKS.lock().unwrap_or_else(|p| p.into_inner()))
    }

    pub fn take_clicks() -> Vec<Click> {
        std::mem::take(&mut *CLICKS.lock().unwrap_or_else(|p| p.into_inner()))
    }

    /// Replaces every menu after the application menu (which winit made)
    /// and puts Preferences into it.
    pub fn build(ctx: &eframe::egui::Context, keys: &Shortcuts, actions: &[ActionEntry]) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let _ = REPAINT.set(ctx.clone());
        let target = TARGET.with(|t| {
            t.borrow_mut()
                .get_or_insert_with(|| Target::new(mtm))
                .clone()
        });
        // AppKit would add its own Enter Full Screen item next to ours.
        NSUserDefaults::standardUserDefaults()
            .setBool_forKey(false, &NSString::from_str("NSFullScreenMenuItemEverywhere"));
        let app = NSApplication::sharedApplication(mtm);
        let main = match app.mainMenu() {
            Some(m) => m,
            None => {
                let m = NSMenu::new(mtm);
                let app_item = NSMenuItem::new(mtm);
                app_item.setSubmenu(Some(&NSMenu::new(mtm)));
                m.addItem(&app_item);
                app.setMainMenu(Some(&m));
                m
            }
        };
        while main.numberOfItems() > 1 {
            main.removeItemAtIndex(main.numberOfItems() - 1);
        }
        let all = items();
        if let Some(app_menu) = main.itemAtIndex(0).and_then(|i| i.submenu()) {
            // winit's stock About is the untagged first item. It is
            // replaced on the first build; a later build finds our own
            // About there (tagged) and only rebuilds the tagged items.
            let stock_about = app_menu
                .itemAtIndex(0)
                .is_some_and(|it| it.tag() < TAG_SEPARATOR);
            for i in (0..app_menu.numberOfItems()).rev() {
                if app_menu
                    .itemAtIndex(i)
                    .is_some_and(|it| it.tag() >= TAG_QUIT || it.action() == Some(sel!(terminate:)))
                {
                    app_menu.removeItemAtIndex(i);
                }
            }
            if stock_about {
                app_menu.removeItemAtIndex(0);
            }
            let mut at = 0;
            for e in super::ABOUT {
                if let Entry::Item(it) = e {
                    app_menu.insertItem_atIndex(&menu_item(mtm, &target, keys, all, it), at);
                    at += 1;
                }
            }
            let sep = NSMenuItem::separatorItem(mtm);
            sep.setTag(TAG_SEPARATOR);
            app_menu.insertItem_atIndex(&sep, at);
            for e in super::APP {
                at += 1;
                match e {
                    Entry::Item(it) => {
                        app_menu.insertItem_atIndex(&menu_item(mtm, &target, keys, all, it), at)
                    }
                    Entry::Sub(t, sub) => {
                        let item = NSMenuItem::new(mtm);
                        item.setTitle(&NSString::from_str(tr(t)));
                        item.setSubmenu(Some(&submenu(mtm, &target, keys, all, t, sub)));
                        app_menu.insertItem_atIndex(&item, at);
                    }
                    Entry::Separator => {
                        app_menu.insertItem_atIndex(&NSMenuItem::separatorItem(mtm), at)
                    }
                }
            }
            // winit's Quit calls terminate:, which ends the process without
            // a question; this one asks the app (⌘Q fires it as well).
            let quit = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    NSMenuItem::alloc(mtm),
                    &NSString::from_str(crate::locale::tr_key("Quit Falcon")),
                    Some(sel!(falconQuit:)),
                    &NSString::from_str("q"),
                )
            };
            quit.setKeyEquivalentModifierMask(NSEventModifierFlags::Command);
            // SAFETY: `target` lives in TARGET for the rest of the process.
            unsafe { quit.setTarget(Some(&target)) };
            quit.setTag(TAG_QUIT);
            app_menu.addItem(&quit);
        }
        *ACTIONS.lock().unwrap_or_else(|p| p.into_inner()) = actions.to_vec();
        for (title, entries) in super::MENUS {
            // Eagle shows its Actions menu only while the library has actions.
            if *title == "Window" && !actions.is_empty() {
                let menu = actions_menu(mtm, &target, actions);
                let top = NSMenuItem::new(mtm);
                top.setTitle(&NSString::from_str(tr("Actions")));
                top.setSubmenu(Some(&menu));
                main.addItem(&top);
            }
            let menu = submenu(mtm, &target, keys, all, title, entries);
            let top = NSMenuItem::new(mtm);
            top.setTitle(&NSString::from_str(tr(title)));
            top.setSubmenu(Some(&menu));
            main.addItem(&top);
            match *title {
                "Window" => app.setWindowsMenu(Some(&menu)),
                "Help" => app.setHelpMenu(Some(&menu)),
                _ => {}
            }
        }
    }

    fn submenu(
        mtm: MainThreadMarker,
        target: &Target,
        keys: &Shortcuts,
        all: &[&super::Item],
        title: &str,
        entries: &'static [Entry],
    ) -> Retained<NSMenu> {
        let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(tr(title)));
        menu.setDelegate(Some(ProtocolObject::from_ref(target)));
        for e in entries {
            match e {
                Entry::Item(it) => menu.addItem(&menu_item(mtm, target, keys, all, it)),
                Entry::Separator => menu.addItem(&NSMenuItem::separatorItem(mtm)),
                Entry::Sub(t, sub) => {
                    let item = NSMenuItem::new(mtm);
                    item.setTitle(&NSString::from_str(tr(t)));
                    item.setSubmenu(Some(&submenu(mtm, target, keys, all, t, sub)));
                    menu.addItem(&item);
                }
            }
        }
        menu
    }

    fn actions_menu(
        mtm: MainThreadMarker,
        target: &Target,
        actions: &[ActionEntry],
    ) -> Retained<NSMenu> {
        let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(tr("Actions")));
        menu.setDelegate(Some(ProtocolObject::from_ref(target)));
        for (i, a) in actions.iter().enumerate() {
            let item = titled_item(mtm, &a.name, sel!(falconAction:), a.chord.as_ref());
            // SAFETY: `target` lives in TARGET for the rest of the process.
            unsafe { item.setTarget(Some(target)) };
            item.setTag(TAG_ACTION + i as isize);
            menu.addItem(&item);
        }
        menu
    }

    fn menu_item(
        mtm: MainThreadMarker,
        target: &Target,
        keys: &Shortcuts,
        all: &[&super::Item],
        it: &super::Item,
    ) -> Retained<NSMenuItem> {
        let index = all.iter().position(|x| std::ptr::eq(*x, it)).unwrap_or(0);
        let item = titled_item(
            mtm,
            tr(it.label),
            sel!(falconMenuItem:),
            super::chord(it.cmd, keys).as_ref(),
        );
        // SAFETY: `target` lives in TARGET for the rest of the process.
        unsafe { item.setTarget(Some(target)) };
        item.setTag(TAG_BASE + index as isize);
        item
    }

    /// An item with a title, an action of the target and a chord shown.
    fn titled_item(
        mtm: MainThreadMarker,
        title: &str,
        action: objc2::runtime::Sel,
        chord: Option<&eframe::egui::KeyboardShortcut>,
    ) -> Retained<NSMenuItem> {
        let ke = chord.and_then(key_equivalent);
        let key = NSString::from_str(ke.as_ref().map_or("", |k| k.key.as_str()));
        // SAFETY: the action is a method of the target, which takes the item.
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str(title),
                Some(action),
                &key,
            )
        };
        if let Some(k) = ke {
            let mut mask = NSEventModifierFlags::empty();
            for (on, flag) in [
                (k.command, NSEventModifierFlags::Command),
                (k.shift, NSEventModifierFlags::Shift),
                (k.alt, NSEventModifierFlags::Option),
                (k.ctrl, NSEventModifierFlags::Control),
            ] {
                if on {
                    mask |= flag;
                }
            }
            item.setKeyEquivalentModifierMask(mask);
        }
        item
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(selected: usize) -> State {
        State {
            library: true,
            selected,
            libraries: 1,
            ..Default::default()
        }
    }

    #[test]
    fn actions_run_on_a_selection_outside_the_trash() {
        let a = ActionEntry {
            id: "A".into(),
            name: "Tidy".into(),
            chord: None,
            runnable: true,
        };
        assert!(action_enabled(&a, &grid(1)));
        assert!(!action_enabled(&a, &grid(0)));
        assert!(!action_enabled(
            &a,
            &State {
                scope: ScopeKind::Trash,
                ..grid(2)
            }
        ));
        assert!(!action_enabled(
            &a,
            &State {
                modal: true,
                ..grid(2)
            }
        ));
        assert!(
            !action_enabled(
                &ActionEntry {
                    runnable: false,
                    ..a.clone()
                },
                &grid(2)
            ),
            "another program's action"
        );
        assert!(enabled(Command::ActionsPanel, &grid(0)));
        assert!(!enabled(
            Command::ActionsPanel,
            &State {
                page: Some(Page::AllTags),
                ..grid(0)
            }
        ));
    }

    #[test]
    fn nothing_acts_behind_preferences() {
        let s = State {
            modal: true,
            ..grid(3)
        };
        assert!(!enabled(Command::Trash, &s));
        assert!(!enabled(Command::Preferences, &s));
    }

    #[test]
    fn a_modal_blocks_commands_but_not_the_window_or_its_text_field() {
        let s = State {
            modal: true,
            ..grid(3)
        };
        for cmd in [
            Command::ActionsPanel,
            Command::TagPanel,
            Command::AddToFolders,
            Command::Find,
            Command::QuickSwitchKey,
            Command::ImportPack,
            Command::NewFolder,
            Command::Rename,
        ] {
            assert!(
                enabled(cmd, &grid(3)) || cmd == Command::ImportPack,
                "{cmd:?} runs without a modal"
            );
            assert!(!enabled(cmd, &s), "{cmd:?} must not run behind a modal");
        }
        assert!(enabled(Command::Minimize, &s));
        assert!(enabled(Command::FullScreen, &s));
        assert!(!enabled(Command::Paste, &s), "no text field, no paste");
        assert!(enabled(
            Command::Paste,
            &State {
                text: true,
                ..s.clone()
            }
        ));
        assert!(!enabled(Command::Trash, &State { text: true, ..s }));
    }

    #[test]
    fn selection_rules() {
        assert!(!enabled(Command::Rename, &grid(0)));
        assert!(enabled(Command::Rename, &grid(1)));
        assert!(
            enabled(Command::Rename, &grid(2)),
            "several items open the Rename dialog"
        );
        assert!(!enabled(Command::Copy, &grid(0)));
        assert!(enabled(Command::Trash, &grid(2)));
        assert!(enabled(Command::Viewer, &grid(1)));
        assert!(
            enabled(Command::Viewer, &grid(2)),
            "Space previews the first of several"
        );
        assert!(
            !enabled(Command::Viewer, &grid(0)),
            "Space previews nothing without a selection"
        );
        assert!(
            enabled(
                Command::Viewer,
                &State {
                    space_scrolls: true,
                    ..grid(0)
                }
            ),
            "page down needs no selection"
        );
    }

    #[test]
    fn the_viewer_blocks_grid_commands() {
        let s = State {
            viewer: true,
            ..grid(1)
        };
        assert!(!enabled(Command::Rename, &s));
        assert!(enabled(Command::ZoomIn, &s), "zooms the image");
        assert!(enabled(Command::ZoomFit, &s));
        assert!(!enabled(Command::ZoomFit, &grid(1)));
        assert!(enabled(Command::ToggleAll, &s));
        assert!(enabled(Command::Back, &s), "Back leaves the viewer");
        assert!(enabled(Command::Viewer, &s));
        assert!(enabled(Command::RevealInFinder, &s));
    }

    #[test]
    fn folder_moves_need_a_folder() {
        assert!(!enabled(Command::FolderUp, &grid(0)));
        assert!(enabled(
            Command::FolderUp,
            &State {
                scope: ScopeKind::Folder,
                ..grid(0)
            }
        ));
        assert!(enabled(
            Command::FolderTop,
            &State {
                scope: ScopeKind::Smart,
                ..grid(0)
            }
        ));
        // Several picked folders can't be stepped, but can be moved.
        let picked = State {
            scope: ScopeKind::Folder,
            picked_folders: 3,
            ..grid(0)
        };
        assert!(!enabled(Command::FolderUp, &picked));
        assert!(!enabled(
            Command::FolderBottom,
            &State {
                scope: ScopeKind::Smart,
                picked_smart: 2,
                ..grid(0)
            }
        ));
        assert!(enabled(Command::MoveFolder, &picked));
        assert!(enabled(
            Command::MoveFolder,
            &State {
                scope: ScopeKind::Folder,
                ..grid(0)
            }
        ));
        assert!(!enabled(
            Command::MoveFolder,
            &State {
                scope: ScopeKind::Smart,
                ..grid(0)
            }
        ));
    }

    #[test]
    fn folder_cover_needs_a_folder_and_a_selection() {
        let folder = |selected| State {
            scope: ScopeKind::Folder,
            ..grid(selected)
        };
        assert!(enabled(Command::SetFolderCover, &folder(1)));
        assert!(
            enabled(Command::SetFolderCover, &folder(3)),
            "the first selected item is used"
        );
        assert!(!enabled(Command::SetFolderCover, &folder(0)));
        assert!(!enabled(Command::SetFolderCover, &grid(1)));
        assert!(!enabled(
            Command::SetFolderCover,
            &State {
                scope: ScopeKind::Smart,
                ..grid(1)
            }
        ));
    }

    #[test]
    fn menus_follow_eagles_order() {
        let titles: Vec<&str> = MENUS.iter().map(|m| m.0).collect();
        assert_eq!(
            titles,
            [
                "File", "Library", "Edit", "Find", "Organize", "View", "Window", "Help"
            ]
        );
        let keys = Shortcuts::default();
        // Always on Top comes first, then the View pages, ⌘1 to ⌘7.
        let view = MENUS.iter().find(|m| m.0 == "View").unwrap().1;
        assert!(matches!(&view[0], Entry::Item(i) if i.cmd == Command::AlwaysOnTop));
        let pages: Vec<String> = view
            .iter()
            .skip(2)
            .take(7)
            .filter_map(|e| {
                if let Entry::Item(i) = e {
                    chord(i.cmd, &keys).map(|c| crate::shortcuts::format(&c))
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(
            pages,
            (1..=7)
                .map(|n| format!("Command + {n}"))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn every_item_has_its_own_tag() {
        let all = items();
        for (n, it) in all.iter().enumerate() {
            assert_eq!(
                all.iter().position(|x| std::ptr::eq(*x, *it)),
                Some(n),
                "{}",
                it.label
            );
            assert!(!matches!(it.cmd, Command::Player(_)), "{}", it.label);
        }
        // Labels are unique within a menu (Close Window is in File and Window).
        for (title, entries) in MENUS {
            let mut seen = std::collections::HashSet::new();
            for e in entries.iter() {
                if let Entry::Item(i) = e {
                    assert!(seen.insert(i.label), "{title} repeats {}", i.label);
                }
            }
        }
    }

    #[test]
    fn every_item_can_act_somewhere() {
        // A state where nearly everything applies: a folder with a parent,
        // two selected items, history both ways, two libraries.
        let full = State {
            library: true,
            selected: 1,
            scope: ScopeKind::Folder,
            back: true,
            forward: true,
            parent: true,
            undo: true,
            redo: true,
            libraries: 2,
            flippable: true,
            rotatable: true,
            croppable: true,
            combinable: true,
            has_custom_thumb: true,
            docs: true,
            lockable: true,
            tag_clipboard: true,
            last_folder: true,
            ..Default::default()
        };
        assert!(
            !enabled(
                Command::PasteTags,
                &State {
                    tag_clipboard: false,
                    ..full.clone()
                }
            ),
            "Paste Tags needs copied tags"
        );
        assert!(
            !enabled(Command::LockApp, &State::default()),
            "Lock needs a password"
        );
        assert!(
            !enabled(Command::Reshuffle, &full),
            "Shuffle Again needs the Random page or a random sort"
        );
        assert!(
            enabled(
                Command::Reshuffle,
                &State {
                    random_sorted: true,
                    ..full.clone()
                }
            ),
            "a folder sorted at random shuffles again"
        );
        assert!(
            !enabled(
                Command::AddToLastFolder,
                &State {
                    last_folder: false,
                    ..full.clone()
                }
            ),
            "Add to Last Used Folder needs a used folder"
        );
        let locked = State {
            folder_password: true,
            ..full.clone()
        };
        assert!(
            !enabled(Command::FolderPasswordNew, &locked),
            "a folder has one password"
        );
        assert!(enabled(Command::FolderPasswordRemove, &locked));
        assert!(
            !enabled(Command::LockFolder, &locked),
            "Lock Now needs the folder unlocked"
        );
        assert!(!enabled(
            Command::LockFolder,
            &State {
                scope: ScopeKind::Smart,
                folder_password: true,
                folder_unlocked: true,
                ..full.clone()
            }
        ));
        for it in items().iter() {
            let s = match it.cmd {
                Command::Reshuffle => State {
                    scope: ScopeKind::Random,
                    ..full.clone()
                },
                Command::Cut => State {
                    text: true,
                    ..full.clone()
                },
                Command::ZoomActual | Command::ZoomFit => State {
                    viewer: true,
                    ..full.clone()
                },
                Command::FolderPasswordChange
                | Command::FolderPasswordRemove
                | Command::LockFolder => State {
                    folder_password: true,
                    folder_unlocked: true,
                    ..full.clone()
                },
                _ => full.clone(),
            };
            assert!(enabled(it.cmd, &s), "{} never acts", it.label);
        }
    }

    #[test]
    fn items_show_live_chords() {
        let mut keys = Shortcuts::default();
        let rename = |k: &Shortcuts| chord(Command::Rename, k).and_then(|c| key_equivalent(&c));
        assert_eq!(
            rename(&keys),
            Some(KeyEquivalent {
                key: "r".into(),
                command: true,
                shift: false,
                alt: false,
                ctrl: false
            })
        );
        keys.set(
            Command::Rename,
            crate::shortcuts::parse("Command + Shift + Y"),
        )
        .unwrap();
        assert_eq!(
            rename(&keys).map(|k| (k.key, k.shift)),
            Some(("y".into(), true))
        );
        keys.set(Command::Rename, None).unwrap();
        assert_eq!(rename(&keys), None);
        // Undo, Redo and Cut are egui's own keys.
        assert_eq!(
            chord(Command::Redo, &keys)
                .map(|c| crate::shortcuts::format(&c))
                .as_deref(),
            Some("Command + Shift + Z")
        );
        assert_eq!(chord(Command::Import, &keys), None);
    }

    #[test]
    fn key_equivalents() {
        let ke = |text: &str| key_equivalent(&crate::shortcuts::parse(text).unwrap()).unwrap();
        assert_eq!(ke("Command + Backspace").key, "\u{8}");
        assert_eq!(ke("Command + Shift + Backspace").key, "\u{8}");
        assert_eq!(ke("Alt + Up").key, "\u{f700}");
        assert_eq!(ke("Command + Down").key, "\u{f701}");
        assert_eq!(ke("Home").key, "\u{f729}");
        assert_eq!(ke("PageDown").key, "\u{f72d}");
        assert_eq!(ke("F2").key, "\u{f705}");
        assert_eq!(ke("Shift + Enter").key, "\r");
        assert_eq!(ke("Space").key, " ");
        assert_eq!(ke("Command + =").key, "=");
        assert_eq!(ke("Command + ]").key, "]");
        assert_eq!(ke("/").key, "/");
        assert_eq!(ke("3").key, "3");
        let full = ke("Ctrl + Command + F");
        assert_eq!(
            (
                full.key.as_str(),
                full.command,
                full.ctrl,
                full.shift,
                full.alt
            ),
            ("f", true, true, false, false)
        );
        let n = ke("Command + Shift + Alt + N");
        assert_eq!(
            (n.key.as_str(), n.command, n.shift, n.alt),
            ("n", true, true, true)
        );
        // macOS reports ⌘ as both flags.
        let mac = KeyboardShortcut::new(
            Modifiers {
                mac_cmd: true,
                command: true,
                ..Default::default()
            },
            Key::W,
        );
        assert!(key_equivalent(&mac).unwrap().command);
    }

    #[test]
    fn checkmarks() {
        let s = State {
            library: true,
            layout: Layout::Grid,
            page: Some(Page::Trash),
            sidebar: true,
            ..Default::default()
        };
        let on: Vec<&str> = items()
            .iter()
            .filter(|i| i.check.on(&s))
            .map(|i| i.label)
            .collect();
        assert_eq!(on, ["Unmanaged", "Trash", "Grid", "Sidebar"]);
        let p3 = State {
            color_space: ColorSpace::DisplayP3,
            ..s
        };
        let on: Vec<&str> = items()
            .iter()
            .filter(|i| i.check.on(&p3))
            .map(|i| i.label)
            .collect();
        assert_eq!(on[0], "Display P3");
    }

    /// Registers the AppKit target class, which checks its method
    /// signatures (the menus themselves need the main thread).
    #[cfg(target_os = "macos")]
    #[test]
    fn target_class_registers() {
        let class = <mac::Target as objc2::ClassType>::class();
        for sel in [
            objc2::sel!(falconMenuItem:),
            objc2::sel!(validateMenuItem:),
            objc2::sel!(menuHasKeyEquivalent:forEvent:target:action:),
        ] {
            assert!(class.instance_method(sel).is_some(), "{sel:?}");
        }
    }

    #[test]
    fn presentation_needs_an_item() {
        assert!(!enabled(Command::Presentation, &grid(0)));
        assert!(enabled(Command::Presentation, &grid(1)));
        assert!(enabled(
            Command::Presentation,
            &State {
                library: true,
                viewer: true,
                ..Default::default()
            }
        ));
        let on = State {
            library: true,
            presenting: true,
            ..Default::default()
        };
        assert!(enabled(Command::Presentation, &on));
        assert!(Check::Presentation.on(&on));
    }

    #[test]
    fn about_comes_first_and_always_acts() {
        assert_eq!(items()[0].cmd, Command::About);
        assert_eq!(items()[0].label, "About Falcon");
        assert!(enabled(Command::About, &State::default()));
        assert!(enabled(Command::ErrorLogs, &State::default()));
    }

    #[test]
    fn help_menu_lists_documentation_and_logs() {
        let help = MENUS.iter().find(|m| m.0 == "Help").unwrap().1;
        let labels: Vec<&str> = help
            .iter()
            .map(|e| if let Entry::Item(i) = e { i.label } else { "-" })
            .collect();
        assert_eq!(
            labels,
            [
                "Falcon Documentation",
                "Show Tips",
                "-",
                "Error Logs",
                "-",
                "Export Debug Report…"
            ]
        );
    }

    #[test]
    fn no_library() {
        let s = State::default();
        assert!(enabled(Command::SwitchLibrary, &s));
        assert!(!enabled(Command::NewFolder, &s));
        assert!(!enabled(Command::NextLibrary, &s));
        assert!(enabled(Command::NewLibrary, &s));
        assert!(enabled(Command::ClearLibraryHistory, &s));
        for c in [
            Command::MergeLibrary,
            Command::EmptyCacheReload,
            Command::ImportPack,
            Command::ImportInboard,
        ] {
            assert!(!enabled(c, &s), "{c:?} needs a library");
            assert!(
                enabled(
                    c,
                    &State {
                        library: true,
                        ..Default::default()
                    }
                ),
                "{c:?}"
            );
        }
    }

    #[test]
    fn caption_switches_carry_checkmarks() {
        let s = State {
            show_name: true,
            show_info: false,
            ..grid(0)
        };
        assert!(Check::Name.on(&s));
        assert!(!Check::Info.on(&s));
        assert!(!Check::Comments.on(&s));
        assert!(enabled(Command::ToggleInfo, &s));
        assert!(
            !enabled(Command::ToggleInfo, &State::default()),
            "needs a library"
        );
    }
}
