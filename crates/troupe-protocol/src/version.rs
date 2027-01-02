//! Version and size limits shared by both sockets.

/// The `authenticate` protocol version this contract describes. Both sockets
/// refuse any other version with `protocol_version_mismatch`, so a new number
/// cuts off every app and every host from before it.
///
/// Bump it only when an older side would go wrong with the change: a message or
/// a field it needs is gone, or means something else. A change that an older
/// side ignores keeps the number: a new optional field, a new request, or a new
/// message that only a client gets that asked for it (`output` of a terminal
/// `attach`).
pub const WS_PROTOCOL_VERSION: u32 = 7;

/// Longest accepted `deviceId` / `clientInstanceId`, in bytes.
pub const MAX_CLIENT_ID_LEN: usize = 128;

/// Longest accepted `commandId`, in bytes. A well-formed one is 1-128
/// characters of `[A-Za-z0-9_-]`.
pub const MAX_COMMAND_ID_LEN: usize = 128;

/// Largest value of one store key, in bytes of the JSON that is stored
/// (`{ "_version": 1, "data": … }`). The host refuses a larger one, so clients trim theirs to it.
pub const STORE_VALUE_MAX_BYTES: usize = 256 * 1024;
