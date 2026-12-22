//! RF v1 control pages. Both samples belong to the armed performance session.
pub const CAPABILITIES: &[u8] =
    b"RF\x01\x02\x11\0\x80\x40\x01\x04\x01\x0f\x0e\x1d\x24\x01\x3d\x08\x01\x01\x09\x09\x03";
pub const ANALOG: &[u8] = b"RF\x01\x18\0\0";
pub const ROTARY: &[u8] = b"RF\x01\x1a\0\0";
