//! The viewer's crop tool and rotate and flip buttons. The rectangle math is plain
//! functions with tests; the drawing is an `impl App` block (this file is a
//! child module of `app`).

use eframe::egui::{
    self, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, vec2,
};
use falcon_library::model::Item;
use falcon_library::transform::{self, PixelRect};

use crate::app::image_edit::Op;
use crate::app::{Action, App};
use crate::icons as ic;
use crate::locale::tr;
use crate::theme::{self as t, font, mono};
use crate::ui::widgets::icon_button;

/// What a drag on the crop rectangle changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handle {
    Move,
    N,
    S,
    E,
    W,
    NE,
    NW,
    SE,
    SW,
}

impl Handle {
    pub fn cursor(self) -> egui::CursorIcon {
        use egui::CursorIcon as C;
        match self {
            Handle::Move => C::Move,
            Handle::N | Handle::S => C::ResizeVertical,
            Handle::E | Handle::W => C::ResizeHorizontal,
            Handle::NE | Handle::SW => C::ResizeNeSw,
            Handle::NW | Handle::SE => C::ResizeNwSe,
        }
    }
}

/// Smallest crop side, in image pixels.
pub const MIN_SIDE: f32 = 1.0;

/// Maps a rectangle in image pixels to the screen, for an image of size
/// `natural` drawn into `shown`.
pub fn to_screen(r: Rect, shown: Rect, natural: Vec2) -> Rect {
    let s = shown.width() / natural.x.max(1.0);
    Rect::from_min_max(
        shown.min + r.min.to_vec2() * s,
        shown.min + r.max.to_vec2() * s,
    )
}

/// Maps a screen point to image pixels (not clamped).
pub fn to_image(p: Pos2, shown: Rect, natural: Vec2) -> Pos2 {
    let s = shown.width().max(f32::EPSILON) / natural.x.max(1.0);
    Pos2::ZERO + (p - shown.min) / s
}

/// Which handle of the on-screen crop rectangle `r` is under `pos`: the
/// corners and edges within `tol` points, else the inside (move).
pub fn hit(r: Rect, pos: Pos2, tol: f32) -> Option<Handle> {
    if !r.expand(tol).contains(pos) {
        return None;
    }
    let near = |a: f32, b: f32| (a - b).abs() <= tol;
    let (l, rt, top, b) = (
        near(pos.x, r.left()),
        near(pos.x, r.right()),
        near(pos.y, r.top()),
        near(pos.y, r.bottom()),
    );
    Some(match (l, rt, top, b) {
        (true, _, true, _) => Handle::NW,
        (_, true, true, _) => Handle::NE,
        (true, _, _, true) => Handle::SW,
        (_, true, _, true) => Handle::SE,
        (true, ..) => Handle::W,
        (_, true, ..) => Handle::E,
        (_, _, true, _) => Handle::N,
        (.., true) => Handle::S,
        _ if r.contains(pos) => Handle::Move,
        _ => return None,
    })
}

/// The crop rectangle (image pixels) after dragging `handle` by `delta`
/// image pixels from `start`. It stays inside `bounds` (the image size) and
/// at least [`MIN_SIDE`] on each side; a move keeps the size.
pub fn drag(start: Rect, handle: Handle, delta: Vec2, bounds: Vec2) -> Rect {
    if handle == Handle::Move {
        let dx = delta.x.clamp(-start.min.x, bounds.x - start.max.x);
        let dy = delta.y.clamp(-start.min.y, bounds.y - start.max.y);
        return start.translate(vec2(dx, dy));
    }
    let mut r = start;
    let (west, east, north, south) = match handle {
        Handle::N => (false, false, true, false),
        Handle::S => (false, false, false, true),
        Handle::E => (false, true, false, false),
        Handle::W => (true, false, false, false),
        Handle::NE => (false, true, true, false),
        Handle::NW => (true, false, true, false),
        Handle::SE => (false, true, false, true),
        Handle::SW => (true, false, false, true),
        Handle::Move => unreachable!(),
    };
    if west {
        r.min.x = (start.min.x + delta.x).clamp(0.0, start.max.x - MIN_SIDE);
    }
    if east {
        r.max.x = (start.max.x + delta.x).clamp(start.min.x + MIN_SIDE, bounds.x);
    }
    if north {
        r.min.y = (start.min.y + delta.y).clamp(0.0, start.max.y - MIN_SIDE);
    }
    if south {
        r.max.y = (start.max.y + delta.y).clamp(start.min.y + MIN_SIDE, bounds.y);
    }
    r
}

