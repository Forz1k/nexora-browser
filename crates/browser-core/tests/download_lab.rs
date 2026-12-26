use browser_core::download_lab::*;
use std::time::{Duration, Instant};

const OWNER: Scope = Scope {
    profile: 1,
    controller: 7,
    navigation: 12,
};
const TOP: &str = "https://office.example/notes";
const FILE: &str = "https://office.example/report.txt";
const PAYLOAD: &str = "Школьный отчёт № 26.\r\nПример документа.\nSample report!";
fn offer<'a>(name: &'a str, len: usize) -> Offer<'a> {
    Offer {
        scope: OWNER,
        source: Source::NativeUserInitiatedTopDocument,
        transport: Transport::VerifiedHttps,
        top_url: TOP,
        request_url: FILE,
        offered_filename: name,
        declared_bytes: Some(len as u64),
    }
}
fn accepted(l: &mut Lab, name: &str, len: usize, at: Instant) -> Ticket {
    let t = l.propose(offer(name, len), at).unwrap();
    l.approve(t, OWNER, TOP, FILE, at).unwrap();
    t
}
fn staged(l: &mut Lab, name: &str, at: Instant) -> Ticket {
    let t = accepted(l, name, PAYLOAD.len(), at);
    for (i, c) in PAYLOAD.as_bytes().chunks(4).enumerate() {
        l.append(t, OWNER, FILE, i * 4, c, at).unwrap();
    }
    l.transfer_completed(t, OWNER, FILE, at).unwrap();
    t
}

#[test]
fn positive_plain_text_is_quarantined_never_published() {
    let now = Instant::now();
    let mut lab = Lab::new(now).unwrap();
    let t = lab
        .propose(offer("Report-26.txt", PAYLOAD.len()), now)
        .unwrap();
    let prompt = lab.prompt(t, OWNER, now).unwrap();
    assert_eq!(
        (
            prompt.ticket,
            prompt.origin,
            prompt.source_url,
            prompt.filename,
            prompt.bytes
        ),
        (
            t,
            "https://office.example",
            FILE,
            "Report-26.txt",
            PAYLOAD.len()
        )
    );
    assert_eq!(prompt.expires_at, now + CONSENT_WINDOW);
    assert_eq!(
        lab.append(t, OWNER, FILE, 0, PAYLOAD.as_bytes(), now),
        Err(Rejection::WrongPhase)
    );
    lab.approve(t, OWNER, TOP, FILE, now).unwrap();
    lab.append(t, OWNER, FILE, 0, PAYLOAD.as_bytes(), now)
        .unwrap();
    assert_eq!(lab.status(t), Some(Phase::Receiving));
    lab.transfer_completed(t, OWNER, FILE, now).unwrap();
    assert_eq!(lab.status(t), Some(Phase::AwaitingTrust));
    let input = lab.begin_attachment_check(t, OWNER, now).unwrap();
    assert_eq!(
        (input.ticket, input.filename, input.payload),
        (t, "Report-26.txt", PAYLOAD.as_bytes())
    );
    lab.attachment_report(
        t,
        OWNER,
        TrustReport::ReportedClean {
            rechecked_bytes: PAYLOAD.as_bytes(),
        },
        now,
    )
    .unwrap();
    assert_eq!(lab.status(t), Some(Phase::QuarantinedReportedClean));
    assert_eq!(
        lab.publish(t, OWNER, now),
        Err(Rejection::AttachmentPathNotSupported)
    );
    assert_eq!(lab.reserved_bytes(), PAYLOAD.len());
    lab.expire(now + QUARANTINE_WINDOW).unwrap();
    assert_eq!(lab.status(t), Some(Phase::Expired));
    assert_eq!(lab.reserved_bytes(), 0);
}

#[test]
fn source_and_transport_are_explicit_preconditions() {
    let now = Instant::now();
    let mut l = Lab::new(now).unwrap();
    for source in [Source::Unknown, Source::FrameOrWorker] {
        let mut o = offer("note.txt", 27);
        o.source = source;
        assert_eq!(l.propose(o, now), Err(Rejection::UnknownContext));
    }
    let mut o = offer("note.txt", 27);
    o.transport = Transport::Unknown;
    assert_eq!(l.propose(o, now), Err(Rejection::UnknownTransport));
    let mut o = offer("note.txt", 27);
    o.scope.navigation = 0;
    assert_eq!(l.propose(o, now), Err(Rejection::UnknownContext));
    assert_eq!(l.pending(), 0);
}

