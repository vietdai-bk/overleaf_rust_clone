use crate::auth::pick_user_color;
use crate::error::CoreError;
use crate::models::{
    AdminUserSummary, CommentMessage, CommentThread, CompileResult, CompilerEngine, Project,
    ProjectMember, ProjectRole, ShareLink, SnapshotFileMeta, SnapshotFileRecord, SnapshotSummary,
    User,
};
use chrono::{DateTime, Utc};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use sqlx::{Row, SqlitePool};
use std::collections::HashMap;
use std::path::Path;
use std::str::FromStr;
use uuid::Uuid;

#[derive(Clone)]
pub struct ProjectRepository {
    pool: SqlitePool,
}

impl ProjectRepository {
    pub async fn connect(db_path: &Path) -> Result<Self, CoreError> {
        if let Some(parent) = db_path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        let options = SqliteConnectOptions::new()
            .filename(db_path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .busy_timeout(std::time::Duration::from_secs(10))
            .foreign_keys(true);

        let pool = SqlitePoolOptions::new()
            .max_connections(16)
            .connect_with(options)
            .await?;

        let _ = sqlx::query("PRAGMA synchronous = NORMAL").execute(&pool).await;
        let _ = sqlx::query("PRAGMA cache_size = -16000").execute(&pool).await;

        let repo = Self { pool };
        repo.migrate().await?;
        Ok(repo)
    }

    async fn migrate(&self) -> Result<(), CoreError> {
        let statements = [
            r#"
            CREATE TABLE IF NOT EXISTS projects (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                main_file TEXT NOT NULL,
                compiler TEXT NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            )
            "#,
            r#"
            CREATE TABLE IF NOT EXISTS compile_history (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                project_id TEXT NOT NULL,
                success INTEGER NOT NULL,
                exit_code INTEGER,
                duration_ms INTEGER NOT NULL,
                pdf_ready INTEGER NOT NULL,
                diagnostics_json TEXT NOT NULL,
                raw_log TEXT NOT NULL,
                compiled_at TEXT NOT NULL,
                FOREIGN KEY (project_id) REFERENCES projects(id) ON DELETE CASCADE
            )
            "#,
            r#"
            CREATE INDEX IF NOT EXISTS idx_compile_history_project
            ON compile_history(project_id, id DESC)
            "#,
            r#"
            CREATE TABLE IF NOT EXISTS users (
                id TEXT PRIMARY KEY,
                email TEXT UNIQUE NOT NULL,
                display_name TEXT NOT NULL,
                password_hash TEXT NOT NULL,
                color TEXT NOT NULL,
                created_at TEXT NOT NULL
            )
            "#,
            r#"
            CREATE TABLE IF NOT EXISTS project_members (
                project_id TEXT NOT NULL,
                user_id TEXT NOT NULL,
                role TEXT NOT NULL,
                added_at TEXT NOT NULL,
                PRIMARY KEY (project_id, user_id),
                FOREIGN KEY (project_id) REFERENCES projects(id) ON DELETE CASCADE,
                FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
            )
            "#,
            r#"
            CREATE TABLE IF NOT EXISTS share_links (
                id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL,
                token TEXT UNIQUE NOT NULL,
                role TEXT NOT NULL,
                enabled INTEGER NOT NULL,
                created_by TEXT NOT NULL,
                created_at TEXT NOT NULL,
                FOREIGN KEY (project_id) REFERENCES projects(id) ON DELETE CASCADE
            )
            "#,
            r#"
            CREATE TABLE IF NOT EXISTS project_snapshots (
                id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL,
                label TEXT,
                author_id TEXT NOT NULL,
                author_name TEXT NOT NULL,
                is_auto INTEGER NOT NULL,
                content_hash TEXT NOT NULL,
                file_count INTEGER NOT NULL,
                created_at TEXT NOT NULL,
                FOREIGN KEY (project_id) REFERENCES projects(id) ON DELETE CASCADE
            )
            "#,
            r#"
            CREATE INDEX IF NOT EXISTS idx_snapshots_project
            ON project_snapshots(project_id, created_at DESC)
            "#,
            r#"
            CREATE TABLE IF NOT EXISTS snapshot_files (
                snapshot_id TEXT NOT NULL,
                path TEXT NOT NULL,
                content_text TEXT,
                content_blob BLOB,
                is_binary INTEGER NOT NULL,
                size INTEGER NOT NULL,
                PRIMARY KEY (snapshot_id, path),
                FOREIGN KEY (snapshot_id) REFERENCES project_snapshots(id) ON DELETE CASCADE
            )
            "#,
            r#"
            CREATE TABLE IF NOT EXISTS comment_threads (
                id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL,
                file_path TEXT NOT NULL,
                line_start INTEGER NOT NULL,
                line_end INTEGER NOT NULL,
                quote TEXT,
                resolved INTEGER NOT NULL,
                author_id TEXT NOT NULL,
                author_name TEXT NOT NULL,
                author_color TEXT NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                FOREIGN KEY (project_id) REFERENCES projects(id) ON DELETE CASCADE
            )
            "#,
            r#"
            CREATE INDEX IF NOT EXISTS idx_comments_project
            ON comment_threads(project_id, file_path, line_start)
            "#,
            r#"
            CREATE TABLE IF NOT EXISTS comment_messages (
                id TEXT PRIMARY KEY,
                thread_id TEXT NOT NULL,
                author_id TEXT NOT NULL,
                author_name TEXT NOT NULL,
                author_color TEXT NOT NULL,
                body TEXT NOT NULL,
                created_at TEXT NOT NULL,
                FOREIGN KEY (thread_id) REFERENCES comment_threads(id) ON DELETE CASCADE
            )
            "#,
        ];

        for sql in statements {
            sqlx::query(sql).execute(&self.pool).await?;
        }

        // Incremental migration: add `source_dir` column to existing `projects` tables.
        let cols = sqlx::query("PRAGMA table_info(projects)")
            .fetch_all(&self.pool)
            .await?;
        let has_source_dir = cols.iter().any(|row| {
            row.try_get::<String, _>("name")
                .is_ok_and(|name| name == "source_dir")
        });
        if !has_source_dir {
            sqlx::query("ALTER TABLE projects ADD COLUMN source_dir TEXT")
                .execute(&self.pool)
                .await?;
        }

        // Incremental migration: add admin/disable/token_version columns to `users`.
        let user_cols = sqlx::query("PRAGMA table_info(users)")
            .fetch_all(&self.pool)
            .await?;
        let has_col = |target: &str| {
            user_cols.iter().any(|row| {
                row.try_get::<String, _>("name")
                    .is_ok_and(|name| name == target)
            })
        };
        if !has_col("is_admin") {
            sqlx::query("ALTER TABLE users ADD COLUMN is_admin INTEGER NOT NULL DEFAULT 0")
                .execute(&self.pool)
                .await?;
        }
        if !has_col("disabled") {
            sqlx::query("ALTER TABLE users ADD COLUMN disabled INTEGER NOT NULL DEFAULT 0")
                .execute(&self.pool)
                .await?;
        }
        if !has_col("token_version") {
            sqlx::query("ALTER TABLE users ADD COLUMN token_version INTEGER NOT NULL DEFAULT 1")
                .execute(&self.pool)
                .await?;
        }
        Ok(())
    }

    fn parse_dt(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s)
            .map(|dt| dt.with_timezone(&Utc))
            .unwrap_or_else(|_| Utc::now())
    }

