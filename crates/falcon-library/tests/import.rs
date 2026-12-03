use std::fs;
use std::path::{Path, PathBuf};

use falcon_library::import::ImportOptions;
use falcon_library::{Library, palette};
use image::{ImageFormat, Rgb, RgbImage};

fn fixture() -> Option<PathBuf> {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/Assets.library");
    if p.is_dir() {
        Some(p)
    } else {
        eprintln!("fixture absent, skipping");
        None
    }
}

/// Copies the fixture into `tmp` and opens the copy.
fn scratch(tmp: &Path) -> Option<Library> {
    let p = fixture()?;
    let copy = tmp.join("Copy.library");
    Library::open(p).unwrap().save_to(&copy).unwrap();
    Some(Library::open(copy).unwrap())
}

/// A gradient so the encoder has something to chew on.
fn make_png(path: &Path, w: u32, h: u32) {
    let img = RgbImage::from_fn(w, h, |x, y| {
        Rgb([(x * 255 / w) as u8, (y * 255 / h) as u8, 90])
    });
    img.save_with_format(path, ImageFormat::Png).unwrap();
}

const SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><rect width="40" height="20" fill="#e03030"/></svg>"##;

fn webp_size(path: &Path) -> (u32, u32) {
    let bytes = fs::read(path).unwrap();
    assert_eq!(&bytes[..4], b"RIFF");
    assert_eq!(&bytes[8..12], b"WEBP", "thumbnail bytes are WebP");
    let img = image::load_from_memory_with_format(&bytes, ImageFormat::WebP).unwrap();
    (img.width(), img.height())
}

fn opts() -> ImportOptions {
    ImportOptions {
        palette: false,
        ..Default::default()
    }
}

#[test]
fn imports_large_png() {
    let tmp = tempfile::tempdir().unwrap();
    let Some(mut lib) = scratch(tmp.path()) else {
        return;
    };
    let before = lib.items().len();
    let folder = lib.all_folders()[0].id.clone();
    let src = tmp.path().join("big%pic?.png");
    make_png(&src, 2000, 1000);
    let past = filetime::FileTime::from_unix_time(1_600_000_000, 0);
    filetime::set_file_mtime(&src, past).unwrap();

    let o = ImportOptions {
        folders: vec![folder.clone()],
        tags: vec!["t1".into()],
        annotation: "note".into(),
        ..opts()
    };
    let id = lib.import_file(&src, &o).unwrap();

    let item = lib.item(&id).unwrap();
    assert_eq!((item.name.as_str(), item.ext.as_str()), ("bigpic", "png"));
    assert_eq!((item.width, item.height), (2000, 1000));
    assert_eq!(item.size, fs::metadata(&src).unwrap().len());
    assert_eq!(item.mtime, 1_600_000_000_000);
    assert!(item.btime > 0);
    assert_eq!(item.tags, ["t1"]);
    assert_eq!(item.folders, [folder]);
    assert_eq!(item.annotation, "note");
    assert!(!item.is_deleted);
    assert_eq!((item.no_thumbnail, item.remove_thumbnail), (None, None));
    assert!(item.last_modified >= item.modification_time);
    assert!(item.palettes.is_empty());

    // Original keeps the source mtime; thumbnail is WebP with a 320 short side.
    let raw = item.original_path(lib.root());
    assert_eq!(
        filetime::FileTime::from_last_modification_time(&fs::metadata(&raw).unwrap()),
        past
    );
    let thumb = item.thumbnail_path(lib.root()).expect("thumbnail written");
    assert!(thumb.to_str().unwrap().ends_with("bigpic_thumbnail.png"));
    assert_eq!(webp_size(&thumb), (640, 320));

    // mtime.json
    assert_eq!(lib.mtime.all, Some(before as u64 + 1));
    assert!(
        lib.mtime
            .entries
            .iter()
            .any(|(i, t)| *i == id && *t == item.last_modified)
    );

    // Everything survives a reload, and the JSON on disk is compact.
    let again = Library::open(lib.root()).unwrap();
    assert_eq!(again.item(&id), lib.item(&id));
    assert_eq!(again.mtime, lib.mtime);
    assert_eq!(again.mtime.all, Some(again.items().len() as u64));
    let json = fs::read_to_string(item.info_dir(lib.root()).join("metadata.json")).unwrap();
    assert!(json.starts_with("{\"id\":\"") && !json.ends_with('\n'));
}