#[test]
fn exact_origin_including_scheme_port_and_hostname_is_required() {
    let now = Instant::now();
    let mut l = Lab::new(now).unwrap();
    for url in [
        "http://office.example/report.txt",
        "https://office.example:8443/report.txt",
        "https://docs.office.example/report.txt",
        "https://other.example/report.txt",
        "https://office.example/report.txt?document=sample",
        "https://office.example/report.txt#note",
        "",
        "file:///notes.txt",
        "data:,note",
        "https://office.example/\n",
    ] {
        let mut o = offer("note.txt", 2);
        o.request_url = url;
        assert_eq!(l.propose(o, now), Err(Rejection::Origin));
    }
    let mut o = offer("note.txt", 2);
    o.top_url = "https://office.example:443/docs";
    let t = l.propose(o, now).unwrap();
    assert_eq!(
        l.prompt(t, OWNER, now).unwrap().origin,
        "https://office.example"
    );
}

#[test]
fn confirm_cannot_change_exact_attachment_or_origin() {
    let at = Instant::now();
    let mut l = Lab::new(at).unwrap();
    let t = l.propose(offer("note.txt", 4), at).unwrap();
    assert_eq!(
        l.approve(t, OWNER, TOP, "https://office.example/another.txt", at),
        Err(Rejection::Origin)
    );
    assert_eq!(l.status(t), Some(Phase::Rejected(Rejection::Origin)));
    let t = l.propose(offer("note2.txt", 4), at).unwrap();
    assert_eq!(
        l.approve(t, OWNER, "https://office.example:9443/notes", FILE, at),
        Err(Rejection::Origin)
    );
    assert_eq!(l.reserved_bytes(), 0);
}

#[test]
fn filename_policy_refuses_unsupported_path_or_ambiguous_names() {
    for name in [
        "",
        " CON.txt",
        "CON.txt",
        "aux.txt",
        "PrN.txt",
        "nul.txt",
        "COM1.txt",
        "LPT12.txt",
        "very long name.txt",
        "notes:copy.txt",
        "folder/notes.txt",
        "folder\\notes.txt",
        "notes.txt ",
        "notes.txt.",
        "notes.txt.pdf",
        "notes.exe.txt",
        "note.pdf",
        "note.TXT",
        "тест.txt",
        "notes~1.txt",
        ".txt",
        "notes..txt",
        "x?.txt",
        "notes\0.txt",
    ] {
        assert!(!is_supported_name(name));
    }
    assert!(is_supported_name("Report_2026-12.txt"));
    assert!(is_supported_name("Math_3.txt"));
    assert!(!is_supported_name(&format!("{}.txt", "x".repeat(45))));
}

#[test]
fn actual_document_bytes_not_name_or_mime_are_checked() {
    for data in [
        b"".as_slice(),
        b"%PDF-1.6\nPortable document",
        b"<html>sample</html>",
        b"PK\x03\x04\x00",
        b"sample\x00data",
        b"sample\x1b[A",
        b"\xff",
        b" \r\n",
    ] {
        assert!(!is_supported_text(data));
    }
    assert!(!is_supported_text("sample\u{202e}text".as_bytes()));
    assert!(!is_supported_text("text\u{feff}old".as_bytes()));
    assert!(is_supported_text(PAYLOAD.as_bytes()));
    assert!(is_supported_text("Пример UTF8 2026 года".as_bytes()));
    let at = Instant::now();
    let mut l = Lab::new(at).unwrap();
    let body = b"%PDF-1.6\nDemo";
    let t = accepted(&mut l, "note.txt", body.len(), at);
    l.append(t, OWNER, FILE, 0, body, at).unwrap();
    assert_eq!(
        l.transfer_completed(t, OWNER, FILE, at),
        Err(Rejection::Content)
    );
    assert_eq!(l.reserved_bytes(), 0);
}

