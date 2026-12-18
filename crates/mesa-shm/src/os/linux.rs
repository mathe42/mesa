//! Linux: an anonymous `memfd`, sealed, mapped shared, handed over with
//! `SCM_RIGHTS` (`spec/protocol.md`, section 7.1).

use std::io::{self, IoSlice, IoSliceMut, Read, Write};
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::ptr::NonNull;

use rustix::fs::{MemfdFlags, SealFlags};
use rustix::mm::{MapFlags, ProtFlags};
use rustix::net::{
    RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, SendAncillaryBuffer,
    SendAncillaryMessage, SendFlags,
};

use crate::layout::Layout;
use crate::region::Region;
use crate::sync::AtomicU64;

/// The seals of a segment: it can neither shrink nor grow, and the seals
/// cannot be changed. A client therefore cannot cut the mapping of the
/// server short.
fn seals() -> SealFlags {
    SealFlags::SHRINK | SealFlags::GROW | SealFlags::SEAL
}

/// A mapped segment.
pub struct Segment {
    ptr: NonNull<AtomicU64>,
    /// Bytes, a multiple of 8.
    len: usize,
}

// SAFETY: the mapping is plain memory that lives until `drop`. It is only
// reached through `&[AtomicU64]`, which may be shared and sent between
// threads.
unsafe impl Send for Segment {}
// SAFETY: as above; all access goes through atomics.
unsafe impl Sync for Segment {}

/// What hands a segment to the client: its file descriptor.
pub struct Share {
    fd: OwnedFd,
}

impl Share {
    /// The name in the reply: none on Linux.
    pub(crate) fn name(&self) -> &str {
        ""
    }
}

/// What the client received with the reply.
pub(crate) struct Received {
    fd: Option<OwnedFd>,
}

impl Segment {
    /// A fresh, zeroed segment of `layout.size()` bytes, for the server.
    pub fn create(layout: Layout) -> io::Result<(Segment, Share)> {
        let fd =
            rustix::fs::memfd_create("mesa-shm", MemfdFlags::CLOEXEC | MemfdFlags::ALLOW_SEALING)?;
        rustix::fs::ftruncate(&fd, layout.size() as u64)?;
        rustix::fs::fcntl_add_seals(&fd, seals())?;
        let segment = Segment::map(&fd, layout.size())?;
        Ok((segment, Share { fd }))
    }

    /// Maps the segment the server handed over, for the client. It must be
    /// sealed against shrinking and hold `size` bytes.
    pub(crate) fn open(received: Received, _name: &str, size: usize) -> io::Result<Segment> {
        let fd = received.fd.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "der Server schickte kein Segment",
            )
        })?;
        let sealed = rustix::fs::fcntl_get_seals(&fd)?;
        let st = rustix::fs::fstat(&fd)?;
        if !sealed.contains(SealFlags::SHRINK) || (st.st_size as u64) < size as u64 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "das Segment des Servers ist nicht versiegelt oder zu klein",
            ));
        }
        Segment::map(&fd, size)
    }

    fn map(fd: &OwnedFd, size: usize) -> io::Result<Segment> {
        assert!(size > 0 && size.is_multiple_of(8));
        // SAFETY: a new shared mapping of `size` bytes of `fd`, which holds
        // at least that many and cannot shrink (sealed). The kernel picks
        // the address; nothing else in this process refers to it.
        let ptr = unsafe {
            rustix::mm::mmap(
                std::ptr::null_mut(),
                size,
                ProtFlags::READ | ProtFlags::WRITE,
                MapFlags::SHARED,
                fd,
                0,
            )
        }?;
        let ptr = NonNull::new(ptr.cast::<AtomicU64>()).expect("mmap never returns null");
        assert!(ptr.as_ptr().is_aligned(), "mappings are page aligned");
        Ok(Segment { ptr, len: size })
    }
}

impl Region for Segment {
    fn words(&self) -> &[AtomicU64] {
        // SAFETY: `ptr` is page aligned and the start of a live mapping of
        // `len` bytes (a multiple of 8), readable and writable, until
        // `drop`, which needs `&mut self`. Every bit pattern is a valid
        // `AtomicU64`, and the other process changes the memory only
        // through atomic accesses of its own: shared mutation through
        // atomics is what `AtomicU64` allows.
        unsafe { std::slice::from_raw_parts(self.ptr.as_ptr(), self.len / 8) }
    }
}

impl Drop for Segment {
    fn drop(&mut self) {
        // SAFETY: the mapping of `map`, unmapped once; no `&[AtomicU64]`
        // into it outlives `&self`, which `drop` holds exclusively.
        let _ = unsafe { rustix::mm::munmap(self.ptr.as_ptr().cast(), self.len) };
    }
}

/// Sends the reply of the handshake with the file descriptor attached.
pub(crate) fn send_reply(
    stream: &UnixStream,
    reply: &[u8],
    share: Option<&Share>,
) -> io::Result<()> {
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
    let mut control = SendAncillaryBuffer::new(&mut space);
    let fds;
    if let Some(share) = share {
        fds = [share.fd.as_fd()];
        assert!(control.push(SendAncillaryMessage::ScmRights(&fds)));
    }
    let n = rustix::net::sendmsg(
        stream,
        &[IoSlice::new(reply)],
        &mut control,
        SendFlags::NOSIGNAL,
    )?;
    (&*stream).write_all(&reply[n..])
}

/// Receives the head of the reply, and the file descriptor that comes with
/// it.
pub(crate) fn recv_reply_head(stream: &UnixStream, head: &mut [u8]) -> io::Result<Received> {
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
    let mut control = RecvAncillaryBuffer::new(&mut space);
    let msg = rustix::net::recvmsg(
        stream,
        &mut [IoSliceMut::new(head)],
        &mut control,
        RecvFlags::CMSG_CLOEXEC,
    )?;
    if msg.bytes == 0 {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    let mut fd = None;
    for m in control.drain() {
        if let RecvAncillaryMessage::ScmRights(fds) = m {
            for f in fds {
                // The first one; more would be a broken server, and the
                // rest are closed when dropped.
                fd.get_or_insert(f);
            }
        }
    }
    (&*stream).read_exact(&mut head[msg.bytes..])?;
    Ok(Received { fd })
}
