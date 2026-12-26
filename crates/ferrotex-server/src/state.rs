use crate::collab::CollabHub;
use ferrotex_core::{
    AuthService, CompileBackend, CompileResult, ProjectRepository, ProjectStorage,
    ToolchainStatus, User,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{broadcast, Mutex, RwLock};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ProjectEvent {
    CompileStarted { project_id: String },
    CompileFinished { project_id: String, result: CompileResult },
    FilesUpdated { project_id: String },
    CommentsUpdated { project_id: String },
    SnapshotsUpdated { project_id: String },
}

#[derive(Clone)]
pub struct AppState {
    pub repo: ProjectRepository,
    pub storage: ProjectStorage,
    pub compiler: Arc<dyn CompileBackend>,
    pub compiler_backend_name: String,
    pub toolchain: ToolchainStatus,
    pub auth: Arc<AuthService>,
    pub auth_required: bool,
    pub local_user: User,
    pub collab: Arc<CollabHub>,
    pub project_locks: Arc<Mutex<HashMap<String, Arc<Mutex<()>>>>>,
    pub event_channels: Arc<RwLock<HashMap<String, broadcast::Sender<ProjectEvent>>>>,
    pub last_compile_cache: Arc<RwLock<HashMap<String, CompileResult>>>,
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
        local_user: User,
    ) -> Self {
        Self {
            repo,
            storage,
            compiler,
            compiler_backend_name,
            toolchain,
            auth,
            auth_required,
            local_user,
            collab: Arc::new(CollabHub::new()),
            project_locks: Arc::new(Mutex::new(HashMap::new())),
            event_channels: Arc::new(RwLock::new(HashMap::new())),
            last_compile_cache: Arc::new(RwLock::new(HashMap::new())),
        }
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
