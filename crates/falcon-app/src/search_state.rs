//! What the search box and filter bar remember between launches: the
//! search scope, which filters are pinned to the bar, and the Go to Folder
//! history. Kept with the app state, like Eagle's `localStorage` entries,
//! so it is shared by every library.

use std::collections::BTreeMap;

use falcon_library::search::SearchScope;

use crate::locale::tr_key;

/// One filter of the filter bar, in Eagle's default bar order. falcon's
/// Date chip stands for Eagle's Date Added and Date Modified filters (it
/// has a tab for each, and one for Date Created).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum FilterKind {
    Color,
    Tags,
    Folders,
    Shape,
    Rating,
    Types,
    Dimensions,
    Duration,
    Size,
    Comment,
    Note,
    Url,
    Date,
    Font,
    Bpm,
    Camera,
}

impl FilterKind {
    pub const ALL: [FilterKind; 16] = [
        FilterKind::Color,
        FilterKind::Tags,
        FilterKind::Folders,
        FilterKind::Shape,
        FilterKind::Rating,
        FilterKind::Types,
        FilterKind::Dimensions,
        FilterKind::Duration,
        FilterKind::Size,
        FilterKind::Comment,
        FilterKind::Note,
        FilterKind::Url,
        FilterKind::Date,
        FilterKind::Font,
        FilterKind::Bpm,
        FilterKind::Camera,
    ];

    /// The key the pin is saved under (Eagle's filter id).
    pub fn id(self) -> &'static str {
        match self {
            FilterKind::Color => "color",
            FilterKind::Tags => "tags",
            FilterKind::Folders => "folders",
            FilterKind::Shape => "shape",
            FilterKind::Rating => "rating",
            FilterKind::Types => "types",
            FilterKind::Dimensions => "resolution",
            FilterKind::Duration => "duration",
            FilterKind::Size => "size",
            FilterKind::Comment => "annotation",
            FilterKind::Note => "note",
            FilterKind::Url => "url",
            FilterKind::Date => "import",
            FilterKind::Font => "fontActivated",
            FilterKind::Bpm => "bpm",
            FilterKind::Camera => "camera",
        }
    }

    /// The chip's name, in English; show it with `tr`.
    pub fn label(self) -> &'static str {
        match self {
            FilterKind::Color => tr_key("Color"),
            FilterKind::Tags => tr_key("Tags"),
            FilterKind::Folders => tr_key("Folders"),
            FilterKind::Shape => tr_key("Shape"),
            FilterKind::Rating => tr_key("Rating"),
            FilterKind::Types => tr_key("Type"),
            FilterKind::Dimensions => tr_key("Dimensions"),
            FilterKind::Duration => tr_key("Duration"),
            FilterKind::Size => tr_key("Size"),
            FilterKind::Comment => tr_key("Comment"),
            FilterKind::Note => tr_key("Notes"),
            FilterKind::Url => tr_key("URL"),
            FilterKind::Date => tr_key("Date"),
            FilterKind::Font => tr_key("Font"),
            FilterKind::Bpm => tr_key("BPM"),
            FilterKind::Camera => tr_key("Camera"),
        }
    }

    /// Whether the chip sits in the bar before the user changes anything:
    /// Eagle pins Color, Tags, Folders, Shape, Rating and Type.
    pub fn pinned_by_default(self) -> bool {
        matches!(
            self,
            FilterKind::Color
                | FilterKind::Tags
                | FilterKind::Folders
                | FilterKind::Shape
                | FilterKind::Rating
                | FilterKind::Types
        )
    }
}

/// Remembered search and filter settings.
#[derive(serde::Serialize, serde::Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct SearchPrefs {
    /// The search box's Search Scope menu.
    pub scope: SearchScope,
    /// Pins the user changed, by [`FilterKind::id`]; the others keep
    /// [`FilterKind::pinned_by_default`].
    pub pinned: BTreeMap<String, bool>,
    /// The filter list in the order the user dragged it into, by
    /// [`FilterKind::id`] (Eagle's `eagle.filter.toolbar.orders`); empty
    /// means the default order.
    pub order: Vec<String>,
    /// Folders and smart folders opened from Go to Folder, newest first.
    pub folder_history: Vec<String>,
    pub smart_history: Vec<String>,
}

/// How many folders (and smart folders) Go to Folder remembers, as Eagle.
pub const HISTORY_LEN: usize = 200;

impl SearchPrefs {
    pub fn is_pinned(&self, kind: FilterKind) -> bool {
        self.pinned
            .get(kind.id())
            .copied()
            .unwrap_or_else(|| kind.pinned_by_default())
    }

    /// Pins or unpins a filter; the default needs no entry.
    pub fn set_pinned(&mut self, kind: FilterKind, on: bool) {
        if on == kind.pinned_by_default() {
            self.pinned.remove(kind.id());
        } else {
            self.pinned.insert(kind.id().to_string(), on);
        }
    }