#[test]
fn small_png_has_no_thumbnail() {
    let tmp = tempfile::tempdir().unwrap();
    let Some(mut lib) = scratch(tmp.path()) else {
        return;
    };
    let src = tmp.path().join("small.png");
    make_png(&src, 300, 200);
    let id = lib.import_file(&src, &opts()).unwrap();
    let item = lib.item(&id).unwrap();
    assert_eq!((item.width, item.height), (300, 200));
    assert_eq!(item.no_thumbnail, Some(true));
    assert_eq!(item.remove_thumbnail, None);
    assert!(item.thumbnail_path(lib.root()).is_none());
    assert!(item.original_path(lib.root()).is_file());
}

#[test]
fn small_svg_removes_thumbnail() {
    let tmp = tempfile::tempdir().unwrap();
    let Some(mut lib) = scratch(tmp.path()) else {
        return;
    };
    let src = tmp.path().join("shape.svg");
    fs::write(&src, SVG).unwrap();
    let id = lib.import_file(&src, &opts()).unwrap();
    let item = lib.item(&id).unwrap();
    assert_eq!((item.width, item.height), (40, 20));
    assert_eq!(
        (item.no_thumbnail, item.remove_thumbnail),
        (Some(true), Some(true))
    );
    assert!(item.thumbnail_path(lib.root()).is_none());
}

#[test]
fn large_svg_keeps_thumbnail() {
    let tmp = tempfile::tempdir().unwrap();
    let Some(mut lib) = scratch(tmp.path()) else {
        return;
    };
    let src = tmp.path().join("big.svg");
    let pad = " ".repeat(100_000);
    fs::write(&src, SVG.replace("<rect", &format!("{pad}<rect"))).unwrap();
    let id = lib.import_file(&src, &opts()).unwrap();
    let item = lib.item(&id).unwrap();
    assert_eq!((item.no_thumbnail, item.remove_thumbnail), (None, None));
    // 40x20 is under the limit on its long side, so it is not resized.
    assert_eq!(
        webp_size(&item.thumbnail_path(lib.root()).unwrap()),
        (40, 20)
    );
}

#[test]
fn unsupported_format_imports_bare() {
    let tmp = tempfile::tempdir().unwrap();
    let Some(mut lib) = scratch(tmp.path()) else {
        return;
    };
    let src = tmp.path().join("notes.txt");
    fs::write(&src, "hello").unwrap();
    let id = lib.import_file(&src, &ImportOptions::default()).unwrap();
    let item = lib.item(&id).unwrap();
    assert_eq!((item.width, item.height), (0, 0));
    assert!(item.palettes.is_empty() && item.thumbnail_path(lib.root()).is_none());
}

#[test]
fn rejects_bad_input() {
    let tmp = tempfile::tempdir().unwrap();
    let Some(mut lib) = scratch(tmp.path()) else {
        return;
    };
    let before = lib.items().len();
    let empty = tmp.path().join("empty.png");
    fs::write(&empty, "").unwrap();
    assert!(lib.import_file(&empty, &opts()).is_err());
    assert!(
        lib.import_file(tmp.path().join("missing.png"), &opts())
            .is_err()
    );
    let src = tmp.path().join("a.png");
    make_png(&src, 10, 10);
    let o = ImportOptions {
        folders: vec!["NOSUCHFOLDER".into()],
        ..opts()
    };
    assert!(lib.import_file(&src, &o).is_err());
    assert_eq!(lib.items().len(), before);
    assert_eq!(
        fs::read_dir(lib.root().join("images")).unwrap().count(),
        before
    );
}

#[test]
fn batch_times_increase() {
    let tmp = tempfile::tempdir().unwrap();
    let Some(mut lib) = scratch(tmp.path()) else {
        return;
    };
    let src = tmp.path().join("a.png");
    make_png(&src, 10, 10);
    let ids: Vec<String> = (0..5)
        .map(|_| lib.import_file(&src, &opts()).unwrap())
        .collect();
    let times: Vec<u64> = ids
        .iter()
        .map(|i| lib.item(i).unwrap().modification_time)
        .collect();
    assert!(times.windows(2).all(|w| w[0] < w[1]), "{times:?}");
    assert_eq!(lib.mtime.all, Some(lib.items().len() as u64));
}

