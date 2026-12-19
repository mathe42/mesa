//! A connection over shared memory (`spec/protocol.md`, section 7;
//! ADR 0022). The client asked for it with `MSHM` as its first bytes; the
//! frames are the same as over the socket, and so are the checks and the
//! dispatch. What changes is where a frame comes from and goes to: the
//! slots of the segment, or the socket for frames that do not fit.
//!
//! The server copies every request out of the segment before it looks at
//! it, and believes nothing else of the segment (section 7.5).

use std::io;
use std::time::Duration;

use mesa_proto::frame::REQUEST_HEADER_LEN;
use mesa_shm::{Bell, Incoming, Layout, Segment, ServerEnd, SocketBell};

#[cfg(unix)]
use std::os::unix::net::UnixStream;
#[cfg(windows)]
use uds_windows::UnixStream;

use crate::dispatch::{Checked, Dispatcher, ReadSlot};
use crate::service::Service;
use crate::transport::Connection;

/// The size of the request and response buffers a connection keeps
/// between calls.
const BUFFER: usize = 64 << 10;

/// Serves a connection whose client sent `hello`, until it ends or breaks
/// the protocol. If no segment can be set up, the client gets status 1
/// and the connection ends.
pub(crate) fn serve<S: Service>(
    stream: &mut UnixStream,
    hello: &[u8; mesa_shm::HELLO_LEN],
    dispatcher: &Dispatcher<S>,
    spin: Duration,
) -> io::Result<()> {
    let Ok(mut end) = mesa_shm::accept(stream, hello, Layout::DEFAULT) else {
        return Ok(());
    };
    let mut req = Vec::with_capacity(BUFFER);
    let mut out = Vec::with_capacity(BUFFER);
    // The read transaction of this connection between its queries; freed
    // before the connection sleeps (ADR 0019).
    let mut slot = ReadSlot::new();
    loop {
        let waited = end.wait(spin, &mut SocketBell::new(stream), || slot.release());
        let incoming = match waited {
            Ok(Some(incoming)) => incoming,
            Ok(None) => return Ok(()),
            Err(e) => {
                close(&end, stream);
                return Err(e);
            }
        };
        // The frame into memory of our own, then the checks of section 2.1.
        let header = match incoming {
            Incoming::Slot(len) => {
                end.read_request(len, &mut req);
                let Some(head) = req.first_chunk::<REQUEST_HEADER_LEN>() else {
                    close(&end, stream);
                    return Ok(());
                };
                match dispatcher.check_header(head) {
                    // The slot holds exactly one frame.
                    Checked::Call(h) if REQUEST_HEADER_LEN + h.len as usize == req.len() => h,
                    Checked::Call(_) | Checked::Drop => {
                        close(&end, stream);
                        return Ok(());
                    }
                    Checked::Refuse(response) => {
                        out.clear();
                        response.write_frame(&mut out);
                        respond(&end, stream, &out)?;
                        close(&end, stream);
                        return Ok(());
                    }
                }
            }
            Incoming::OnSocket => {
                req.clear();
                req.resize(REQUEST_HEADER_LEN, 0);
                mesa_shm::read_frame_start(stream, &mut req)?;
                let head = req.first_chunk::<REQUEST_HEADER_LEN>().expect("40 bytes");
                match dispatcher.check_header(head) {
                    Checked::Call(h) => {
                        req.resize(REQUEST_HEADER_LEN + h.len as usize, 0);
                        mesa_shm::read_frame_rest(stream, &mut req[REQUEST_HEADER_LEN..])?;
                        h
                    }
                    Checked::Drop => {
                        close(&end, stream);
                        return Ok(());
                    }
                    Checked::Refuse(response) => {
                        // As over the socket: answer, then drain the rest
                        // of the request, then close (section 2.1).
                        out.clear();
                        response.write_frame(&mut out);
                        respond(&end, stream, &out)?;
                        close(&end, stream);
                        return stream.finish();
                    }
                }
            }
        };
        out.clear();
        dispatcher.call_in(&header, &req[REQUEST_HEADER_LEN..], &mut out, &mut slot);
        respond(&end, stream, &out)?;
        if req.capacity() > BUFFER {
            req = Vec::with_capacity(BUFFER);
        }
        if out.capacity() > BUFFER {
            out = Vec::with_capacity(BUFFER);
        }
    }
}

/// Publishes a response frame: in the slot, or announced and then over the
/// socket.
fn respond(end: &ServerEnd<Segment>, stream: &UnixStream, frame: &[u8]) -> io::Result<()> {
    let sent = end.respond(frame);
    if sent.ring {
        // A failed ring means the client is gone; the next wait sees it.
        let _ = SocketBell::new(stream).ring();
    }
    if sent.on_socket {
        mesa_shm::write_frame(stream, frame)?;
    }
    Ok(())
}

/// Marks the connection as ended and wakes the client if it sleeps.
fn close(end: &ServerEnd<Segment>, stream: &UnixStream) {
    if end.close() {
        let _ = SocketBell::new(stream).ring();
    }
}
