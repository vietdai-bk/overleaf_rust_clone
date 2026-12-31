use ferrotex_core::{CoreError, ProjectStorage};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use tokio::sync::{broadcast, Mutex, RwLock};
use yrs::block::ClientID;
use yrs::encoding::read::Cursor;
use yrs::sync::{Awareness, Message, MessageReader, SyncMessage};
use yrs::updates::decoder::{Decode, DecoderV1};
use yrs::updates::encoder::Encode;
use yrs::{Doc, GetString, ReadTxn, StateVector, Text, Transact, Update};

pub const CODEMIRROR_FIELD: &str = "codemirror";

fn fnv1a_hex(input: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in input.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

fn crdt_state_path(storage: &ProjectStorage, project_id: &str, rel_path: &str) -> PathBuf {
    storage
        .build_dir(project_id)
        .join(".crdt")
        .join(format!("{}.yrs", fnv1a_hex(rel_path)))
}

async fn write_crdt_state(path: &Path, bytes: &[u8]) -> Result<(), CoreError> {
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    tokio::fs::write(path, bytes).await?;
    Ok(())
}

/// Server-authoritative Yjs/Yrs CRDT document room for a single `(project_id, rel_path)` file.
pub struct DocRoom {
    awareness: Mutex<Awareness>,
    dirty: AtomicBool,
    tx: broadcast::Sender<(u64, Vec<u8>)>,
    peer_clients: Mutex<HashMap<u64, HashSet<ClientID>>>,
}

impl DocRoom {
    pub fn new_with_text(initial_text: &str) -> Self {
        let doc = Doc::new();
        {
            let text = doc.get_or_insert_text(CODEMIRROR_FIELD);
            let mut txn = doc.transact_mut();
            if !initial_text.is_empty() {
                text.insert(&mut txn, 0, initial_text);
            }
        }
        let awareness = Awareness::new(doc);
        let (tx, _rx) = broadcast::channel(256);
        Self {
            awareness: Mutex::new(awareness),
            dirty: AtomicBool::new(false),
            tx,
            peer_clients: Mutex::new(HashMap::new()),
        }
    }

    pub fn from_persisted_state(state_bytes: &[u8]) -> Result<Self, CoreError> {
        let doc = Doc::new();
        let update = Update::decode_v1(state_bytes)
            .map_err(|e| CoreError::Other(format!("invalid persisted CRDT state: {e}")))?;
        doc.transact_mut()
            .apply_update(update)
            .map_err(|e| CoreError::Other(format!("failed to apply persisted CRDT state: {e}")))?;
        let awareness = Awareness::new(doc);
        let (tx, _rx) = broadcast::channel(256);
        Ok(Self {
            awareness: Mutex::new(awareness),
            dirty: AtomicBool::new(false),
            tx,
            peer_clients: Mutex::new(HashMap::new()),
        })
    }

    pub async fn encode_full_state(&self) -> Vec<u8> {
        let awareness = self.awareness.lock().await;
        let bytes = awareness
            .doc()
            .transact()
            .encode_state_as_update_v1(&StateVector::default());
        bytes
    }

    pub fn subscribe(&self) -> broadcast::Receiver<(u64, Vec<u8>)> {
        self.tx.subscribe()
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty.load(Ordering::Acquire)
    }

    pub fn clear_dirty(&self) {
        self.dirty.store(false, Ordering::Release);
    }

    pub async fn initial_messages(&self) -> Vec<Vec<u8>> {
        let awareness = self.awareness.lock().await;
        let mut out = Vec::new();
        let sv = awareness.doc().transact().state_vector();
        out.push(Message::Sync(SyncMessage::SyncStep1(sv)).encode_v1());
        if let Ok(aw_update) = awareness.update() {
            if !aw_update.clients.is_empty() {
                out.push(Message::Awareness(aw_update).encode_v1());
            }
        }
        out
    }

    pub async fn current_text(&self) -> String {
        let awareness = self.awareness.lock().await;
        let doc = awareness.doc();
        let text = doc.get_or_insert_text(CODEMIRROR_FIELD);
        let txn = doc.transact();
        text.get_string(&txn)
    }

    /// Replaces the document text in-place inside a Yrs transaction and broadcasts
    /// the resulting update to all connected clients (e.g. after REST write or snapshot restore).
    pub async fn replace_text(&self, new_text: &str) {
        let update_bytes = {
            let awareness = self.awareness.lock().await;
            let doc = awareness.doc();
            let text = doc.get_or_insert_text(CODEMIRROR_FIELD);
            let mut txn = doc.transact_mut();
            let current = text.get_string(&txn);
            if current == new_text {
                return;
            }
            let len = text.len(&txn);
            if len > 0 {
                text.remove_range(&mut txn, 0, len);
            }
            if !new_text.is_empty() {
                text.insert(&mut txn, 0, new_text);
            }
            txn.encode_update_v1()
        };
        self.clear_dirty();
        let frame = Message::Sync(SyncMessage::Update(update_bytes)).encode_v1();
        let _ = self.tx.send((0, frame));
    }

    /// Processes an incoming binary Y-protocol frame from `peer_id`.
    /// Returns direct reply frames to send back to the sender, while broadcasting
    /// mutations and awareness updates to all other peers.
    pub async fn handle_client_message(
        &self,
        peer_id: u64,
        data: &[u8],
        can_edit: bool,
    ) -> Vec<Vec<u8>> {
        let mut replies = Vec::new();
        let mut broadcasts: Vec<Vec<u8>> = Vec::new();
        let mut seen_clients = Vec::new();

        {
            let mut decoder = DecoderV1::new(Cursor::new(data));
            let reader = MessageReader::new(&mut decoder);
            let mut awareness = self.awareness.lock().await;

            for item in reader {
                let Ok(msg) = item else {
                    break;
                };
                match msg {
                    Message::Sync(SyncMessage::SyncStep1(sv)) => {
                        let diff = awareness.doc().transact().encode_diff_v1(&sv);
                        replies.push(Message::Sync(SyncMessage::SyncStep2(diff)).encode_v1());
                    }
                    Message::Sync(SyncMessage::SyncStep2(upd)) => {
                        if !can_edit {
                            continue;
                        }
                        if let Ok(update) = Update::decode_v1(&upd) {
                            let mut txn = awareness.doc_mut().transact_mut();
                            if txn.apply_update(update).is_ok() {
                                drop(txn);
                                self.dirty.store(true, Ordering::Release);
                                broadcasts.push(Message::Sync(SyncMessage::Update(upd)).encode_v1());
                            }
                        }
                    }
                    Message::Sync(SyncMessage::Update(upd)) => {
                        if !can_edit {
                            continue;
                        }
                        if let Ok(update) = Update::decode_v1(&upd) {
                            let mut txn = awareness.doc_mut().transact_mut();
                            if txn.apply_update(update).is_ok() {
                                drop(txn);
                                self.dirty.store(true, Ordering::Release);
                                broadcasts.push(Message::Sync(SyncMessage::Update(upd)).encode_v1());
                            }
                        }
                    }
                    Message::AwarenessQuery => {
                        if let Ok(aw) = awareness.update() {
                            replies.push(Message::Awareness(aw).encode_v1());
                        }
                    }
                    Message::Awareness(aw_update) => {
                        seen_clients.extend(aw_update.clients.keys().copied());
                        let encoded = Message::Awareness(aw_update.clone()).encode_v1();
                        if awareness.apply_update(aw_update).is_ok() {
                            broadcasts.push(encoded);
                        }
                    }
                    Message::Auth(_) | Message::Custom(_, _) => {}
                }
            }
        }

        if !seen_clients.is_empty() {
            let mut map = self.peer_clients.lock().await;
            let entry = map.entry(peer_id).or_default();
            for cid in seen_clients {
                entry.insert(cid);
            }
        }

        for frame in broadcasts {
            let _ = self.tx.send((peer_id, frame));
        }

        replies
    }

    /// Removes awareness states belonging to `peer_id` and notifies remaining peers.
    pub async fn disconnect_peer(&self, peer_id: u64) {
        let client_ids: Vec<ClientID> = {
            let mut map = self.peer_clients.lock().await;
            map.remove(&peer_id)
                .map(|s| s.into_iter().collect())
                .unwrap_or_default()
        };
        if client_ids.is_empty() {
            return;
        }
        let removal_frame = {
            let mut awareness = self.awareness.lock().await;
            for cid in &client_ids {
                awareness.remove_state(*cid);
            }
            awareness
                .update_with_clients(client_ids)
                .ok()
                .map(|upd| Message::Awareness(upd).encode_v1())
        };
        if let Some(frame) = removal_frame {
            let _ = self.tx.send((peer_id, frame));
        }
    }
}

pub struct CollabHub {
    rooms: RwLock<HashMap<(String, String), Arc<DocRoom>>>,
    next_peer_id: AtomicU64,
}

impl Default for CollabHub {
    fn default() -> Self {
        Self::new()
    }
}

impl CollabHub {
    pub fn new() -> Self {
        Self {
            rooms: RwLock::new(HashMap::new()),
            next_peer_id: AtomicU64::new(1),
        }
    }

    pub fn alloc_peer_id(&self) -> u64 {
        self.next_peer_id.fetch_add(1, Ordering::Relaxed)
    }

    pub async fn get_or_load_room(
        &self,
        project_id: &str,
        rel_path: &str,
        storage: &ProjectStorage,
    ) -> Result<Arc<DocRoom>, CoreError> {
        let key = (project_id.to_string(), rel_path.to_string());
        if let Some(room) = self.rooms.read().await.get(&key).cloned() {
            return Ok(room);
        }

        let (initial_text, is_binary) = storage.read_text_file(project_id, rel_path).await?;
        if is_binary {
            return Err(CoreError::BadRequest(
                "cannot open collaborative session for binary file".into(),
            ));
        }

        let mut rooms = self.rooms.write().await;
        if let Some(existing) = rooms.get(&key).cloned() {
            return Ok(existing);
        }

        let state_path = crdt_state_path(storage, project_id, rel_path);
        let room = if state_path.exists() {
            match tokio::fs::read(&state_path).await {
                Ok(bytes) => match DocRoom::from_persisted_state(&bytes) {
                    Ok(loaded) => {
                        if loaded.current_text().await != initial_text {
                            loaded.replace_text(&initial_text).await;
                            let state_bytes = loaded.encode_full_state().await;
                            let _ = write_crdt_state(&state_path, &state_bytes).await;
                        }
                        Arc::new(loaded)
                    }
                    Err(_) => {
                        let fresh = Arc::new(DocRoom::new_with_text(&initial_text));
                        let state_bytes = fresh.encode_full_state().await;
                        let _ = write_crdt_state(&state_path, &state_bytes).await;
                        fresh
                    }
                },
                Err(_) => {
                    let fresh = Arc::new(DocRoom::new_with_text(&initial_text));
                    let state_bytes = fresh.encode_full_state().await;
                    let _ = write_crdt_state(&state_path, &state_bytes).await;
                    fresh
                }
            }
        } else {
            let fresh = Arc::new(DocRoom::new_with_text(&initial_text));
            let state_bytes = fresh.encode_full_state().await;
            let _ = write_crdt_state(&state_path, &state_bytes).await;
            fresh
        };

        rooms.insert(key, room.clone());
        Ok(room)
    }

    pub async fn flush_room(
        &self,
        project_id: &str,
        rel_path: &str,
        storage: &ProjectStorage,
    ) -> Result<bool, CoreError> {
        let key = (project_id.to_string(), rel_path.to_string());
        let Some(room) = self.rooms.read().await.get(&key).cloned() else {
            return Ok(false);
        };
        if !room.is_dirty() {
            return Ok(false);
        }
        let text = room.current_text().await;
        let state_bytes = room.encode_full_state().await;
        storage.write_text_file(project_id, rel_path, &text).await?;
        let _ = write_crdt_state(&crdt_state_path(storage, project_id, rel_path), &state_bytes).await;
        room.clear_dirty();
        Ok(true)
    }

    pub async fn flush_project(
        &self,
        project_id: &str,
        storage: &ProjectStorage,
    ) -> Result<usize, CoreError> {
        let targets: Vec<(String, Arc<DocRoom>)> = {
            let rooms = self.rooms.read().await;
            rooms
                .iter()
                .filter(|((pid, _), room)| pid == project_id && room.is_dirty())
                .map(|((_, path), room)| (path.clone(), room.clone()))
                .collect()
        };
        let mut flushed = 0usize;
        for (path, room) in targets {
            let text = room.current_text().await;
            let state_bytes = room.encode_full_state().await;
            storage.write_text_file(project_id, &path, &text).await?;
            let _ = write_crdt_state(&crdt_state_path(storage, project_id, &path), &state_bytes).await;
            room.clear_dirty();
            flushed += 1;
        }
        Ok(flushed)
    }

    pub async fn flush_all_dirty(&self, storage: &ProjectStorage) {
        let targets: Vec<(String, String, Arc<DocRoom>)> = {
            let rooms = self.rooms.read().await;
            rooms
                .iter()
                .filter(|(_, room)| room.is_dirty())
                .map(|((pid, path), room)| (pid.clone(), path.clone(), room.clone()))
                .collect()
        };
        for (pid, path, room) in targets {
            let text = room.current_text().await;
            let state_bytes = room.encode_full_state().await;
            if storage.write_text_file(&pid, &path, &text).await.is_ok() {
                let _ = write_crdt_state(&crdt_state_path(storage, &pid, &path), &state_bytes).await;
                room.clear_dirty();
            }
        }
    }

    pub async fn replace_doc_content(
        &self,
        project_id: &str,
        rel_path: &str,
        new_text: &str,
        storage: &ProjectStorage,
    ) {
        let key = (project_id.to_string(), rel_path.to_string());
        if let Some(room) = self.rooms.read().await.get(&key).cloned() {
            room.replace_text(new_text).await;
            let state_bytes = room.encode_full_state().await;
            let _ = write_crdt_state(&crdt_state_path(storage, project_id, rel_path), &state_bytes)
                .await;
        }
    }

    pub async fn flush_prefix(
        &self,
        project_id: &str,
        prefix: &str,
        storage: &ProjectStorage,
    ) -> Result<usize, CoreError> {
        let child_prefix = format!("{prefix}/");
        let targets: Vec<(String, Arc<DocRoom>)> = {
            let rooms = self.rooms.read().await;
            rooms
                .iter()
                .filter(|((pid, path), room)| {
                    pid == project_id
                        && room.is_dirty()
                        && (path == prefix || path.starts_with(&child_prefix))
                })
                .map(|((_, path), room)| (path.clone(), room.clone()))
                .collect()
        };
        let mut flushed = 0usize;
        for (path, room) in targets {
            let text = room.current_text().await;
            let state_bytes = room.encode_full_state().await;
            storage.write_text_file(project_id, &path, &text).await?;
            let _ = write_crdt_state(&crdt_state_path(storage, project_id, &path), &state_bytes).await;
            room.clear_dirty();
            flushed += 1;
        }
        Ok(flushed)
    }

    pub async fn close_project_rooms(&self, project_id: &str) {
        let mut rooms = self.rooms.write().await;
        rooms.retain(|(pid, _), _| pid != project_id);
    }

    pub async fn rename_doc_room(&self, project_id: &str, from_path: &str, to_path: &str) {
        let child_prefix = format!("{from_path}/");
        let mut rooms = self.rooms.write().await;
        let matching: Vec<(String, String)> = rooms
            .keys()
            .filter_map(|(pid, path)| {
                if pid != project_id {
                    return None;
                }
                if path == from_path {
                    Some((path.clone(), to_path.to_string()))
                } else {
                    path.strip_prefix(&child_prefix)
                        .map(|rest| (path.clone(), format!("{to_path}/{rest}")))
                }
            })
            .collect();
        for (old_p, new_p) in matching {
            if let Some(room) = rooms.remove(&(project_id.to_string(), old_p)) {
                rooms.insert((project_id.to_string(), new_p), room);
            }
        }
    }

    pub async fn remove_doc_room(&self, project_id: &str, rel_path: &str) {
        let child_prefix = format!("{rel_path}/");
        let mut rooms = self.rooms.write().await;
        rooms.retain(|(pid, path), _| {
            !(pid == project_id && (path == rel_path || path.starts_with(&child_prefix)))
        });
    }

    pub async fn room_count(&self) -> usize {
        self.rooms.read().await.len()
    }

    /// Flushes dirty rooms and evicts idle CRDT rooms with no active WebSocket subscribers
    /// to keep RAM usage minimal on small VPS instances.
    pub async fn evict_idle_rooms(&self, storage: &ProjectStorage) -> usize {
        self.flush_all_dirty(storage).await;
        let mut rooms = self.rooms.write().await;
        let before = rooms.len();
        rooms.retain(|_, room| room.tx.receiver_count() > 0 || room.is_dirty());
        before.saturating_sub(rooms.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use yrs::StateVector;

    #[tokio::test]
    async fn doc_room_converges_and_blocks_viewer_edits() {
        let room = DocRoom::new_with_text("Hello ");

        // Peer 1 (editor) syncs and appends "CRDT".
        let doc1 = Doc::new();
        let sv1 = doc1.transact().state_vector();
        let step1 = Message::Sync(SyncMessage::SyncStep1(sv1)).encode_v1();
        let replies = room.handle_client_message(1, &step1, true).await;
        assert_eq!(replies.len(), 1);
        let mut dec = DecoderV1::new(Cursor::new(&replies[0]));
        if let Some(Ok(Message::Sync(SyncMessage::SyncStep2(u)))) = MessageReader::new(&mut dec).next() {
            doc1.transact_mut()
                .apply_update(Update::decode_v1(&u).unwrap())
                .unwrap();
        }
        let t1 = doc1.get_or_insert_text(CODEMIRROR_FIELD);
        let edit_upd = {
            let mut txn = doc1.transact_mut();
            let len = t1.len(&txn);
            t1.insert(&mut txn, len, "CRDT");
            txn.encode_update_v1()
        };
        let mut rx = room.subscribe();
        room.handle_client_message(1, &Message::Sync(SyncMessage::Update(edit_upd)).encode_v1(), true)
            .await;
        assert_eq!(room.current_text().await, "Hello CRDT");
        assert!(room.is_dirty());
        let (_sender, _frame) = rx.try_recv().unwrap();

        // Peer 2 (viewer) tries to mutate; room must reject it.
        let doc2 = Doc::new();
        let t2 = doc2.get_or_insert_text(CODEMIRROR_FIELD);
        let bad_upd = {
            let mut txn = doc2.transact_mut();
            t2.insert(&mut txn, 0, "HACK");
            txn.encode_update_v1()
        };
        let _ = StateVector::default();
        room.handle_client_message(2, &Message::Sync(SyncMessage::Update(bad_upd)).encode_v1(), false)
            .await;
        assert_eq!(room.current_text().await, "Hello CRDT");

        // Server-side replace propagates live.
        room.replace_text("Restored").await;
        assert_eq!(room.current_text().await, "Restored");
        assert!(!room.is_dirty());
    }

    #[tokio::test]
    async fn persisted_crdt_state_prevents_duplication_on_restart() {
        let room1 = DocRoom::new_with_text("Hello world");

        // Client syncs with room1 before server restart.
        let client_doc = Doc::new();
        let sv = client_doc.transact().state_vector();
        let step1 = Message::Sync(SyncMessage::SyncStep1(sv)).encode_v1();
        let replies = room1.handle_client_message(1, &step1, true).await;
        let mut dec = DecoderV1::new(Cursor::new(&replies[0]));
        if let Some(Ok(Message::Sync(SyncMessage::SyncStep2(u)))) =
            MessageReader::new(&mut dec).next()
        {
            client_doc
                .transact_mut()
                .apply_update(Update::decode_v1(&u).unwrap())
                .unwrap();
        }

        // Persist room1 and simulate server restart loading room2.
        let persisted = room1.encode_full_state().await;
        let room2 = DocRoom::from_persisted_state(&persisted).unwrap();

        // Client reconnects and sends its full SyncStep2 back to room2.
        let client_full = client_doc
            .transact()
            .encode_state_as_update_v1(&StateVector::default());
        room2
            .handle_client_message(
                2,
                &Message::Sync(SyncMessage::SyncStep2(client_full)).encode_v1(),
                true,
            )
            .await;

        assert_eq!(room2.current_text().await, "Hello world");
    }
}
