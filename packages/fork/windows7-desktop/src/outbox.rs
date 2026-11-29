use crate::storage::IsolatedStorage;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StagedAttachment {
    pub upload_id: String,
    pub file_name: String,
    pub local_path: String,
    pub size: u64,
    pub sha256: String,
    pub remote_attachment_id: Option<String>,
    pub completed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct OutboundDraftPayload {
    pub to: String,
    pub cc: String,
    pub bcc: String,
    pub subject: String,
    pub body_text: String,
    pub replying_to_id: Option<String>,
    pub thread_db_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalDraft {
    pub local_id: String,
    pub link_id: Option<String>,
    pub payload: OutboundDraftPayload,
    pub attachments: Vec<StagedAttachment>,
    pub updated_at_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutboxPhase {
    Queued,
    Uploading,
    Sending,
    Sent,
    FailedPermanent,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutboxItem {
    pub client_send_id: String,
    pub source_draft_id: String,
    pub link_id: Option<String>,
    pub payload: OutboundDraftPayload,
    pub attachments: Vec<StagedAttachment>,
    pub remote_draft_id: Option<String>,
    pub remote_draft_generation: i32,
    pub submission_started: bool,
    pub phase: OutboxPhase,
    pub attempts: u32,
    pub last_error: Option<String>,
    pub remote_message_id: Option<String>,
    pub updated_at_ms: u64,
}

#[derive(Debug, Clone)]
pub struct RemoteDraftHandle {
    pub draft_id: String,
    pub draft_generation: i32,
}

#[derive(Debug, Clone)]
pub struct DraftAttachmentReservation {
    pub attachment_id: String,
    pub upload_url: String,
    pub content_type: String,
}

#[derive(Debug, Clone)]
pub enum TransportError {
    Transient(String),
    Permanent(String),
}

pub trait MailTransport {
    fn upsert_remote_draft(
        &self,
        link_id: Option<&str>,
        payload: &OutboundDraftPayload,
        existing_draft_id: Option<&str>,
        draft_generation: i32,
    ) -> Result<RemoteDraftHandle, TransportError>;

    fn reserve_draft_attachment(
        &self,
        link_id: Option<&str>,
        draft_id: &str,
        draft_generation: i32,
        file_name: &str,
        size: u64,
        sha256_hex: &str,
        upload_id: &str,
    ) -> Result<DraftAttachmentReservation, TransportError>;

    fn upload_attachment_bytes(
        &self,
        upload_url: &str,
        content_type: &str,
        local_path: &Path,
    ) -> Result<(), TransportError>;

    fn complete_draft_attachment(
        &self,
        link_id: Option<&str>,
        draft_id: &str,
        draft_generation: i32,
        attachment_id: &str,
    ) -> Result<(), TransportError>;

    fn check_draft_already_sent(
        &self,
        link_id: Option<&str>,
        draft_id: &str,
    ) -> Result<bool, TransportError>;

    fn send_message(
        &self,
        link_id: Option<&str>,
        payload: &OutboundDraftPayload,
        draft_id: Option<&str>,
        draft_generation: i32,
        client_send_id: &str,
    ) -> Result<String, TransportError>;
}

pub struct OutboxCoordinator {
    storage: IsolatedStorage,
}

impl OutboxCoordinator {
    pub fn new(storage: IsolatedStorage) -> Self {
        Self { storage }
    }

    pub fn list_drafts(&self) -> Result<Vec<LocalDraft>, String> {
        Ok(self.storage.read_json("drafts.json")?.unwrap_or_default())
    }

    pub fn save_draft(&self, mut draft: LocalDraft) -> Result<LocalDraft, String> {
        if draft.local_id.trim().is_empty() {
            draft.local_id = Uuid::new_v4().to_string();
        }
        draft.updated_at_ms = now_ms();
        let mut drafts = self.list_drafts()?;
        if let Some(existing) = drafts.iter_mut().find(|d| d.local_id == draft.local_id) {
            *existing = draft.clone();
        } else {
            drafts.insert(0, draft.clone());
        }
        self.storage.write_json("drafts.json", &drafts)?;
        Ok(draft)
    }

    pub fn delete_draft(&self, local_id: &str) -> Result<(), String> {
        let mut drafts = self.list_drafts()?;
        drafts.retain(|d| d.local_id != local_id);
        self.storage.write_json("drafts.json", &drafts)
    }

    pub fn list_outbox(&self) -> Result<Vec<OutboxItem>, String> {
        Ok(self
            .storage
            .read_json("outbox_queue.json")?
            .unwrap_or_default())
    }

    /// Enqueues a draft for sending with an idempotent `client_send_id`.
    /// Deduplicates by `source_draft_id` if an unfinished item for the same draft already exists.
    pub fn enqueue_send(&self, draft: LocalDraft) -> Result<OutboxItem, String> {
        if draft.payload.to.trim().is_empty() {
            return Err("请至少填写一位收件人邮箱地址。".to_string());
        }
        let saved = self.save_draft(draft)?;
        let mut queue = self.list_outbox()?;
        if let Some(existing) = queue.iter().find(|item| {
            item.source_draft_id == saved.local_id
                && item.phase != OutboxPhase::Sent
                && item.phase != OutboxPhase::FailedPermanent
        }) {
            return Ok(existing.clone());
        }

        let item = OutboxItem {
            client_send_id: Uuid::new_v4().to_string(),
            source_draft_id: saved.local_id.clone(),
            link_id: saved.link_id.clone(),
            payload: saved.payload.clone(),
            attachments: saved.attachments.clone(),
            remote_draft_id: None,
            remote_draft_generation: 0,
            submission_started: false,
            phase: OutboxPhase::Queued,
            attempts: 0,
            last_error: None,
            remote_message_id: None,
            updated_at_ms: now_ms(),
        };
        queue.insert(0, item.clone());
        self.storage.write_json("outbox_queue.json", &queue)?;
        Ok(item)
    }

    /// Flushes all pending (`Queued` / `Uploading` / `Sending`) items idempotently.
    /// Never sends duplicate messages when recovering from mid-flight network drops.
    pub fn flush_pending<T: MailTransport>(&self, transport: &T) -> Result<Vec<OutboxItem>, String> {
        let mut queue = self.list_outbox()?;
        let mut completed_draft_ids: Vec<String> = Vec::new();

        for item in queue.iter_mut() {
            if item.phase == OutboxPhase::Sent || item.phase == OutboxPhase::FailedPermanent {
                continue;
            }

            item.attempts = item.attempts.saturating_add(1);
            item.updated_at_ms = now_ms();

            let step_result = process_single_item(item, transport, &self.storage);
            match step_result {
                Ok(remote_msg_id) => {
                    item.phase = OutboxPhase::Sent;
                    item.last_error = None;
                    item.remote_message_id = Some(remote_msg_id);
                    item.updated_at_ms = now_ms();
                    completed_draft_ids.push(item.source_draft_id.clone());
                }
                Err(TransportError::Transient(reason)) => {
                    item.last_error = Some(format!("待重连自动补发：{}", reason));
                    item.updated_at_ms = now_ms();
                }
                Err(TransportError::Permanent(reason)) => {
                    item.phase = OutboxPhase::FailedPermanent;
                    item.last_error = Some(reason);
                    item.updated_at_ms = now_ms();
                }
            }
        }

        self.storage.write_json("outbox_queue.json", &queue)?;
        for draft_id in completed_draft_ids {
            let _ = self.delete_draft(&draft_id);
        }
        Ok(queue)
    }
}

fn process_single_item<T: MailTransport>(
    item: &mut OutboxItem,
    transport: &T,
    storage: &IsolatedStorage,
) -> Result<String, TransportError> {
    let link_id = item.link_id.as_deref();

    // 1. Always create/bind a remote draft first so retries share one deterministic `db_id`.
    if item.remote_draft_id.is_none() {
        let handle = transport.upsert_remote_draft(
            link_id,
            &item.payload,
            None,
            item.remote_draft_generation,
        )?;
        item.remote_draft_id = Some(handle.draft_id);
        item.remote_draft_generation = handle.draft_generation;
        item.phase = OutboxPhase::Uploading;
    }

    let draft_id = item.remote_draft_id.clone().unwrap();

    // 2. If a previous attempt already started `/email/messages` before a network drop,
    // verify whether the server already accepted and sent that draft before resubmitting!
    if item.submission_started {
        if transport.check_draft_already_sent(link_id, &draft_id)? {
            storage.append_diagnostic_log(
                "INFO",
                &format!(
                    "Idempotent recovery confirmed message {} already sent; skipping duplicate send",
                    draft_id
                ),
            );
            return Ok(draft_id);
        }
    }

    // 3. Upload any unfinished attachments resumptively using stable `upload_id`.
    for att in item.attachments.iter_mut() {
        if att.completed {
            continue;
        }
        item.phase = OutboxPhase::Uploading;
        let reservation = transport.reserve_draft_attachment(
            link_id,
            &draft_id,
            item.remote_draft_generation,
            &att.file_name,
            att.size,
            &att.sha256,
            &att.upload_id,
        )?;
        att.remote_attachment_id = Some(reservation.attachment_id.clone());
        transport.upload_attachment_bytes(
            &reservation.upload_url,
            &reservation.content_type,
            &PathBuf::from(&att.local_path),
        )?;
        transport.complete_draft_attachment(
            link_id,
            &draft_id,
            item.remote_draft_generation,
            &reservation.attachment_id,
        )?;
        att.completed = true;
    }

    // 4. Mark `submission_started = true` BEFORE network send so crash/drop recovery knows to check status first.
    item.phase = OutboxPhase::Sending;
    item.submission_started = true;
    transport.send_message(
        link_id,
        &item.payload,
        Some(&draft_id),
        item.remote_draft_generation,
        &item.client_send_id,
    )
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct SimulatedFlakyTransport {
        online: RefCell<bool>,
        drop_send_response_once: RefCell<bool>,
        server_sent_drafts: RefCell<Vec<String>>,
        actual_provider_deliveries: RefCell<u32>,
    }

    impl MailTransport for SimulatedFlakyTransport {
        fn upsert_remote_draft(
            &self,
            _link_id: Option<&str>,
            _payload: &OutboundDraftPayload,
            existing_draft_id: Option<&str>,
            draft_generation: i32,
        ) -> Result<RemoteDraftHandle, TransportError> {
            if !*self.online.borrow() {
                return Err(TransportError::Transient("离线状态".to_string()));
            }
            Ok(RemoteDraftHandle {
                draft_id: existing_draft_id
                    .map(String::from)
                    .unwrap_or_else(|| "remote-draft-001".to_string()),
                draft_generation: draft_generation + 1,
            })
        }

        fn reserve_draft_attachment(
            &self,
            _link_id: Option<&str>,
            _draft_id: &str,
            _draft_generation: i32,
            _file_name: &str,
            _size: u64,
            _sha256_hex: &str,
            _upload_id: &str,
        ) -> Result<DraftAttachmentReservation, TransportError> {
            if !*self.online.borrow() {
                return Err(TransportError::Transient("离线状态".to_string()));
            }
            Ok(DraftAttachmentReservation {
                attachment_id: "att-001".to_string(),
                upload_url: "https://mock/upload".to_string(),
                content_type: "text/plain".to_string(),
            })
        }

        fn upload_attachment_bytes(
            &self,
            _upload_url: &str,
            _content_type: &str,
            _local_path: &Path,
        ) -> Result<(), TransportError> {
            if !*self.online.borrow() {
                return Err(TransportError::Transient("离线状态".to_string()));
            }
            Ok(())
        }

        fn complete_draft_attachment(
            &self,
            _link_id: Option<&str>,
            _draft_id: &str,
            _draft_generation: i32,
            _attachment_id: &str,
        ) -> Result<(), TransportError> {
            Ok(())
        }

        fn check_draft_already_sent(
            &self,
            _link_id: Option<&str>,
            draft_id: &str,
        ) -> Result<bool, TransportError> {
            if !*self.online.borrow() {
                return Err(TransportError::Transient("离线状态".to_string()));
            }
            Ok(self
                .server_sent_drafts
                .borrow()
                .iter()
                .any(|d| d == draft_id))
        }

        fn send_message(
            &self,
            _link_id: Option<&str>,
            _payload: &OutboundDraftPayload,
            draft_id: Option<&str>,
            _draft_generation: i32,
            _client_send_id: &str,
        ) -> Result<String, TransportError> {
            if !*self.online.borrow() {
                return Err(TransportError::Transient("离线状态".to_string()));
            }
            let id = draft_id.unwrap().to_string();
            if !self.server_sent_drafts.borrow().contains(&id) {
                *self.actual_provider_deliveries.borrow_mut() += 1;
                self.server_sent_drafts.borrow_mut().push(id.clone());
            }
            if *self.drop_send_response_once.borrow() {
                *self.drop_send_response_once.borrow_mut() = false;
                return Err(TransportError::Transient("响应途中网络闪断".to_string()));
            }
            Ok(id)
        }
    }

    #[test]
    fn recovers_draft_across_restart_and_resends_on_reconnect_without_duplication() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().join("MacroData-Win7");
        let sid = crate::win32_security::current_user_sid().unwrap();
        let attachment_file = temp.path().join("sample.txt");
        std::fs::write(&attachment_file, b"hello win7").unwrap();

        // 1. Save draft and enqueue while offline
        let store1 = IsolatedStorage::initialize_under_root(&base, &sid).unwrap();
        let outbox1 = OutboxCoordinator::new(store1);
        let saved_draft = outbox1
            .save_draft(LocalDraft {
                local_id: String::new(),
                link_id: None,
                payload: OutboundDraftPayload {
                    to: "recipient@example.com".to_string(),
                    cc: String::new(),
                    bcc: String::new(),
                    subject: "Win7 断网补发测试".to_string(),
                    body_text: "测试离线入队与重连幂等补发".to_string(),
                    replying_to_id: None,
                    thread_db_id: None,
                },
                attachments: vec![StagedAttachment {
                    upload_id: Uuid::new_v4().to_string(),
                    file_name: "sample.txt".to_string(),
                    local_path: attachment_file.to_string_lossy().into_owned(),
                    size: 10,
                    sha256: "abc".to_string(),
                    remote_attachment_id: None,
                    completed: false,
                }],
                updated_at_ms: 0,
            })
            .unwrap();

        outbox1.enqueue_send(saved_draft.clone()).unwrap();

        let transport = SimulatedFlakyTransport {
            online: RefCell::new(false),
            drop_send_response_once: RefCell::new(true),
            server_sent_drafts: RefCell::new(Vec::new()),
            actual_provider_deliveries: RefCell::new(0),
        };

        // Offline flush keeps item queued
        let after_offline = outbox1.flush_pending(&transport).unwrap();
        assert_eq!(after_offline[0].phase, OutboxPhase::Queued);
        assert_eq!(*transport.actual_provider_deliveries.borrow(), 0);

        // 2. Simulate process restart: draft and queued item both survive!
        let store2 = IsolatedStorage::initialize_under_root(&base, &sid).unwrap();
        let outbox2 = OutboxCoordinator::new(store2);
        assert_eq!(outbox2.list_drafts().unwrap().len(), 1);
        assert_eq!(outbox2.list_outbox().unwrap().len(), 1);

        // 3. Reconnect, but network drops right after server accepts send
        *transport.online.borrow_mut() = true;
        let after_drop = outbox2.flush_pending(&transport).unwrap();
        assert_eq!(after_drop[0].phase, OutboxPhase::Sending);
        assert!(after_drop[0].submission_started);
        assert_eq!(*transport.actual_provider_deliveries.borrow(), 1);

        // 4. Subsequent reconnect confirms server acceptance without delivering a duplicate!
        let after_recover = outbox2.flush_pending(&transport).unwrap();
        assert_eq!(after_recover[0].phase, OutboxPhase::Sent);
        assert_eq!(*transport.actual_provider_deliveries.borrow(), 1);
        assert!(outbox2.list_drafts().unwrap().is_empty());
    }
}
