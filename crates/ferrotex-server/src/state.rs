use crate::collab::CollabHub;
use ferrotex_core::{
    AuthService, CompileBackend, CompileResult, CoreError, ProjectRepository, ProjectRole,
    ProjectStorage, ToolchainStatus, User,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{broadcast, Mutex, RwLock, Semaphore};

const LOGIN_RATE_WINDOW: Duration = Duration::from_secs(300);
const LOGIN_MAX_FAILURES: usize = 8;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectPresenceEntry {
    pub user_id: String,
    pub display_name: String,
    pub color: String,
    pub role: ProjectRole,
    pub active_file: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ProjectEvent {
    CompileStarted {
        project_id: String,
    },
    CompileFinished {
        project_id: String,
        result: CompileResult,
    },
    FilesUpdated {
        project_id: String,
    },
    CommentsUpdated {
        project_id: String,
    },
    SnapshotsUpdated {
        project_id: String,
    },
    MembersUpdated {
        project_id: String,
    },
    PresenceUpdated {
        project_id: String,
        users: Vec<ProjectPresenceEntry>,
    },
}

type PresenceMap = HashMap<String, Vec<(u64, ProjectPresenceEntry)>>;

#[derive(Clone)]
pub struct AppState {
    pub repo: ProjectRepository,
    pub storage: ProjectStorage,
    pub compiler: Arc<dyn CompileBackend>,
    pub compiler_backend_name: String,
    pub toolchain: ToolchainStatus,
    pub auth: Arc<AuthService>,
    pub auth_required: bool,
    pub allow_register: bool,
    pub allow_guest_share: bool,
    pub max_concurrent_compiles: usize,
    pub local_user: User,
    pub collab: Arc<CollabHub>,
    pub compile_semaphore: Arc<Semaphore>,
    pub login_failures: Arc<Mutex<HashMap<String, Vec<Instant>>>>,
    pub project_locks: Arc<Mutex<HashMap<String, Arc<Mutex<()>>>>>,
    pub event_channels: Arc<RwLock<HashMap<String, broadcast::Sender<ProjectEvent>>>>,
    pub last_compile_cache: Arc<RwLock<HashMap<String, CompileResult>>>,
    pub project_presence: Arc<RwLock<PresenceMap>>,
    pub next_presence_session_id: Arc<AtomicU64>,
}

fn dedup_presence(sessions: &[(u64, ProjectPresenceEntry)]) -> Vec<ProjectPresenceEntry> {
    let mut by_user: HashMap<String, ProjectPresenceEntry> = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    for (_sid, entry) in sessions {
        if let Some(existing) = by_user.get_mut(&entry.user_id) {
            existing.display_name = entry.display_name.clone();
            existing.color = entry.color.clone();
            existing.role = entry.role;
            if entry.active_file.is_some() {
                existing.active_file = entry.active_file.clone();
            }
        } else {
            order.push(entry.user_id.clone());
            by_user.insert(entry.user_id.clone(), entry.clone());
        }
    }
    order
        .into_iter()
        .filter_map(|uid| by_user.remove(&uid))
        .collect()
}

impl AppState {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        repo: ProjectRepository,
        storage: ProjectStorage,
        compiler: Arc<dyn CompileBackend>,
        compiler_backend_name: String,
        toolchain: ToolchainStatus,
        auth: Arc<AuthService>,
        auth_required: bool,
        allow_register: bool,
        allow_guest_share: bool,
        local_user: User,
    ) -> Self {
        let max_compiles = std::env::var("FERROTEX_MAX_CONCURRENT_COMPILES")
            .ok()
            .and_then(|v| v.trim().parse::<usize>().ok())
            .map(|n| n.max(1))
            .unwrap_or(2);
        Self {
            repo,
            storage,
            compiler,
            compiler_backend_name,
            toolchain,
            auth,
            auth_required,
            allow_register,
            allow_guest_share,
            max_concurrent_compiles: max_compiles,
            local_user,
            collab: Arc::new(CollabHub::new()),
            compile_semaphore: Arc::new(Semaphore::new(max_compiles)),
            login_failures: Arc::new(Mutex::new(HashMap::new())),
            project_locks: Arc::new(Mutex::new(HashMap::new())),
            event_channels: Arc::new(RwLock::new(HashMap::new())),
            last_compile_cache: Arc::new(RwLock::new(HashMap::new())),
            project_presence: Arc::new(RwLock::new(HashMap::new())),
            next_presence_session_id: Arc::new(AtomicU64::new(1)),
        }
    }

    pub fn alloc_presence_session_id(&self) -> u64 {
        self.next_presence_session_id.fetch_add(1, Ordering::Relaxed)
    }

    pub async fn register_presence(
        &self,
        project_id: &str,
        session_id: u64,
        entry: ProjectPresenceEntry,
    ) -> Vec<ProjectPresenceEntry> {
        let mut map = self.project_presence.write().await;
        let sessions = map.entry(project_id.to_string()).or_default();
        sessions.push((session_id, entry));
        dedup_presence(sessions)
    }

    pub async fn update_presence_file(
        &self,
        project_id: &str,
        session_id: u64,
        active_file: Option<String>,
    ) -> Vec<ProjectPresenceEntry> {
        let mut map = self.project_presence.write().await;
        let Some(sessions) = map.get_mut(project_id) else {
            return Vec::new();
        };
        if let Some((_, entry)) = sessions.iter_mut().find(|(sid, _)| *sid == session_id) {
            entry.active_file = active_file;
        }
        dedup_presence(sessions)
    }

    pub async fn unregister_presence(
        &self,
        project_id: &str,
        session_id: u64,
    ) -> Vec<ProjectPresenceEntry> {
        let mut map = self.project_presence.write().await;
        let Some(sessions) = map.get_mut(project_id) else {
            return Vec::new();
        };
        sessions.retain(|(sid, _)| *sid != session_id);
        let deduped = dedup_presence(sessions);
        if sessions.is_empty() {
            map.remove(project_id);
        }
        deduped
    }

    pub async fn check_login_rate_limit(&self, key: &str) -> Result<(), CoreError> {
        let mut map = self.login_failures.lock().await;
        let now = Instant::now();
        if let Some(entries) = map.get_mut(key) {
            entries.retain(|t| now.duration_since(*t) < LOGIN_RATE_WINDOW);
            if entries.len() >= LOGIN_MAX_FAILURES {
                return Err(CoreError::TooManyRequests(
                    "too many failed login attempts; please wait 5 minutes".into(),
                ));
            }
        }
        Ok(())
    }

    pub async fn record_login_failure(&self, key: &str) {
        let mut map = self.login_failures.lock().await;
        let now = Instant::now();
        // Opportunistically purge stale keys to bound memory.
        map.retain(|_, v| {
            v.retain(|t| now.duration_since(*t) < LOGIN_RATE_WINDOW);
            !v.is_empty()
        });
        map.entry(key.to_string()).or_default().push(now);
    }

    pub async fn clear_login_failures(&self, key: &str) {
        self.login_failures.lock().await.remove(key);
    }

    pub async fn project_lock(&self, project_id: &str) -> Arc<Mutex<()>> {
        let mut locks = self.project_locks.lock().await;
        locks
            .entry(project_id.to_string())
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone()
    }

    pub async fn subscribe(&self, project_id: &str) -> broadcast::Receiver<ProjectEvent> {
        let mut channels = self.event_channels.write().await;
        let tx = channels
            .entry(project_id.to_string())
            .or_insert_with(|| broadcast::channel(64).0);
        tx.subscribe()
    }

    pub async fn emit(&self, project_id: &str, event: ProjectEvent) {
        let channels = self.event_channels.read().await;
        if let Some(tx) = channels.get(project_id) {
            let _ = tx.send(event);
        }
    }
}
