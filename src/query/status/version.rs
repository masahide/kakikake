use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cloud {
    Pending(Option<Timestamp>),
    Held(Option<Timestamp>),
    Excluded(Option<Timestamp>),
    #[default]
    Unconfirmed,
    Sent(Option<Timestamp>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeerScope {
    Unknown,
    Included,
    Excluded,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Receipt {
    Received(Option<Timestamp>),
    Unconfirmed,
}

pub struct Peer {
    pub device: String,
    pub scope: PeerScope,
    pub scope_at: Option<Timestamp>,
    pub receipt: Receipt,
}

#[derive(Default)]
pub struct Transfer {
    pub cloud: Cloud,
    pub peers: Vec<Peer>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalState {
    Saved,
    NotDownloaded,
    Pruned,
    BrokenLink,
}

pub struct LocalStatus<'a> {
    pub device: Option<&'a str>,
    pub state: LocalState,
    pub at: Option<Timestamp>,
}

pub struct VersionStatus<'a> {
    pub id: VersionId,
    pub path: Option<&'a str>,
    pub local: LocalStatus<'a>,
    pub cloud: Cloud,
    pub peers: &'a [Peer],
    pub attachments: Vec<AttachmentStatus<'a>>,
    pub scan: Option<ScanNotice>,
}

pub struct AttachmentStatus<'a> {
    pub id: VersionId,
    pub name: &'a str,
    pub local: LocalStatus<'a>,
    pub cloud: Cloud,
    pub peers: &'a [Peer],
}

impl Reader {
    /// 保存先や受信側から得た、そのバージョンだけの記録を置き換える。応答不明時は Unconfirmed。
    pub fn set_transfer(&mut self, id: VersionId, transfer: Transfer) -> Result<(), StatusError> {
        if !self.records.contains_key(&id) {
            return Err(StatusError::RefNotFound);
        }
        self.status.transfers.insert(id, transfer);
        Ok(())
    }

    /// 記録時に確認済みの関連だけを登録する。バージョンが変われば同じ添付名でも引き継がない。
    pub fn link_attachment(
        &mut self,
        owner: VersionId,
        index: usize,
        target: VersionId,
    ) -> Result<(), StatusError> {
        let parent = self.records.get(&owner).ok_or(StatusError::RefNotFound)?;
        let child = self.records.get(&target).ok_or(StatusError::RefNotFound)?;
        let link = parent
            .attachments
            .get(index)
            .ok_or(StatusError::InvalidArgument)?;
        if parent.file == child.file
            || child.source.path.rsplit(['/', '\\']).next() != Some(link.name.as_str())
            || !matches!(child.body, Body::Image(_) | Body::Pdf(_))
            || self.status.links.contains_key(&(owner, index))
        {
            return Err(StatusError::InvalidArgument);
        }
        self.status.links.insert((owner, index), target);
        Ok(())
    }

    pub fn status_version(&self, id: VersionId) -> StatusReport<VersionStatus<'_>> {
        if self.locked {
            return StatusReport::failure(StatusError::VaultLocked);
        }
        match self.version_status(id) {
            Ok(version) => self.status_result(version),
            Err(error) => StatusReport::failure(error),
        }
    }

    pub(super) fn scan_notice(&self, id: VersionId) -> Option<ScanNotice> {
        let file = self.records[&id].file;
        match self.files[&file].check_read(id) {
            Ok(()) => None,
            Err(ReadError::Pending) => Some(ScanNotice::Pending),
            Err(ReadError::Held) => {
                Some(ScanNotice::Held(self.status.detections.get(&id).copied()))
            }
            Err(ReadError::Failed | ReadError::UnknownVersion) => Some(ScanNotice::Failed),
        }
    }

    pub(super) fn version_status(&self, id: VersionId) -> Result<VersionStatus<'_>, StatusError> {
        let record = self.records.get(&id).ok_or(StatusError::RefNotFound)?;
        let scan = self.scan_notice(id);
        if scan == Some(ScanNotice::Failed) || matches!(record.body, Body::Unreadable) {
            return Err(StatusError::IoError);
        }
        let transfer = self.status.transfers.get(&id);
        let cloud = transfer.map(|t| t.cloud).unwrap_or_default();
        // 明示した対象の保留通知は可能。原文・出典・周辺のバージョンをたどる情報は返さない。
        if scan.is_some() {
            return Ok(VersionStatus {
                id,
                path: None,
                local: self.local_status(record, false),
                cloud: match cloud {
                    Cloud::Held(at) => Cloud::Held(at),
                    _ => Cloud::Held(None),
                },
                peers: &[],
                attachments: Vec::new(),
                scan,
            });
        }
        let attachments = self
            .visible_attachments(id, record)
            .filter_map(|(link, target)| {
                let target = target?;
                let child = &self.records[&target];
                let delivery = self.status.transfers.get(&target);
                Some(AttachmentStatus {
                    id: target,
                    name: link.name,
                    local: self.local_status(child, true),
                    cloud: delivery.map(|t| t.cloud).unwrap_or_default(),
                    peers: delivery.map_or(&[][..], |t| t.peers.as_slice()),
                })
            })
            .collect();
        Ok(VersionStatus {
            id,
            path: Some(&record.source.path),
            local: self.local_status(record, true),
            cloud,
            peers: transfer.map_or(&[][..], |t| t.peers.as_slice()),
            attachments,
            scan,
        })
    }

    fn local_status<'a>(&'a self, record: &'a Record, visible: bool) -> LocalStatus<'a> {
        let state = match &record.body {
            Body::Text(_) | Body::Deleted => LocalState::Saved,
            Body::Image(location) | Body::Pdf(location) => match location {
                Location::Local(_) => LocalState::Saved,
                Location::NotDownloaded => LocalState::NotDownloaded,
                Location::Pruned => LocalState::Pruned,
                Location::BrokenLink => LocalState::BrokenLink,
            },
            Body::NotDownloaded => LocalState::NotDownloaded,
            Body::Pruned => LocalState::Pruned,
            Body::Unreadable => unreachable!("読み取り不能なバージョン"),
        };
        let source = &record.source;
        let device = if visible {
            self.status.health.device.as_deref().or_else(|| {
                source
                    .received_at
                    .is_none()
                    .then_some(source.device.as_str())
            })
        } else {
            None
        };
        let at = (state == LocalState::Saved)
            .then_some(source.received_at.unwrap_or(source.recorded_at));
        LocalStatus { device, state, at }
    }
}