    /// Every filter once: those named in `order` first, in that order
    /// (unknown ids and repeats ignored), then the rest in default order.
    pub fn ordered(&self) -> Vec<FilterKind> {
        let mut out: Vec<FilterKind> = Vec::with_capacity(FilterKind::ALL.len());
        for id in &self.order {
            if let Some(k) = FilterKind::ALL.into_iter().find(|k| k.id() == id)
                && !out.contains(&k)
            {
                out.push(k);
            }
        }
        let rest: Vec<FilterKind> = FilterKind::ALL
            .into_iter()
            .filter(|k| !out.contains(k))
            .collect();
        out.extend(rest);
        out
    }

    /// Moves `kind` to just before `before` (`None`: to the end) and
    /// stores the whole list, as Eagle does; the default order stores
    /// nothing.
    pub fn move_kind(&mut self, kind: FilterKind, before: Option<FilterKind>) {
        if before == Some(kind) {
            return;
        }
        let mut list = self.ordered();
        list.retain(|k| *k != kind);
        let at = before
            .and_then(|b| list.iter().position(|k| *k == b))
            .unwrap_or(list.len());
        list.insert(at, kind);
        self.order = if list == FilterKind::ALL {
            Vec::new()
        } else {
            list.iter().map(|k| k.id().to_string()).collect()
        };
    }
}

/// Puts `id` first in a Go to Folder history, without repeats, keeping at
/// most [`HISTORY_LEN`].
pub fn push_history(list: &mut Vec<String>, id: &str) {
    list.retain(|x| x != id);
    list.insert(0, id.to_string());
    list.truncate(HISTORY_LEN);
}

/// How long the search box waits after the last keystroke before the
/// typed text becomes the applied query. Eagle applies the search after a
/// short debounce; the exact value is not documented, so falcon uses 200 ms.
pub const SEARCH_DEBOUNCE: f64 = 0.2;

/// What the search box does with the text typed so far.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum SearchPoll {
    /// Nothing typed is waiting.
    Idle,
    /// Typed text is waiting for this many more seconds.
    Wait(f64),
    /// Apply the typed text as the query now.
    Apply,
}

/// The debounce rule of the search box: the typed text becomes the applied
/// query once it has been unchanged for [`SEARCH_DEBOUNCE`], or at once on
/// Return. A new keystroke restarts the delay; a programmatic change of the
/// query applies at once and drops any pending wait ([`SearchDebounce::reset`]).
/// Times are seconds on any monotonic clock.
#[derive(Clone, Copy, Default, Debug)]
pub struct SearchDebounce {
    changed_at: Option<f64>,
}

impl SearchDebounce {
    /// Decides what to do this frame. `edited` is whether the typed text
    /// changed this frame, `submitted` whether Return was pressed in the field.
    pub fn poll(&mut self, edited: bool, submitted: bool, now: f64) -> SearchPoll {
        if edited {
            self.changed_at = Some(now);
        }
        let Some(at) = self.changed_at else {
            return SearchPoll::Idle;
        };
        let left = at + SEARCH_DEBOUNCE - now;
        if submitted || left <= 0.0 {
            self.changed_at = None;
            SearchPoll::Apply
        } else {
            SearchPoll::Wait(left)
        }
    }

