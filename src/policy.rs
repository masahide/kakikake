/// この読み取り時点でのバージョンごとの判定。検出値や本文は持たない。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScanState {
    Allowed,
    Pending,
    Held,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadError {
    UnknownVersion,
    Pending,
    Held,
    Failed,
}

impl ScanState {
    pub(crate) fn check_read(self) -> Result<(), ReadError> {
        match self {
            Self::Allowed => Ok(()),
            Self::Pending => Err(ReadError::Pending),
            Self::Held => Err(ReadError::Held),
            Self::Failed => Err(ReadError::Failed),
        }
    }
}
