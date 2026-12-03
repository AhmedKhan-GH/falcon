//! Eagle's "Open in New Window" (⌘O): the selected items in a window of
//! their own, stepped with ← and →, a further eframe viewport like the
//! collect window; each open makes another window. Pictures zoom and pan
//! (with the navigator); rotate and flip write to the file or only turn the
//! view, by the rotate preference, and only turn the view of a video; video, audio,
//! text and PDF files get a viewer of the window's own; fonts, 3D models
//! and web pages get the main viewer's, drawn on the window's own state
//! (the 3D scene through the same wgpu callback, which every window
//! shares; the page in a `WKWebView` put on this window); the window can stay
//! on top, be made translucent, show in grayscale and copy the item (see
//! the desktop app chapter; the menu bar's View ▸ Grayscale acts on the
//! focused window). Each window decodes with a loader of its own,
//! so its grayscale, its sampling and the sharp renders of its zoom don't
//! touch the main window's.

mod kind;
mod opacity;
mod pdf;
mod players;

use std::collections::HashMap;

use eframe::egui::{self, Color32, Pos2, Rect, Sense, TextureHandle, Ui, Vec2, vec2};
use falcon_library::Library;
use falcon_library::model::Item;

use crate::app::image_edit::Op;
use crate::app::{Action, App};
use crate::gesture::Outcome;
use crate::loader::{Job, Loader, Tier, job_for};
use crate::locale::{tr, trf};
use crate::logic;
use crate::theme as t;
use crate::ui::dialogs::export::{CopyKind, Request};
use crate::ui::viewer::crop::ViewTransform;
use crate::ui::viewer::image::{
    RegionView, SharpAsk, ask_sharp, paint_patched, paint_tiles, paint_transformed,
};
use crate::ui::widgets::ext_placeholder;
use falcon_library::transform::{self, Flip};
use kind::{Kind, OPACITIES, Turn, kind_of, turn_target};

/// Decoding threads of one window's loader: it shows one item at a time.
const WINDOW_WORKERS: usize = 2;

/// The grayscale flag the app menu bar's View ▸ Grayscale reads: the focused
/// preview window's, else the main window's.
fn gray_flag(main: bool, windows: &[PreviewWin]) -> bool {
    windows.iter().find(|w| w.focused).map_or(main, |w| w.gray)
}

/// Toggles the flag [`gray_flag`] reads and no other. With no window focused
/// (the app in the background) it is the main window's.
fn toggle_gray_flag(main: &mut bool, windows: &mut [PreviewWin]) {
    let flag = windows
        .iter_mut()
        .find(|w| w.focused)
        .map_or(main, |w| &mut w.gray);
    *flag = !*flag;
}

/// Sends View ▸ Zoom In or Out to the focused preview window, if there is
/// one, by `factor`. False leaves the command to the main window.
fn zoom_focused(windows: &mut [PreviewWin], factor: f32) -> bool {
    match windows.iter_mut().find(|w| w.focused) {
        Some(w) => {
            w.menu_zoom = Some(factor);
            true
        }
        None => false,
    }
}

/// The viewer an item got in the window.
enum Pane {
    /// Not chosen yet (the window just opened).
    Pending,
    /// The zoomable picture: images, and the thumbnail of anything else.
    Picture,
    Video(players::VideoPane),
    Audio(players::AudioPane),
    Text(players::TextPane),
    Pdf(pdf::PdfPane),
    /// The font viewer, with a state of its own so the main viewer's font
    /// page isn't disturbed.
    Font(Box<crate::ui::viewer::font::FontView>),
    /// The 3D viewer, with the window's own model and camera (`None` until
    /// the viewer opens it).
    Model(Option<Box<crate::model3d::ModelView>>),
    /// The web viewer, with a web view of the window's own.
    Web(Box<crate::webview::WebView>),
}

impl Pane {
    /// The viewer for `item`; `gpu` says whether windows draw with wgpu
    /// (the 3D viewer needs it). A video FFmpeg plays sounds through `mixer`.
    fn open(
        ctx: &egui::Context,
        lib: &Library,
        item: &Item,
        autoplay: bool,
        gpu: bool,
        mixer: Option<&rodio::mixer::Mixer>,
    ) -> Pane {
        let file = item.original_path(lib.root());
        match kind_of(&item.ext) {
            Kind::Video => {
                players::VideoPane::open(&file, autoplay, mixer).map_or(Pane::Picture, Pane::Video)
            }
            Kind::Audio => players::AudioPane::open(&file, item).map_or(Pane::Picture, Pane::Audio),
            Kind::Text => Pane::Text(players::TextPane::open(&file)),
            Kind::Pdf => Pane::Pdf(pdf::PdfPane::open(ctx, file)),
            Kind::Font => Pane::Font(Box::default()),
            Kind::Model if gpu => Pane::Model(None),
            Kind::Web => Pane::Web(Box::default()),
            Kind::Model | Kind::Picture => Pane::Picture,
        }
    }
}