    fn row_to_project(row: sqlx::sqlite::SqliteRow) -> Project {
        let compiler_str: String = row.get("compiler");
        let compiler = CompilerEngine::from_str(&compiler_str).unwrap_or(CompilerEngine::PdfLatex);
        let created_str: String = row.get("created_at");
        let updated_str: String = row.get("updated_at");
        let source_dir: Option<String> = row
            .try_get::<Option<String>, _>("source_dir")
            .ok()
            .flatten()
            .filter(|s| !s.trim().is_empty());
        let role: Option<ProjectRole> = row
            .try_get::<Option<String>, _>("member_role")
            .ok()
            .flatten()
            .and_then(|s| ProjectRole::from_str(&s).ok());

        Project {
            id: row.get("id"),
            name: row.get("name"),
            main_file: row.get("main_file"),
            compiler,
            source_dir,
            role,
            created_at: Self::parse_dt(&created_str),
            updated_at: Self::parse_dt(&updated_str),
        }
    }

    fn row_to_user(row: &sqlx::sqlite::SqliteRow) -> User {
        let created_str: String = row.get("created_at");
        User {
            id: row.get("id"),
            email: row.get("email"),
            display_name: row.get("display_name"),
            color: row.get("color"),
            is_admin: row.try_get::<i64, _>("is_admin").unwrap_or(0) != 0,
            disabled: row.try_get::<i64, _>("disabled").unwrap_or(0) != 0,
            token_version: row.try_get::<i64, _>("token_version").unwrap_or(1),
            created_at: Self::parse_dt(&created_str),
        }
    }

    // ------------------------------------------------------------------
    // Projects
    // ------------------------------------------------------------------

    pub async fn list_projects(&self) -> Result<Vec<Project>, CoreError> {
        let rows = sqlx::query(
            "SELECT id, name, main_file, compiler, source_dir, created_at, updated_at FROM projects ORDER BY updated_at DESC",
        )
        .fetch_all(&self.pool)
        .await?;

        Ok(rows.into_iter().map(Self::row_to_project).collect())
    }

    pub async fn list_projects_for_user(
        &self,
        user_id: &str,
        include_unowned: bool,
    ) -> Result<Vec<Project>, CoreError> {
        let rows = if include_unowned {
            sqlx::query(
                r#"
                SELECT p.id, p.name, p.main_file, p.compiler, p.source_dir, p.created_at, p.updated_at,
                       COALESCE(pm.role, 'owner') AS member_role
                FROM projects p
                LEFT JOIN project_members pm ON pm.project_id = p.id AND pm.user_id = ?
                WHERE pm.user_id IS NOT NULL
                   OR NOT EXISTS (SELECT 1 FROM project_members pm2 WHERE pm2.project_id = p.id)
                ORDER BY p.updated_at DESC
                "#,
            )
            .bind(user_id)
            .fetch_all(&self.pool)
            .await?
        } else {
            sqlx::query(
                r#"
                SELECT p.id, p.name, p.main_file, p.compiler, p.source_dir, p.created_at, p.updated_at,
                       pm.role AS member_role
                FROM projects p
                INNER JOIN project_members pm ON pm.project_id = p.id AND pm.user_id = ?
                ORDER BY p.updated_at DESC
                "#,
            )
            .bind(user_id)
            .fetch_all(&self.pool)
            .await?
        };

        Ok(rows.into_iter().map(Self::row_to_project).collect())
    }

