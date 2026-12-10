// Modified for Tenkai (2026): rebrand from LOKA. Original: LOKA by Aufa Nirsad.
//! A file of a streamed drag that is still being received: reads wait for bytes not written yet and end
//! at the announced size.

use crate::network::transfer::{self, Promised};
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::PathBuf,
    time::Duration,
};

/// No byte of a streamed batch for this long: its sender is gone.
const STALL: Duration = Duration::from_secs(30);

pub struct Growing {
    batch: u64,
    path: PathBuf,
    pub size: u64,
    pub pos: u64,
    file: Option<File>,
}

impl Growing {
    pub fn new(batch: u64, file: &Promised) -> Self {
        Self {
            batch,
            path: file.path.clone(),
            size: file.size,
            pos: 0,
            file: None,
        }
    }

    /// Bytes at `pos` into `buf` (0 at the end), or `None` while the next ones are still on their way.
    pub fn try_read(&mut self, buf: &mut [u8]) -> Option<io::Result<usize>> {
        let want = (self.size.saturating_sub(self.pos)).min(buf.len() as u64);
        if want == 0 {
            return Some(Ok(0));
        }
        // before the length: once the batch is complete, the length read after it is final
        let batch = transfer::streamed(self.batch);
        if self.file.is_none() {
            self.file = File::open(&self.path).ok();
        }
        if let Some(f) = &mut self.file {
            let r = f.metadata().and_then(|m| {
                let ready = m.len().saturating_sub(self.pos).min(want) as usize;
                if ready == 0 {
                    return Ok(0);
                }
                f.seek(SeekFrom::Start(self.pos))?;
                f.read(&mut buf[..ready])
            });
            match r {
                Ok(0) => {}
                Ok(n) => {
                    self.pos += n as u64;
                    return Some(Ok(n));
                }
                Err(e) => return Some(Err(e)),
            }
        }
        match batch {
            None => Some(Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "the file arrived shorter than announced",
            ))),
            Some((_, true)) => Some(Err(io::Error::other("the transfer failed"))),
            Some((last, _)) if last.elapsed() > STALL => Some(Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "the sender stopped",
            ))),
            Some(_) => None,
        }
    }
}

impl Read for Growing {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            match self.try_read(buf) {
                Some(r) => return r,
                None => std::thread::sleep(Duration::from_millis(15)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn growing_file_reads_as_it_arrives_and_ends_at_its_size() {
        let path = std::env::temp_dir().join(format!("tenkai-growing-{}", uuid::Uuid::new_v4()));
        let batch = uuid::Uuid::new_v4().as_u128() as u64;
        transfer::announce(batch);
        let mut g = Growing::new(
            batch,
            &Promised {
                name: "g".into(),
                path: path.clone(),
                size: 4,
            },
        );
        let mut buf = [0u8; 8];
        assert!(g.try_read(&mut buf).is_none(), "not created yet");
        std::fs::write(&path, b"ab").unwrap();
        assert_eq!(g.try_read(&mut buf).unwrap().unwrap(), 2);
        assert!(g.try_read(&mut buf).is_none());
        std::fs::write(&path, b"abcd").unwrap();
        assert_eq!(g.read(&mut buf).unwrap(), 2);
        assert_eq!(&buf[..2], b"cd");
        assert_eq!(g.read(&mut buf).unwrap(), 0);
        let _ = std::fs::remove_file(&path);
    }
}
