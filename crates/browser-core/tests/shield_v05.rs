use browser_core::shield::*;

fn eval(idx: &ShieldIndex, target: &str, kind: RequestKind) -> Decision {
    idx.evaluate(
        ShieldMode::Basic,
        Some("http://127.0.0.1:4201/doc"),
        target,
        kind,
        &OriginExceptions::default(),
    )
}
#[test]
fn shipped_snapshot_and_qa_snapshot_do_not_cross() {
    let rules = ShieldIndex::bundled();
    assert!(std::ptr::eq(rules, ShieldIndex::bundled()));
    assert_eq!((rules.version(), rules.rule_count()), (1, 4));
    let real = [
        (
            "https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js?synthetic=yes",
            RequestKind::Script,
            1,
        ),
        (
            "https://www.google-analytics.com/mp/collect",
            RequestKind::Fetch,
            2,
        ),
        (
            "https://region1.google-analytics.com/mp/collect",
            RequestKind::Fetch,
            3,
        ),
        (
            "https://mc.yandex.ru/metrika/tag.js",
            RequestKind::Script,
            4,
        ),
    ];
    for (url, kind, id) in real {
        assert_eq!(eval(rules, url, kind), Decision::Block(id));
        assert_eq!(eval(rules, url, RequestKind::Document), Decision::Allow);
        assert_eq!(
            eval(ShieldIndex::loopback_fixture(), url, kind),
            Decision::Allow
        );
    }
    assert_eq!(
        eval(rules, "http://localhost:6184/ad.js", RequestKind::Script),
        Decision::Allow
    );
    assert_eq!(
        eval(
            ShieldIndex::loopback_fixture(),
            "http://localhost:6184/ad.js",
            RequestKind::Script
        ),
        Decision::Block(1)
    );
}
#[test]
fn exact_matching_never_uses_url_substrings_or_queries() {
    let idx = ShieldIndex::compile(
        8,
        "7 image assets.example /ad.png\n22 fetch stats.example *",
    )
    .unwrap();
    let mut cases = vec![
        (
            "https://assets.example/ad.png",
            RequestKind::Image,
            Decision::Block(7),
        ),
        (
            "https://assets.example/ad.png?fixture=1",
            RequestKind::Image,
            Decision::Block(7),
        ),
        (
            "https://stats.example/odd",
            RequestKind::Fetch,
            Decision::Block(22),
        ),
    ];
    for other in [
        "https://cdn.assets.example/ad.png",
        "https://assets.example/ad.png.v2",
        "https://assets.example/Ad.png",
        "https://assets.example.e2e.test/ad.png",
        "https://assets.example/path?next=/ad.png",
        "https://intranet.example/assets.example/ad.png",
    ] {
        cases.push((other, RequestKind::Image, Decision::Allow));
    }
    for (url, kind, expect) in cases {
        assert_eq!(eval(&idx, url, kind), expect);
    }
    assert_eq!(
        eval(&idx, "https://assets.example/ad.png", RequestKind::Script),
        Decision::Allow
    );
}
#[test]
fn only_known_committed_http_context_is_eligible() {
    use RequestKind::*;
    let idx = ShieldIndex::loopback_fixture();
    let target = "http://localhost:4950/ad.js";
    for top in [
        None,
        Some("about:blank"),
        Some("https://"),
        Some("https:///qa.test"),
    ] {
        assert_eq!(
            idx.evaluate(ShieldMode::Basic, top, target, Script, &Default::default()),
            Decision::Unsupported
        );
    }
    for url in [
        "data:,example",
        "blob:https://example.test/1",
        "file:///fixture",
        "https://user@sample.test/ad.js",
        "",
    ] {
        assert_eq!(eval(idx, url, Script), Decision::Unsupported);
    }
    for kind in [Unknown, Other] {
        assert_eq!(eval(idx, target, kind), Decision::Unsupported);
    }
    assert_eq!(eval(idx, target, Document), Decision::Allow);
    assert_eq!(
        idx.evaluate(ShieldMode::Off, None, target, Unknown, &Default::default()),
        Decision::Allow
    );
}
#[test]
fn exceptions_need_an_exact_origin_and_stay_with_the_owning_profile() {
    let idx = ShieldIndex::loopback_fixture();
    let target = "http://localhost:4021/ad.js";
    let mut local = OriginExceptions::default();
    for invalid in [
        "*",
        "https://site.test/path",
        "https://sub.site.test/?x=1",
        "https://example.test/#a",
        "https://@site.test",
        "file:///test",
        "https://site.test/../",
    ] {
        assert!(!local.add(invalid));
    }
    assert!(local.add("hTTps://site.test:443/"));
    assert!(!local.add("https://site.test"));
    assert_eq!(local.iter().collect::<Vec<_>>(), ["https://site.test"]);
    assert!(local.contains("https://SITE.test"));
    assert!(!local.contains("https://site.test:8080"));
    for ok in ["https://site.test", "https://site.test/notes?id=123"] {
        assert_eq!(
            idx.evaluate(
                ShieldMode::Basic,
                Some(ok),
                target,
                RequestKind::Script,
                &local
            ),
            Decision::AllowException
        );
    }
    for not in [
        "https://site.test:8080",
        "http://site.test",
        "https://sub.site.test",
    ] {
        assert_eq!(
            idx.evaluate(
                ShieldMode::Basic,
                Some(not),
                target,
                RequestKind::Script,
                &local
            ),
            Decision::Block(1)
        );
    }
    assert_eq!(
        idx.evaluate(
            ShieldMode::Basic,
            Some("https://site.test"),
            target,
            RequestKind::Script,
            &Default::default()
        ),
        Decision::Block(1)
    );
    assert!(local.remove("https://SITE.test"));
    assert!(!local.remove("https://site.test"));
    assert_eq!(
        http_origin("http://пример.рф/a"),
        Some("http://xn--e1afmkfd.xn--p1ai".to_owned())
    );
    assert_eq!(
        http_origin("https://[::1]:444/x"),
        Some("https://[::1]:444".to_owned())
    );
    for i in 0..MAX_EXCEPTIONS {
        assert!(local.add(&format!("https://x{i}.example")));
    }
    assert!(!local.add("https://more.example"));
}
#[test]
fn reject_whole_invalid_candidate_leave_existing_snapshot_unchanged() {
    let original = ShieldIndex::bundled();
    let invalid = [
        "",
        "# empty",
        "1 frame site.example /ads",
        "1 script .site.example /ad",
        "2 script a..b /js",
        "7 fetch * /x",
        "0 image x /x",
        "0001 image x /x",
        "2 script x /../ads",
        "8 image x /x?key=1",
        "5 script x tracking",
        "1 image x /a\n1 image y /b",
        "2 image x /a\n3 image x /a",
        "1 fetch x *\n2 fetch x /one",
        "1 fetch x /one\n2 fetch x *",
        "## selector\n||site.test^",
        "1 image x /a extra",
        "1 script café.test /ad",
    ];
    for text in invalid {
        assert!(
            ShieldIndex::compile(2, text).is_err(),
            "unexpectedly accepted policy"
        );
    }
    assert_eq!(
        ShieldIndex::compile(0, "1 script x *").unwrap_err(),
        RuleError::Version
    );
    assert_eq!(
        ShieldIndex::compile(1, &"a".repeat(MAX_RULE_BYTES + 1)).unwrap_err(),
        RuleError::Size
    );
    assert_eq!(
        ShieldIndex::compile(1, &"#".repeat(513)).unwrap_err(),
        RuleError::LineLength
    );
    assert_eq!(
        ShieldIndex::compile(1, &"\n".repeat(513)).unwrap_err(),
        RuleError::Lines
    );
    let at_limit = (1..=MAX_RULES)
        .map(|id| format!("{id} image c.example /{id}\n"))
        .collect::<String>();
    assert_eq!(
        ShieldIndex::compile(1, &at_limit).unwrap().rule_count(),
        MAX_RULES
    );
    assert_eq!(
        ShieldIndex::compile(1, &(at_limit + "257 image c.example /257")).unwrap_err(),
        RuleError::RuleCount
    );
    assert_eq!(
        eval(
            original,
            "https://mc.yandex.ru/metrika/tag.js",
            RequestKind::Script
        ),
        Decision::Block(4)
    );
}
#[test]
fn counters_are_categorical_saturating_and_record_applied_not_matched() {
    let mut c = ShieldCounts {
        allowed: u64::MAX,
        ..Default::default()
    };
    c.record(Decision::Allow, false);
    c.record(Decision::Block(23), false);
    c.record(Decision::Block(23), true);
    c.record(Decision::AllowException, false);
    c.record(Decision::Unsupported, false);
    assert_eq!(
        c,
        ShieldCounts {
            allowed: u64::MAX,
            blocked: 1,
            excepted: 1,
            unsupported: 1,
            response_failed: 1
        }
    );
}