    pub async fn get_project(&self, id: &str) -> Result<Project, CoreError> {
        let row = sqlx::query(
            "SELECT id, name, main_file, compiler, source_dir, created_at, updated_at FROM projects WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| CoreError::NotFound(format!("project {id}")))?;

        Ok(Self::row_to_project(row))
    }

    pub async fn create_project(&self, project: &Project) -> Result<Project, CoreError> {
        sqlx::query(
            r#"
            INSERT INTO projects (id, name, main_file, compiler, source_dir, created_at, updated_at)
            VALUES (?, ?, ?, ?, ?, ?, ?)
            "#,
        )
        .bind(&project.id)
        .bind(&project.name)
        .bind(&project.main_file)
        .bind(project.compiler.as_str())
        .bind(&project.source_dir)
        .bind(project.created_at.to_rfc3339())
        .bind(project.updated_at.to_rfc3339())
        .execute(&self.pool)
        .await?;

        Ok(project.clone())
    }

    pub async fn update_project(
        &self,
        id: &str,
        name: Option<&str>,
        main_file: Option<&str>,
        compiler: Option<CompilerEngine>,
        source_dir: Option<Option<&str>>,
    ) -> Result<Project, CoreError> {
        let mut project = self.get_project(id).await?;
        if let Some(n) = name {
            project.name = n.trim().to_string();
        }
        if let Some(mf) = main_file {
            project.main_file = mf.to_string();
        }
        if let Some(c) = compiler {
            project.compiler = c;
        }
        if let Some(sd) = source_dir {
            project.source_dir = sd
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
        }
        project.updated_at = Utc::now();

        sqlx::query(
            "UPDATE projects SET name = ?, main_file = ?, compiler = ?, source_dir = ?, updated_at = ? WHERE id = ?",
        )
        .bind(&project.name)
        .bind(&project.main_file)
        .bind(project.compiler.as_str())
        .bind(&project.source_dir)
        .bind(project.updated_at.to_rfc3339())
        .bind(&project.id)
        .execute(&self.pool)
        .await?;

        Ok(project)
    }

    pub async fn touch_project(&self, id: &str) -> Result<(), CoreError> {
        let now = Utc::now().to_rfc3339();
        sqlx::query("UPDATE projects SET updated_at = ? WHERE id = ?")
            .bind(now)
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn delete_project(&self, id: &str) -> Result<(), CoreError> {
        let result = sqlx::query("DELETE FROM projects WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        if result.rows_affected() == 0 {
            return Err(CoreError::NotFound(format!("project {id}")));
        }
        Ok(())
    }

    // ------------------------------------------------------------------
    // Compile History
    // ------------------------------------------------------------------

    pub async fn record_compile(&self, project_id: &str, result: &CompileResult) -> Result<(), CoreError> {
        let diagnostics_json = serde_json::to_string(&result.diagnostics)
            .unwrap_or_else(|_| "[]".to_string());
        sqlx::query(
            r#"
            INSERT INTO compile_history
                (project_id, success, exit_code, duration_ms, pdf_ready, diagnostics_json, raw_log, compiled_at)
            VALUES (?, ?, ?, ?, ?, ?, ?, ?)
            "#,
        )
        .bind(project_id)
        .bind(if result.success { 1_i64 } else { 0_i64 })
        .bind(result.exit_code)
        .bind(result.duration_ms as i64)
        .bind(if result.pdf_ready { 1_i64 } else { 0_i64 })
        .bind(diagnostics_json)
        .bind(&result.raw_log)
        .bind(result.compiled_at.to_rfc3339())
        .execute(&self.pool)
        .await?;

        sqlx::query(
            r#"
            DELETE FROM compile_history
            WHERE project_id = ?
              AND id NOT IN (
                  SELECT id FROM compile_history
                  WHERE project_id = ?
                  ORDER BY id DESC
                  LIMIT 20
              )
            "#,
        )
        .bind(project_id)
        .bind(project_id)
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    pub async fn last_compile(&self, project_id: &str) -> Result<Option<CompileResult>, CoreError> {
        let row = sqlx::query(
            r#"
            SELECT success, exit_code, duration_ms, pdf_ready, diagnostics_json, raw_log, compiled_at
            FROM compile_history
            WHERE project_id = ?
            ORDER BY id DESC
            LIMIT 1
            "#,
        )
        .bind(project_id)
        .fetch_optional(&self.pool)
        .await?;

        let Some(row) = row else {
            return Ok(None);
        };

        let diagnostics_json: String = row.get("diagnostics_json");
        let diagnostics = serde_json::from_str(&diagnostics_json).unwrap_or_default();
        let compiled_str: String = row.get("compiled_at");

        Ok(Some(CompileResult {
            success: row.get::<i64, _>("success") != 0,
            exit_code: row.get("exit_code"),
            duration_ms: row.get::<i64, _>("duration_ms").max(0) as u64,
            pdf_ready: row.get::<i64, _>("pdf_ready") != 0,
            diagnostics,
            raw_log: row.get("raw_log"),
            compiled_at: Self::parse_dt(&compiled_str),
        }))
    }

    // ------------------------------------------------------------------
    // Users
    // ------------------------------------------------------------------

    pub async fn ensure_local_user(&self) -> Result<User, CoreError> {
        let email = "local@ferrotex.app";
        if let Some((user, _)) = self.get_user_by_email(email).await? {
            return Ok(user);
        }
        let user = User {
            id: "local-user".to_string(),
            email: email.to_string(),
            display_name: "Local Author".to_string(),
            color: pick_user_color(email),
            is_admin: false,
            disabled: false,
            token_version: 1,
            created_at: Utc::now(),
        };
        sqlx::query(
            r#"
            INSERT OR IGNORE INTO users (id, email, display_name, password_hash, color, is_admin, disabled, token_version, created_at)
            VALUES (?, ?, ?, '', ?, 0, 0, 1, ?)
            "#,
        )
        .bind(&user.id)
        .bind(&user.email)
        .bind(&user.display_name)
        .bind(&user.color)
        .bind(user.created_at.to_rfc3339())
        .execute(&self.pool)
        .await?;

        self.get_user_by_id(&user.id).await
    }

    pub async fn create_user(
        &self,
        email: &str,
        display_name: &str,
        password_hash: &str,
    ) -> Result<User, CoreError> {
        self.create_user_with_role(email, display_name, password_hash, false)
            .await
    }

    pub async fn create_user_with_role(
        &self,
        email: &str,
        display_name: &str,
        password_hash: &str,
        is_admin: bool,
    ) -> Result<User, CoreError> {
        let normalized_email = email.trim().to_ascii_lowercase();
        if normalized_email.is_empty() || !normalized_email.contains('@') {
            return Err(CoreError::BadRequest("valid email is required".into()));
        }
        let name = display_name.trim();
        if name.is_empty() {
            return Err(CoreError::BadRequest("display name is required".into()));
        }
        if self.get_user_by_email(&normalized_email).await?.is_some() {
            return Err(CoreError::AlreadyExists(format!(
                "account with email {normalized_email} already exists"
            )));
        }

        let user = User {
            id: Uuid::new_v4().to_string(),
            email: normalized_email.clone(),
            display_name: name.to_string(),
            color: pick_user_color(&normalized_email),
            is_admin,
            disabled: false,
            token_version: 1,
            created_at: Utc::now(),
        };

        sqlx::query(
            r#"
            INSERT INTO users (id, email, display_name, password_hash, color, is_admin, disabled, token_version, created_at)
            VALUES (?, ?, ?, ?, ?, ?, 0, 1, ?)
            "#,
        )
        .bind(&user.id)
        .bind(&user.email)
        .bind(&user.display_name)
        .bind(password_hash)
        .bind(&user.color)
        .bind(if is_admin { 1i64 } else { 0i64 })
        .bind(user.created_at.to_rfc3339())
        .execute(&self.pool)
        .await?;

        Ok(user)
    }

    pub async fn get_user_by_email(&self, email: &str) -> Result<Option<(User, String)>, CoreError> {
        let normalized = email.trim().to_ascii_lowercase();
        let row = sqlx::query(
            "SELECT id, email, display_name, password_hash, color, is_admin, disabled, token_version, created_at FROM users WHERE email = ?",
        )
        .bind(normalized)
        .fetch_optional(&self.pool)
        .await?;

        let Some(row) = row else {
            return Ok(None);
        };
        let hash: String = row.get("password_hash");
        let user = Self::row_to_user(&row);
        Ok(Some((user, hash)))
    }

    pub async fn get_user_by_id(&self, id: &str) -> Result<User, CoreError> {
        let row = sqlx::query(
            "SELECT id, email, display_name, color, is_admin, disabled, token_version, created_at FROM users WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| CoreError::NotFound(format!("user {id}")))?;

        Ok(Self::row_to_user(&row))
    }

    /// Searches active registered users by display name or email (Unicode case-insensitive),
    /// optionally excluding users who are already members of `exclude_project_id`.
    pub async fn search_active_users(
        &self,
        query: &str,
        exclude_project_id: Option<&str>,
        limit: usize,
    ) -> Result<Vec<User>, CoreError> {
        let rows = if let Some(pid) = exclude_project_id.filter(|s| !s.trim().is_empty()) {
            sqlx::query(
                r#"
                SELECT u.id, u.email, u.display_name, u.color, u.is_admin, u.disabled, u.token_version, u.created_at
                FROM users u
                WHERE u.disabled = 0
                  AND u.id != 'local-user'
                  AND u.id NOT IN (SELECT user_id FROM project_members WHERE project_id = ?)
                ORDER BY u.display_name ASC
                "#,
            )
            .bind(pid)
            .fetch_all(&self.pool)
            .await?
        } else {
            sqlx::query(
                r#"
                SELECT id, email, display_name, color, is_admin, disabled, token_version, created_at
                FROM users
                WHERE disabled = 0
                  AND id != 'local-user'
                ORDER BY display_name ASC
                "#,
            )
            .fetch_all(&self.pool)
            .await?
        };

        let needle = query.trim().to_lowercase();
        let mut ranked: Vec<(u8, User)> = Vec::new();
        for row in rows {
            let user = Self::row_to_user(&row);
            if needle.is_empty() {
                ranked.push((3, user));
                continue;
            }
            let name_lc = user.display_name.to_lowercase();
            let email_lc = user.email.to_lowercase();
            let rank = if name_lc == needle || email_lc == needle {
                0
            } else if name_lc.starts_with(&needle) || email_lc.starts_with(&needle) {
                1
            } else if name_lc.contains(&needle) || email_lc.contains(&needle) {
                2
            } else {
                continue;
            };
            ranked.push((rank, user));
        }

        ranked.sort_by(|(ra, ua), (rb, ub)| {
            ra.cmp(rb)
                .then_with(|| ua.display_name.to_lowercase().cmp(&ub.display_name.to_lowercase()))
        });

        Ok(ranked.into_iter().take(limit).map(|(_, u)| u).collect())
    }

    pub async fn find_active_users_by_display_name(&self, name: &str) -> Result<Vec<User>, CoreError> {
        let target = name.trim().to_lowercase();
        if target.is_empty() {
            return Ok(Vec::new());
        }
        let rows = sqlx::query(
            r#"
            SELECT id, email, display_name, color, is_admin, disabled, token_version, created_at
            FROM users
            WHERE disabled = 0 AND id != 'local-user'
            ORDER BY display_name ASC
            "#,
        )
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| Self::row_to_user(&r))
            .filter(|u| u.display_name.trim().to_lowercase() == target)
            .collect())
    }

    pub async fn get_user_auth_state(&self, id: &str) -> Result<Option<(bool, bool, i64)>, CoreError> {
        let row = sqlx::query(
            "SELECT is_admin, disabled, token_version FROM users WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(|r| {
            (
                r.get::<i64, _>("is_admin") != 0,
                r.get::<i64, _>("disabled") != 0,
                r.get::<i64, _>("token_version"),
            )
        }))
    }

