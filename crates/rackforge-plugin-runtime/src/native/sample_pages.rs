//! Bounded, non-blocking exchange with a wasm-v1 sample cache.
//! The reader owns an anonymous file and never sees guest memory.
use anyhow::{Result, ensure};
use crossbeam_queue::ArrayQueue;
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

pub(super) const PAGE_BYTES: usize = 32 * 1024;
pub(super) const SLOT_COUNT: usize = 512;
const SLOT_BYTES: usize = 8 + PAGE_BYTES;
const IN_FLIGHT: usize = 64;
const COPIES_PER_BLOCK: usize = 16;

#[derive(Clone, Copy)]
struct Request {
    slot: usize,
    page: u32,
}
struct Block {
    request: Request,
    bytes: Box<[u8]>,
}
struct Queues {
    requests: ArrayQueue<Request>,
    ready: ArrayQueue<Block>,
    free: ArrayQueue<Block>,
    running: AtomicBool,
}
pub(super) struct PageService {
    offset: usize,
    pages: u32,
    pending: [u32; SLOT_COUNT],
    queues: Arc<Queues>,
    reader: Option<JoinHandle<()>>,
}

impl PageService {
    pub fn start(file: File, pages: u32, offset: usize, memory: usize) -> Result<Self> {
        ensure!(
            offset > 0
                && offset
                    .checked_add(SLOT_COUNT * SLOT_BYTES)
                    .is_some_and(|end| end <= memory),
            "invalid sample cache region"
        );
        let queues = Arc::new(Queues {
            requests: ArrayQueue::new(SLOT_COUNT),
            ready: ArrayQueue::new(IN_FLIGHT),
            free: ArrayQueue::new(IN_FLIGHT),
            running: AtomicBool::new(true),
        });
        for _ in 0..IN_FLIGHT {
            let _ = queues.free.push(Block {
                request: Request { slot: 0, page: 0 },
                bytes: vec![0; PAGE_BYTES].into_boxed_slice(),
            });
        }
        let worker = queues.clone();
        let reader = thread::Builder::new()
            .name("rackforge-sample-pages".into())
            .spawn(move || read_pages(file, &worker))?;
        Ok(Self {
            offset,
            pages,
            pending: [0; SLOT_COUNT],
            queues,
            reader: Some(reader),
        })
    }

    /// Called before the guest renders. No disk I/O, allocation, lock or wait.
    pub fn exchange(&mut self, memory: &mut [u8]) {
        let slots = &mut memory[self.offset..self.offset + SLOT_COUNT * SLOT_BYTES];
        for _ in 0..COPIES_PER_BLOCK {
            let Some(block) = self.queues.ready.pop() else {
                break;
            };
            let Request { slot, page } = block.request;
            let start = slot * SLOT_BYTES;
            self.pending[slot] = 0;
            // A voice can stop and the slot can be reused before completion.
            if slots[start..start + 4] == page.to_le_bytes() {
                slots[start + 8..start + SLOT_BYTES].copy_from_slice(&block.bytes);
                slots[start + 4..start + 8].copy_from_slice(&page.to_le_bytes());
            }
            // The two queues share a fixed pool of exactly IN_FLIGHT blocks.
            let _ = self.queues.free.push(block);
        }
        for (slot, entry) in slots.as_chunks::<SLOT_BYTES>().0.iter().enumerate() {
            let page = u32::from_le_bytes(entry[..4].try_into().unwrap());
            if page == 0
                || page > self.pages
                || self.pending[slot] != 0
                || entry[4..8] == entry[..4]
            {
                continue;
            }
            if self.queues.requests.push(Request { slot, page }).is_ok() {
                self.pending[slot] = page;
            }
        }
    }
}

fn read_pages(mut file: File, queues: &Queues) {
    while queues.running.load(Ordering::Acquire) {
        if queues.requests.is_empty() || queues.free.is_empty() {
            thread::sleep(Duration::from_millis(1));
            continue;
        }
        let Some(request) = queues.requests.pop() else {
            continue;
        };
        let Some(mut block) = queues.free.pop() else {
            break;
        };
        let offset = u64::from(request.page - 1) * PAGE_BYTES as u64;
        if file
            .seek(SeekFrom::Start(offset))
            .and_then(|_| file.read_exact(&mut block.bytes))
            .is_err()
        {
            block.bytes.fill(0);
        }
        block.request = request;
        let _ = queues.ready.push(block);
    }
}
impl Drop for PageService {
    fn drop(&mut self) {
        self.queues.running.store(false, Ordering::Release);
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    #[test]
    fn an_evicted_page_never_overwrites_its_replacement() {
        let mut file = tempfile::tempfile().unwrap();
        for value in [0x11, 0x22] {
            file.write_all(&[value; PAGE_BYTES]).unwrap();
        }
        let mut memory = vec![0u8; 8 + SLOT_BYTES * SLOT_COUNT];
        let mut service = PageService::start(file, 2, 8, memory.len()).unwrap();
        memory[8..12].copy_from_slice(&1u32.to_le_bytes());
        service.exchange(&mut memory);
        memory[8..12].copy_from_slice(&2u32.to_le_bytes());
        memory[8 + SLOT_BYTES..12 + SLOT_BYTES].copy_from_slice(&3u32.to_le_bytes());
        for _ in 0..500 {
            service.exchange(&mut memory);
            assert_ne!(memory[12], 1);
            if memory[12] == 2 {
                break;
            }
            thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(memory[12], 2);
        assert_eq!(&memory[16..16 + PAGE_BYTES], &[0x22; PAGE_BYTES]);
        assert_eq!(memory[12 + SLOT_BYTES], 0);
    }
    #[test]
    fn cache_region_must_fit_guest_memory() {
        assert!(PageService::start(tempfile::tempfile().unwrap(), 1, 4, 128).is_err());
    }
}
