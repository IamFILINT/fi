use std::env;
use std::fs;
use std::io::{self, Read, Seek, Write};
use std::path::Path;

const MAGIC: &[u8; 8] = b"FISTDv1\0";
const TRAILER_SIZE: usize = 8 + 8;

pub fn append_payload(exe_path: &Path, payload: &[u8]) -> io::Result<()> {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .append(true)
        .open(exe_path)?;
    file.write_all(payload)?;
    let len = payload.len() as u64;
    file.write_all(&len.to_le_bytes())?;
    file.write_all(MAGIC)?;
    Ok(())
}

pub fn read_payload_from(path: &Path) -> io::Result<Option<Vec<u8>>> {
    let mut file = fs::File::open(path)?;
    let len = file.metadata()?.len() as usize;
    if len < TRAILER_SIZE {
        return Ok(None);
    }
    let mut trailer = vec![0u8; TRAILER_SIZE];
    file.seek(io::SeekFrom::End(-(TRAILER_SIZE as i64)))?;
    file.read_exact(&mut trailer)?;
    if &trailer[8..16] != MAGIC {
        return Ok(None);
    }
    let payload_len = u64::from_le_bytes(trailer[0..8].try_into().unwrap()) as usize;
    if payload_len > len - TRAILER_SIZE {
        return Ok(None);
    }
    let mut payload = vec![0u8; payload_len];
    file.seek(io::SeekFrom::End(
        -(TRAILER_SIZE as i64 + payload_len as i64),
    ))?;
    file.read_exact(&mut payload)?;
    Ok(Some(payload))
}

pub fn read_self_payload() -> Option<Vec<u8>> {
    env::current_exe()
        .ok()
        .and_then(|p| read_payload_from(&p).ok().flatten())
}