/// Runs only once `palette::extract` is implemented.
#[test]
fn palette_is_extracted_when_available() {
    let probe = std::panic::catch_unwind(|| {
        palette::extract(&image::DynamicImage::ImageRgb8(RgbImage::new(4, 4)))
    });
    if probe.is_err() {
        eprintln!("palette::extract not implemented yet, skipping");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let Some(mut lib) = scratch(tmp.path()) else {
        return;
    };
    let png = tmp.path().join("p.png");
    make_png(&png, 2000, 1000);
    let svg = tmp.path().join("s.svg");
    fs::write(&svg, SVG).unwrap();
    for src in [png, svg] {
        let id = lib.import_file(&src, &ImportOptions::default()).unwrap();
        assert!(!lib.item(&id).unwrap().palettes.is_empty(), "{src:?}");
    }
}

#[test]
fn editing_renames_files_and_trashes() {
    let Some(src) = fixture() else { return };
    let tmp = tempfile::tempdir().unwrap();
    let dest = tmp.path().join("Edit.library");
    Library::open(&src).unwrap().save_to(&dest).unwrap();
    let mut lib = Library::open(&dest).unwrap();

    let mut item = lib
        .items()
        .iter()
        .find(|i| i.thumbnail_path(lib.root()).is_some())
        .unwrap()
        .clone();
    let before = item.last_modified;
    item.name = "Renamed: item".into();
    item.tags.push("edited".into());
    lib.update_item(item.clone()).unwrap();

    let reopened = Library::open(&dest).unwrap();
    let got = reopened.item(&item.id).unwrap();
    assert_eq!(got.name, "Renamed item");
    assert!(got.tags.contains(&"edited".to_string()));
    assert!(got.last_modified > before);
    assert!(got.original_path(reopened.root()).is_file());
    assert!(got.thumbnail_path(reopened.root()).is_some());

    lib.set_trashed(std::slice::from_ref(&item.id), true)
        .unwrap();
    let got = Library::open(&dest)
        .unwrap()
        .item(&item.id)
        .unwrap()
        .clone();
    assert!(got.is_deleted);
    assert!(got.extra.contains_key("deletedTime"));

    lib.record_tag_use(&["edited".into()]).unwrap();
    assert_eq!(Library::open(&dest).unwrap().tags.history_tags[0], "edited");
}

#[test]
fn folders_create_rename_delete() {
    let Some(src) = fixture() else { return };
    let tmp = tempfile::tempdir().unwrap();
    let dest = tmp.path().join("Folders.library");
    Library::open(&src).unwrap().save_to(&dest).unwrap();
    let mut lib = Library::open(&dest).unwrap();

    let parent = lib.create_folder(None, "Parent").unwrap();
    let child = lib.create_folder(Some(&parent), "Child").unwrap();
    lib.rename_folder(&child, "Renamed").unwrap();
    let mut item = lib.items()[0].clone();
    item.folders = vec![child.clone()];
    lib.update_item(item.clone()).unwrap();

    let reopened = Library::open(&dest).unwrap();
    assert!(reopened.folder_ids().contains(child.as_str()));
    assert_eq!(
        reopened
            .all_folders()
            .iter()
            .find(|f| f.id == child)
            .unwrap()
            .name,
        "Renamed"
    );

    lib.delete_folder(&parent).unwrap();
    let reopened = Library::open(&dest).unwrap();
    assert!(!reopened.folder_ids().contains(parent.as_str()));
    let got = reopened.item(&item.id).unwrap();
    assert!(got.folders.is_empty());
    assert!(got.is_deleted);
}

#[test]
fn emptying_the_trash_removes_files() {
    let Some(src) = fixture() else { return };
    let tmp = tempfile::tempdir().unwrap();
    let dest = tmp.path().join("Trash.library");
    Library::open(&src).unwrap().save_to(&dest).unwrap();
    let mut lib = Library::open(&dest).unwrap();
    let ids: Vec<String> = lib.items().iter().take(2).map(|i| i.id.clone()).collect();
    let dir = lib.item(&ids[0]).unwrap().info_dir(lib.root());
    lib.set_trashed(&ids, true).unwrap();
    assert_eq!(lib.empty_trash().unwrap(), 2);
    assert!(!dir.exists());
    let reopened = Library::open(&dest).unwrap();
    assert_eq!(reopened.items().len(), 89);
    assert_eq!(reopened.mtime.all, Some(89));
    assert!(
        reopened
            .mtime
            .entries
            .iter()
            .all(|(id, _)| !ids.contains(id))
    );
}

#[cfg(target_os = "macos")]
#[test]
fn quicklook_formats_get_thumbnails() {
    let Some(src) = fixture() else { return };
    let tmp = tempfile::tempdir().unwrap();
    let dest = tmp.path().join("QL.library");
    Library::open(&src).unwrap().save_to(&dest).unwrap();
    let mut lib = Library::open(&dest).unwrap();
    let eagle = lib.items().iter().find(|i| i.ext == "pdf").unwrap().clone();
    let pdf = tmp.path().join("seal.pdf");
    std::fs::copy(eagle.original_path(lib.root()), &pdf).unwrap();

    let id = lib.import_file(&pdf, &ImportOptions::default()).unwrap();
    let item = lib.item(&id).unwrap();
    let thumb = item.thumbnail_path(lib.root()).expect("thumbnail");
    let img = falcon_library::thumbnail::decode(&thumb).unwrap();
    assert_eq!(img.width().min(img.height()), 480); // documents use the 480 limit
    // QuickLook truncates the scaled side where Eagle rounds, so allow 1 px.
    assert_eq!(item.width.max(item.height), eagle.width.max(eagle.height));
    assert!(item.width.abs_diff(eagle.width) <= 1 && item.height.abs_diff(eagle.height) <= 1);
    assert!(!item.palettes.is_empty());
    eprintln!("eagle {:?}\nours  {:?}", eagle.palettes, item.palettes);
}

/// A web archive is thumbnailed from its unpacked page: QuickLook has no
/// MHTML renderer, so without the unpacking there would be no thumbnail.
/// The render shows the archive's style sheet (the light blue page) and
/// its image (the red square), and the item gets Eagle's 1440 × 900.
#[cfg(target_os = "macos")]
#[test]
fn mhtml_archives_get_thumbnails_from_their_page() {
    let tmp = tempfile::tempdir().unwrap();
    let mut lib = Library::create(tmp.path().join("Web.library")).unwrap();
    let src = tmp.path().join("cafe.mhtml");
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/mhtml/chrome.mhtml"),
        &src,
    )
    .unwrap();
    let id = lib.import_file(&src, &ImportOptions::default()).unwrap();
    let item = lib.item(&id).unwrap();
    assert_eq!((item.width, item.height), (1440, 900));
    let thumb = item.thumbnail_path(lib.root()).expect("thumbnail");
    let img = falcon_library::thumbnail::decode(&thumb).unwrap().to_rgb8();
    let ratio = f64::from(img.width()) / f64::from(img.height());
    assert!(
        (ratio - 1.6).abs() < 0.02,
        "cut to 16:10, got {}x{}",
        img.width(),
        img.height()
    );
    let near = |p: &Rgb<u8>, c: [u8; 3]| p.0.iter().zip(c).all(|(a, b)| a.abs_diff(b) < 24);
    assert!(
        near(
            img.get_pixel(img.width() - 2, img.height() - 2),
            [200, 230, 255]
        ),
        "the archive's CSS applies"
    );
    assert!(
        img.pixels().any(|p| near(p, [255, 0, 0])),
        "the archive's image shows"
    );
    // The original stays where it was, untouched.
    assert_eq!(
        fs::read(&src).unwrap(),
        fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/mhtml/chrome.mhtml"))
            .unwrap()
    );
}