/// The preview window's state. It owns its players, which stop when the
/// item changes or the window closes.
pub(crate) struct PreviewWin {
    /// The item shown, one of `ids`.
    pub id: String,
    /// The items the window steps through, and where `id` is among them.
    ids: Vec<String>,
    index: usize,
    /// Tells this window's viewport apart from the others.
    serial: u64,
    /// Scale relative to the image's pixels; `None` fits the window.
    zoom: Option<f32>,
    /// A step of View ▸ Zoom In or Out still to apply.
    menu_zoom: Option<f32>,
    pan: Vec2,
    on_top: bool,
    /// The window is being closed this frame.
    close: bool,
    /// The view-only rotation and flip: the preview-only preference, a format
    /// that can't be written, a video.
    tf: ViewTransform,
    /// Window opacity in percent.
    opacity: u8,
    /// The title and opacity last set on the window.
    applied: Option<(String, u8)>,
    /// Where in the navigator's frame a drag took hold, from its centre.
    nav_grab: Vec2,
    pane: Pane,
    /// A viewer of the window's own is drawing (not the picture).
    custom: bool,
    /// A right- or middle-button drag on the picture (`crate::gesture`).
    gesture: Option<crate::gesture::Gesture>,
    /// The window's own decoding, made once it first draws.
    loader: Option<Loader>,
    /// The main loader's `forget_mark` of each item last seen here.
    seen: HashMap<String, u64>,
    /// Whether the window is in grayscale; starts off, as Eagle's does.
    gray: bool,
    /// Whether the window had the keyboard focus when it last drew.
    focused: bool,
    /// Whether the PSD shown has a merged image to draw.
    psd: crate::psd_status::PsdStatus,
    psd_opened: bool,
    /// The sharp render last asked for.
    region_view: Option<RegionView>,
}

impl PreviewWin {
    /// A window over `ids`, which must not be empty, showing the first.
    pub fn new(ids: Vec<String>, serial: u64) -> PreviewWin {
        PreviewWin {
            id: ids[0].clone(),
            ids,
            index: 0,
            serial,
            zoom: None,
            menu_zoom: None,
            pan: Vec2::ZERO,
            on_top: false,
            close: false,
            tf: ViewTransform::default(),
            opacity: 100,
            applied: None,
            nav_grab: Vec2::ZERO,
            pane: Pane::Pending,
            custom: false,
            gesture: None,
            loader: None,
            seen: HashMap::new(),
            gray: false,
            focused: false,
            psd: Default::default(),
            psd_opened: false,
            region_view: None,
        }
    }

    /// Rotate and flip apply: a video or the picture pane, not the other viewers.
    fn turnable(&self) -> bool {
        matches!(self.pane, Pane::Video(_)) || !self.custom
    }

    /// Moves `by` items along, stopping at either end as Eagle does. The
    /// new item starts with a fresh view and viewer; Always on Top, the
    /// opacity, the grayscale and the loader stay.
    fn step(&mut self, by: isize) {
        let next = self.index as isize + by;
        if next < 0 || next as usize >= self.ids.len() || next as usize == self.index {
            return;
        }
        let keep = PreviewWin {
            on_top: self.on_top,
            opacity: self.opacity,
            applied: self.applied.take(),
            loader: self.loader.take(),
            seen: std::mem::take(&mut self.seen),
            gray: self.gray,
            focused: self.focused,
            ..PreviewWin::new(self.ids.clone(), self.serial)
        };
        *self = PreviewWin {
            id: keep.ids[next as usize].clone(),
            index: next as usize,
            ..keep
        };
    }
}

/// The items Eagle opens in a new window: every one given except audio.
pub fn window_items(items: &[(String, String)]) -> Vec<String> {
    items
        .iter()
        .filter(|(_, ext)| !falcon_library::media::is_audio(&ext.to_lowercase()))
        .map(|(id, _)| id.clone())
        .collect()
}

/// The window's first size for a picture `natural` big: the picture at
/// most 1000 × 760 points, never under 320 × 240.
pub fn window_size(natural: (f32, f32)) -> Vec2 {
    let (w, h) = (natural.0.max(1.0), natural.1.max(1.0));
    let k = (1000.0 / w).min(760.0 / h).min(1.0);
    vec2((w * k).max(320.0), (h * k).max(240.0))
}

/// What a menu entry asks for once the menu is closed.
enum Act {
    CopyFile,
    CopyFrame,
    SaveFrame,
}

impl App {
    /// Opens the items acted on (the viewer's, or every selected one) in a
    /// new preview window.
    pub(crate) fn open_preview_window(&mut self) {
        let ids = self.acted_on();
        let Some(shared) = self.ws.lib.clone() else {
            return;
        };
        let lib = crate::app::lock(&shared);
        self.open_preview_items(&lib, &ids);
    }

    /// Opens `ids`, less audio, in a new preview window, as Eagle's
    /// `openInPreviewWindow` does, and records them as Recently Used.
    pub(crate) fn open_preview_items(&mut self, lib: &Library, ids: &[String]) {
        let items: Vec<(String, String)> = ids
            .iter()
            .filter_map(|id| lib.item(id).map(|i| (id.clone(), i.ext.clone())))
            .collect();
        let ids = window_items(&items);
        if ids.is_empty() {
            return;
        }
        for id in &ids {
            self.used_item(id);
        }
        self.preview_serial += 1;
        self.preview.push(PreviewWin::new(ids, self.preview_serial));
    }

    /// Shows each open preview window as its own OS window.
    pub(crate) fn preview_window(&mut self, ctx: &egui::Context, lib: &Library) {
        let mut wins = std::mem::take(&mut self.preview);
        wins.retain_mut(|pw| {
            let Some(item) = lib.item(&pw.id).cloned() else {
                return false;
            };
            let natural = (item.width as f32, item.height as f32);
            let builder = egui::ViewportBuilder::default()
                .with_title(pw.title(&item))
                .with_inner_size(window_size(natural))
                .with_min_inner_size([200.0, 150.0]);
            let vid = egui::ViewportId::from_hash_of(("falcon-preview", pw.serial));
            let forgot = self.ws.loader.forget_mark(&item.id);
            ctx.show_viewport_immediate(vid, builder, |ui, _class| {
                let mut own = pw.own_loader(ui.ctx(), &item.id, forgot);
                self.in_window_state(&mut own, pw, |app, pw| {
                    app.preview_contents(ui, lib, &item, pw)
                });
                pw.loader = Some(own);
            });
            !pw.close
        });
        // Windows opened while these were drawn come after them.
        wins.append(&mut self.preview);
        self.preview = wins;
    }

