//! DX RUST: a frame's small buffer writes, sent together.
//!
//! wgpu makes a staging buffer for every `Queue::write_buffer` - created, bound to memory and freed again two frames
//! later - and a frame here holds nearly a hundred of them, most a few hundred bytes. They took a sixth of the render
//! thread's time. Here they're gathered in memory and copied out of one mapped buffer, right before the next
//! submission: the same order the queue itself keeps.

use super::{RenderDevice, RenderQueue};
use std::sync::{Mutex, MutexGuard, PoisonError};
use wgpu::{util::StagingBelt, Buffer, BufferSize, CommandBuffer, CommandEncoderDescriptor, SubmissionIndex};

/// Most bytes gathered before they're sent, and the largest single write taken in.
const FULL: usize = 1 << 22;
const LARGE: usize = 1 << 18;

struct Copy {
    to: Buffer,
    at: u64,
    from: u64,
    len: u64,
}

struct Batch {
    device: RenderDevice,
    belt: StagingBelt,
    data: Vec<u8>,
    copies: Vec<Copy>,
}

static BATCH: Mutex<Option<Batch>> = Mutex::new(None);

fn batch() -> MutexGuard<'static, Option<Batch>> {
    BATCH.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Gather buffer writes from now on.
pub fn batch_writes(device: &RenderDevice) {
    let belt = StagingBelt::new(device.wgpu_device().clone(), FULL as u64);
    *batch() = Some(Batch { device: device.clone(), belt, data: Vec::with_capacity(FULL), copies: Vec::new() });
}

impl Batch {
    /// The commands that carry out what was gathered.
    fn take(&mut self) -> Option<CommandBuffer> {
        let size = BufferSize::new(self.data.len() as u64)?;
        let mut encoder = self.device.create_command_encoder(&CommandEncoderDescriptor { label: Some("buffer writes") });
        {
            let staged = self.belt.allocate(size, BufferSize::new(16).unwrap());
            let (buffer, start) = (staged.buffer().clone(), staged.offset());
            staged.get_mapped_range_mut().ok()?.slice(..).copy_from_slice(&self.data);
            for c in self.copies.drain(..) {
                encoder.copy_buffer_to_buffer(&buffer, start + c.from, &c.to, c.at, c.len);
            }
        }
        self.data.clear();
        self.belt.finish();
        Some(encoder.finish())
    }
}

impl RenderQueue {
    /// As [`wgpu::Queue::write_buffer`]: `data` is in the buffer before the next submission's commands run.
    pub fn write_buffer(&self, to: &Buffer, at: u64, data: &[u8]) {
        let mut guard = batch();
        let Some(b) = guard.as_mut().filter(|_| data.len() % 4 == 0) else {
            drop(guard);
            self.send();
            self.0.write_buffer(to, at, data);
            return;
        };
        if data.is_empty() {
            return;
        }
        // A big write goes to the queue directly, which copies it once instead of twice. It overtakes the ones gathered
        // here, so those are sent first if one of them goes to the same buffer. (Sending is a submission, and each
        // makes wgpu look through everything still in flight.)
        if data.len() > LARGE {
            let same = b.copies.iter().any(|c| c.to == *to);
            drop(guard);
            if same {
                self.send();
            }
            self.0.write_buffer(to, at, data);
            return;
        }
        if b.data.len() + data.len() > FULL {
            drop(guard);
            self.send();
            self.write_buffer(to, at, data);
            return;
        }
        let (from, len) = (b.data.len() as u64, data.len() as u64);
        b.data.extend_from_slice(data);
        match b.copies.last_mut() {
            Some(c) if c.at + c.len == at && c.to == *to => c.len += len,
            _ => b.copies.push(Copy { to: to.clone(), at, from, len }),
        }
    }

    /// Everything gathered so far, now.
    pub fn send(&self) {
        let mut guard = batch();
        if let Some(b) = guard.as_mut()
            && let Some(writes) = b.take()
        {
            self.0.submit([writes]);
            b.belt.recall();
        }
    }

    /// As [`wgpu::Queue::submit`], after the writes gathered since the last one.
    pub fn submit<I: IntoIterator<Item = CommandBuffer>>(&self, buffers: I) -> SubmissionIndex {
        let mut guard = batch();
        let Some(b) = guard.as_mut() else {
            return self.0.submit(buffers);
        };
        let writes = b.take();
        let any = writes.is_some();
        let index = self.0.submit(writes.into_iter().chain(buffers));
        if any {
            b.belt.recall();
        }
        index
    }
}
