use ferrotex_core::{
    detect_toolchain, templates, CompileBackend, CompilerEngine, LocalTeXLiveBackend,
    ProjectStorage, SyncTexService,
};
use std::time::Duration;

#[tokio::test]
async fn compiles_paper_and_runs_synctex_roundtrip() {
    let status = detect_toolchain();
    assert!(status.latexmk, "latexmk should be available");
    assert!(status.pdflatex, "pdflatex should be available");
    assert!(status.synctex, "synctex should be available");

    let tmp = tempfile::tempdir().unwrap();
    let storage = ProjectStorage::new(tmp.path());
    let project_id = "test-paper";
    storage.init_project_dir(project_id).await.unwrap();

    let seed = templates::get_template("paper");
    for (rel, content) in seed.files {
        storage.write_text_file(project_id, rel, content).await.unwrap();
    }

    let backend = LocalTeXLiveBackend::new(Duration::from_secs(60));
    let src_dir = storage.src_dir(project_id);
    let build_dir = storage.build_dir(project_id);

    let result = backend
        .compile(&src_dir, &build_dir, seed.main_file, CompilerEngine::PdfLatex, false)
        .await
        .unwrap();

    assert!(result.pdf_ready, "expected pdf_ready=true, log:\n{}", result.raw_log);
    assert!(result.success, "expected success=true, diags: {:?}", result.diagnostics);

    // Forward SyncTeX on an included section file.
    let targets = SyncTexService::forward(
        &src_dir,
        &build_dir,
        seed.main_file,
        "sections/introduction.tex",
        4,
        1,
    )
    .await
    .unwrap();
    assert!(!targets.is_empty(), "expected forward SyncTeX targets");
    let first = &targets[0];
    assert!(first.page >= 1);

    // Inverse SyncTeX from the returned coordinate.
    let inv = SyncTexService::inverse(
        &src_dir,
        &build_dir,
        seed.main_file,
        first.page,
        first.x.max(72.0),
        first.y.max(72.0),
    )
    .await
    .unwrap();
    assert!(inv.is_some(), "expected inverse SyncTeX result");
    let inv = inv.unwrap();
    assert!(inv.file.ends_with(".tex"), "unexpected inverse file: {}", inv.file);
    assert!(inv.line >= 1);
}

#[tokio::test]
async fn compiles_vietnamese_template_with_xelatex() {
    let status = detect_toolchain();
    assert!(status.xelatex, "xelatex should be available");

    let tmp = tempfile::tempdir().unwrap();
    let storage = ProjectStorage::new(tmp.path());
    let project_id = "test-vi";
    storage.init_project_dir(project_id).await.unwrap();

    let seed = templates::get_template("vietnamese");
    for (rel, content) in seed.files {
        storage.write_text_file(project_id, rel, content).await.unwrap();
    }

    let backend = LocalTeXLiveBackend::new(Duration::from_secs(60));
    let result = backend
        .compile(
            &storage.src_dir(project_id),
            &storage.build_dir(project_id),
            seed.main_file,
            CompilerEngine::XeLatex,
            false,
        )
        .await
        .unwrap();

    assert!(result.pdf_ready, "vietnamese pdf failed:\n{}", result.raw_log);
    assert!(result.success, "vietnamese compile errors: {:?}", result.diagnostics);
}

#[tokio::test]
async fn compiles_and_synctex_with_relative_data_dir() {
    let rel_dir = std::path::PathBuf::from(format!("./.tmp_rel_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&rel_dir);

    let storage = ProjectStorage::new(&rel_dir);
    let project_id = "rel-proj";
    storage.init_project_dir(project_id).await.unwrap();
    let seed = templates::get_template("article");
    for (rel, content) in seed.files {
        storage.write_text_file(project_id, rel, content).await.unwrap();
    }

    let backend = LocalTeXLiveBackend::new(Duration::from_secs(60));
    let src_dir = storage.src_dir(project_id);
    let build_dir = storage.build_dir(project_id);
    let result = backend
        .compile(&src_dir, &build_dir, seed.main_file, CompilerEngine::PdfLatex, false)
        .await
        .unwrap();

    let stray = src_dir.join(&rel_dir);
    let targets = SyncTexService::forward(
        &src_dir,
        &build_dir,
        seed.main_file,
        seed.main_file,
        15,
        1,
    )
    .await
    .unwrap();

    let _ = std::fs::remove_dir_all(&rel_dir);

    assert!(!stray.exists(), "latexmk wrote into stray nested relative path");
    assert!(result.pdf_ready, "expected pdf_ready=true with relative data dir");
    assert!(result.success, "expected success=true with relative data dir");
    assert!(!targets.is_empty(), "expected forward SyncTeX targets with relative data dir");
}

#[tokio::test]
async fn compiles_multichapter_book_with_include_and_synctex() {
    let tmp = tempfile::tempdir().unwrap();
    let storage = ProjectStorage::new(tmp.path());
    let project_id = "test-book";
    storage.init_project_dir(project_id).await.unwrap();

    let seed = templates::get_template("book");
    for (rel, content) in seed.files {
        storage.write_text_file(project_id, rel, content).await.unwrap();
    }

    let backend = LocalTeXLiveBackend::new(Duration::from_secs(60));
    let src_dir = storage.src_dir(project_id);
    let build_dir = storage.build_dir(project_id);

    let result = backend
        .compile(&src_dir, &build_dir, seed.main_file, CompilerEngine::PdfLatex, true)
        .await
        .unwrap();

    assert!(result.pdf_ready, "book pdf failed:\n{}", result.raw_log);
    assert!(result.success, "book compile errors: {:?}", result.diagnostics);

    let targets = SyncTexService::forward(
        &src_dir,
        &build_dir,
        seed.main_file,
        "chapters/chapter2.tex",
        5,
        1,
    )
    .await
    .unwrap();
    assert!(!targets.is_empty(), "expected forward SyncTeX targets for included chapter");
    let first = &targets[0];
    let inv = SyncTexService::inverse(
        &src_dir,
        &build_dir,
        seed.main_file,
        first.page,
        first.x.max(72.0),
        first.y.max(72.0),
    )
    .await
    .unwrap();
    assert!(inv.is_some(), "expected inverse SyncTeX result for book");
    assert_eq!(inv.unwrap().file, "chapters/chapter2.tex");
}

#[tokio::test]
async fn compiles_beamer_template() {
    let tmp = tempfile::tempdir().unwrap();
    let storage = ProjectStorage::new(tmp.path());
    let project_id = "test-beamer";
    storage.init_project_dir(project_id).await.unwrap();

    let seed = templates::get_template("beamer");
    for (rel, content) in seed.files {
        storage.write_text_file(project_id, rel, content).await.unwrap();
    }

    let backend = LocalTeXLiveBackend::new(Duration::from_secs(60));
    let result = backend
        .compile(
            &storage.src_dir(project_id),
            &storage.build_dir(project_id),
            seed.main_file,
            CompilerEngine::PdfLatex,
            true,
        )
        .await
        .unwrap();

    assert!(result.pdf_ready, "beamer pdf failed:\n{}", result.raw_log);
    assert!(result.success, "beamer compile errors: {:?}", result.diagnostics);
}