#[test]
fn tags_rename_merge_and_delete() {
    let Some(src) = fixture() else { return };
    let tmp = tempfile::tempdir().unwrap();
    let dest = tmp.path().join("Tags.library");
    Library::open(&src).unwrap().save_to(&dest).unwrap();
    let mut lib = Library::open(&dest).unwrap();
    let count = |lib: &Library, t: &str| {
        lib.items()
            .iter()
            .filter(|i| i.tags.iter().any(|x| x == t))
            .count()
    };
    let (glyph, logo) = (count(&lib, "glyph"), count(&lib, "logo"));
    assert!(glyph > 0 && logo > 0);

    lib.set_tag_starred("glyph", true).unwrap();
    assert_eq!(lib.rename_tag("glyph", "letter").unwrap(), glyph);
    let lib2 = Library::open(&dest).unwrap();
    assert_eq!(count(&lib2, "glyph"), 0);
    assert_eq!(count(&lib2, "letter"), glyph);
    assert_eq!(lib2.tags.starred_tags, ["letter"]);

    // Merging: items with both end up with one copy.
    lib.rename_tag("letter", "logo").unwrap();
    let lib3 = Library::open(&dest).unwrap();
    assert!(
        lib3.items()
            .iter()
            .all(|i| i.tags.iter().filter(|t| *t == "logo").count() <= 1)
    );

    let n = count(&lib3, "logo");
    assert_eq!(lib.delete_tag("logo").unwrap(), n);
    assert_eq!(count(&Library::open(&dest).unwrap(), "logo"), 0);
}

