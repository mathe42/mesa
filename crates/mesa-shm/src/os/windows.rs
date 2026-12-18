//! Windows: a section of the paging file with a random name in `Local\`
//! and an access list for the current user only (`spec/protocol.md`,
//! section 7.1). The section has a fixed size; it disappears with its last
//! handle, also after a crash.

use std::ffi::c_void;
use std::io::{self, Read, Write};
use std::ptr::{NonNull, null_mut};

use uds_windows::UnixStream;
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, ERROR_INSUFFICIENT_BUFFER, GetLastError, HANDLE,
    INVALID_HANDLE_VALUE, LocalFree,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{
    GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
    TokenUser,
};
use windows_sys::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP_READ, FILE_MAP_WRITE, MEMORY_BASIC_INFORMATION,
    MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile, OpenFileMappingW, PAGE_READWRITE, UnmapViewOfFile,
    VirtualQuery,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

use crate::layout::Layout;
use crate::region::Region;
use crate::sync::AtomicU64;

/// A handle that is closed when dropped.
struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: a handle this module opened and owns; closed once.
        unsafe { CloseHandle(self.0) };
    }
}

/// Memory from `LocalAlloc` (returned by the conversion functions), freed
/// when dropped.
struct Local(*mut c_void);

impl Drop for Local {
    fn drop(&mut self) {
        // SAFETY: memory a conversion function allocated for us; freed once.
        unsafe { LocalFree(self.0) };
    }
}

/// A mapped segment and its section.
pub struct Segment {
    ptr: NonNull<AtomicU64>,
    /// Bytes, a multiple of 8.
    len: usize,
    _section: Handle,
}

// SAFETY: the view is plain memory that lives until `drop`, reached only
// through `&[AtomicU64]`; the handle may be used from any thread.
unsafe impl Send for Segment {}
// SAFETY: as above; all access goes through atomics.
unsafe impl Sync for Segment {}

/// What hands a segment to the client: the name of its section.
pub struct Share {
    name: String,
}

impl Share {
    /// The name in the reply.
    pub(crate) fn name(&self) -> &str {
        &self.name
    }
}

/// What the client received with the reply: nothing besides the name.
pub(crate) struct Received;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn last_error() -> io::Error {
    io::Error::last_os_error()
}

/// A random name in the session's namespace: `Local\mesa-shm-` and 32 hex
/// digits.
fn random_name() -> io::Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|e| io::Error::other(e.to_string()))?;
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    Ok(format!("Local\\mesa-shm-{hex}"))
}

/// The SID of the current user as a string, such as `S-1-5-21-…`.
fn user_sid() -> io::Result<String> {
    let mut token: HANDLE = null_mut();
    // SAFETY: returns the pseudo handle of this process; no preconditions.
    let process = unsafe { GetCurrentProcess() };
    // SAFETY: a valid process handle and a valid place for the token
    // handle.
    if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) } == 0 {
        return Err(last_error());
    }
    let token = Handle(token);
    let mut len = 0u32;
    // SAFETY: asks only for the size: no buffer, length 0.
    let ok = unsafe { GetTokenInformation(token.0, TokenUser, null_mut(), 0, &mut len) };
    // SAFETY: reads the error of the call above on this thread.
    if ok != 0 || unsafe { GetLastError() } != ERROR_INSUFFICIENT_BUFFER {
        return Err(last_error());
    }
    // u64 words: aligned for TOKEN_USER.
    let mut buf = vec![0u64; (len as usize).div_ceil(8)];
    // SAFETY: a writable buffer of at least `len` bytes, aligned for
    // TOKEN_USER.
    let ok =
        unsafe { GetTokenInformation(token.0, TokenUser, buf.as_mut_ptr().cast(), len, &mut len) };
    if ok == 0 {
        return Err(last_error());
    }
    // SAFETY: the call filled `buf` with a TOKEN_USER, whose SID points
    // into `buf`, which lives until the end of this function.
    let sid = unsafe { (*buf.as_ptr().cast::<TOKEN_USER>()).User.Sid };
    let mut text = null_mut();
    // SAFETY: a valid SID and a place for the pointer to the string.
    if unsafe { ConvertSidToStringSidW(sid, &mut text) } == 0 {
        return Err(last_error());
    }
    let text = Local(text.cast());
    let p = text.0.cast::<u16>();
    let mut n = 0;
    loop {
        // SAFETY: the string is zero terminated, and `n` has not passed
        // the zero yet: `p + n` is inside it.
        let at = unsafe { p.add(n) };
        // SAFETY: as above; aligned, initialised, alive until `text` drops.
        let unit = unsafe { at.read() };
        if unit == 0 {
            break;
        }
        n += 1;
    }
    // SAFETY: `n` u16 before the zero, alive until `text` is dropped.
    let units = unsafe { std::slice::from_raw_parts(p, n) };
    Ok(String::from_utf16_lossy(units))
}