    /// Whether the window View ▸ Grayscale acts on is in grayscale, for the
    /// menu's checkmark.
    pub(crate) fn grayscale_shown(&self) -> bool {
        gray_flag(self.modes.grayscale, &self.preview)
    }

    /// View ▸ Grayscale: toggles the focused window's flag. While a preview
    /// window draws, `preview` is empty and `modes.grayscale` is the
    /// window's, so a command run from inside one acts on it as well.
    pub(crate) fn zoom_preview(&mut self, factor: f32) -> bool {
        let sent = zoom_focused(&mut self.preview, factor);
        if sent {
            self.ctx.request_repaint();
        }
        sent
    }

    pub(crate) fn toggle_grayscale(&mut self) {
        toggle_gray_flag(&mut self.modes.grayscale, &mut self.preview);
    }

    /// Runs `draw` with the window's loader, jobs and grayscale in the
    /// main window's places, so the code it shares with the main viewer
    /// (fonts, 3D, web) reads the window's, and the main window keeps its
    /// own. Eagle's grayscale belongs to each window in the same way: the
    /// main window's grays its grid and viewer, a preview window's only
    /// itself, and neither changes the other. The window's menu and key
    /// toggle `modes.grayscale` here, which is the window's during `draw`.
    fn in_window_state(
        &mut self,
        own: &mut Loader,
        pw: &mut PreviewWin,
        draw: impl FnOnce(&mut App, &mut PreviewWin),
    ) {
        std::mem::swap(&mut self.ws.loader, own);
        std::mem::swap(&mut self.modes.grayscale, &mut pw.gray);
        let main_jobs = std::mem::take(&mut self.ws.frame_jobs);
        draw(self, pw);
        self.ws.loader.keep_original(Some(&pw.id));
        self.ws
            .loader
            .want(std::mem::replace(&mut self.ws.frame_jobs, main_jobs));
        std::mem::swap(&mut self.modes.grayscale, &mut pw.gray);
        std::mem::swap(&mut self.ws.loader, own);
    }

