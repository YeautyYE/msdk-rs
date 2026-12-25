//! Unified error model for HID transport, protocol framing, and device status codes.

use std::fmt;

/// Result alias for `msdk-rs` operations.
pub type MsdkResult<T> = Result<T, MsdkError>;

/// Unified error type across transport, session state, protocol, and vendor status codes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MsdkError {
    /// HID transport failure (enumeration, open, read/write, timeout, disconnect).
    Hid(String),
    /// Failed to open a matching box.
    Open(String),
    /// Session prerequisite missing (e.g. resolution unset, cursor baseline unset, info table unread).
    NotReady(String),
    /// Feature unsupported by the device/firmware or platform.
    Unsupported(String),
    /// Protocol framing error (e.g. config payload exceeds 60 bytes).
    Protocol(String),
    /// Device command rejected or returned a non-zero status code.
    Api {
        /// Status code matching vendor semantics (e.g. `-2` unsupported, `-10` invalid arg).
        code: i32,
        /// Operation label (e.g. `"M_MoveR"`).
        what: &'static str,
    },
}

impl MsdkError {
    /// Converts a [`crate::hid::HidError`] into [`MsdkError::Hid`].
    #[inline]
    pub fn from_hid(e: crate::hid::HidError) -> Self {
        Self::Hid(e.to_string())
    }

    /// Constructs a status-code error (`what` names the operation).
    #[inline]
    pub const fn api(what: &'static str, code: i32) -> Self {
        Self::Api { code, what }
    }
}

impl From<std::io::Error> for MsdkError {
    fn from(e: std::io::Error) -> Self {
        Self::Hid(format!("IO: {e}"))
    }
}

impl From<crate::protocol::ProtocolError> for MsdkError {
    fn from(e: crate::protocol::ProtocolError) -> Self {
        Self::Protocol(e.to_string())
    }
}

/// Status code returned when resolution parameters are invalid (`M_ResolutionUsed`).
pub const RC_ABS_UNSUPPORTED: i32 = -10;

impl fmt::Display for MsdkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Hid(m) => write!(f, "HID 传输错误：{m}"),
            Self::Open(m) => write!(f, "打开盒子失败：{m}"),
            Self::NotReady(m) => write!(f, "状态未就绪：{m}"),
            Self::Unsupported(m) => write!(f, "该盒子/固件不支持：{m}"),
            Self::Protocol(m) => write!(f, "协议帧错误：{m}"),
            Self::Api { code, what } => write!(f, "{what} 返回 {code}"),
        }
    }
}

impl std::error::Error for MsdkError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_messages() {
        let api = MsdkError::api("M_ResolutionUsed", RC_ABS_UNSUPPORTED);
        assert_eq!(api.to_string(), "M_ResolutionUsed 返回 -10");
        assert!(MsdkError::NotReady("x".into())
            .to_string()
            .contains("未就绪"));
        assert!(MsdkError::Unsupported("enc".into())
            .to_string()
            .contains("不支持"));
        assert!(MsdkError::Open("no box".into())
            .to_string()
            .contains("打开盒子失败"));
        assert!(MsdkError::Protocol("too long".into())
            .to_string()
            .contains("协议帧错误"));
    }
}