/// Whole pixels for the library: edges rounded to the nearest pixel.
pub fn pixel_rect(r: Rect) -> PixelRect {
    let x = r.min.x.round().max(0.0) as u32;
    let y = r.min.y.round().max(0.0) as u32;
    let right = r.max.x.round().max(0.0) as u32;
    let bottom = r.max.y.round().max(0.0) as u32;
    PixelRect {
        x,
        y,
        width: right.saturating_sub(x).max(1),
        height: bottom.saturating_sub(y).max(1),
    }
}

/// The crop rectangle after the width and height fields are committed:
/// `width` and `height` (whole pixels, `None` to keep a side) replace the
/// sides, each at least 1 and at most the image size, and the top-left corner
/// stays put with the rectangle inside the image.
pub fn set_size(rect: Rect, width: Option<u32>, height: Option<u32>, bounds: Vec2) -> Rect {
    let w = width
        .map_or(rect.width(), |w| w as f32)
        .clamp(MIN_SIDE, bounds.x.max(MIN_SIDE));
    let h = height
        .map_or(rect.height(), |h| h as f32)
        .clamp(MIN_SIDE, bounds.y.max(MIN_SIDE));
    let w = w.min((bounds.x - rect.min.x).max(MIN_SIDE));
    let h = h.min((bounds.y - rect.min.y).max(MIN_SIDE));
    Rect::from_min_size(rect.min, vec2(w, h))
}

/// Eagle's smallest crop side, which its keys stop at.
pub const KEY_MIN_SIDE: f32 = 24.0;

/// What a key does to the open crop tool.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CropKey {
    Move(f32, f32),
    Resize(f32, f32),
    Save,
}

/// The crop tool's fixed keys, as Eagle hard-codes them: the arrows (and
/// bare W, A, S and D) move the box 1 px and with ⇧ 10 px; with ⌘ they resize
/// it 1 px and with ⌘⇧ 10 px; ⌘S saves. Page Up and Page Down also move it
/// 10 px, which Eagle doesn't do. `letters_free` says whether a bare letter
/// isn't bound to a command.
pub fn crop_key(key: egui::Key, m: egui::Modifiers, letters_free: bool) -> Option<CropKey> {
    use egui::Key as K;
    let m = crate::shortcuts::normalize(m);
    if m.alt || m.ctrl {
        return None;
    }
    let arrow = match key {
        K::ArrowLeft => Some((-1.0, 0.0)),
        K::ArrowRight => Some((1.0, 0.0)),
        K::ArrowUp => Some((0.0, -1.0)),
        K::ArrowDown => Some((0.0, 1.0)),
        _ => None,
    };
    if let Some((x, y)) = arrow {
        let n = if m.shift { 10.0 } else { 1.0 };
        return Some(if m.command {
            CropKey::Resize(x * n, y * n)
        } else {
            CropKey::Move(x * n, y * n)
        });
    }
    match (key, m.command, m.shift) {
        (K::S, true, false) => Some(CropKey::Save),
        (K::A, false, false) if letters_free => Some(CropKey::Move(-1.0, 0.0)),
        (K::D, false, false) if letters_free => Some(CropKey::Move(1.0, 0.0)),
        (K::W, false, false) if letters_free => Some(CropKey::Move(0.0, -1.0)),
        (K::S, false, false) if letters_free => Some(CropKey::Move(0.0, 1.0)),
        _ => None,
    }
}

/// `r` with its edges on whole pixels, which a key then moves.
fn whole(r: Rect) -> Rect {
    Rect::from_min_max(r.min.round(), r.max.round())
}

/// The rectangle after a resize key: the top-left corner stays and the right
/// and bottom edges move, stopping at the image and at [`KEY_MIN_SIDE`]. A
/// smaller rectangle, drawn with the mouse, isn't grown by a key that shrinks.
pub fn key_resize(rect: Rect, dx: f32, dy: f32, bounds: Vec2) -> Rect {
    let r = whole(rect);
    let side = |size: f32, by: f32, room: f32| {
        if by > 0.0 {
            (size + by).min(room)
        } else if by < 0.0 {
            (size + by).max(KEY_MIN_SIDE.min(size))
        } else {
            size
        }
    };
    Rect::from_min_size(
        r.min,
        vec2(
            side(r.width(), dx, bounds.x - r.min.x),
            side(r.height(), dy, bounds.y - r.min.y),
        ),
    )
}

/// A rotation and mirror of the picture the viewer draws, without touching
/// the file (the "preview only" rotate mode). The picture is mirrored
/// horizontally first when `mirror` is set, then turned clockwise by `turns`
/// quarter turns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ViewTransform {
    /// Clockwise quarter turns, 0 to 3.
    pub turns: u8,
    pub mirror: bool,
}