    fn preview_contents(&mut self, ui: &mut Ui, lib: &Library, item: &Item, pw: &mut PreviewWin) {
        let ctx = ui.ctx().clone();
        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0.0, t::p().main);
        pw.focused = ctx.input(|i| i.viewport().focused) == Some(true);
        let (close, esc, cmd_w) = ctx.input(|i| {
            (
                i.viewport().close_requested(),
                i.key_pressed(egui::Key::Escape),
                i.modifiers.command && i.key_pressed(egui::Key::W),
            )
        });
        if close || esc || cmd_w {
            pw.close = true;
        }
        // ← and → step through the window's items (not while typing, nor
        // in the text and PDF viewers, which use the arrows); the next
        // frame shows the new item.
        let typing =
            ctx.egui_wants_keyboard_input() || matches!(pw.pane, Pane::Text(_) | Pane::Pdf(_));
        let (left, right) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::ArrowLeft),
                i.key_pressed(egui::Key::ArrowRight),
            )
        });
        if pw.ids.len() > 1 && !typing && (left || right) {
            pw.step(if right { 1 } else { -1 });
            ctx.request_repaint();
            return;
        }
        if matches!(pw.pane, Pane::Pending) {
            let mixer = (kind_of(&item.ext) == Kind::Video && falcon_video::ffmpeg_available())
                .then(|| self.audio.mixer())
                .flatten();
            pw.pane = Pane::open(
                &ctx,
                lib,
                item,
                self.prefs.video_autoplay,
                self.model3d.target.is_some(),
                mixer.as_ref(),
            );
        }
        if !ctx.egui_wants_keyboard_input() {
            use crate::shortcuts::Command as C;
            let take = |cmd: C| {
                self.shortcuts
                    .chords(cmd)
                    .iter()
                    .any(|c| ctx.input_mut(|i| i.consume_shortcut(c)))
            };
            let (rotate, flip, gray_key) = (
                take(C::RotateLeft),
                take(C::FlipHorizontal),
                take(C::Grayscale),
            );
            if rotate && pw.turnable() {
                self.window_rotate(pw, item, -1);
            }
            if flip && pw.turnable() {
                self.window_flip(pw, item, Flip::Horizontal);
            }
            if gray_key {
                self.modes.grayscale = !self.modes.grayscale;
            }
        }
        // The opacity belongs to the NSWindow, found by its title.
        let want = (pw.title(item), pw.opacity);
        if pw.applied.as_ref() != Some(&want) {
            if opacity::set(&want.0, want.1) {
                pw.applied = Some(want);
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
            }
        }

        // The picture: the full render, else the preview, else the type.
        for tier in [Tier::Full, Tier::Preview] {
            if let Some(j) = job_for(item, lib.root(), tier) {
                self.ws.frame_jobs.push(j);
            }
        }
        let tex = self
            .ws
            .loader
            .get(&item.id, Tier::Full)
            .cloned()
            .or_else(|| self.ws.loader.get(&item.id, Tier::Preview).cloned());
        let gray = self.modes.grayscale;
        let file = item.original_path(lib.root());
        let tf = pw.tf;

        let resp = ui.interact(
            full,
            ui.scope_id().with("preview-canvas"),
            Sense::click_and_drag(),
        );
        pw.custom = match &mut pw.pane {
            Pane::Video(v) => {
                v.show(ui, full, &resp, gray, tf);
                true
            }
            Pane::Audio(a) => {
                a.show(ui, full, &mut self.ws.waveforms, item, &file, gray);
                true
            }
            Pane::Text(x) => {
                x.show(ui, full, gray);
                true
            }
            Pane::Pdf(p) => p.show(ui, full, gray),
            Pane::Font(fv) => self.preview_font(ui, lib, item, full, fv),
            Pane::Model(mv) => self.preview_model(ui, lib, item, full, mv, pw.serial),
            Pane::Web(wv) => self.preview_web(ui, lib, item, full, wv, pw.serial),
            Pane::Pending | Pane::Picture => false,
        };
        if !pw.custom {
            let scale = pw.picture(
                ui,
                &resp,
                tex,
                item,
                lib.root(),
                full,
                self.modes.hide_navigator,
                &mut self.ws.loader,
                &mut self.ws.frame_jobs,
            );
            self.ws
                .loader
                .set_pixelated(logic::pixelated_at(self.prefs.pixelated, scale));
        }

        // Eagle's window menu, from a right-click (over a model, on the
        // scene, which takes the clicks).
        let mut act = None;
        let menu_on = self
            .model3d
            .scene_resp
            .take()
            .filter(|_| matches!(pw.pane, Pane::Model(_)))
            .unwrap_or(resp);
        // A popup can't leave its window, and this one can be as small as a
        // short clip, so the menu scrolls when it doesn't fit.
        let menu_height = ctx.content_rect().height() - 16.0;
        let reopened = menu_on.secondary_clicked();
        menu_on.context_menu(|ui| {
            let mut scroll = egui::ScrollArea::vertical().max_height(menu_height);
            if reopened {
                scroll = scroll.vertical_scroll_offset(0.0);
            }
            scroll.show(ui, |ui| act = self.window_menu(ui, pw, item, &file));
        });
        match act {
            Some(Act::CopyFile) => self.copy_preview_file(item, &file),
            Some(Act::CopyFrame) => {
                if let Pane::Video(v) = &pw.pane
                    && let Some((img, _)) = v.current_frame()
                {
                    let (w, h) = img.dimensions();
                    let data = arboard::ImageData {
                        width: w as usize,
                        height: h as usize,
                        bytes: img.into_raw().into(),
                    };
                    if arboard::Clipboard::new()
                        .and_then(|mut c| c.set_image(data))
                        .is_ok()
                    {
                        self.flash_brief(tr("Frame copied"));
                    }
                }
            }
            Some(Act::SaveFrame) => {
                if let Pane::Video(v) = &pw.pane
                    && let Some((img, at)) = v.current_frame()
                {
                    self.save_frame_to_library(item, img, at);
                }
            }
            None => {}
        }
        self.ws.loader.set_grayscale(gray);
        // The page goes on this window once its menus are known (one over
        // the page hides it).
        let title = pw.title(item);
        if let Pane::Web(wv) = &mut pw.pane {
            wv.sync_window(&ctx, &title);
        }
    }

    /// The 3D viewer in the window: the main viewer's code on the window's
    /// own model and camera (swapped in for the call, as are the zoom key
    /// and the bar's main-viewer buttons). False when the model can't be
    /// shown (the still shows then).
    fn preview_model(
        &mut self,
        ui: &mut Ui,
        lib: &Library,
        item: &Item,
        full: Rect,
        mv: &mut Option<Box<crate::model3d::ModelView>>,
        serial: u64,
    ) -> bool {
        let mut own = mv.take().map(|b| *b);
        std::mem::swap(&mut self.model3d.view, &mut own);
        let zoom_key = self.ws.view.zoom_key.take();
        self.preview_drawing = Some(serial);
        let shown = self.model_viewer(ui, lib, item, full);
        self.preview_drawing = None;
        self.ws.view.zoom_key = zoom_key;
        std::mem::swap(&mut self.model3d.view, &mut own);
        *mv = own.map(Box::new);
        shown
    }

    /// The web viewer in the window, on a web view of the window's own,
    /// placed on this window after the frame (`WebView::sync_window`).
    fn preview_web(
        &mut self,
        ui: &mut Ui,
        lib: &Library,
        item: &Item,
        full: Rect,
        wv: &mut crate::webview::WebView,
        serial: u64,
    ) -> bool {
        std::mem::swap(&mut self.web, wv);
        self.preview_drawing = Some(serial);
        let shown = self.web_viewer(ui, lib, item, full);
        self.preview_drawing = None;
        std::mem::swap(&mut self.web, wv);
        shown
    }

    /// The font viewer in the window, drawn by the main viewer's code on the
    /// window's own state (swapped in for the call, as is the zoom key, which
    /// belongs to the main viewer). False until the font is ready (the
    /// thumbnail shows meanwhile).
    fn preview_font(
        &mut self,
        ui: &mut Ui,
        lib: &Library,
        item: &Item,
        full: Rect,
        fv: &mut crate::ui::viewer::font::FontView,
    ) -> bool {
        let ctx = ui.ctx().clone();
        std::mem::swap(&mut self.ws.font_view, fv);
        let zoom_key = self.ws.view.zoom_key.take();
        let ready = self.font_ready(&ctx, lib, item);
        if ready {
            self.font_view(ui, lib, item, full);
        }
        self.ws.view.zoom_key = zoom_key;
        std::mem::swap(&mut self.ws.font_view, fv);
        ready
    }

    /// The window's right-click menu; returns what to do after it closes.
    /// A rotate in the window: the file in write mode, else the view.
    fn window_rotate(&mut self, pw: &mut PreviewWin, item: &Item, turns: i32) {
        let video = matches!(pw.pane, Pane::Video(_));
        match turn_target(
            self.prefs.rotate_mode,
            video,
            transform::can_rotate(&item.ext),
        ) {
            Turn::File => self
                .ws
                .actions
                .push(Action::Edit(Op::Rotate(vec![item.id.clone()], turns))),
            Turn::View => pw.tf = pw.tf.rotated(turns),
        }
    }

    /// A flip in the window: the file in write mode, else the view.
    fn window_flip(&mut self, pw: &mut PreviewWin, item: &Item, flip: Flip) {
        let video = matches!(pw.pane, Pane::Video(_));
        match turn_target(
            self.prefs.rotate_mode,
            video,
            transform::can_flip(&item.ext),
        ) {
            Turn::File => self
                .ws
                .actions
                .push(Action::Edit(Op::Flip(vec![item.id.clone()], flip))),
            Turn::View => {
                pw.tf = match flip {
                    Flip::Horizontal => pw.tf.flipped_h(),
                    Flip::Vertical => pw.tf.flipped_v(),
                }
            }
        }
    }

    fn window_menu(
        &mut self,
        ui: &mut Ui,
        pw: &mut PreviewWin,
        item: &Item,
        file: &std::path::Path,
    ) -> Option<Act> {
        let mut act = None;
        ui.set_min_width(200.0);
        if ui
            .add(egui::Button::new(tr("Always on Top")).selected(pw.on_top))
            .clicked()
        {
            pw.on_top = !pw.on_top;
            let level = if pw.on_top {
                egui::WindowLevel::AlwaysOnTop
            } else {
                egui::WindowLevel::Normal
            };
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::WindowLevel(level));
            ui.close();
        }
        ui.menu_button(tr("Opacity"), |ui| {
            for pct in OPACITIES {
                if ui
                    .add(egui::Button::new(format!("{pct}%")).selected(pw.opacity == pct))
                    .clicked()
                {
                    pw.opacity = pct;
                    ui.close();
                }
            }
        });
        let gray_keys = self.shortcut_text(ui.ctx(), crate::shortcuts::Command::Grayscale);
        if ui
            .add(
                egui::Button::new(tr("Grayscale"))
                    .selected(self.modes.grayscale)
                    .shortcut_text(gray_keys),
            )
            .clicked()
        {
            self.modes.grayscale = !self.modes.grayscale;
            ui.close();
        }
        if !pw.custom {
            ui.separator();
            if ui.button(tr("Actual Size")).clicked() {
                pw.zoom = Some(1.0);
                pw.pan = Vec2::ZERO;
                ui.close();
            }
            if ui.button(tr("Zoom to Fit")).clicked() {
                pw.zoom = None;
                ui.close();
            }
            if ui
                .add(egui::Button::new(tr("Navigator")).selected(!self.modes.hide_navigator))
                .clicked()
            {
                self.modes.hide_navigator = !self.modes.hide_navigator;
                ui.close();
            }
        }
        if pw.turnable() {
            use crate::shortcuts::Command as C;
            ui.separator();
            let (rot_keys, flip_keys) = (
                self.shortcut_text(ui.ctx(), C::RotateLeft),
                self.shortcut_text(ui.ctx(), C::FlipHorizontal),
            );
            if ui
                .add(egui::Button::new(tr("Rotate Left")).shortcut_text(rot_keys))
                .clicked()
            {
                self.window_rotate(pw, item, -1);
                ui.close();
            }
            if ui.button(tr("Rotate Right")).clicked() {
                self.window_rotate(pw, item, 1);
                ui.close();
            }
            if ui
                .add(egui::Button::new(tr("Flip Horizontal")).shortcut_text(flip_keys))
                .clicked()
            {
                self.window_flip(pw, item, Flip::Horizontal);
                ui.close();
            }
            if ui.button(tr("Flip Vertical")).clicked() {
                self.window_flip(pw, item, Flip::Vertical);
                ui.close();
            }
        }
        ui.separator();
        if ui.button(tr("Copy")).clicked() {
            act = Some(Act::CopyFile);
            ui.close();
        }
        if ui.button(tr("Copy File Path")).clicked() {
            self.ws.export.request = Some(Request::Copy(CopyKind::Path, vec![item.id.clone()]));
            ui.close();
        }
        // Eagle Link, as the item menu copies it: the local API link.
        ui.menu_button(tr("Copy"), |ui| {
            if ui.button(tr("Eagle Link")).clicked() {
                self.ws.export.request =
                    Some(Request::Copy(CopyKind::EagleLink, vec![item.id.clone()]));
                ui.close();
            }
        });
        if matches!(pw.pane, Pane::Video(_)) {
            ui.separator();
            if ui.button(tr("Copy Frame")).clicked() {
                act = Some(Act::CopyFrame);
                ui.close();
            }
            if ui.button(tr("Save Current Frame to Library")).clicked() {
                act = Some(Act::SaveFrame);
                ui.close();
            }
        }
        ui.separator();
        if ui.button(tr("Open in Default App")).clicked() {
            crate::open_with::open_default(std::slice::from_ref(&file.to_path_buf()));
            ui.close();
        }
        if ui.button(tr("Show in Finder")).clicked() {
            crate::open_with::reveal(std::slice::from_ref(&file.to_path_buf()));
            ui.close();
        }
        if ui.button(tr("Show in Falcon")).clicked() {
            // Eagle's Reveal in Eagle: the item selected in the main window.
            self.ws.viewer = None;
            self.ws.selected = vec![item.id.clone()];
            self.ws.anchor = Some(item.id.clone());
            self.ws.scroll_to = Some(item.id.clone());
            ui.ctx()
                .send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
            ui.close();
        }
        ui.separator();
        if ui.button(tr("Close Window")).clicked() {
            pw.close = true;
            ui.close();
        }
        act
    }

    /// Copy: the original on the clipboard as a file, as ⌘C does in the grid.
    fn copy_preview_file(&mut self, item: &Item, file: &std::path::Path) {
        let files = [file.to_path_buf()];
        if let Ok(mut clip) = arboard::Clipboard::new()
            && clip.set().file_list(&files).is_ok()
        {
            self.used(&files);
            self.flash_brief(trf(
                "Copied {name}",
                &[("name", &format!("{}.{}", item.name, item.ext))],
            ));
        }
    }
}

