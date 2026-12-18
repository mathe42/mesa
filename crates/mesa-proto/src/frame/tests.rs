use proptest::prelude::*;

use super::*;

/// The header of `add_todo` with request ID 00 01 … 0f and a 9-byte
/// payload, byte by byte, as in `spec/protocol.md`, section 2.1.
#[test]
fn request_header_golden_bytes() {
    let mut id = [0u8; 16];
    for (i, b) in id.iter_mut().enumerate() {
        *b = i as u8;
    }
    let h = RequestHeader {
        method: 0xc094_4b7e,
        request_id: RequestId(id),
        len: 9,
    };
    let expected: [u8; 40] = [
        b'M', b'E', b'S', b'A', // magic
        0x00, 0x01, // version 1
        0xc0, 0x94, 0x4b, 0x7e, // method ID of add_todo
        0x00, 0x00, // flags, reserved
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // session ID, reserved
        0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, // request ID
        0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e, 0x0f, //
        0x00, 0x00, 0x00, 0x09, // payload length
    ];
    assert_eq!(h.encode(), expected);
    assert_eq!(RequestHeader::decode(&expected), Ok(h));
}

#[test]
fn response_header_golden_bytes() {
    let h = ResponseHeader {
        status: Status::Ok,
        flags: FLAG_TRUNCATED,
        code: 0,
        len: 3,
    };
    let expected: [u8; 18] = [
        b'M', b'E', b'S', b'A', 0x00, 0x01, // magic, version
        0x00, 0x00, // status Ok, reserved
        0x00, 0x01, // flags: truncated
        0x00, 0x00, 0x00, 0x00, // code
        0x00, 0x00, 0x00, 0x03, // payload length
    ];
    assert_eq!(h.encode(), expected);
    assert_eq!(ResponseHeader::decode(&expected), Ok(h));
}

proptest! {
    /// The session ID is reserved: whatever the call, the encoder writes 0
    /// into bytes 12 to 19, and so do the reserved flags in 10 and 11.
    #[test]
    fn session_id_is_always_zero(method: u32, id: [u8; 16], len: u32) {
        let b = RequestHeader { method, request_id: RequestId(id), len }.encode();
        prop_assert_eq!(&b[12..20], &[0u8; 8]);
        prop_assert_eq!(&b[10..12], &[0u8; 2]);
        prop_assert_eq!(
            RequestHeader::decode(&b),
            Ok(RequestHeader { method, request_id: RequestId(id), len })
        );
    }

    /// Any session ID other than 0 is rejected.
    #[test]
    fn nonzero_session_id_is_rejected(session in 1u64.., method: u32) {
        let mut b = RequestHeader { method, request_id: RequestId::NONE, len: 0 }.encode();
        b[12..20].copy_from_slice(&session.to_be_bytes());
        prop_assert_eq!(RequestHeader::decode(&b), Err(HeaderError::Session(session)));
    }

    /// A frame written in place has the bytes of `to_frame`, also behind
    /// other bytes in the buffer.
    #[test]
    fn response_written_in_place(status in 0u8..3, flags: u16, code: u32, payload: Vec<u8>, before: Vec<u8>) {
        let r = Response { status: Status::from_byte(status).unwrap(), flags, code, payload };
        let mut out = before.clone();
        let f = ResponseFrame::begin(&mut out);
        out.extend_from_slice(&r.payload);
        f.finish(&mut out, r.status, r.flags, r.code);
        prop_assert_eq!(&out[..before.len()], &before[..]);
        prop_assert_eq!(&out[before.len()..], &r.to_frame()[..]);
        let mut again = before.clone();
        r.write_frame(&mut again);
        prop_assert_eq!(again, out);
    }

    #[test]
    fn request_written_in_place(method: u32, id: [u8; 16], payload: Vec<u8>) {
        let mut out = Vec::new();
        let f = RequestFrame::begin(&mut out);
        out.extend_from_slice(&payload);
        f.finish(&mut out, method, RequestId(id)).unwrap();
        let mut expected = RequestHeader { method, request_id: RequestId(id), len: payload.len() as u32 }
            .encode()
            .to_vec();
        expected.extend_from_slice(&payload);
        prop_assert_eq!(out, expected);
    }

    #[test]
    fn response_round_trip(status in 0u8..3, flags: u16, code: u32, payload: Vec<u8>) {
        let r = Response { status: Status::from_byte(status).unwrap(), flags, code, payload };
        let frame = r.to_frame();
        let h = ResponseHeader::decode(frame[..18].try_into().unwrap()).unwrap();
        prop_assert_eq!(h, r.header());
        prop_assert_eq!(&frame[18..], &r.payload[..]);
        prop_assert_eq!(Response::from_stored(&r.to_stored()), Some(r));
    }
}