#[test]
fn declared_size_is_required_and_strictly_bounded() {
    let now = Instant::now();
    let mut l = Lab::new(now).unwrap();
    let mut o = offer("note.txt", 4);
    o.declared_bytes = None;
    assert_eq!(l.propose(o, now), Err(Rejection::Length));
    for n in [0, MAX_DOCUMENT + 1] {
        assert_eq!(l.propose(offer("note.txt", n), now), Err(Rejection::Length));
    }
    let mut o = offer("note.txt", 4);
    o.declared_bytes = Some(u64::MAX);
    assert_eq!(l.propose(o, now), Err(Rejection::Length));
    assert_eq!(l.pending(), 0);
}

#[test]
fn queue_and_total_reservation_are_bounded_and_terminal_work_reclaimable() {
    let at = Instant::now();
    let mut l = Lab::new(at).unwrap();
    let a = l.propose(offer("a.txt", MAX_DOCUMENT), at).unwrap();
    let b = l.propose(offer("b.txt", MAX_DOCUMENT), at).unwrap();
    assert_eq!(l.reserved_bytes(), MAX_RESERVED);
    assert_eq!(l.propose(offer("c.txt", 1), at), Err(Rejection::Capacity));
    assert_eq!(l.reap(a, at), Err(Rejection::WrongPhase));
    l.cancel(a, OWNER, at).unwrap();
    l.cancel(b, OWNER, at).unwrap();
    assert_eq!(l.reserved_bytes(), 0);
    l.reap(a, at).unwrap();
    l.reap(b, at).unwrap();
    assert_eq!(l.status(a), None);
    let mut ts = vec![];
    for i in 0..MAX_PENDING {
        ts.push(l.propose(offer(&format!("sample-{i}.txt"), 1), at).unwrap());
    }
    assert_eq!(
        l.propose(offer("extra.txt", 1), at),
        Err(Rejection::Capacity)
    );
    for t in ts {
        l.cancel(t, OWNER, at).unwrap();
        l.reap(t, at).unwrap();
    }
    assert_eq!(l.pending(), 0);
}

#[test]
fn same_display_name_not_reissued_while_active_case_insensitive() {
    let now = Instant::now();
    let mut l = Lab::new(now).unwrap();
    let t = l.propose(offer("Report.txt", 10), now).unwrap();
    assert_eq!(
        l.propose(offer("report.txt", 10), now),
        Err(Rejection::NameInUse)
    );
    l.cancel(t, OWNER, now).unwrap();
    let later = l.propose(offer("report.txt", 10), now).unwrap();
    assert_ne!(t, later);
    assert_eq!(
        l.approve(t, OWNER, TOP, FILE, now),
        Err(Rejection::WrongPhase)
    );
}

#[test]
fn consent_and_transfer_deadlines_expire_not_resume() {
    let start = Instant::now();
    let mut l = Lab::new(start).unwrap();
    let t = l.propose(offer("note.txt", 3), start).unwrap();
    let expired = start + CONSENT_WINDOW;
    assert_eq!(
        l.approve(t, OWNER, TOP, FILE, expired),
        Err(Rejection::WrongPhase)
    );
    assert_eq!(l.status(t), Some(Phase::Expired));
    let t = accepted(&mut l, "another.txt", 3, expired);
    let expired = expired + TRANSFER_WINDOW;
    assert_eq!(
        l.append(t, OWNER, FILE, 0, b"abc", expired),
        Err(Rejection::WrongPhase)
    );
    assert_eq!(l.status(t), Some(Phase::Expired));
    assert_eq!(l.reserved_bytes(), 0);
}

#[test]
fn explicit_cancellation_before_during_and_after_staging() {
    let at = Instant::now();
    let mut l = Lab::new(at).unwrap();
    let a = l.propose(offer("a.txt", 2), at).unwrap();
    let b = accepted(&mut l, "b.txt", 2, at);
    let c = staged(&mut l, "c.txt", at);
    for t in [a, b, c] {
        l.cancel(t, OWNER, at).unwrap();
        l.cancel(t, OWNER, at).unwrap();
        assert_eq!(l.status(t), Some(Phase::Cancelled));
        assert_eq!(
            l.approve(t, OWNER, TOP, FILE, at),
            Err(Rejection::WrongPhase)
        );
    }
    assert_eq!(l.reserved_bytes(), 0);
}