impl ViewTransform {
    pub fn is_identity(self) -> bool {
        self == ViewTransform::default()
    }

    /// After `n` more clockwise quarter turns (negative: anticlockwise).
    pub fn rotated(self, n: i32) -> ViewTransform {
        ViewTransform {
            turns: (self.turns as i32 + n).rem_euclid(4) as u8,
            ..self
        }
    }

    /// After mirroring what is on screen left to right.
    pub fn flipped_h(self) -> ViewTransform {
        ViewTransform {
            turns: (4 - self.turns) % 4,
            mirror: !self.mirror,
        }
    }

    /// After mirroring what is on screen top to bottom (a left-right mirror
    /// and a half turn).
    pub fn flipped_v(self) -> ViewTransform {
        self.flipped_h().rotated(2)
    }

    /// The size the picture is drawn at, from its file size.
    pub fn size(self, w: f32, h: f32) -> Vec2 {
        if self.turns % 2 == 1 {
            vec2(h, w)
        } else {
            vec2(w, h)
        }
    }

    /// Where each corner of the drawn rectangle (top-left, top-right,
    /// bottom-right, bottom-left) reads the texture, as (u, v).
    pub fn uv_corners(self) -> [(f32, f32); 4] {
        let base = if self.mirror {
            [(1.0, 0.0), (0.0, 0.0), (0.0, 1.0), (1.0, 1.0)]
        } else {
            [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]
        };
        let k = self.turns as usize % 4;
        std::array::from_fn(|i| base[(i + 4 - k) % 4])
    }
}

/// The crop tool's state while it is open.
#[derive(Debug, Clone)]
pub struct CropState {
    /// The rectangle in image pixels.
    pub rect: Rect,
    /// The drag in progress: handle and rectangle at its start.
    pub drag: Option<(Handle, Rect)>,
    /// Asking before the original is overwritten.
    pub confirming: bool,
    /// Text being typed in the width and height fields, while they have focus.
    pub fields: [Option<String>; 2],
    /// The image size, which the rectangle stays inside.
    pub bounds: Vec2,
    /// Until when the size readout stays up after a key, in `InputState::time`.
    pub readout_until: f64,
}

impl CropState {
    pub fn new(w: f32, h: f32) -> CropState {
        CropState {
            rect: Rect::from_min_size(Pos2::ZERO, vec2(w, h)),
            drag: None,
            confirming: false,
            fields: [None, None],
            bounds: vec2(w, h),
            readout_until: 0.0,
        }
    }

    /// Acts on the crop keys among `events` and takes them out, so nothing
    /// else reads them. While the tool asks to confirm or a handle is being
    /// dragged they change nothing. Returns whether the rectangle moved.
    pub fn take_keys(&mut self, events: &mut Vec<egui::Event>, letters_free: bool) -> bool {
        let mut moved = false;
        events.retain(|e| {
            let egui::Event::Key {
                key,
                pressed,
                modifiers,
                ..
            } = e
            else {
                return true;
            };
            let Some(act) = crop_key(*key, *modifiers, letters_free) else {
                return true;
            };
            if *pressed && self.drag.is_none() && !self.confirming {
                match act {
                    CropKey::Move(x, y) => {
                        self.rect = drag(whole(self.rect), Handle::Move, vec2(x, y), self.bounds);
                        moved = true;
                    }
                    CropKey::Resize(x, y) => {
                        self.rect = key_resize(self.rect, x, y, self.bounds);
                        moved = true;
                    }
                    CropKey::Save => self.confirming = true,
                }
            }
            false
        });
        moved
    }
}

