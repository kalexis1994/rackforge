//! The lab peer speaks the same ordered panel protocol as the USB adapter.
use anyhow::{Result, bail, ensure};
use std::{
    io::{Read, Write},
    net::{Ipv4Addr, TcpStream},
    time::Duration,
};

const DEFAULT_PORT: u16 = 47861;
const TIMEOUT: Duration = Duration::from_millis(850);

pub(super) struct Emulator(TcpStream);

impl Emulator {
    pub fn connect() -> Result<Self> {
        // The ARM roundtrip harness assigns a temporary loopback port.
        let port = std::env::var("RACKFORGE_EMULATOR_PORT")
            .ok()
            .map(|value| value.parse::<u16>())
            .transpose()?
            .unwrap_or(DEFAULT_PORT);
        let stream = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), TIMEOUT)?;
        stream.set_read_timeout(Some(TIMEOUT))?;
        stream.set_write_timeout(Some(TIMEOUT))?;
        stream.set_nodelay(true)?;
        Ok(Self(stream))
    }

    pub fn exchange(&mut self, packet: &[u8]) -> Result<Vec<u8>> {
        let (expected, lengths) = match packet.get(3) {
            Some(1) => (2, 6..=7),
            Some(3 | 4) => (5, 4..=36),
            Some(0x40) => (0x41, 0..=63),
            _ => bail!("Unsupported emulator request"),
        };
        self.0.write_all(packet)?;
        let mut header = [0; 6];
        self.0.read_exact(&mut header)?;
        let length = usize::from(u16::from_le_bytes([header[4], header[5]]));
        ensure!(
            header[..4] == [b'R', b'F', 1, expected] && lengths.contains(&length),
            "Unexpected emulator response"
        );
        let mut reply = header.to_vec();
        reply.resize(6 + length, 0);
        self.0.read_exact(&mut reply[6..])?;
        if expected == 2 && length == 7 {
            ensure!(reply[12] == 1, "Unknown control extension");
        }
        Ok(reply)
    }
}