#[test]
fn folders_move_and_quick_access() {
    let Some(src) = fixture() else { return };
    let tmp = tempfile::tempdir().unwrap();
    let dest = tmp.path().join("Move.library");
    Library::open(&src).unwrap().save_to(&dest).unwrap();
    let mut lib = Library::open(&dest).unwrap();
    let a = lib.create_folder(None, "A").unwrap();
    let b = lib.create_folder(None, "B").unwrap();
    lib.move_folder(&b, Some(&a)).unwrap();
    assert!(lib.move_folder(&a, Some(&b)).is_err(), "cycle refused");
    let reopened = Library::open(&dest).unwrap();
    let fa = reopened
        .metadata
        .folders
        .iter()
        .find(|f| f.id == a)
        .unwrap();
    assert_eq!(fa.children[0].id, b);

    lib.add_quick_access("folder", &b).unwrap();
    lib.add_quick_access("folder", &b).unwrap();
    assert_eq!(Library::open(&dest).unwrap().metadata.quick_access.len(), 1);
    lib.delete_folder(&a).unwrap();
    assert!(
        Library::open(&dest)
            .unwrap()
            .metadata
            .quick_access
            .is_empty()
    );
}

#[test]
fn quick_access_placement() {
    let tmp = tempfile::tempdir().unwrap();
    let mut lib = Library::create(tmp.path().join("Quick.library")).unwrap();
    let ids = |lib: &Library| -> Vec<String> {
        lib.metadata
            .quick_access
            .iter()
            .map(|q| q["id"].as_str().unwrap().to_string())
            .collect()
    };
    for id in ["a", "b", "c"] {
        lib.add_quick_access("folder", id).unwrap();
    }
    // Reorder above and below.
    lib.place_quick_access("folder", "c", "a", false).unwrap();
    assert_eq!(ids(&lib), ["c", "a", "b"]);
    lib.place_quick_access("folder", "c", "b", true).unwrap();
    assert_eq!(ids(&lib), ["a", "b", "c"]);
    // A new entry lands beside the target, with `type` before `id`.
    lib.place_quick_access("smartFolder", "s", "b", false)
        .unwrap();
    assert_eq!(ids(&lib), ["a", "s", "b", "c"]);
    assert_eq!(
        serde_json::to_string(&lib.metadata.quick_access[1]).unwrap(),
        r#"{"type":"smartFolder","id":"s"}"#
    );
    // Moving an existing entry keeps one copy, unchanged.
    lib.metadata.quick_access[0]["extra"] = serde_json::json!(1);
    lib.place_quick_access("folder", "a", "c", true).unwrap();
    assert_eq!(ids(&lib), ["s", "b", "c", "a"]);
    assert_eq!(
        serde_json::to_string(&lib.metadata.quick_access[3]).unwrap(),
        r#"{"type":"folder","id":"a","extra":1}"#
    );
    // On itself: nothing.
    lib.place_quick_access("folder", "b", "b", true).unwrap();
    assert_eq!(ids(&lib), ["s", "b", "c", "a"]);
    // An unknown target appends.
    lib.place_quick_access("folder", "s", "zzz", false).unwrap();
    assert_eq!(ids(&lib), ["b", "c", "a", "s"]);
    assert_eq!(
        ids(&Library::open(tmp.path().join("Quick.library")).unwrap()),
        ["b", "c", "a", "s"]
    );
}

#[test]
fn folder_auto_tags_on_import() {
    let tmp = tempfile::tempdir().unwrap();
    let mut lib = Library::create(tmp.path().join("Auto.library")).unwrap();
    let top = lib.create_folder(None, "Top").unwrap();
    let sub = lib.create_folder(Some(&top), "Sub").unwrap();
    lib.set_folder_auto_tags(&top, &["a".into(), "shared".into()])
        .unwrap();
    lib.set_folder_auto_tags(&sub, &["b".into(), "shared".into()])
        .unwrap();
    let src = tmp.path().join("a.png");
    make_png(&src, 10, 10);
    let on = ImportOptions {
        folders: vec![sub.clone()],
        tags: vec!["mine".into(), "b".into()],
        folder_auto_tags: true,
        ..opts()
    };
    let id = lib.import_file(&src, &on).unwrap();
    // [b, shared] + [a, shared] → [b, shared, a] → reversed, appended.
    assert_eq!(lib.item(&id).unwrap().tags, ["mine", "b", "a", "shared"]);
    // Off (the default, like Eagle's API): only the given tags.
    let off = ImportOptions {
        folders: vec![sub],
        tags: vec!["mine".into()],
        ..opts()
    };
    let id = lib.import_file(&src, &off).unwrap();
    assert_eq!(lib.item(&id).unwrap().tags, ["mine"]);
}