impl App {
    /// Draws the crop rectangle over the image at `shown` and handles its
    /// drags. Returns true while the tool is open, so the viewer doesn't pan.
    pub(crate) fn crop_overlay(
        &mut self,
        ui: &mut Ui,
        item: &Item,
        shown: Rect,
        area: Rect,
    ) -> bool {
        let natural = vec2(item.width as f32, item.height as f32);
        let Some(crop) = self.ws.tools.crop.as_mut() else {
            return false;
        };
        let p = ui.painter().clone().with_clip_rect(area);
        let screen = to_screen(crop.rect, shown, natural);
        // Dim what will be cut away.
        let dim = Color32::from_black_alpha(150);
        for r in [
            Rect::from_min_max(shown.min, Pos2::new(shown.right(), screen.top())),
            Rect::from_min_max(Pos2::new(shown.left(), screen.bottom()), shown.max),
            Rect::from_min_max(
                Pos2::new(shown.left(), screen.top()),
                Pos2::new(screen.left(), screen.bottom()),
            ),
            Rect::from_min_max(
                Pos2::new(screen.right(), screen.top()),
                Pos2::new(shown.right(), screen.bottom()),
            ),
        ] {
            p.rect_filled(r, 0.0, dim);
        }
        p.rect_stroke(
            screen,
            0.0,
            Stroke::new(1.0, Color32::WHITE),
            StrokeKind::Outside,
        );
        for k in 1..3 {
            let f = k as f32 / 3.0;
            let x = screen.left() + screen.width() * f;
            let y = screen.top() + screen.height() * f;
            p.vline(
                x,
                screen.y_range(),
                Stroke::new(1.0, Color32::from_white_alpha(70)),
            );
            p.hline(
                screen.x_range(),
                y,
                Stroke::new(1.0, Color32::from_white_alpha(70)),
            );
        }
        for c in [
            screen.left_top(),
            screen.right_top(),
            screen.left_bottom(),
            screen.right_bottom(),
        ] {
            p.rect_filled(
                Rect::from_center_size(c, Vec2::splat(9.0)),
                1.0,
                Color32::WHITE,
            );
        }

        let resp = ui.interact(area, ui.scope_id().with("crop-canvas"), Sense::drag());
        let pos = ui.input(|i| i.pointer.interact_pos());
        if let Some(h) = pos.and_then(|p| hit(screen, p, 8.0)) {
            ui.ctx().set_cursor_icon(h.cursor());
        }
        if resp.drag_started()
            && let Some(h) = ui
                .input(|i| i.pointer.press_origin())
                .and_then(|p| hit(screen, p, 8.0))
        {
            crop.drag = Some((h, crop.rect));
        }
        if let Some((h, start)) = crop.drag {
            ui.ctx().set_cursor_icon(h.cursor());
            let total = resp.total_drag_delta().unwrap_or_default();
            let s = shown.width() / natural.x.max(1.0);
            crop.rect = drag(start, h, total / s.max(f32::EPSILON), natural);
        }
        if resp.drag_stopped() {
            crop.drag = None;
        }

        // Position and size readout under the rectangle, during a drag and
        // for a second after a key, as in Eagle.
        let left = crop.readout_until - ui.input(|i| i.time);
        if left > 0.0 {
            ui.ctx().request_repaint_after_secs(left as f32);
        }
        if crop.drag.is_some() || left > 0.0 {
            let px = pixel_rect(crop.rect);
            let label = format!("x:{} y:{}, W:{} H:{}", px.x, px.y, px.width, px.height);
            let g = ui.painter().layout_no_wrap(label, mono(12.0), t::p().text);
            let half = g.size().x / 2.0 + 6.0;
            let x = screen.center().x.clamp(
                area.left() + half.min(area.width() / 2.0),
                area.right() - half.min(area.width() / 2.0),
            );
            let at = Pos2::new(x, (screen.bottom() + 16.0).min(area.bottom() - 12.0));
            let bg = Rect::from_center_size(at, g.size() + vec2(12.0, 6.0));
            p.rect_filled(bg, CornerRadius::same(4), Color32::from_black_alpha(180));
            p.galley(bg.min + vec2(6.0, 3.0), g, t::p().text);
        }
        true
    }

