//! Error types shared by the library, the transport layer and the CLI.

use std::path::PathBuf;

use thiserror::Error;

/// Unified error type of the crate.
///
/// The variants mirror the exception surface of the upstream Python package:
/// `TransportError` maps to [`Error::Transport`], `ValueError` maps to the
/// argument and configuration variants, `FileNotFoundError` maps to
/// [`Error::ConfigNotFound`] and `KeyError` maps to
/// [`Error::UnknownPlatform`].
#[derive(Debug, Error)]
pub enum Error {
    /// A remote resource could not be requested, decoded or probed.
    ///
    /// The payload carries the complete message already, mirroring the
    /// upstream `TransportError(msg)` whose `str()` is the message verbatim.
    #[error("{0}")]
    Transport(String),

    /// The response body was not valid JSON under any supported encoding.
    #[error("响应不是合法的 JSON")]
    InvalidJson,

    /// An explicitly requested configuration file does not exist.
    #[error("配置文件不存在：{}", .0.display())]
    ConfigNotFound(PathBuf),

    /// The configuration file root node is not a JSON object.
    #[error("配置文件根节点必须是对象：{}", .0.display())]
    ConfigNotObject(PathBuf),

    /// The configuration file is not valid JSON.
    #[error("配置文件解析失败：{0}")]
    ConfigJson(String),

    /// A platform key that is not part of the supported platform set.
    #[error("未知平台 key：{0}")]
    UnknownPlatform(String),

    /// A caller supplied an invalid argument such as `top_n = 0`.
    #[error("{0}")]
    InvalidArgument(String),

    /// A platform payload had an unexpected structure.
    #[error("解析失败：{0}")]
    Parse(String),

    /// Reading the configuration file failed.
    #[error("配置文件读取失败：{0}")]
    Io(#[from] std::io::Error),
}

/// Convenient result alias used across the crate.
pub type Result<T, E = Error> = std::result::Result<T, E>;