/// A security descriptor that gives the current user all access and
/// nobody else any (no inherited entries).
fn user_only() -> io::Result<Local> {
    let sddl = wide(&format!("D:P(A;;GA;;;{})", user_sid()?));
    let mut sd: PSECURITY_DESCRIPTOR = null_mut();
    // SAFETY: a zero-terminated SDDL string and a place for the pointer.
    let ok = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut sd,
            null_mut(),
        )
    };
    if ok == 0 {
        return Err(last_error());
    }
    Ok(Local(sd))
}

impl Segment {
    /// A fresh, zeroed segment of `layout.size()` bytes, for the server.
    pub fn create(layout: Layout) -> io::Result<(Segment, Share)> {
        let name = random_name()?;
        let sd = user_only()?;
        let attributes = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sd.0,
            bInheritHandle: 0,
        };
        let size = layout.size();
        let wname = wide(&name);
        // SAFETY: a section of the paging file (no file handle) of `size`
        // bytes (below 4 GiB, `Layout::new`), with valid attributes and a
        // zero-terminated name.
        let h = unsafe {
            CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                &attributes,
                PAGE_READWRITE,
                0,
                size as u32,
                wname.as_ptr(),
            )
        };
        if h.is_null() {
            return Err(last_error());
        }
        let section = Handle(h);
        // SAFETY: reads the error of the call above on this thread.
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("{name} gibt es schon"),
            ));
        }
        let segment = Segment::map(section, size)?;
        Ok((segment, Share { name }))
    }

    /// Maps the segment the server named, for the client; it must hold
    /// `size` bytes.
    pub(crate) fn open(_received: Received, name: &str, size: usize) -> io::Result<Segment> {
        if !name.starts_with("Local\\mesa-shm-") {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "der Server nannte kein Segment von Mesa",
            ));
        }
        let wname = wide(name);
        // SAFETY: a zero-terminated name.
        let h = unsafe { OpenFileMappingW(FILE_MAP_READ | FILE_MAP_WRITE, 0, wname.as_ptr()) };
        if h.is_null() {
            return Err(last_error());
        }
        Segment::map(Handle(h), size)
    }

    fn map(section: Handle, size: usize) -> io::Result<Segment> {
        assert!(size > 0 && size.is_multiple_of(8));
        // SAFETY: maps the whole section for reading and writing.
        let view = unsafe { MapViewOfFile(section.0, FILE_MAP_READ | FILE_MAP_WRITE, 0, 0, 0) };
        let Some(ptr) = NonNull::new(view.Value.cast::<AtomicU64>()) else {
            return Err(last_error());
        };
        let segment = Segment {
            ptr,
            len: size,
            _section: section,
        };
        // The view must hold `size` bytes; a smaller section is refused
        // (and unmapped by `drop`).
        let mut info = MEMORY_BASIC_INFORMATION::default();
        // SAFETY: queries the view just mapped into a local structure.
        let n = unsafe {
            VirtualQuery(
                ptr.as_ptr().cast::<c_void>().cast_const(),
                &mut info,
                size_of::<MEMORY_BASIC_INFORMATION>(),
            )
        };
        if n == 0 {
            return Err(last_error());
        }
        if info.RegionSize < size {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "das Segment des Servers ist zu klein",
            ));
        }
        assert!(ptr.as_ptr().is_aligned(), "views are page aligned");
        Ok(segment)
    }
}

impl Region for Segment {
    fn words(&self) -> &[AtomicU64] {
        // SAFETY: `ptr` is the page-aligned start of a live view of at
        // least `len` bytes (checked in `map`), readable and writable,
        // until `drop`, which needs `&mut self`. Every bit pattern is a
        // valid `AtomicU64`, and the other process changes the memory only
        // through atomic accesses of its own.
        unsafe { std::slice::from_raw_parts(self.ptr.as_ptr(), self.len / 8) }
    }
}

impl Drop for Segment {
    fn drop(&mut self) {
        let view = MEMORY_MAPPED_VIEW_ADDRESS {
            Value: self.ptr.as_ptr().cast(),
        };
        // SAFETY: the view of `map`, unmapped once; no `&[AtomicU64]` into
        // it outlives `&self`, which `drop` holds exclusively. The section
        // handle is closed after this by its own `drop`.
        unsafe { UnmapViewOfFile(view) };
    }
}

/// Sends the reply of the handshake; the name is part of it.
pub(crate) fn send_reply(
    stream: &UnixStream,
    reply: &[u8],
    _share: Option<&Share>,
) -> io::Result<()> {
    (&*stream).write_all(reply)
}

/// Receives the head of the reply.
pub(crate) fn recv_reply_head(stream: &UnixStream, head: &mut [u8]) -> io::Result<Received> {
    (&*stream).read_exact(head)?;
    Ok(Received)
}