    /// The crop tool's controls in the viewer bar, right-aligned at `right`.
    /// Returns the x left of what it drew.
    pub(crate) fn crop_bar(&mut self, ui: &mut Ui, item: &Item, right: f32, cy: f32) -> f32 {
        let Some(crop) = self.ws.tools.crop.as_mut() else {
            return right;
        };
        let button = |ui: &mut Ui, x: f32, w: f32, label: &str, primary: bool| {
            let r = Rect::from_center_size(Pos2::new(x - w / 2.0, cy), vec2(w, 26.0));
            let b =
                egui::Button::new(egui::RichText::new(label).color(t::p().text)).fill(if primary {
                    t::p().primary
                } else {
                    t::p().button
                });
            ui.put(r, b)
        };
        if crop.confirming {
            if button(ui, right, 130.0, tr("Replace Original"), true).clicked() {
                let rect = pixel_rect(crop.rect);
                self.ws
                    .actions
                    .push(Action::Edit(Op::Crop(item.id.clone(), rect)));
                self.ws.tools.crop = None;
                return right - 138.0;
            }
            if button(ui, right - 138.0, 70.0, tr("Back"), false).clicked() {
                crop.confirming = false;
            }
            let g = ui.painter().layout_no_wrap(
                tr("Cropping overwrites the original file and can't be undone").into(),
                font(12.0),
                t::p().text_muted,
            );
            let left = right - 216.0 - g.size().x;
            ui.painter()
                .galley(Pos2::new(left, cy - g.size().y / 2.0), g, t::p().text_muted);
            left - 8.0
        } else {
            if button(ui, right, 70.0, tr("Save"), true)
                .on_hover_text(tr("Save (Enter, ⇧C, ⌘S)"))
                .clicked()
            {
                crop.confirming = true;
            }
            if button(ui, right - 78.0, 80.0, tr("Save As"), false)
                .on_hover_text(tr("Save the crop as a new item"))
                .clicked()
            {
                let rect = pixel_rect(crop.rect);
                self.ws
                    .actions
                    .push(Action::Edit(Op::CropAsNew(item.id.clone(), rect)));
                self.ws.tools.crop = None;
                return right - 166.0;
            }
            if button(ui, right - 166.0, 70.0, tr("Cancel"), false)
                .on_hover_text(tr("Cancel (Esc)"))
                .clicked()
            {
                self.ws.tools.crop = None;
                return right - 244.0;
            }
            // Width and height of the rectangle in image pixels.
            let bounds = vec2(item.width as f32, item.height as f32);
            let px = pixel_rect(crop.rect);
            let mut edited = [None, None];
            let mut x = right - 244.0;
            for (i, (name, value)) in [("W", px.width), ("H", px.height)]
                .into_iter()
                .enumerate()
                .rev()
            {
                let id = ui.make_persistent_id(("crop-field", i));
                let mut text = crop.fields[i].clone().unwrap_or_else(|| value.to_string());
                let r = Rect::from_center_size(Pos2::new(x - 28.0, cy), vec2(56.0, 24.0));
                let resp = ui.put(
                    r,
                    egui::TextEdit::singleline(&mut text)
                        .id(id)
                        .font(mono(12.0))
                        .align(egui::Align2::CENTER_CENTER),
                );
                if resp.has_focus() || resp.lost_focus() {
                    crop.fields[i] = Some(text.clone());
                }
                if resp.lost_focus() {
                    let escaped = ui.input(|inp| inp.key_pressed(egui::Key::Escape));
                    if !escaped {
                        edited[i] = text.trim().parse::<u32>().ok();
                    }
                    crop.fields[i] = None;
                    // Enter in the width field moves on to the height field.
                    if i == 0 && ui.input(|inp| inp.key_pressed(egui::Key::Enter)) {
                        ui.memory_mut(|m| {
                            m.request_focus(ui.make_persistent_id(("crop-field", 1)))
                        });
                    }
                }
                let g = ui
                    .painter()
                    .layout_no_wrap(name.into(), font(12.0), t::p().text_muted);
                ui.painter().galley(
                    Pos2::new(r.left() - 4.0 - g.size().x, cy - g.size().y / 2.0),
                    g,
                    t::p().text_muted,
                );
                x = r.left() - 22.0;
            }
            if edited.iter().any(Option::is_some) {
                crop.rect = set_size(crop.rect, edited[0], edited[1], bounds);
            }
            x
        }
    }

    /// Rotate and crop buttons for the viewer bar, laid out leftwards from
    /// `x`. Returns the x where the next control can go.
    pub(crate) fn rotate_crop_buttons(
        &mut self,
        ui: &mut Ui,
        item: &Item,
        mut x: f32,
        cy: f32,
    ) -> f32 {
        if transform::can_crop(&item.ext) {
            let open = self.ws.tools.crop.is_some();
            if icon_button(ui, Pos2::new(x, cy), ic::CROP, 17.0, !open, tr("Crop")).clicked()
                && !open
            {
                self.start_crop(item);
            }
            x -= 30.0;
        }
        let keyed = |label: &str, cmd| self.shortcuts.tooltip(ui.ctx(), label, cmd);
        let (rotate_tip, flip_tip) = (
            keyed(tr("Rotate Left"), crate::shortcuts::Command::RotateLeft),
            format!(
                "{}\n{}",
                keyed(
                    tr("Flip Horizontal"),
                    crate::shortcuts::Command::FlipHorizontal
                ),
                tr("⇧-click: Flip Vertical")
            ),
        );
        if transform::can_rotate(&item.ext) {
            if icon_button(
                ui,
                Pos2::new(x, cy),
                ic::ARROW_CLOCKWISE,
                17.0,
                true,
                tr("Rotate Right"),
            )
            .clicked()
            {
                self.rotate_request(vec![item.id.clone()], 1);
            }
            x -= 30.0;
            if icon_button(
                ui,
                Pos2::new(x, cy),
                ic::ARROW_COUNTER_CLOCKWISE,
                17.0,
                true,
                &rotate_tip,
            )
            .clicked()
            {
                self.rotate_request(vec![item.id.clone()], -1);
            }
            x -= 30.0;
        }
        if transform::can_flip(&item.ext) {
            if icon_button(
                ui,
                Pos2::new(x, cy),
                ic::FLIP_HORIZONTAL,
                17.0,
                true,
                &flip_tip,
            )
            .clicked()
            {
                let flip = crate::app::image_edit::flip_for_click(ui.input(|i| i.modifiers.shift));
                self.flip_request(vec![item.id.clone()], flip);
            }
            x -= 30.0;
        }
        x
    }