fn window_title(item: &Item) -> String {
    format!("{}.{}", item.name, item.ext)
}

impl PreviewWin {
    /// The window's title: the file name, with the position when the
    /// window holds several items.
    fn title(&self, item: &Item) -> String {
        if self.ids.len() > 1 {
            format!(
                "{} ({}/{})",
                window_title(item),
                self.index + 1,
                self.ids.len()
            )
        } else {
            window_title(item)
        }
    }
}

impl PreviewWin {
    /// The window's loader, taken out for the frame (made on the first),
    /// having caught up with what arrived and with an item changed on disk
    /// (`forgot`, the main loader's `forget_mark`).
    fn own_loader(&mut self, ctx: &egui::Context, id: &str, forgot: u64) -> Loader {
        let mut own = self
            .loader
            .take()
            .unwrap_or_else(|| Loader::with_workers(ctx, WINDOW_WORKERS));
        if self.seen.get(id).copied().unwrap_or(0) != forgot {
            own.forget(id);
            self.seen.insert(id.to_string(), forgot);
        }
        own.poll(ctx);
        own
    }

    /// The zoomable picture (or the thumbnail of a type with no viewer of
    /// its own) with its navigator, sharp at each zoom as in the main viewer
    /// (`ask_sharp`).
    /// Returns the zoom it was drawn at.
    #[allow(clippy::too_many_arguments)]
    fn picture(
        &mut self,
        ui: &mut Ui,
        resp: &egui::Response,
        tex: Option<TextureHandle>,
        item: &Item,
        root: &std::path::Path,
        full: Rect,
        hide_navigator: bool,
        loader: &mut Loader,
        jobs: &mut Vec<Job>,
    ) -> f32 {
        let ctx = ui.ctx().clone();
        let tf = self.tf;
        if falcon_library::psd::handles(&item.ext.to_lowercase()) && !self.psd_opened {
            self.psd_opened = true;
            self.psd.open(&item.id, item.original_path(root), &ctx);
        }
        self.psd.poll();
        let natural = if let Some((w, h)) = self.psd.size(&item.id) {
            tf.size(w as f32, h as f32)
        } else if item.width > 0 && item.height > 0 {
            tf.size(item.width as f32, item.height as f32)
        } else {
            tex.as_ref().map_or(Vec2::splat(512.0), |t| {
                tf.size(t.size_vec2().x, t.size_vec2().y)
            })
        };
        let fit = (full.width() / natural.x)
            .min(full.height() / natural.y)
            .min(1.0);
        if let Some(factor) = self.menu_zoom.take() {
            self.zoom =
                Some((self.zoom.unwrap_or(fit) * factor).clamp(logic::ZOOM_MIN, logic::ZOOM_MAX));
        }
        let scale = self.zoom.unwrap_or(fit);

        let (scroll, pinch, pointer) = ctx.input(|i| {
            (
                i.smooth_scroll_delta.y,
                i.zoom_delta(),
                i.pointer.hover_pos(),
            )
        });
        let factor = if pinch != 1.0 {
            pinch
        } else {
            (scroll / 200.0).exp()
        };
        if resp.hovered() && factor != 1.0 {
            let new = (scale * factor).clamp(logic::ZOOM_MIN, logic::ZOOM_MAX);
            if let Some(pos) = pointer {
                let off = pos - (full.center() + self.pan);
                self.pan += off - off * (new / scale);
            }
            self.zoom = Some(new);
        }
        if resp.dragged_by(egui::PointerButton::Primary) {
            self.pan += resp.drag_delta();
            self.zoom.get_or_insert(scale);
        }
        // Right-drag up or down zooms about where it was pressed and a
        // quick sideways swipe steps through the window's items, as in the
        // main viewer.
        let now = self.zoom.unwrap_or(fit);
        let (zoomed, swipe) =
            crate::ui::viewer::image::drive_gesture(ui, resp, &mut self.gesture, now);
        if let (Some(new), Some(g)) = (zoomed, &self.gesture) {
            let off = g.start - (full.center() + self.pan);
            self.pan += off - off * (new / now);
            self.zoom = Some(new);
        }
        if resp.double_clicked() {
            self.zoom = None;
        }
        let scale = self.zoom.unwrap_or(fit);
        if self.zoom.is_none() {
            self.pan = Vec2::ZERO;
        }
        let r = Rect::from_center_size(full.center() + self.pan, natural * scale);
        let plain = crate::anim::kind(&item.ext).is_none();
        let ask = SharpAsk {
            item,
            root,
            natural,
            r,
            area: full,
            tex: tex.as_ref(),
            tf,
            plain,
        };
        let sharp = ask_sharp(ui, loader, jobs, &self.psd, &mut self.region_view, &ask);
        match (&tex, loader.original(&item.id).filter(|_| sharp.original)) {
            (_, Some(o)) => paint_tiles(ui.painter(), o, r, full),
            (Some(tex), None) => match sharp.patch {
                Some(patch) => paint_patched(ui.painter(), tex.id(), r, patch),
                None if tf.is_identity() => {
                    ui.painter().image(
                        tex.id(),
                        r,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
                None => paint_transformed(ui.painter(), tex.id(), r, tf),
            },
            (None, None) => ext_placeholder(
                ui,
                Rect::from_center_size(full.center(), Vec2::splat(180.0)),
                &item.ext,
            ),
        }
        if !hide_navigator {
            self.navigator(ui, tex.as_ref(), natural, r, full);
        }
        if let Some(g) = &self.gesture {
            crate::ui::viewer::image::paint_trail(&ui.painter().with_clip_rect(full), g);
        }
        // The next frame shows the new item.
        match swipe {
            Outcome::Next => self.step(1),
            Outcome::Prev => self.step(-1),
            Outcome::None => {}
        }
        if swipe != Outcome::None {
            ui.ctx().request_repaint();
        }
        scale
    }

    /// The navigator of the image viewer: while the picture overflows the
    /// window, a small copy of it at the bottom right with a frame around
    /// the part on screen. Clicking it centres the view there; dragging
    /// moves the view along.
    fn navigator(
        &mut self,
        ui: &Ui,
        tex: Option<&TextureHandle>,
        natural: Vec2,
        r: Rect,
        area: Rect,
    ) {
        let Some(tex) = tex else { return };
        if !logic::navigator_shown((r.width(), r.height()), (area.width(), area.height())) {
            return;
        }
        let side = logic::NAVIGATOR_SIDE;
        let inset = Vec2::splat(logic::NAVIGATOR_INSET + side);
        let boxr = Rect::from_min_size(area.max - inset, Vec2::splat(side));
        let [px, py, pw, ph] = logic::navigator_picture((natural.x, natural.y), side);
        let pic = Rect::from_min_size(boxr.min + vec2(px, py), vec2(pw, ph));
        let [x0, y0, x1, y1] = logic::visible_part(
            [r.min.x, r.min.y, r.max.x, r.max.y],
            [area.min.x, area.min.y, area.max.x, area.max.y],
        );
        let frame =
            Rect::from_min_max(pic.lerp_inside(vec2(x0, y0)), pic.lerp_inside(vec2(x1, y1)));
        let frame = Rect::from_center_size(
            frame.center(),
            frame.size().max(Vec2::splat(logic::NAVIGATOR_MIN_FRAME)),
        );

        let resp = ui.interact(
            boxr,
            ui.scope_id().with("preview-navigator"),
            Sense::click_and_drag(),
        );
        if resp.drag_started() || resp.clicked() {
            let at = ui
                .input(|i| i.pointer.press_origin())
                .or(resp.interact_pointer_pos());
            self.nav_grab = at
                .filter(|p| frame.contains(*p))
                .map_or(Vec2::ZERO, |p| p - frame.center());
        }
        if (resp.dragged() || resp.clicked())
            && let Some(p) = resp.interact_pointer_pos()
        {
            let f = (p - self.nav_grab - pic.min) / pic.size();
            let pan = logic::pan_to_show(f.x, f.y, (r.width(), r.height()));
            let (px, py) =
                logic::clamp_pan(pan, (r.width(), r.height()), (area.width(), area.height()));
            self.pan = vec2(px, py);
            self.zoom = Some(r.width() / natural.x.max(1.0));
            ui.ctx().request_repaint();
        }
        if resp.hovered() {
            ui.ctx()
                .set_cursor_icon(if frame.contains(resp.hover_pos().unwrap_or_default()) {
                    egui::CursorIcon::Move
                } else {
                    egui::CursorIcon::Default
                });
        }

        let p = ui.painter().with_clip_rect(area);
        let round = egui::CornerRadius::same(6);
        p.rect_filled(boxr, round, Color32::from_black_alpha(102));
        if self.tf.is_identity() {
            p.image(
                tex.id(),
                pic,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::from_white_alpha(230),
            );
        } else {
            paint_transformed(&p, tex.id(), pic, self.tf);
        }
        // The picture outside the frame is dimmed.
        let dim = Color32::from_black_alpha(153);
        for part in [
            Rect::from_min_max(pic.min, Pos2::new(pic.max.x, frame.min.y)),
            Rect::from_min_max(Pos2::new(pic.min.x, frame.max.y), pic.max),
            Rect::from_min_max(
                Pos2::new(pic.min.x, frame.min.y),
                Pos2::new(frame.min.x, frame.max.y),
            ),
            Rect::from_min_max(
                Pos2::new(frame.max.x, frame.min.y),
                Pos2::new(pic.max.x, frame.max.y),
            ),
        ] {
            let part = part.intersect(pic);
            if part.is_positive() {
                p.rect_filled(part, 0.0, dim);
            }
        }
        let frame_round = (frame.size().min_elem() / 2.0).min(6.0);
        p.rect_stroke(
            frame,
            frame_round,
            egui::Stroke::new(1.0, Color32::WHITE),
            egui::StrokeKind::Inside,
        );
        p.rect_stroke(
            boxr,
            round,
            egui::Stroke::new(1.0, Color32::from_white_alpha(38)),
            egui::StrokeKind::Inside,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_acts_on_the_focused_window() {
        let window = |focused, gray| PreviewWin {
            focused,
            gray,
            ..PreviewWin::new(vec!["a".into()], 1)
        };
        let flags = |main: bool, w: &[PreviewWin]| (main, w[0].gray, w[1].gray);
        // A preview window has the focus: its flag, and the other's stays.
        let (mut main, mut wins) = (false, vec![window(false, false), window(true, true)]);
        assert!(
            gray_flag(main, &wins),
            "the checkmark shows the focused window's flag"
        );
        toggle_gray_flag(&mut main, &mut wins);
        assert_eq!(flags(main, &wins), (false, false, false));
        toggle_gray_flag(&mut main, &mut wins);
        assert_eq!(flags(main, &wins), (false, false, true));
        // The main window has it, or none has: the main window's flag.
        let (mut main, mut wins) = (true, vec![window(false, true), window(false, false)]);
        assert!(gray_flag(main, &wins));
        toggle_gray_flag(&mut main, &mut wins);
        assert_eq!(flags(main, &wins), (false, true, false));
        assert!(!gray_flag(main, &wins));
        // No preview windows at all.
        let mut main = false;
        toggle_gray_flag(&mut main, &mut []);
        assert!(main);
    }

    #[test]
    fn menu_zoom_goes_to_the_focused_window_only() {
        let mut wins = vec![
            PreviewWin::new(vec!["a".into()], 1),
            PreviewWin {
                focused: true,
                ..PreviewWin::new(vec!["b".into()], 2)
            },
        ];
        assert!(zoom_focused(&mut wins, 1.25));
        assert_eq!((wins[0].menu_zoom, wins[1].menu_zoom), (None, Some(1.25)));
        wins[1].focused = false;
        assert!(!zoom_focused(&mut wins, 0.8), "left to the main window");
        assert!(!zoom_focused(&mut [], 0.8));
    }

    #[test]
    fn stepping_keeps_the_focus() {
        let mut w = PreviewWin {
            focused: true,
            ..PreviewWin::new(vec!["a".into(), "b".into()], 1)
        };
        w.step(1);
        assert!(w.focused);
    }

    #[test]
    fn window_fits_the_picture() {
        assert_eq!(window_size((800.0, 600.0)), vec2(800.0, 600.0));
        assert_eq!(window_size((4000.0, 2000.0)), vec2(1000.0, 500.0));
        assert_eq!(window_size((100.0, 50.0)), vec2(320.0, 240.0));
        assert_eq!(window_size((0.0, 0.0)), vec2(320.0, 240.0));
    }

    #[test]
    fn turning_applies_to_the_picture_and_video_only() {
        let mut w = PreviewWin::new(vec!["a".into()], 1);
        assert!(w.turnable());
        w.custom = true;
        assert!(!w.turnable());
    }

    #[test]
    fn audio_stays_out_and_steps_stop_at_the_ends() {
        let items = [
            ("a".to_string(), "png".to_string()),
            ("b".to_string(), "MP3".to_string()),
            ("c".to_string(), "mp4".to_string()),
        ];
        let ids = window_items(&items);
        assert_eq!(ids, ["a", "c"]);
        let mut w = PreviewWin::new(ids, 1);
        w.step(-1);
        assert_eq!(w.id, "a");
        (w.zoom, w.on_top, w.opacity, w.gray) = (Some(2.0), true, 50, true);
        w.step(1);
        assert_eq!(
            (w.id.as_str(), w.index, w.zoom, w.on_top, w.opacity, w.gray),
            ("c", 1, None, true, 50, true)
        );
        w.step(1);
        assert_eq!(w.id, "c");
    }

    #[test]
    fn a_window_starts_in_colour() {
        assert!(!PreviewWin::new(vec!["a".into()], 1).gray);
    }

    #[test]
    fn the_window_loader_forgets_what_the_main_one_did() {
        let ctx = egui::Context::default();
        let mut main = Loader::with_workers(&ctx, 1);
        let mut w = PreviewWin::new(vec!["a".into()], 1);
        let own = w.own_loader(&ctx, "a", main.forget_mark("a"));
        assert_eq!(own.forget_mark("a"), 0, "nothing changed yet");
        main.forget("a");
        let own = w.own_loader(&ctx, "a", main.forget_mark("a"));
        let first = own.forget_mark("a");
        assert!(first > 0, "the item changed");
        w.loader = Some(own);
        let own = w.own_loader(&ctx, "a", main.forget_mark("a"));
        assert_eq!(own.forget_mark("a"), first, "only once for one change");
    }

    fn item(ext: &str, side: u32) -> Item {
        let json = format!(
            r#"{{"id":"a","name":"n","ext":"{ext}","width":{side},"height":{side},"size":1,"btime":0,"mtime":0,"modificationTime":0,"lastModified":0,"tags":[],"folders":[],"url":"","annotation":"","palettes":[],"isDeleted":false}}"#
        );
        serde_json::from_str(&json).unwrap()
    }

    /// One frame of the picture at actual size; the jobs asked for.
    fn draw_at_actual_size(w: &mut PreviewWin, item: &Item) -> Vec<Job> {
        let ctx = egui::Context::default();
        let mut loader = Loader::with_workers(&ctx, 1);
        let mut jobs = Vec::new();
        w.zoom = Some(1.0);
        let tex = ctx.load_texture(
            "t",
            egui::ColorImage::new([16, 16], vec![Color32::WHITE; 256]),
            egui::TextureOptions::LINEAR,
        );
        let mut out = ctx.run_ui(Default::default(), |ui| {
            let full = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 800.0));
            let resp = ui.interact(full, ui.scope_id().with("canvas"), Sense::click_and_drag());
            w.picture(
                ui,
                &resp,
                Some(tex.clone()),
                item,
                std::path::Path::new("/nowhere"),
                full,
                true,
                &mut loader,
                &mut jobs,
            );
        });
        out.textures_delta.clear();
        jobs
    }

    #[test]
    fn a_zoomed_picture_asks_for_its_original() {
        let mut w = PreviewWin::new(vec!["a".into()], 1);
        let jobs = draw_at_actual_size(&mut w, &item("jpg", 8000));
        assert!(
            jobs.iter().any(|j| j.key.1 == Tier::Original),
            "past the full tier, the tiles"
        );
    }

    #[test]
    fn a_zoomed_special_format_asks_for_its_part_on_screen() {
        let mut w = PreviewWin::new(vec!["a".into()], 1);
        draw_at_actual_size(&mut w, &item("ai", 8000));
        assert!(w.region_view.is_some(), "the redraw at the zoom shown");
    }

    #[test]
    fn a_view_turned_picture_stays_on_its_render() {
        let mut w = PreviewWin::new(vec!["a".into()], 1);
        w.tf = w.tf.rotated(1);
        draw_at_actual_size(&mut w, &item("ai", 8000));
        assert!(w.region_view.is_none());
        let jobs = draw_at_actual_size(&mut w, &item("jpg", 8000));
        assert!(!jobs.iter().any(|j| j.key.1 == Tier::Original));
    }
}
