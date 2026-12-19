use diskmap::{scan, Error, Metric, PAGE};
use std::{
    fs,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};
// Resolve only the fixture root because /var on macOS is a link.
// The scanner still refuses links in paths provided by the user.
#[cfg(not(target_os = "macos"))]
use tempfile::tempdir;
#[cfg(target_os = "macos")]
fn tempdir() -> std::io::Result<tempfile::TempDir> {
    tempfile::tempdir_in(std::env::temp_dir().canonicalize()?)
}

fn run(p: &Path) -> diskmap::Analysis {
    scan(p, &AtomicBool::new(false), |_| {}).unwrap()
}

#[test]
fn folders_links_totals_and_large_files() {
    let t = tempdir().unwrap();
    let p = t.path();
    let a = p.join("项目 A");
    let b = a.join("res");
    fs::create_dir_all(&b).unwrap();
    fs::write(a.join("file.bin"), [3u8; 10_000]).unwrap();
    fs::hard_link(a.join("file.bin"), a.join("alias.bin")).unwrap();
    fs::write(b.join("empty"), []).unwrap();
    fs::write(p.join("x"), [1u8; 50]).unwrap();
    let data = run(p);
    assert_eq!(data.sizes().0, 10_050);
    assert_eq!(
        (
            data.stats.folders,
            data.stats.files,
            data.stats.duplicates,
            data.stats.errors
        ),
        (2, 3, 1, 0)
    );
    let page = data.page(0, false, Metric::Logical, 0).unwrap();
    assert_eq!(page.rows.len(), 2);
    assert_eq!(page.rows[0].name, "项目 A");
    let dir = data
        .page(page.rows[0].id, false, Metric::Logical, 0)
        .unwrap();
    assert_eq!(dir.current.logical, "10000");
    assert_eq!(dir.rows[0].logical, "10000");
    assert!(matches!(
        data.page(dir.rows[0].id, false, Metric::Logical, 0),
        Err(Error::InvalidPage)
    ));
    let large = data.page(0, true, Metric::Logical, 0).unwrap();
    assert_eq!(large.rows.len(), 3);
    assert_eq!(large.rows[0].parent, page.rows[0].id);
    assert_eq!(large.rows[1].logical, "50");
    assert!(large.rows[0].name.contains("项目 A"));
    assert_eq!(fs::read(a.join("alias.bin")).unwrap(), vec![3u8; 10_000]);
}

#[test]
fn no_autoscan_and_cancellation() {
    let t = tempdir().unwrap();
    let p = t.path();
    fs::write(p.join("not-folder"), b"abc").unwrap();
    for bad in [Path::new("."), &p.join("missing"), &p.join("not-folder")] {
        assert!(matches!(
            scan(bad, &AtomicBool::new(false), |_| {}),
            Err(Error::Root)
        ));
    }
    let stopped = AtomicBool::new(true);
    assert!(matches!(
        scan(p, &stopped, |_| panic!()),
        Err(Error::Cancelled)
    ));
    stopped.store(false, Ordering::Release);
    let result = scan(p, &stopped, |s| {
        if s.entries > 0 {
            stopped.store(true, Ordering::Release)
        }
    });
    assert!(matches!(result, Err(Error::Cancelled)));
}

#[test]
fn ties_across_pages_and_empty() {
    let t = tempdir().unwrap();
    let p = t.path();
    assert_eq!(
        run(p).page(0, false, Metric::Allocated, 0).unwrap().total,
        0
    );
    for i in (0..(2 * PAGE + 5)).rev() {
        fs::write(p.join(format!("test{i:04}")), []).unwrap()
    }
    let a = run(p);
    for largest in [true, false] {
        let mut names = Vec::new();
        for offset in [0, PAGE, PAGE * 2] {
            let view = a.page(0, largest, Metric::Allocated, offset).unwrap();
            assert_eq!(view.total, 205);
            names.extend(
                view.rows
                    .into_iter()
                    .map(|row| Path::new(&row.name).file_name().unwrap().to_owned()),
            );
        }
        for (n, s) in names.iter().enumerate() {
            assert_eq!(s.to_string_lossy(), format!("test{n:04}"))
        }
        assert!(matches!(
            a.page(0, largest, Metric::Logical, usize::MAX),
            Err(Error::InvalidPage)
        ));
    }
}

#[test]
fn depth_limit_is_reported() {
    let t = tempdir().unwrap();
    let mut path = t.path().to_owned();
    for _ in 0..100 {
        path.push("x");
        fs::create_dir(&path).unwrap()
    }
    fs::write(path.join("miss"), b"abc").unwrap();
    let a = run(t.path());
    assert_eq!(a.stats.deep, 1);
    assert_eq!(a.stats.files, 0);
    assert!(
        a.page(0, false, Metric::Allocated, 0)
            .unwrap()
            .current
            .partial
    );
}

#[cfg(unix)]
#[test]
fn links_and_sparse_size() {
    use std::os::unix::fs::symlink;
    let t = tempdir().unwrap();
    let base = t.path();
    let root = base.join("start");
    fs::create_dir(&root).unwrap();
    fs::write(base.join("outside"), b"outside").unwrap();
    symlink(base.join("outside"), root.join("escape")).unwrap();
    symlink(&root, root.join("loop")).unwrap();
    symlink(&root, base.join("select")).unwrap();
    assert!(matches!(
        scan(&base.join("select"), &AtomicBool::new(false), |_| {}),
        Err(Error::Root)
    ));
    fs::File::create(root.join("sparse"))
        .unwrap()
        .set_len(1 << 28)
        .unwrap();
    fs::write(root.join("full"), [3u8; 8192]).unwrap();
    let a = run(&root);
    assert_eq!(a.stats.skipped, 2);
    assert!(a.sizes().1 < a.sizes().0);
    assert_eq!(
        a.page(0, false, Metric::Allocated, 0).unwrap().rows[0].name,
        "full"
    );
    assert_eq!(
        a.page(0, false, Metric::Logical, 0).unwrap().rows[0].name,
        "sparse"
    );
}