    /// Drops the pending wait, after the query was set from code.
    pub fn reset(&mut self) {
        self.changed_at = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pins_default_to_eagles_and_store_only_changes() {
        let mut p = SearchPrefs::default();
        let shown: Vec<_> = FilterKind::ALL
            .into_iter()
            .filter(|k| p.is_pinned(*k))
            .collect();
        assert_eq!(
            shown,
            [
                FilterKind::Color,
                FilterKind::Tags,
                FilterKind::Folders,
                FilterKind::Shape,
                FilterKind::Rating,
                FilterKind::Types
            ]
        );
        p.set_pinned(FilterKind::Size, true);
        p.set_pinned(FilterKind::Color, false);
        assert!(p.is_pinned(FilterKind::Size) && !p.is_pinned(FilterKind::Color));
        p.set_pinned(FilterKind::Color, true);
        assert_eq!(p.pinned.keys().collect::<Vec<_>>(), ["size"]);
        let ids: std::collections::HashSet<_> = FilterKind::ALL.iter().map(|k| k.id()).collect();
        assert_eq!(ids.len(), FilterKind::ALL.len());
    }

    #[test]
    fn history_is_newest_first_without_repeats() {
        let mut h = vec!["a".to_string(), "b".to_string()];
        push_history(&mut h, "b");
        assert_eq!(h, ["b", "a"]);
        for n in 0..300 {
            push_history(&mut h, &n.to_string());
        }
        assert_eq!(h.len(), HISTORY_LEN);
        assert_eq!(h[0], "299");
    }

    #[test]
    fn prefs_survive_a_round_trip_and_missing_fields() {
        let mut p = SearchPrefs::default();
        p.scope.comments = false;
        p.set_pinned(FilterKind::Bpm, true);
        let json = serde_json::to_string(&p).unwrap();
        assert_eq!(serde_json::from_str::<SearchPrefs>(&json).unwrap(), p);
        let old: SearchPrefs = serde_json::from_str("{}").unwrap();
        assert_eq!(old, SearchPrefs::default());
        assert!(old.scope.comments);
    }

    #[test]
    fn order_defaults_and_tolerates_bad_lists() {
        let mut p = SearchPrefs::default();
        assert_eq!(p.ordered(), FilterKind::ALL);
        p.order = ["bpm", "nope", "tags", "bpm"].map(String::from).to_vec();
        let o = p.ordered();
        assert_eq!(o.len(), FilterKind::ALL.len());
        assert_eq!(&o[..2], [FilterKind::Bpm, FilterKind::Tags]);
        assert_eq!(o[2], FilterKind::Color);
        assert_eq!(
            o.iter().collect::<std::collections::HashSet<_>>().len(),
            o.len()
        );
    }

    #[test]
    fn moving_a_kind_stores_the_full_order() {
        let mut p = SearchPrefs::default();
        p.move_kind(FilterKind::Color, Some(FilterKind::Rating));
        assert_eq!(
            &p.ordered()[..4],
            [
                FilterKind::Tags,
                FilterKind::Folders,
                FilterKind::Shape,
                FilterKind::Color
            ]
        );
        assert_eq!(p.order.len(), FilterKind::ALL.len());
        p.move_kind(FilterKind::Rating, Some(FilterKind::Tags));
        assert_eq!(p.ordered()[0], FilterKind::Rating);
        p.move_kind(FilterKind::Rating, None);
        assert_eq!(p.ordered().last(), Some(&FilterKind::Rating));
        p.move_kind(FilterKind::Rating, Some(FilterKind::Types));
        p.move_kind(FilterKind::Color, Some(FilterKind::Tags));
        assert!(p.order.is_empty());
        assert_eq!(p.ordered(), FilterKind::ALL);
        p.move_kind(FilterKind::Color, Some(FilterKind::Color));
        assert!(p.order.is_empty());
    }

    #[test]
    fn order_round_trips_and_is_optional() {
        let mut p = SearchPrefs::default();
        p.move_kind(FilterKind::Camera, Some(FilterKind::Color));
        let json = serde_json::to_string(&p).unwrap();
        assert_eq!(serde_json::from_str::<SearchPrefs>(&json).unwrap(), p);
        let old: SearchPrefs = serde_json::from_str(r#"{"pinned":{"size":true}}"#).unwrap();
        assert!(old.order.is_empty());
    }

    #[test]
    fn typed_text_applies_after_the_delay_not_before() {
        let mut d = SearchDebounce::default();
        assert_eq!(d.poll(false, false, 0.0), SearchPoll::Idle);
        assert!(
            matches!(d.poll(true, false, 1.0), SearchPoll::Wait(w) if (w - SEARCH_DEBOUNCE).abs() < 1e-9)
        );
        assert!(matches!(
            d.poll(false, false, 1.0 + SEARCH_DEBOUNCE / 2.0),
            SearchPoll::Wait(_)
        ));
        assert_eq!(
            d.poll(false, false, 1.0 + SEARCH_DEBOUNCE),
            SearchPoll::Apply
        );
        assert_eq!(d.poll(false, false, 5.0), SearchPoll::Idle);
    }

    #[test]
    fn return_applies_at_once() {
        let mut d = SearchDebounce::default();
        assert_eq!(d.poll(true, true, 1.0), SearchPoll::Apply);
        assert_eq!(d.poll(false, false, 1.0), SearchPoll::Idle);
        // Return with nothing pending does nothing.
        assert_eq!(d.poll(false, true, 2.0), SearchPoll::Idle);
    }

    #[test]
    fn a_new_keystroke_restarts_the_delay() {
        let mut d = SearchDebounce::default();
        d.poll(true, false, 0.0);
        assert!(matches!(d.poll(true, false, 0.15), SearchPoll::Wait(_)));
        assert!(matches!(d.poll(false, false, 0.25), SearchPoll::Wait(_)));
        assert_eq!(
            d.poll(false, false, 0.15 + SEARCH_DEBOUNCE),
            SearchPoll::Apply
        );
    }

    #[test]
    fn a_programmatic_set_drops_the_pending_wait() {
        let mut d = SearchDebounce::default();
        d.poll(true, false, 0.0);
        d.reset();
        assert_eq!(d.poll(false, false, 10.0), SearchPoll::Idle);
    }
}