    pub async fn list_users_with_stats(&self) -> Result<Vec<AdminUserSummary>, CoreError> {
        let rows = sqlx::query(
            r#"
            SELECT u.id, u.email, u.display_name, u.color, u.is_admin, u.disabled, u.created_at,
                   COUNT(pm.project_id) AS project_count
            FROM users u
            LEFT JOIN project_members pm ON pm.user_id = u.id
            WHERE u.id != 'local-user'
            GROUP BY u.id
            ORDER BY u.is_admin DESC, u.created_at ASC
            "#,
        )
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| {
                let created_str: String = r.get("created_at");
                AdminUserSummary {
                    id: r.get("id"),
                    email: r.get("email"),
                    display_name: r.get("display_name"),
                    color: r.get("color"),
                    is_admin: r.get::<i64, _>("is_admin") != 0,
                    disabled: r.get::<i64, _>("disabled") != 0,
                    project_count: r.get::<i64, _>("project_count"),
                    created_at: Self::parse_dt(&created_str),
                }
            })
            .collect())
    }

    async fn count_active_admins(&self) -> Result<i64, CoreError> {
        let row = sqlx::query(
            "SELECT COUNT(*) AS cnt FROM users WHERE is_admin = 1 AND disabled = 0 AND id != 'local-user'",
        )
        .fetch_one(&self.pool)
        .await?;
        Ok(row.get::<i64, _>("cnt"))
    }

    pub async fn admin_update_user(
        &self,
        id: &str,
        display_name: Option<&str>,
        is_admin: Option<bool>,
        disabled: Option<bool>,
        new_password_hash: Option<&str>,
        revoke_sessions: bool,
    ) -> Result<User, CoreError> {
        if id == "local-user" {
            return Err(CoreError::Forbidden("cannot modify local system user".into()));
        }
        let existing = self.get_user_by_id(id).await?;
        let next_name = display_name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&existing.display_name)
            .to_string();
        let next_admin = is_admin.unwrap_or(existing.is_admin);
        let next_disabled = disabled.unwrap_or(existing.disabled);

        if existing.is_admin && !existing.disabled && (!next_admin || next_disabled) {
            let active_admins = self.count_active_admins().await?;
            if active_admins <= 1 {
                return Err(CoreError::BadRequest(
                    "cannot disable or demote the last active admin account".into(),
                ));
            }
        }

        let bump_tv = revoke_sessions || new_password_hash.is_some() || next_disabled;
        let next_tv = if bump_tv {
            existing.token_version + 1
        } else {
            existing.token_version
        };

        if let Some(hash) = new_password_hash {
            sqlx::query(
                "UPDATE users SET display_name = ?, is_admin = ?, disabled = ?, password_hash = ?, token_version = ? WHERE id = ?",
            )
            .bind(&next_name)
            .bind(if next_admin { 1i64 } else { 0i64 })
            .bind(if next_disabled { 1i64 } else { 0i64 })
            .bind(hash)
            .bind(next_tv)
            .bind(id)
            .execute(&self.pool)
            .await?;
        } else {
            sqlx::query(
                "UPDATE users SET display_name = ?, is_admin = ?, disabled = ?, token_version = ? WHERE id = ?",
            )
            .bind(&next_name)
            .bind(if next_admin { 1i64 } else { 0i64 })
            .bind(if next_disabled { 1i64 } else { 0i64 })
            .bind(next_tv)
            .bind(id)
            .execute(&self.pool)
            .await?;
        }

        self.get_user_by_id(id).await
    }

    pub async fn admin_delete_user(&self, id: &str) -> Result<(), CoreError> {
        if id == "local-user" {
            return Err(CoreError::Forbidden("cannot delete local system user".into()));
        }
        let existing = self.get_user_by_id(id).await?;
        if existing.is_admin && !existing.disabled && self.count_active_admins().await? <= 1 {
            return Err(CoreError::BadRequest(
                "cannot delete the last active admin account".into(),
            ));
        }
        sqlx::query("DELETE FROM users WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn update_own_password(
        &self,
        id: &str,
        new_password_hash: &str,
    ) -> Result<User, CoreError> {
        sqlx::query(
            "UPDATE users SET password_hash = ?, token_version = token_version + 1 WHERE id = ?",
        )
        .bind(new_password_hash)
        .bind(id)
        .execute(&self.pool)
        .await?;
        self.get_user_by_id(id).await
    }

    pub async fn bootstrap_admin_user(
        &self,
        email: &str,
        display_name: &str,
        password_hash: &str,
    ) -> Result<User, CoreError> {
        if let Some((existing, _)) = self.get_user_by_email(email).await? {
            sqlx::query(
                "UPDATE users SET is_admin = 1, disabled = 0 WHERE id = ?",
            )
            .bind(&existing.id)
            .execute(&self.pool)
            .await?;
            return self.get_user_by_id(&existing.id).await;
        }
        self.create_user_with_role(email, display_name, password_hash, true)
            .await
    }

    // ------------------------------------------------------------------
    // Members & Share Links
    // ------------------------------------------------------------------

    pub async fn add_project_member(
        &self,
        project_id: &str,
        user_id: &str,
        role: ProjectRole,
    ) -> Result<(), CoreError> {
        let now = Utc::now().to_rfc3339();
        sqlx::query(
            r#"
            INSERT INTO project_members (project_id, user_id, role, added_at)
            VALUES (?, ?, ?, ?)
            ON CONFLICT(project_id, user_id) DO UPDATE SET role = excluded.role
            "#,
        )
        .bind(project_id)
        .bind(user_id)
        .bind(role.as_str())
        .bind(now)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn get_member_role(
        &self,
        project_id: &str,
        user_id: &str,
    ) -> Result<Option<ProjectRole>, CoreError> {
        let row = sqlx::query(
            "SELECT role FROM project_members WHERE project_id = ? AND user_id = ?",
        )
        .bind(project_id)
        .bind(user_id)
        .fetch_optional(&self.pool)
        .await?;

        Ok(row.and_then(|r| {
            let s: String = r.get("role");
            ProjectRole::from_str(&s).ok()
        }))
    }

    pub async fn list_project_members(&self, project_id: &str) -> Result<Vec<ProjectMember>, CoreError> {
        let rows = sqlx::query(
            r#"
            SELECT pm.project_id, pm.user_id, u.email, u.display_name, u.color, pm.role, pm.added_at
            FROM project_members pm
            INNER JOIN users u ON u.id = pm.user_id
            WHERE pm.project_id = ?
            ORDER BY pm.added_at ASC
            "#,
        )
        .bind(project_id)
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| {
                let role_str: String = r.get("role");
                let added_str: String = r.get("added_at");
                ProjectMember {
                    project_id: r.get("project_id"),
                    user_id: r.get("user_id"),
                    email: r.get("email"),
                    display_name: r.get("display_name"),
                    color: r.get("color"),
                    role: ProjectRole::from_str(&role_str).unwrap_or(ProjectRole::Viewer),
                    added_at: Self::parse_dt(&added_str),
                }
            })
            .collect())
    }

    pub async fn remove_project_member(
        &self,
        project_id: &str,
        user_id: &str,
    ) -> Result<(), CoreError> {
        sqlx::query("DELETE FROM project_members WHERE project_id = ? AND user_id = ?")
            .bind(project_id)
            .bind(user_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn create_share_link(
        &self,
        project_id: &str,
        role: ProjectRole,
        created_by: &str,
    ) -> Result<ShareLink, CoreError> {
        if role == ProjectRole::Owner {
            return Err(CoreError::BadRequest(
                "share links cannot grant owner role".into(),
            ));
        }
        let link = ShareLink {
            id: Uuid::new_v4().to_string(),
            project_id: project_id.to_string(),
            token: Uuid::new_v4().simple().to_string(),
            role,
            enabled: true,
            created_at: Utc::now(),
        };
        sqlx::query(
            r#"
            INSERT INTO share_links (id, project_id, token, role, enabled, created_by, created_at)
            VALUES (?, ?, ?, ?, 1, ?, ?)
            "#,
        )
        .bind(&link.id)
        .bind(&link.project_id)
        .bind(&link.token)
        .bind(link.role.as_str())
        .bind(created_by)
        .bind(link.created_at.to_rfc3339())
        .execute(&self.pool)
        .await?;

        Ok(link)
    }

    pub async fn list_share_links(&self, project_id: &str) -> Result<Vec<ShareLink>, CoreError> {
        let rows = sqlx::query(
            r#"
            SELECT id, project_id, token, role, enabled, created_at
            FROM share_links
            WHERE project_id = ? AND enabled = 1
            ORDER BY created_at DESC
            "#,
        )
        .bind(project_id)
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| {
                let role_str: String = r.get("role");
                let created_str: String = r.get("created_at");
                ShareLink {
                    id: r.get("id"),
                    project_id: r.get("project_id"),
                    token: r.get("token"),
                    role: ProjectRole::from_str(&role_str).unwrap_or(ProjectRole::Viewer),
                    enabled: r.get::<i64, _>("enabled") != 0,
                    created_at: Self::parse_dt(&created_str),
                }
            })
            .collect())
    }

    pub async fn get_share_link_by_token(&self, token: &str) -> Result<Option<ShareLink>, CoreError> {
        let row = sqlx::query(
            r#"
            SELECT id, project_id, token, role, enabled, created_at
            FROM share_links
            WHERE token = ? AND enabled = 1
            "#,
        )
        .bind(token.trim())
        .fetch_optional(&self.pool)
        .await?;

        Ok(row.map(|r| {
            let role_str: String = r.get("role");
            let created_str: String = r.get("created_at");
            ShareLink {
                id: r.get("id"),
                project_id: r.get("project_id"),
                token: r.get("token"),
                role: ProjectRole::from_str(&role_str).unwrap_or(ProjectRole::Viewer),
                enabled: r.get::<i64, _>("enabled") != 0,
                created_at: Self::parse_dt(&created_str),
            }
        }))
    }

    pub async fn revoke_share_link(&self, project_id: &str, link_id: &str) -> Result<(), CoreError> {
        sqlx::query("DELETE FROM share_links WHERE id = ? AND project_id = ?")
            .bind(link_id)
            .bind(project_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    // ------------------------------------------------------------------
    // Snapshots (Version History)
    // ------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    pub async fn create_snapshot(
        &self,
        project_id: &str,
        author_id: &str,
        author_name: &str,
        label: Option<&str>,
        is_auto: bool,
        content_hash: &str,
        files: &[SnapshotFileRecord],
    ) -> Result<SnapshotSummary, CoreError> {
        let id = Uuid::new_v4().to_string();
        let now = Utc::now();
        let file_count = files.len() as i64;

        let mut tx = self.pool.begin().await?;
        sqlx::query(
            r#"
            INSERT INTO project_snapshots
                (id, project_id, label, author_id, author_name, is_auto, content_hash, file_count, created_at)
            VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
            "#,
        )
        .bind(&id)
        .bind(project_id)
        .bind(label)
        .bind(author_id)
        .bind(author_name)
        .bind(if is_auto { 1_i64 } else { 0_i64 })
        .bind(content_hash)
        .bind(file_count)
        .bind(now.to_rfc3339())
        .execute(&mut *tx)
        .await?;

        for f in files {
            sqlx::query(
                r#"
                INSERT INTO snapshot_files (snapshot_id, path, content_text, content_blob, is_binary, size)
                VALUES (?, ?, ?, ?, ?, ?)
                "#,
            )
            .bind(&id)
            .bind(&f.path)
            .bind(&f.content_text)
            .bind(&f.content_blob)
            .bind(if f.is_binary { 1_i64 } else { 0_i64 })
            .bind(f.size as i64)
            .execute(&mut *tx)
            .await?;
        }

        tx.commit().await?;

        Ok(SnapshotSummary {
            id,
            project_id: project_id.to_string(),
            label: label.map(str::to_string),
            author_id: author_id.to_string(),
            author_name: author_name.to_string(),
            is_auto,
            file_count,
            created_at: now,
        })
    }

    pub async fn latest_snapshot_meta(
        &self,
        project_id: &str,
    ) -> Result<Option<(String, bool, DateTime<Utc>)>, CoreError> {
        let row = sqlx::query(
            r#"
            SELECT content_hash, is_auto, created_at
            FROM project_snapshots
            WHERE project_id = ?
            ORDER BY created_at DESC
            LIMIT 1
            "#,
        )
        .bind(project_id)
        .fetch_optional(&self.pool)
        .await?;

        Ok(row.map(|r| {
            let hash: String = r.get("content_hash");
            let is_auto = r.get::<i64, _>("is_auto") != 0;
            let dt = Self::parse_dt(&r.get::<String, _>("created_at"));
            (hash, is_auto, dt)
        }))
    }

    pub async fn list_snapshots(&self, project_id: &str) -> Result<Vec<SnapshotSummary>, CoreError> {
        let rows = sqlx::query(
            r#"
            SELECT id, project_id, label, author_id, author_name, is_auto, file_count, created_at
            FROM project_snapshots
            WHERE project_id = ?
            ORDER BY created_at DESC
            "#,
        )
        .bind(project_id)
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| SnapshotSummary {
                id: r.get("id"),
                project_id: r.get("project_id"),
                label: r.get("label"),
                author_id: r.get("author_id"),
                author_name: r.get("author_name"),
                is_auto: r.get::<i64, _>("is_auto") != 0,
                file_count: r.get("file_count"),
                created_at: Self::parse_dt(&r.get::<String, _>("created_at")),
            })
            .collect())
    }

    pub async fn get_snapshot(
        &self,
        project_id: &str,
        snapshot_id: &str,
    ) -> Result<SnapshotSummary, CoreError> {
        let r = sqlx::query(
            r#"
            SELECT id, project_id, label, author_id, author_name, is_auto, file_count, created_at
            FROM project_snapshots
            WHERE project_id = ? AND id = ?
            "#,
        )
        .bind(project_id)
        .bind(snapshot_id)
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| CoreError::NotFound(format!("snapshot {snapshot_id}")))?;

        Ok(SnapshotSummary {
            id: r.get("id"),
            project_id: r.get("project_id"),
            label: r.get("label"),
            author_id: r.get("author_id"),
            author_name: r.get("author_name"),
            is_auto: r.get::<i64, _>("is_auto") != 0,
            file_count: r.get("file_count"),
            created_at: Self::parse_dt(&r.get::<String, _>("created_at")),
        })
    }

    pub async fn list_snapshot_file_metas(
        &self,
        snapshot_id: &str,
    ) -> Result<Vec<SnapshotFileMeta>, CoreError> {
        let rows = sqlx::query(
            r#"
            SELECT path, is_binary, size
            FROM snapshot_files
            WHERE snapshot_id = ?
            ORDER BY path ASC
            "#,
        )
        .bind(snapshot_id)
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| SnapshotFileMeta {
                path: r.get("path"),
                is_binary: r.get::<i64, _>("is_binary") != 0,
                size: r.get::<i64, _>("size").max(0) as u64,
            })
            .collect())
    }

    pub async fn get_snapshot_files(
        &self,
        snapshot_id: &str,
    ) -> Result<Vec<SnapshotFileRecord>, CoreError> {
        let rows = sqlx::query(
            r#"
            SELECT path, content_text, content_blob, is_binary, size
            FROM snapshot_files
            WHERE snapshot_id = ?
            ORDER BY path ASC
            "#,
        )
        .bind(snapshot_id)
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| SnapshotFileRecord {
                path: r.get("path"),
                content_text: r.get("content_text"),
                content_blob: r.get("content_blob"),
                is_binary: r.get::<i64, _>("is_binary") != 0,
                size: r.get::<i64, _>("size").max(0) as u64,
            })
            .collect())
    }

    // ------------------------------------------------------------------
    // Comment Threads & Messages
    // ------------------------------------------------------------------

    pub async fn list_comment_threads(
        &self,
        project_id: &str,
        file_filter: Option<&str>,
        include_resolved: bool,
    ) -> Result<Vec<CommentThread>, CoreError> {
        let thread_rows = sqlx::query(
            r#"
            SELECT id, project_id, file_path, line_start, line_end, quote, resolved,
                   author_id, author_name, author_color, created_at, updated_at
            FROM comment_threads
            WHERE project_id = ?
              AND (? IS NULL OR file_path = ?)
              AND (? = 1 OR resolved = 0)
            ORDER BY resolved ASC, file_path ASC, line_start ASC, created_at ASC
            "#,
        )
        .bind(project_id)
        .bind(file_filter)
        .bind(file_filter)
        .bind(if include_resolved { 1_i64 } else { 0_i64 })
        .fetch_all(&self.pool)
        .await?;

        let msg_rows = sqlx::query(
            r#"
            SELECT m.id, m.thread_id, m.author_id, m.author_name, m.author_color, m.body, m.created_at
            FROM comment_messages m
            INNER JOIN comment_threads t ON t.id = m.thread_id
            WHERE t.project_id = ?
            ORDER BY m.created_at ASC
            "#,
        )
        .bind(project_id)
        .fetch_all(&self.pool)
        .await?;

        let mut msgs_by_thread: HashMap<String, Vec<CommentMessage>> = HashMap::new();
        for mr in msg_rows {
            let tid: String = mr.get("thread_id");
            msgs_by_thread.entry(tid.clone()).or_default().push(CommentMessage {
                id: mr.get("id"),
                thread_id: tid,
                author_id: mr.get("author_id"),
                author_name: mr.get("author_name"),
                author_color: mr.get("author_color"),
                body: mr.get("body"),
                created_at: Self::parse_dt(&mr.get::<String, _>("created_at")),
            });
        }

        Ok(thread_rows
            .into_iter()
            .map(|r| {
                let id: String = r.get("id");
                let messages = msgs_by_thread.remove(&id).unwrap_or_default();
                CommentThread {
                    id,
                    project_id: r.get("project_id"),
                    file_path: r.get("file_path"),
                    line_start: r.get::<i64, _>("line_start").max(1) as u32,
                    line_end: r.get::<i64, _>("line_end").max(1) as u32,
                    quote: r.get("quote"),
                    resolved: r.get::<i64, _>("resolved") != 0,
                    author_id: r.get("author_id"),
                    author_name: r.get("author_name"),
                    author_color: r.get("author_color"),
                    created_at: Self::parse_dt(&r.get::<String, _>("created_at")),
                    updated_at: Self::parse_dt(&r.get::<String, _>("updated_at")),
                    messages,
                }
            })
            .collect())
    }

    pub async fn get_comment_thread(
        &self,
        project_id: &str,
        thread_id: &str,
    ) -> Result<CommentThread, CoreError> {
        let r = sqlx::query(
            r#"
            SELECT id, project_id, file_path, line_start, line_end, quote, resolved,
                   author_id, author_name, author_color, created_at, updated_at
            FROM comment_threads
            WHERE project_id = ? AND id = ?
            "#,
        )
        .bind(project_id)
        .bind(thread_id)
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| CoreError::NotFound(format!("comment thread {thread_id}")))?;

        let msg_rows = sqlx::query(
            r#"
            SELECT id, thread_id, author_id, author_name, author_color, body, created_at
            FROM comment_messages
            WHERE thread_id = ?
            ORDER BY created_at ASC
            "#,
        )
        .bind(thread_id)
        .fetch_all(&self.pool)
        .await?;

        let messages = msg_rows
            .into_iter()
            .map(|mr| CommentMessage {
                id: mr.get("id"),
                thread_id: mr.get("thread_id"),
                author_id: mr.get("author_id"),
                author_name: mr.get("author_name"),
                author_color: mr.get("author_color"),
                body: mr.get("body"),
                created_at: Self::parse_dt(&mr.get::<String, _>("created_at")),
            })
            .collect();

        Ok(CommentThread {
            id: r.get("id"),
            project_id: r.get("project_id"),
            file_path: r.get("file_path"),
            line_start: r.get::<i64, _>("line_start").max(1) as u32,
            line_end: r.get::<i64, _>("line_end").max(1) as u32,
            quote: r.get("quote"),
            resolved: r.get::<i64, _>("resolved") != 0,
            author_id: r.get("author_id"),
            author_name: r.get("author_name"),
            author_color: r.get("author_color"),
            created_at: Self::parse_dt(&r.get::<String, _>("created_at")),
            updated_at: Self::parse_dt(&r.get::<String, _>("updated_at")),
            messages,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn create_comment_thread(
        &self,
        project_id: &str,
        file_path: &str,
        line_start: u32,
        line_end: u32,
        quote: Option<&str>,
        author_id: &str,
        author_name: &str,
        author_color: &str,
        body: &str,
    ) -> Result<CommentThread, CoreError> {
        let trimmed = body.trim();
        if trimmed.is_empty() {
            return Err(CoreError::BadRequest("comment body must not be empty".into()));
        }
        let thread_id = Uuid::new_v4().to_string();
        let msg_id = Uuid::new_v4().to_string();
        let now = Utc::now();
        let ls = line_start.max(1);
        let le = line_end.max(ls);

        let mut tx = self.pool.begin().await?;
        sqlx::query(
            r#"
            INSERT INTO comment_threads
                (id, project_id, file_path, line_start, line_end, quote, resolved, author_id, author_name, author_color, created_at, updated_at)
            VALUES (?, ?, ?, ?, ?, ?, 0, ?, ?, ?, ?, ?)
            "#,
        )
        .bind(&thread_id)
        .bind(project_id)
        .bind(file_path)
        .bind(ls as i64)
        .bind(le as i64)
        .bind(quote)
        .bind(author_id)
        .bind(author_name)
        .bind(author_color)
        .bind(now.to_rfc3339())
        .bind(now.to_rfc3339())
        .execute(&mut *tx)
        .await?;

        sqlx::query(
            r#"
            INSERT INTO comment_messages
                (id, thread_id, author_id, author_name, author_color, body, created_at)
            VALUES (?, ?, ?, ?, ?, ?, ?)
            "#,
        )
        .bind(&msg_id)
        .bind(&thread_id)
        .bind(author_id)
        .bind(author_name)
        .bind(author_color)
        .bind(trimmed)
        .bind(now.to_rfc3339())
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;

        Ok(CommentThread {
            id: thread_id.clone(),
            project_id: project_id.to_string(),
            file_path: file_path.to_string(),
            line_start: ls,
            line_end: le,
            quote: quote.map(str::to_string),
            resolved: false,
            author_id: author_id.to_string(),
            author_name: author_name.to_string(),
            author_color: author_color.to_string(),
            created_at: now,
            updated_at: now,
            messages: vec![CommentMessage {
                id: msg_id,
                thread_id,
                author_id: author_id.to_string(),
                author_name: author_name.to_string(),
                author_color: author_color.to_string(),
                body: trimmed.to_string(),
                created_at: now,
            }],
        })
    }

    pub async fn add_comment_reply(
        &self,
        project_id: &str,
        thread_id: &str,
        author_id: &str,
        author_name: &str,
        author_color: &str,
        body: &str,
    ) -> Result<CommentThread, CoreError> {
        let trimmed = body.trim();
        if trimmed.is_empty() {
            return Err(CoreError::BadRequest("reply body must not be empty".into()));
        }
        let _ = self.get_comment_thread(project_id, thread_id).await?;
        let msg_id = Uuid::new_v4().to_string();
        let now = Utc::now();

        sqlx::query(
            r#"
            INSERT INTO comment_messages
                (id, thread_id, author_id, author_name, author_color, body, created_at)
            VALUES (?, ?, ?, ?, ?, ?, ?)
            "#,
        )
        .bind(&msg_id)
        .bind(thread_id)
        .bind(author_id)
        .bind(author_name)
        .bind(author_color)
        .bind(trimmed)
        .bind(now.to_rfc3339())
        .execute(&self.pool)
        .await?;

        sqlx::query("UPDATE comment_threads SET updated_at = ? WHERE id = ?")
            .bind(now.to_rfc3339())
            .bind(thread_id)
            .execute(&self.pool)
            .await?;

        self.get_comment_thread(project_id, thread_id).await
    }

    pub async fn set_comment_resolved(
        &self,
        project_id: &str,
        thread_id: &str,
        resolved: bool,
    ) -> Result<CommentThread, CoreError> {
        let now = Utc::now().to_rfc3339();
        let res = sqlx::query(
            "UPDATE comment_threads SET resolved = ?, updated_at = ? WHERE project_id = ? AND id = ?",
        )
        .bind(if resolved { 1_i64 } else { 0_i64 })
        .bind(now)
        .bind(project_id)
        .bind(thread_id)
        .execute(&self.pool)
        .await?;
        if res.rows_affected() == 0 {
            return Err(CoreError::NotFound(format!("comment thread {thread_id}")));
        }
        self.get_comment_thread(project_id, thread_id).await
    }

    pub async fn delete_comment_thread(
        &self,
        project_id: &str,
        thread_id: &str,
    ) -> Result<(), CoreError> {
        let res = sqlx::query("DELETE FROM comment_threads WHERE project_id = ? AND id = ?")
            .bind(project_id)
            .bind(thread_id)
            .execute(&self.pool)
            .await?;
        if res.rows_affected() == 0 {
            return Err(CoreError::NotFound(format!("comment thread {thread_id}")));
        }
        Ok(())
    }
}
