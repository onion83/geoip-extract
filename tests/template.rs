use geoip_extract::template::{Variables, render};

fn vars() -> Variables<'static> {
    Variables {
        tags: "cn-hk-mo-us",
        date: "2026-11-23 23:22:33",
        timestamp: "1795447353",
        result_v4: "Total: 2 (cn: 2)",
        result_v6: "Total: 0 (cn: 0)",
    }
}

#[test]
fn replaces_variables_and_preserves_loop_line_endings() {
    let template = "# <!-- $geoip-extract-date -->\n# <!--  $geoip-extract-timestamp  -->\n# <!-- $geoip-extract-result-v4 -->\n# <!-- $geoip-extract-result-v6 -->\nremove list=cn\n<!-- geoip-extract-loop-begin -->\nadd address=<!-- $geoip-extract-item --> list=cn\n<!-- geoip-extract-loop-end -->\n# done\n";
    let out = render(
        template,
        &["1.1.1.1/32".into(), "223.5.5.0/24".into()],
        &vars(),
    )
    .unwrap();
    assert_eq!(
        out,
        "# 2026-11-23 23:22:33\n# 1795447353\n# Total: 2 (cn: 2)\n# Total: 0 (cn: 0)\nremove list=cn\nadd address=1.1.1.1/32 list=cn\nadd address=223.5.5.0/24 list=cn\n# done\n"
    );
    let crlf = "start\r\n  <!-- geoip-extract-loop-begin -->\r\n<!-- $geoip-extract-item -->\r\n  <!-- geoip-extract-loop-end -->\r\nend\r\n";
    assert_eq!(
        render(crlf, &["::1/128".into()], &vars()).unwrap(),
        "start\r\n::1/128\r\nend\r\n"
    );
}

#[test]
fn supports_empty_multiple_inline_loops_and_ordinary_comments() {
    let template = "<!-- normal comment -->\n<!-- geoip-extract-loop-begin -->[<!-- $geoip-extract-item -->]<!-- geoip-extract-loop-end -->/<!-- geoip-extract-loop-begin --><!-- $geoip-extract-item --><!-- geoip-extract-loop-end -->";
    assert_eq!(
        render(template, &["a".into(), "b".into()], &vars()).unwrap(),
        "<!-- normal comment -->\n[a][b]/ab"
    );
    assert_eq!(
        render(template, &[], &vars()).unwrap(),
        "<!-- normal comment -->\n/"
    );
}

#[test]
fn rejects_invalid_variables_and_loops_even_with_no_items() {
    for template in [
        "<!--$geoip-extract-date-->",
        "<!-- $geoip-extract-date",
        "<!-- $geoip-extract-item -->",
        "<!-- geoip-extract-loop-begin -->",
        "<!-- geoip-extract-loop-end -->",
        "<!-- geoip-extract-loop-begin --><!-- geoip-extract-loop-begin --><!-- geoip-extract-loop-end --><!-- geoip-extract-loop-end -->",
    ] {
        assert!(render(template, &[], &vars()).is_err(), "{template}");
    }
}

#[test]
fn item_comments_are_literal_and_not_reparsed() {
    use geoip_extract::template::render_with_comments;
    let template = "<!-- geoip-extract-loop-begin -->\n<!-- $geoip-extract-item --> # <!-- $geoip-extract-item-comment -->\n<!-- geoip-extract-loop-end -->\n";
    let output = render_with_comments(
        template,
        &["1.1.1.1/32".into(), "::1/128".into()],
        &["DNS <!-- $geoip-extract-date -->".into(), "".into()],
        &vars(),
    )
    .unwrap();
    assert_eq!(
        output,
        "1.1.1.1/32 # DNS <!-- $geoip-extract-date -->\n::1/128 # \n"
    );
    assert!(render("<!-- $geoip-extract-item-comment -->", &[], &vars()).is_err());
}

#[test]
fn conditions_emit_only_nonempty_values_and_substitute_complete_names() {
    use geoip_extract::template::render_report;
    let template = r#"<!-- geoip-extract-loop-begin -->
add address=<!-- $geoip-extract-item --> <!-- if $geoip-extract-item-comment | 'comment="$geoip-extract-item-comment" ip="$geoip-extract-item"' -->
<!-- geoip-extract-loop-end -->
<!-- if $geoip-extract-date | ‘generated=$geoip-extract-date’ -->"#;
    let result = render_report(
        template,
        &["1.1.1.1/32".into(), "::1/128".into()],
        &["DNS".into(), "".into()],
        &vars(),
    )
    .unwrap();
    assert!(result.warnings.is_empty());
    assert_eq!(
        result.text,
        "add address=1.1.1.1/32 comment=\"DNS\" ip=\"1.1.1.1/32\"\nadd address=::1/128 \ngenerated=2026-11-23 23:22:33"
    );
}

#[test]
fn unknown_variables_warn_once_and_leave_whole_expression_intact() {
    use geoip_extract::template::render_report;
    let input = "<!-- $geoip-extract-ite -->\n<!-- if $geoip-extract-date | '$geoip-extract-date $geoip-extract-ite' -->\n<!-- if $unknown | 'literal' -->\n<!-- geoip-extract-date -->";
    let result = render_report(input, &[], &[], &vars()).unwrap();
    assert_eq!(result.text, input);
    assert_eq!(result.warnings.len(), 3);
    let input = "<!-- geoip-extract-loop-begin --><!-- if $geoip-extract-item-comment | '$typo' --><!-- geoip-extract-loop-end -->";
    let result = render_report(input, &[], &[], &vars()).unwrap();
    assert_eq!(result.text, "");
    assert_eq!(result.warnings.len(), 1);
}

#[test]
fn conditions_validate_scope_and_do_not_evaluate_inserted_data() {
    use geoip_extract::template::render_report;
    for input in [
        "<!-- if $geoip-extract-item-comment | 'x' -->",
        "<!-- if $geoip-extract-date | '$geoip-extract-item' -->",
        "<!-- if $geoip-extract-date 'x' -->",
        "<!-- if $geoip-extract-date | unquoted -->",
    ] {
        assert!(render_report(input, &[], &[], &vars()).is_err());
    }
    let input = "<!-- geoip-extract-loop-begin --><!-- if $geoip-extract-item-comment | '$geoip-extract-item-comment' --><!-- geoip-extract-loop-end -->";
    let data = "$geoip-extract-date <!-- $geoip-extract-item -->";
    let result = render_report(input, &["1.1.1.1/32".into()], &[data.into()], &vars()).unwrap();
    assert_eq!(result.text, data);
    assert!(result.warnings.is_empty());
}

#[test]
fn loop_directives_are_separate_from_dollar_variables() {
    use geoip_extract::template::{VARIABLES, render_report};
    assert!(
        VARIABLES
            .iter()
            .all(|name| name.starts_with('$') && !name.contains("loop-"))
    );
    let input = "<!-- geoip-extract-loop-begin --><!-- if $geoip-extract-item-comment | '$geoip-extract-item:$geoip-extract-item-comment' --><!-- geoip-extract-loop-end -->";
    let result = render_report(input, &["1.1.1.1/32".into()], &["DNS".into()], &vars()).unwrap();
    assert_eq!(result.text, "1.1.1.1/32:DNS");
    assert!(result.warnings.is_empty());
    let invalid = "<!-- $geoip-extract-loop-begin --><!-- $geoip-extract-loop-end -->";
    let result = render_report(invalid, &[], &[], &vars()).unwrap();
    assert_eq!(result.text, invalid);
    assert_eq!(result.warnings.len(), 2);
}