#[test]
fn merging_duplicates_keeps_one_combines_the_rest_and_undoes() {
    use falcon_library::merge::Choices;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("Merge.library");
    let mut lib = Library::create(&root).unwrap();
    let f1 = lib.create_folder(None, "One").unwrap();
    let f2 = lib.create_folder(None, "Two").unwrap();
    let opts = ImportOptions {
        palette: false,
        ..Default::default()
    };
    let mut ids = Vec::new();
    for (n, name) in ["keep.png", "copy.png", "third.png"].iter().enumerate() {
        let p = tmp.path().join(name);
        make_png(&p, 40, 30);
        let id = lib.import_file(&p, &opts).unwrap();
        let mut item = lib.item(&id).unwrap().clone();
        item.folders = vec![[&f1, &f2, &f1][n].clone()];
        item.tags = vec![format!("t{n}")];
        item.annotation = format!("note {n}");
        item.url = if n == 1 {
            "https://example.com/copy".into()
        } else {
            String::new()
        };
        if n == 2 {
            item.extra.insert("star".into(), 3.into());
        }
        lib.update_item(item).unwrap();
        ids.push(id);
    }
    let before: Vec<_> = ids.iter().map(|id| lib.item(id).unwrap().clone()).collect();
    let items: Vec<_> = before.iter().collect();
    let choices = Choices::of(&items);
    let mut merge = choices.defaults(
        &ids[0],
        vec![ids[1].clone(), ids[2].clone(), ids[0].clone()],
    );
    merge.name = Some("copy".into());
    merge.note = choices.merged_note.clone().unwrap();

    lib.begin_transaction("Merge");
    let report = lib.merge_duplicates(&[merge]).unwrap();
    let tx = lib.end_transaction().unwrap();
    assert_eq!(
        (report.kept, report.trashed),
        (1, 2),
        "the kept item is never trashed"
    );
    assert_eq!(report.bytes, before[1].size + before[2].size);

    let reopened = Library::open(&root).unwrap();
    let kept = reopened.item(&ids[0]).unwrap();
    assert!(!kept.is_deleted);
    assert_eq!(kept.name, "copy");
    assert!(
        kept.original_path(&root).is_file(),
        "the original was renamed with the item"
    );
    assert_eq!(kept.folders, [f1.clone(), f2.clone()]);
    assert_eq!(kept.tags, ["t0", "t1", "t2"]);
    assert_eq!(kept.url, "https://example.com/copy");
    assert_eq!(kept.annotation, "note 0\nnote 1\nnote 2");
    assert_eq!(kept.extra.get("star").and_then(|v| v.as_u64()), Some(3));
    assert!(
        reopened.item(&ids[1]).unwrap().is_deleted && reopened.item(&ids[2]).unwrap().is_deleted
    );
    assert!(
        reopened
            .item(&ids[1])
            .unwrap()
            .original_path(&root)
            .is_file(),
        "trashed copies keep their files"
    );

    lib.revert(tx).unwrap();
    let back = Library::open(&root).unwrap();
    for b in &before {
        let now = back.item(&b.id).unwrap();
        assert_eq!(
            (
                &now.name,
                &now.folders,
                &now.tags,
                &now.annotation,
                &now.url,
                now.is_deleted
            ),
            (&b.name, &b.folders, &b.tags, &b.annotation, &b.url, false)
        );
        assert_eq!(now.extra.get("star"), b.extra.get("star"));
        assert!(now.original_path(&root).is_file());
    }
}

#[test]
fn blank_documents_from_templates_import_as_their_formats() {
    use falcon_library::templates::Template;
    let dir = tempfile::tempdir().unwrap();
    let mut lib = Library::create(dir.path().join("T.library")).unwrap();
    for t in Template::ALL {
        let src = dir.path().join("src").join(format!("{:?}", t));
        std::fs::create_dir_all(&src).unwrap();
        let file = src.join(t.file_name());
        std::fs::write(&file, t.bytes()).unwrap();
        let id = lib.import_file(&file, &Default::default()).unwrap();
        let item = lib.item(&id).unwrap();
        assert_eq!(
            (item.name.as_str(), item.ext.as_str()),
            ("Untitled", t.ext())
        );
    }
}