#[test]
fn reserved_fields_are_checked_in_order() {
    let good = RequestHeader {
        method: 1,
        request_id: RequestId::NONE,
        len: 0,
    }
    .encode();

    let mut b = good;
    b[0] = b'X';
    assert!(matches!(
        RequestHeader::decode(&b),
        Err(HeaderError::Magic(_))
    ));

    let mut b = good;
    b[5] = 2;
    assert_eq!(RequestHeader::decode(&b), Err(HeaderError::Version(2)));

    let mut b = good;
    b[11] = 1;
    assert_eq!(RequestHeader::decode(&b), Err(HeaderError::Flags(1)));

    let mut b = good;
    b[19] = 1;
    assert_eq!(RequestHeader::decode(&b), Err(HeaderError::Session(1)));
}

#[test]
fn response_header_rejects_unknown_status_and_reserved_byte() {
    let mut b = Response::ok(Vec::new(), 0).header().encode();
    b[6] = 3;
    assert_eq!(
        ResponseHeader::decode(&b),
        Err(ResponseHeaderError::Status(3))
    );
    let mut b = Response::ok(Vec::new(), 0).header().encode();
    b[7] = 1;
    assert_eq!(
        ResponseHeader::decode(&b),
        Err(ResponseHeaderError::Reserved(1))
    );
}

#[test]
fn error_codes_are_fixed() {
    let codes: Vec<(u32, &str)> = ErrorCode::ALL
        .iter()
        .map(|e| (*e as u32, e.name()))
        .collect();
    assert_eq!(
        codes,
        [
            (1, "UnknownMethod"),
            (2, "BadPayload"),
            (3, "LimitExceeded"),
            (4, "RequestIdReused"),
            (5, "Internal"),
            (6, "BadHeader"),
        ]
    );
    assert_eq!(ErrorCode::from_code(4), Some(ErrorCode::RequestIdReused));
    assert_eq!(ErrorCode::from_code(7), None);
}

#[test]
fn request_id_display() {
    let mut id = [0u8; 16];
    id[0] = 0xab;
    id[15] = 1;
    assert_eq!(
        RequestId(id).to_string(),
        "ab000000-0000-0000-0000-000000000001"
    );
    assert!(RequestId::NONE.is_none());
}

#[test]
fn new_request_ids_are_uuid_v7_and_distinct() {
    let a = RequestId::new();
    let b = RequestId::new();
    assert_ne!(a, b);
    for id in [a, b] {
        assert!(!id.is_none());
        assert_eq!(id.0[6] >> 4, 7, "version 7");
        assert_eq!(id.0[8] >> 6, 0b10, "RFC 9562 variant");
    }
    let millis = u64::from_be_bytes([0, 0, a.0[0], a.0[1], a.0[2], a.0[3], a.0[4], a.0[5]]);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    assert!(
        now - millis < 60_000,
        "the time of creation in the first 48 bits"
    );
}

#[test]
fn request_id_from_text() {
    let id: RequestId = "AB000000-0000-0000-0000-000000000001".parse().unwrap();
    assert_eq!(id.to_string(), "ab000000-0000-0000-0000-000000000001");
    for bad in [
        "",
        "ab000000-0000-0000-0000-00000000000",
        "ab000000-0000-0000-0000-0000000000011",
        "ab0000000000-0000-0000-000000000001",
        "ab000000-0000-0000-0000_000000000001",
        "gb000000-0000-0000-0000-000000000001",
        "+b000000-0000-0000-0000-000000000001",
        "ä00000-0000-0000-0000-000000000001",
    ] {
        assert!(bad.parse::<RequestId>().is_err(), "{bad}");
    }
    let nil = "00000000-0000-0000-0000-000000000000".parse::<RequestId>();
    assert!(nil.unwrap_err().contains("Abfragen"));
}

proptest! {
    #[test]
    fn request_id_text_round_trip(b in any::<[u8; 16]>()) {
        let id = RequestId(b);
        let parsed = id.to_string().parse::<RequestId>();
        if id.is_none() {
            prop_assert!(parsed.is_err());
        } else {
            prop_assert_eq!(parsed.unwrap(), id);
        }
    }
}