#[test]
fn current_context_required_through_every_callback() {
    let at = Instant::now();
    let mut l = Lab::new(at).unwrap();
    for scope in [
        Scope {
            navigation: 13,
            ..OWNER
        },
        Scope {
            controller: 8,
            ..OWNER
        },
        Scope {
            profile: 3,
            ..OWNER
        },
    ] {
        let t = accepted(&mut l, "notes.txt", 3, at);
        assert_eq!(
            l.append(t, scope, FILE, 0, b"abc", at),
            Err(Rejection::ScopeChanged)
        );
        assert_eq!(l.status(t), Some(Phase::Rejected(Rejection::ScopeChanged)));
        l.reap(t, at).unwrap();
    }
    let t = staged(&mut l, "closed.txt", at);
    l.invalidate_scope(OWNER, at).unwrap();
    assert_eq!(l.status(t), Some(Phase::Rejected(Rejection::ScopeChanged)));
    assert_eq!(l.reserved_bytes(), 0);
}

#[test]
fn replayed_events_do_not_extend_authorization_or_duplicate_data() {
    let at = Instant::now();
    let mut l = Lab::new(at).unwrap();
    let t = accepted(&mut l, "note.txt", 6, at);
    assert_eq!(
        l.approve(t, OWNER, TOP, FILE, at),
        Err(Rejection::WrongPhase)
    );
    l.append(t, OWNER, FILE, 0, b"abc", at).unwrap();
    assert_eq!(
        l.append(t, OWNER, FILE, 0, b"abc", at),
        Err(Rejection::Sequence)
    );
    assert_eq!(l.status(t), Some(Phase::Rejected(Rejection::Sequence)));
    assert_eq!(l.reserved_bytes(), 0);
    assert_eq!(
        l.transfer_completed(t, OWNER, FILE, at),
        Err(Rejection::WrongPhase)
    );
}

#[test]
fn source_change_interrupts_bound_transfer() {
    let at = Instant::now();
    let mut l = Lab::new(at).unwrap();
    let t = accepted(&mut l, "note.txt", 3, at);
    assert_eq!(
        l.append(t, OWNER, "https://other.example/report.txt", 0, b"abc", at),
        Err(Rejection::Origin)
    );
    assert_eq!(l.status(t), Some(Phase::Rejected(Rejection::Origin)));
    let t = accepted(&mut l, "note.txt", 3, at);
    l.append(t, OWNER, FILE, 0, b"abc", at).unwrap();
    assert_eq!(
        l.transfer_completed(t, OWNER, "https://office.example/other.txt", at),
        Err(Rejection::Origin)
    );
}

#[test]
fn partial_or_excessive_or_invalid_chunks_fail_without_retaining_payload() {
    let at = Instant::now();
    let mut l = Lab::new(at).unwrap();
    let t = accepted(&mut l, "note.txt", 5, at);
    l.append(t, OWNER, FILE, 0, b"abc", at).unwrap();
    assert_eq!(
        l.transfer_completed(t, OWNER, FILE, at),
        Err(Rejection::Length)
    );
    let t = accepted(&mut l, "note.txt", 3, at);
    assert_eq!(
        l.append(t, OWNER, FILE, 0, b"abcd", at),
        Err(Rejection::Length)
    );
    let t = accepted(&mut l, "note.txt", MAX_DOCUMENT, at);
    let chunk = vec![b'a'; MAX_CHUNK + 1];
    assert_eq!(
        l.append(t, OWNER, FILE, 0, &chunk, at),
        Err(Rejection::Length)
    );
    let t = accepted(&mut l, "note.txt", 6, at);
    assert_eq!(l.append(t, OWNER, FILE, 0, b"", at), Err(Rejection::Length));
    assert_eq!(l.reserved_bytes(), 0);
}

#[test]
fn full_supported_capacity_completes_multiple_chunks() {
    let at = Instant::now();
    let mut l = Lab::new(at).unwrap();
    let t = accepted(&mut l, "maximum.txt", MAX_DOCUMENT, at);
    let chunk = vec![b'a'; MAX_CHUNK];
    for offset in (0..MAX_DOCUMENT).step_by(MAX_CHUNK) {
        l.append(t, OWNER, FILE, offset, &chunk, at).unwrap();
    }
    l.transfer_completed(t, OWNER, FILE, at).unwrap();
    assert_eq!(
        l.begin_attachment_check(t, OWNER, at)
            .unwrap()
            .payload
            .len(),
        MAX_DOCUMENT
    );
    assert_eq!(l.reserved_bytes(), MAX_DOCUMENT);
    l.interrupt(t, OWNER, at).unwrap();
    assert_eq!(l.reserved_bytes(), 0);
}