    /// Rotates `ids` by `turns` quarter turns: in the preview-only mode, if
    /// they are just the image in the viewer, only how it is drawn; else the
    /// files.
    pub(crate) fn rotate_request(&mut self, ids: Vec<String>, turns: i32) {
        if self.preview_only(&ids) {
            self.image.tf = self.image.tf.rotated(turns);
        } else {
            self.ws.actions.push(Action::Edit(Op::Rotate(ids, turns)));
        }
    }

    /// Mirrors `ids`, as [`App::rotate_request`] rotates them.
    pub(crate) fn flip_request(&mut self, ids: Vec<String>, flip: transform::Flip) {
        if self.preview_only(&ids) {
            self.image.tf = if flip == transform::Flip::Horizontal {
                self.image.tf.flipped_h()
            } else {
                self.image.tf.flipped_v()
            };
        } else {
            self.ws.actions.push(Action::Edit(Op::Flip(ids, flip)));
        }
    }

    fn preview_only(&self, ids: &[String]) -> bool {
        self.prefs.rotate_mode == crate::prefs::RotateMode::Preview
            && matches!((ids, &self.ws.viewer), ([a], Some(v)) if a == v)
    }

    /// Opens the crop tool on the whole image. A preview-only rotation is
    /// dropped first: the rectangle is in file pixels.
    pub(crate) fn start_crop(&mut self, item: &Item) {
        if item.width > 0 && item.height > 0 && transform::can_crop(&item.ext) {
            self.image.tf = ViewTransform::default();
            self.ws.tools.comment_mode = false;
            self.ws.tools.crop = Some(CropState::new(item.width as f32, item.height as f32));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(Pos2::new(x, y), vec2(w, h))
    }

    #[test]
    fn screen_mapping_round_trips() {
        let shown = r(100.0, 50.0, 400.0, 200.0);
        let natural = vec2(2000.0, 1000.0);
        let s = to_screen(r(500.0, 250.0, 1000.0, 500.0), shown, natural);
        assert_eq!(s, r(200.0, 100.0, 200.0, 100.0));
        assert_eq!(
            to_image(Pos2::new(200.0, 100.0), shown, natural),
            Pos2::new(500.0, 250.0)
        );
    }

    #[test]
    fn handles_are_found_by_distance() {
        let s = r(100.0, 100.0, 200.0, 100.0);
        assert_eq!(hit(s, Pos2::new(101.0, 99.0), 8.0), Some(Handle::NW));
        assert_eq!(hit(s, Pos2::new(305.0, 205.0), 8.0), Some(Handle::SE));
        assert_eq!(hit(s, Pos2::new(200.0, 96.0), 8.0), Some(Handle::N));
        assert_eq!(hit(s, Pos2::new(296.0, 150.0), 8.0), Some(Handle::E));
        assert_eq!(hit(s, Pos2::new(200.0, 150.0), 8.0), Some(Handle::Move));
        assert_eq!(hit(s, Pos2::new(50.0, 150.0), 8.0), None);
    }

    #[test]
    fn drags_stay_inside_the_image() {
        let bounds = vec2(1000.0, 500.0);
        let start = r(100.0, 100.0, 300.0, 200.0);
        // Moving keeps the size and stops at the edges.
        assert_eq!(
            drag(start, Handle::Move, vec2(-500.0, 50.0), bounds),
            r(0.0, 150.0, 300.0, 200.0)
        );
        assert_eq!(
            drag(start, Handle::Move, vec2(900.0, 900.0), bounds),
            r(700.0, 300.0, 300.0, 200.0)
        );
        // Edges move alone and can't pass the opposite edge or the image.
        assert_eq!(
            drag(start, Handle::E, vec2(50.0, 30.0), bounds),
            r(100.0, 100.0, 350.0, 200.0)
        );
        assert_eq!(
            drag(start, Handle::W, vec2(-400.0, 0.0), bounds),
            r(0.0, 100.0, 400.0, 200.0)
        );
        assert_eq!(
            drag(start, Handle::W, vec2(1000.0, 0.0), bounds).width(),
            MIN_SIDE
        );
        assert_eq!(
            drag(start, Handle::SE, vec2(5000.0, 5000.0), bounds),
            r(100.0, 100.0, 900.0, 400.0)
        );
        assert_eq!(
            drag(start, Handle::NW, vec2(-10.0, -10.0), bounds),
            r(90.0, 90.0, 310.0, 210.0)
        );
    }

    #[test]
    fn typed_sizes_keep_the_corner_and_stay_inside() {
        let bounds = vec2(1000.0, 500.0);
        let start = r(100.0, 50.0, 300.0, 200.0);
        assert_eq!(
            set_size(start, Some(400), None, bounds),
            r(100.0, 50.0, 400.0, 200.0)
        );
        assert_eq!(
            set_size(start, None, Some(100), bounds),
            r(100.0, 50.0, 300.0, 100.0)
        );
        // Too large: to the image edge from the corner.
        assert_eq!(
            set_size(start, Some(5000), Some(5000), bounds),
            r(100.0, 50.0, 900.0, 450.0)
        );
        // Zero becomes one pixel.
        assert_eq!(
            set_size(start, Some(0), Some(0), bounds),
            r(100.0, 50.0, 1.0, 1.0)
        );
        assert_eq!(set_size(start, None, None, bounds), start);
    }

    fn key(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    #[test]
    fn crop_keys_are_eagles() {
        use egui::{Key as K, Modifiers as M};
        let cmd = M {
            command: true,
            mac_cmd: true,
            ..M::NONE
        };
        let cmd_shift = M { shift: true, ..cmd };
        let bare = |k| crop_key(k, M::NONE, true);
        assert_eq!(bare(K::ArrowLeft), Some(CropKey::Move(-1.0, 0.0)));
        assert_eq!(bare(K::ArrowDown), Some(CropKey::Move(0.0, 1.0)));
        assert_eq!(
            crop_key(K::ArrowRight, M::SHIFT, true),
            Some(CropKey::Move(10.0, 0.0))
        );
        assert_eq!(
            crop_key(K::ArrowUp, M::SHIFT, true),
            Some(CropKey::Move(0.0, -10.0))
        );
        assert_eq!(
            crop_key(K::ArrowRight, cmd, true),
            Some(CropKey::Resize(1.0, 0.0))
        );
        assert_eq!(
            crop_key(K::ArrowUp, cmd, true),
            Some(CropKey::Resize(0.0, -1.0))
        );
        assert_eq!(
            crop_key(K::ArrowLeft, cmd_shift, true),
            Some(CropKey::Resize(-10.0, 0.0))
        );
        assert_eq!(
            crop_key(K::ArrowDown, cmd_shift, true),
            Some(CropKey::Resize(0.0, 10.0))
        );
        assert_eq!(crop_key(K::S, cmd, true), Some(CropKey::Save));
        // The letters are arrows too, unless a command has them.
        assert_eq!(bare(K::W), Some(CropKey::Move(0.0, -1.0)));
        assert_eq!(bare(K::S), Some(CropKey::Move(0.0, 1.0)));
        assert_eq!(crop_key(K::S, M::NONE, false), None);
        assert_eq!(crop_key(K::S, cmd, false), Some(CropKey::Save));
        // ⌥ and other keys are left alone.
        assert_eq!(crop_key(K::ArrowLeft, M::ALT, true), None);
        assert_eq!(bare(K::C), None);
    }

    #[test]
    fn crop_resize_keys_move_the_far_edges() {
        let bounds = vec2(100.0, 100.0);
        let start = r(10.0, 20.0, 50.0, 40.0);
        assert_eq!(
            key_resize(start, 1.0, 0.0, bounds),
            r(10.0, 20.0, 51.0, 40.0)
        );
        assert_eq!(
            key_resize(start, 0.0, -10.0, bounds),
            r(10.0, 20.0, 50.0, 30.0)
        );
        // They stop at the image and at Eagle's smallest side.
        assert_eq!(
            key_resize(start, 500.0, 500.0, bounds),
            r(10.0, 20.0, 90.0, 80.0)
        );
        assert_eq!(
            key_resize(r(0.0, 0.0, 30.0, 30.0), -10.0, -10.0, bounds),
            r(0.0, 0.0, 24.0, 24.0)
        );
        // A box smaller than that isn't grown by shrinking it.
        assert_eq!(
            key_resize(r(0.0, 0.0, 10.0, 10.0), -1.0, -1.0, bounds),
            r(0.0, 0.0, 10.0, 10.0)
        );
        // Off whole pixels (after a mouse drag), they land on whole pixels.
        assert_eq!(
            key_resize(r(1.4, 1.4, 50.0, 50.0), 1.0, 0.0, bounds),
            r(1.0, 1.0, 51.0, 50.0)
        );
    }

    #[test]
    fn crop_state_takes_its_keys_from_the_events() {
        use egui::{Key as K, Modifiers as M};
        let mut crop = CropState::new(100.0, 80.0);
        crop.rect = r(10.0, 10.0, 50.0, 50.0);
        let other = key(K::C, M::NONE);
        let mut events = vec![
            key(K::ArrowRight, M::NONE),
            key(K::ArrowDown, M::SHIFT),
            other.clone(),
            egui::Event::Text("x".into()),
        ];
        assert!(crop.take_keys(&mut events, true));
        assert_eq!(crop.rect, r(11.0, 20.0, 50.0, 50.0));
        assert_eq!(
            events,
            [other, egui::Event::Text("x".into())],
            "only the crop keys are taken"
        );

        // A move stops at the image and keeps the size.
        let mut events = vec![key(K::ArrowDown, M::SHIFT), key(K::ArrowDown, M::SHIFT)];
        crop.take_keys(&mut events, true);
        assert_eq!(crop.rect, r(11.0, 30.0, 50.0, 50.0));

        // ⌘S asks to confirm, as the Save button does; then the box stays put
        // and the keys are still taken.
        let cmd = M {
            command: true,
            mac_cmd: true,
            ..M::NONE
        };
        assert!(!crop.take_keys(&mut vec![key(K::S, cmd)], true));
        assert!(crop.confirming);
        let mut events = vec![key(K::ArrowLeft, M::NONE)];
        assert!(!crop.take_keys(&mut events, true));
        assert!(events.is_empty());
        assert_eq!(crop.rect, r(11.0, 30.0, 50.0, 50.0));
    }

    #[test]
    fn view_transforms_compose() {
        let id = ViewTransform::default();
        assert!(id.is_identity());
        assert_eq!(id.rotated(1).rotated(1).rotated(2), id);
        assert_eq!(
            id.rotated(-1),
            ViewTransform {
                turns: 3,
                mirror: false
            }
        );
        // A flip twice is nothing, in either direction and after turns.
        assert!(id.flipped_h().flipped_h().is_identity());
        assert!(id.flipped_v().flipped_v().is_identity());
        assert!(
            id.rotated(1)
                .flipped_h()
                .flipped_h()
                .rotated(-1)
                .is_identity()
        );
        // Both mirrors are a half turn.
        assert_eq!(id.flipped_h().flipped_v(), id.rotated(2));
        // On-screen flips: after a quarter turn, ⇧F still mirrors left to right.
        let t = id.rotated(1).flipped_h();
        assert_eq!(
            t,
            ViewTransform {
                turns: 3,
                mirror: true
            }
        );
    }

    #[test]
    fn view_transform_sizes_and_corners() {
        assert_eq!(ViewTransform::default().size(30.0, 10.0), vec2(30.0, 10.0));
        assert_eq!(
            ViewTransform::default().rotated(1).size(30.0, 10.0),
            vec2(10.0, 30.0)
        );
        assert_eq!(
            ViewTransform::default().rotated(2).size(30.0, 10.0),
            vec2(30.0, 10.0)
        );
        assert_eq!(
            ViewTransform::default()
                .flipped_h()
                .rotated(3)
                .size(30.0, 10.0),
            vec2(10.0, 30.0)
        );
        // Identity reads the texture as is; a clockwise turn shows its bottom-left at the top-left.
        assert_eq!(
            ViewTransform::default().uv_corners(),
            [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]
        );
        assert_eq!(
            ViewTransform::default().rotated(1).uv_corners()[0],
            (0.0, 1.0)
        );
        assert_eq!(
            ViewTransform::default().flipped_h().uv_corners()[0],
            (1.0, 0.0)
        );
        // A vertical flip shows the bottom row at the top.
        assert_eq!(
            ViewTransform::default().flipped_v().uv_corners(),
            [(0.0, 1.0), (1.0, 1.0), (1.0, 0.0), (0.0, 0.0)]
        );
    }

    #[test]
    fn pixel_rects_round_edges() {
        assert_eq!(
            pixel_rect(r(10.4, 0.6, 99.8, 50.0)),
            PixelRect {
                x: 10,
                y: 1,
                width: 100,
                height: 50
            }
        );
        assert_eq!(pixel_rect(r(5.0, 5.0, 0.2, 0.2)).width, 1);
    }
}
