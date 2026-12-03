//! Tests against the real model. They need the model's files and some
//! pictures, so they are `#[ignore]`d; normal `cargo test` uses neither the
//! network nor the weights.
//!
//! `FALCON_CLIP_MODEL` is a folder holding the files in `model::FILES`.
//! `FALCON_CLIP_IMAGES` is a folder of pictures sorted into one folder per
//! class (`cat/1.jpg`, `car/1.jpg`...). The results reported came from
//! CC0 and public-domain pictures on Wikimedia Commons, kept outside the
//! repository.
//!
//! ```sh
//! FALCON_CLIP_MODEL=/tmp/model FALCON_CLIP_IMAGES=/tmp/images \
//!     cargo test -p falcon-clip --release --test real_model -- --ignored --nocapture
//! ```

use std::path::PathBuf;
use std::time::Instant;

use falcon_clip::Embedder;
use falcon_clip::clip::ClipEmbedder;
use image::DynamicImage;

fn model_dir() -> PathBuf {
    PathBuf::from(std::env::var("FALCON_CLIP_MODEL").expect("set FALCON_CLIP_MODEL"))
}

fn images() -> Vec<(String, String, DynamicImage)> {
    let root = PathBuf::from(std::env::var("FALCON_CLIP_IMAGES").expect("set FALCON_CLIP_IMAGES"));
    let mut out = Vec::new();
    let mut classes: Vec<_> = std::fs::read_dir(root)
        .unwrap()
        .flatten()
        .filter(|e| e.path().is_dir())
        .collect();
    classes.sort_by_key(|e| e.file_name());
    for class in classes {
        let mut files: Vec<_> = std::fs::read_dir(class.path()).unwrap().flatten().collect();
        files.sort_by_key(|e| e.file_name());
        for file in files {
            let image = image::open(file.path()).unwrap();
            out.push((
                class.file_name().to_string_lossy().into_owned(),
                file.file_name().to_string_lossy().into_owned(),
                image,
            ));
        }
    }
    out
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

fn embed_all(
    clip: &mut ClipEmbedder,
    pictures: &[(String, String, DynamicImage)],
) -> Vec<Vec<f32>> {
    let mut vectors = Vec::new();
    for chunk in pictures.chunks(8) {
        let batch: Vec<DynamicImage> = chunk.iter().map(|p| p.2.clone()).collect();
        vectors.extend(clip.embed_images(&batch).unwrap());
    }
    vectors
}

/// The named test: a picture of a cat ranks above unrelated pictures for
/// "a cat". Also prints how each class does on its own word, and the scores
/// the search cut-offs in `service.rs` were chosen from.
#[test]
#[ignore = "needs the model's files and test pictures"]
fn a_cat_ranks_above_unrelated_pictures() {
    let started = Instant::now();
    let mut clip = ClipEmbedder::load(&model_dir()).unwrap();
    println!(
        "loaded on {} in {:.2}s",
        clip.device(),
        started.elapsed().as_secs_f32()
    );
    let pictures = images();
    let vectors = embed_all(&mut clip, &pictures);
    for vector in &vectors {
        assert_eq!(vector.len(), clip.dim());
        assert!(
            (dot(vector, vector) - 1.0).abs() < 1e-3,
            "vectors are unit length"
        );
    }

    let rank = |clip: &mut ClipEmbedder, query: &str| -> Vec<(f32, usize)> {
        let text = clip.embed_text(query).unwrap();
        let mut scores: Vec<(f32, usize)> = vectors
            .iter()
            .enumerate()
            .map(|(i, v)| (dot(&text, v), i))
            .collect();
        scores.sort_by(|a, b| b.0.total_cmp(&a.0));
        scores
    };

    let cats = rank(&mut clip, "a cat");
    println!("query \"a cat\":");
    for (score, i) in cats.iter().take(8) {
        println!("  {score:.3} {}/{}", pictures[*i].0, pictures[*i].1);
    }
    let cat_count = pictures.iter().filter(|p| p.0 == "cat").count();
    assert!(cat_count > 0);
    assert_eq!(
        pictures[cats[0].1].0, "cat",
        "the best match for \"a cat\" is a cat"
    );
    let worst_cat = cats
        .iter()
        .rposition(|(_, i)| pictures[*i].0 == "cat")
        .unwrap()
        + 1;
    println!(
        "  the {cat_count} cats are all within the top {worst_cat} of {}",
        pictures.len()
    );

    let classes: std::collections::BTreeSet<String> =
        pictures.iter().map(|p| p.0.clone()).collect();
    let (mut top1, mut within) = (0, 0);
    for class in &classes {
        let query = format!("a photo of a {class}");
        let ranked = rank(&mut clip, &query);
        let first = &pictures[ranked[0].1].0;
        let count = pictures.iter().filter(|p| &p.0 == class).count();
        let hits = ranked
            .iter()
            .take(count)
            .filter(|(_, i)| &pictures[*i].0 == class)
            .count();
        let scores: Vec<String> = ranked
            .iter()
            .take(4)
            .map(|(s, i)| format!("{s:.3} {}", pictures[*i].0))
            .collect();
        println!(
            "{query:32} top: {first:9} {hits}/{count} in top {count}  [{}]",
            scores.join(", ")
        );
        top1 += usize::from(first == class);
        within += hits;
    }
    println!(
        "top-1 right for {top1} of {} classes; {within} of {} pictures in their class's top-N",
        classes.len(),
        pictures.len()
    );

    println!("picture-to-picture (best other picture per picture):");
    let (mut same, mut others) = (Vec::new(), Vec::new());
    for (i, a) in vectors.iter().enumerate() {
        for (j, b) in vectors.iter().enumerate().skip(i + 1) {
            let score = dot(a, b);
            if pictures[i].0 == pictures[j].0 {
                same.push(score)
            } else {
                others.push(score)
            }
        }
    }
    let mean = |v: &[f32]| v.iter().sum::<f32>() / v.len().max(1) as f32;
    let max = |v: &[f32]| v.iter().copied().fold(f32::MIN, f32::max);
    println!(
        "  same class mean {:.3}; other classes mean {:.3}, max {:.3}",
        mean(&same),
        mean(&others),
        max(&others)
    );
}

/// The whole path on a temporary library: the worker indexes through
/// thumbnails with its throttle on, then answers a text and an image search.
#[test]
#[ignore = "needs the model's files and test pictures"]
fn the_worker_indexes_a_library_and_finds_the_cat() {
    use falcon_clip::service::Options;
    use falcon_clip::{Phase, Query, Service, model};
    use falcon_library::Library;
    use falcon_library::import::ImportOptions;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    let tmp = tempfile::tempdir().unwrap();
    let mut library = Library::create(tmp.path().join("T.library")).unwrap();
    let root = PathBuf::from(std::env::var("FALCON_CLIP_IMAGES").unwrap());
    let mut class_of = std::collections::HashMap::new();
    for class in std::fs::read_dir(&root)
        .unwrap()
        .flatten()
        .filter(|e| e.path().is_dir())
    {
        for file in std::fs::read_dir(class.path()).unwrap().flatten() {
            let name = format!(
                "{}-{}",
                class.file_name().to_string_lossy(),
                file.file_name().to_string_lossy()
            );
            let copy = tmp.path().join(name);
            std::fs::copy(file.path(), &copy).unwrap();
            let id = library
                .import_file(&copy, &ImportOptions::default())
                .unwrap();
            class_of.insert(id, class.file_name().to_string_lossy().into_owned());
        }
    }
    let count = class_of.len();
    let dir = model_dir();
    let (for_load, for_check) = (dir.clone(), dir.clone());
    let service = Service::start(Options {
        index_dir: tmp.path().join("indexes"),
        model_id: model::ID.to_string(),
        dim: 512,
        throttle: true,
        is_installed: Box::new(move || model::is_installed(&for_check)),
        loader: Box::new(move || {
            ClipEmbedder::load(&for_load).map(|e| Box::new(e) as Box<dyn Embedder>)
        }),
        notify: Box::new(|| {}),
    });
    service.set_library(Some(Arc::new(Mutex::new(library))));
    service.set_enabled(true);
    let started = Instant::now();
    let status = loop {
        let status = service.status();
        if status.phase == Phase::Ready && status.total == count && status.done == count {
            break status;
        }
        assert!(started.elapsed() < Duration::from_secs(300), "{status:?}");
        std::thread::sleep(Duration::from_millis(20));
    };
    println!(
        "{count} pictures indexed in {:.2}s with the throttle ({:.0} ms each, model load included), on {:?}, {:.0}/s before the throttle",
        started.elapsed().as_secs_f32(),
        started.elapsed().as_secs_f64() * 1000.0 / count as f64,
        status.device,
        status.rate,
    );
    let wait = Duration::from_secs(60);
    let started = Instant::now();
    let hits = service
        .search_blocking(Query::Text("a cat".to_string()), 20, wait)
        .unwrap();
    println!(
        "\"a cat\" answered in {:.0} ms: {:?}",
        started.elapsed().as_secs_f64() * 1000.0,
        hits.iter()
            .map(|h| (&class_of[&h.id], h.score))
            .collect::<Vec<_>>()
    );
    assert_eq!(class_of[&hits[0].id], "cat");
    let cat = hits[0].id.clone();
    let started = Instant::now();
    let similar = service
        .search_blocking(Query::Item(cat.clone()), 20, wait)
        .unwrap();
    println!(
        "visual match answered in {:.0} ms: {:?}",
        started.elapsed().as_secs_f64() * 1000.0,
        similar
            .iter()
            .map(|h| (&class_of[&h.id], h.score))
            .collect::<Vec<_>>()
    );
    assert_eq!(similar[0].id, cat);
    assert_eq!(
        class_of[&similar[1].id], "cat",
        "the next closest is another cat"
    );
}

/// Index speed per picture, on Metal (or the fallback) and on the CPU.
#[test]
#[ignore = "needs the model's files and test pictures"]
fn index_speed() {
    let pictures = images();
    let batch: Vec<DynamicImage> = pictures
        .iter()
        .cycle()
        .take(32)
        .map(|p| p.2.clone())
        .collect();
    let mut first: Vec<(Vec<f32>, Vec<f32>)> = Vec::new();
    for cpu in [false, true] {
        let started = Instant::now();
        let mut clip = if cpu {
            ClipEmbedder::load_cpu(&model_dir()).unwrap()
        } else {
            ClipEmbedder::load(&model_dir()).unwrap()
        };
        let loaded = started.elapsed();
        let started = Instant::now();
        for chunk in batch.chunks(falcon_clip::service::BATCH) {
            clip.embed_images(chunk).unwrap();
        }
        let images = started.elapsed();
        let started = Instant::now();
        for _ in 0..8 {
            clip.embed_text("a black cat on a sofa").unwrap();
        }
        let text = started.elapsed();
        println!(
            "{}: load {:.2}s, {:.1} ms per picture (batches of {}), {:.1} ms per text",
            clip.device(),
            loaded.as_secs_f32(),
            images.as_secs_f64() * 1000.0 / batch.len() as f64,
            falcon_clip::service::BATCH,
            text.as_secs_f64() * 1000.0 / 8.0,
        );
        let picture = clip.embed_images(&batch[..1]).unwrap().pop().unwrap();
        first.push((picture, clip.embed_text("a cat").unwrap()));
    }
    // The fallback must land in the same space as Metal.
    let (picture, text) = (dot(&first[0].0, &first[1].0), dot(&first[0].1, &first[1].1));
    println!("Metal against the CPU: picture {picture:.5}, text {text:.5}");
    assert!(picture > 0.999 && text > 0.999);
}