#[test]
fn trust_unknown_denied_error_changed_and_byte_mismatch_fail_closed() {
    let at = Instant::now();
    let mut l = Lab::new(at).unwrap();
    let rows = [
        (TrustReport::Unavailable, Rejection::UnknownTrust),
        (TrustReport::Denied, Rejection::TrustDenied),
        (TrustReport::Error, Rejection::TrustError),
        (TrustReport::Changed, Rejection::TrustChanged),
        (
            TrustReport::ReportedClean {
                rechecked_bytes: b"Unrelated sample",
            },
            Rejection::TrustChanged,
        ),
    ];
    for (report, why) in rows {
        let t = staged(&mut l, "note.txt", at);
        l.begin_attachment_check(t, OWNER, at).unwrap();
        assert_eq!(l.attachment_report(t, OWNER, report, at), Err(why));
        assert_eq!(l.status(t), Some(Phase::Rejected(why)));
        assert_eq!(l.publish(t, OWNER, at), Err(Rejection::WrongPhase));
        assert_eq!(l.reserved_bytes(), 0);
        l.reap(t, at).unwrap();
    }
}

#[test]
fn delayed_or_out_of_order_attachment_result_never_unquarantines() {
    let at = Instant::now();
    let mut l = Lab::new(at).unwrap();
    let t = staged(&mut l, "note.txt", at);
    assert_eq!(
        l.attachment_report(
            t,
            OWNER,
            TrustReport::ReportedClean {
                rechecked_bytes: PAYLOAD.as_bytes()
            },
            at
        ),
        Err(Rejection::WrongPhase)
    );
    l.begin_attachment_check(t, OWNER, at).unwrap();
    assert_eq!(
        l.begin_attachment_check(t, OWNER, at).err(),
        Some(Rejection::WrongPhase)
    );
    l.cancel(t, OWNER, at).unwrap();
    assert_eq!(
        l.attachment_report(
            t,
            OWNER,
            TrustReport::ReportedClean {
                rechecked_bytes: PAYLOAD.as_bytes()
            },
            at
        ),
        Err(Rejection::WrongPhase)
    );
    assert_eq!(l.reserved_bytes(), 0);
    let t = staged(&mut l, "next.txt", at);
    l.begin_attachment_check(t, OWNER, at).unwrap();
    let late = at + QUARANTINE_WINDOW;
    assert_eq!(
        l.attachment_report(
            t,
            OWNER,
            TrustReport::ReportedClean {
                rechecked_bytes: PAYLOAD.as_bytes()
            },
            late
        ),
        Err(Rejection::WrongPhase)
    );
    assert_eq!(l.status(t), Some(Phase::Expired));
}

#[test]
fn interruption_and_recreated_kernel_cannot_restore_old_tickets() {
    let at = Instant::now();
    let mut first = Lab::new(at).unwrap();
    let t = accepted(&mut first, "note.txt", 6, at);
    first.append(t, OWNER, FILE, 0, b"abc", at).unwrap();
    first.interrupt(t, OWNER, at).unwrap();
    assert_eq!(first.status(t), Some(Phase::Interrupted));
    assert_eq!(first.reserved_bytes(), 0);
    drop(first);
    let mut next = Lab::new(at).unwrap();
    let candidate = accepted(&mut next, "note.txt", 6, at);
    assert_ne!(t, candidate);
    assert_eq!(
        next.append(t, OWNER, FILE, 3, b"def", at),
        Err(Rejection::StaleTicket)
    );
    assert_eq!(next.status(candidate), Some(Phase::Receiving));
}

#[test]
fn backwards_clock_stops_all_work_fail_closed() {
    let at = Instant::now();
    let mut l = Lab::new(at).unwrap();
    let t = accepted(&mut l, "note.txt", 3, at);
    l.expire(at + Duration::from_secs(1)).unwrap();
    assert_eq!(l.expire(at), Err(Rejection::Clock));
    assert_eq!(l.status(t), Some(Phase::Rejected(Rejection::Clock)));
    assert_eq!(l.reserved_bytes(), 0);
    assert_eq!(
        l.propose(offer("new.txt", 3), at + Duration::from_secs(2)),
        Err(Rejection::Clock)
    );
}
