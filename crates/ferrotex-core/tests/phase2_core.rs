use chrono::Utc;
use ferrotex_core::{
    CompilerEngine, Project, ProjectRepository, ProjectRole, ProjectStorage, SnapshotService,
};

#[tokio::test]
async fn phase2_snapshots_diff_restore_and_comments() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = ProjectRepository::connect(&tmp.path().join("test.db")).await.unwrap();
    let storage = ProjectStorage::new(tmp.path());

    let user = repo.ensure_local_user().await.unwrap();
    let project = Project {
        id: "proj-1".into(),
        name: "Test".into(),
        main_file: "main.tex".into(),
        compiler: CompilerEngine::PdfLatex,
        source_dir: None,
        role: None,
        created_at: Utc::now(),
        updated_at: Utc::now(),
    };
    repo.create_project(&project).await.unwrap();
    repo.add_project_member(&project.id, &user.id, ProjectRole::Owner)
        .await
        .unwrap();
    storage.init_project_dir(&project.id).await.unwrap();
    storage
        .write_text_file(&project.id, "main.tex", "line 1\nline 2\nline 3\n")
        .await
        .unwrap();

    // Capture initial snapshot.
    let snap1 = SnapshotService::capture_snapshot(
        &repo,
        &storage,
        &project.id,
        &user.id,
        &user.display_name,
        Some("v1"),
        false,
    )
    .await
    .unwrap()
    .unwrap();

    // Auto-snapshot with identical content is deduplicated.
    let auto_dup = SnapshotService::capture_snapshot(
        &repo,
        &storage,
        &project.id,
        &user.id,
        &user.display_name,
        None,
        true,
    )
    .await
    .unwrap();
    assert!(auto_dup.is_none());

    // Modify file and add a new file.
    storage
        .write_text_file(&project.id, "main.tex", "line 1\nline TWO\nline 3\nline 4\n")
        .await
        .unwrap();
    storage
        .write_text_file(&project.id, "extra.tex", "hello\n")
        .await
        .unwrap();

    // Diff v1 against current workspace.
    let diff = SnapshotService::diff_snapshot(&repo, &storage, &project.id, &snap1.id, None)
        .await
        .unwrap();
    assert_eq!(diff.files.len(), 2);
    let main_diff = diff.files.iter().find(|f| f.path == "main.tex").unwrap();
    assert_eq!(main_diff.status, "modified");
    assert_eq!(main_diff.additions, 2);
    assert_eq!(main_diff.deletions, 1);
    let extra_diff = diff.files.iter().find(|f| f.path == "extra.tex").unwrap();
    assert_eq!(extra_diff.status, "added");

    // Restore full v1 snapshot (removes extra.tex, reverts main.tex, takes "Before restore").
    let changes = SnapshotService::restore_snapshot(
        &repo,
        &storage,
        &project.id,
        &snap1.id,
        &user.id,
        &user.display_name,
        None,
    )
    .await
    .unwrap();
    assert!(changes.iter().any(|(p, c)| p == "extra.tex" && c.is_none()));
    let (restored_text, _) = storage.read_text_file(&project.id, "main.tex").await.unwrap();
    assert_eq!(restored_text, "line 1\nline 2\nline 3\n");
    let snaps = repo.list_snapshots(&project.id).await.unwrap();
    assert_eq!(snaps.len(), 2);
    assert_eq!(snaps[0].label.as_deref(), Some("Before restore"));

    // Comments lifecycle.
    let thread = repo
        .create_comment_thread(
            &project.id,
            "main.tex",
            2,
            2,
            Some("line 2"),
            &user.id,
            &user.display_name,
            &user.color,
            "Clarify this sentence",
        )
        .await
        .unwrap();
    assert_eq!(thread.messages.len(), 1);

    let replied = repo
        .add_comment_reply(
            &project.id,
            &thread.id,
            &user.id,
            &user.display_name,
            &user.color,
            "Done!",
        )
        .await
        .unwrap();
    assert_eq!(replied.messages.len(), 2);

    let resolved = repo
        .set_comment_resolved(&project.id, &thread.id, true)
        .await
        .unwrap();
    assert!(resolved.resolved);

    let open_only = repo
        .list_comment_threads(&project.id, None, false)
        .await
        .unwrap();
    assert!(open_only.is_empty());

    let all = repo
        .list_comment_threads(&project.id, None, true)
        .await
        .unwrap();
    assert_eq!(all.len(), 1);

    repo.delete_comment_thread(&project.id, &thread.id).await.unwrap();
    assert!(repo
        .list_comment_threads(&project.id, None, true)
        .await
        .unwrap()
        .is_empty());
}
