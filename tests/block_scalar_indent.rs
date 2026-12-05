use granit_parser::{
    input::BufferedInput, options, ErrorKind, Event, Parser, ScalarKind, ScanError, Scanner,
    StrInput, Token, TokenType,
};

fn scan_both_inputs(input: &str) -> [Vec<Result<Token<'_>, ScanError>>; 2] {
    let options = options! { block_scalar_indent_at_least_one: true };
    [
        Scanner::with_options(StrInput::new(input), options.clone()).collect(),
        Scanner::with_options(BufferedInput::new(input.chars()), options).collect(),
    ]
}

fn scalars(input: &str, options: granit_parser::Options) -> Result<Vec<String>, ScanError> {
    let parser = Parser::new_from_str_with_options(input, options);
    let mut out = Vec::new();
    for next in parser {
        if let (Event::Scalar { value, .. }, _) = next? {
            out.push(value.into_owned());
        }
    }
    Ok(out)
}

#[test]
fn a_top_level_block_scalar_may_start_at_column_zero_by_default() {
    for header in ["|", ">"] {
        let input = format!("{header}\nfoo\n");
        assert_eq!(scalars(&input, options! {}).unwrap(), ["foo\n"]);
    }
}

#[test]
fn with_the_option_column_zero_reserved_indicators_are_scanned_after_the_scalar() {
    for header in ["|", ">"] {
        for blank_lines in ["", "\n"] {
            let input = format!("{header}\n{blank_lines}@");
            let error =
                scalars(&input, options! { block_scalar_indent_at_least_one: true }).unwrap_err();
            assert_eq!(
                error.kind(),
                &ErrorKind::UnexpectedCharacter { character: '@' },
                "{input:?}"
            );
            assert_eq!(error.marker().line(), 2 + blank_lines.len());
            assert_eq!(error.marker().col(), 0);
        }
    }
}

#[test]
fn scanner_finishes_the_block_scalar_before_column_zero_content() {
    for (header, kind) in [("|", ScalarKind::Literal), (">", ScalarKind::Folded)] {
        for (suffix, blank_lines, expected) in [("", "", ""), ("+", "\n", "\n")] {
            let input = format!("{header}{suffix}\n{blank_lines}foo\n");
            for scanned in scan_both_inputs(&input) {
                let tokens = scanned
                    .into_iter()
                    .map(|token| token.map(|token| token.into_parts().1))
                    .collect::<Result<Vec<_>, _>>()
                    .expect("column-zero content is a separate token");
                assert!(
                    matches!(
                        tokens.as_slice(),
                        [TokenType::StreamStart { .. },
                         TokenType::Scalar { style, value, .. },
                         TokenType::Scalar { style: next_style, value: next_value, .. },
                         TokenType::StreamEnd { .. }]
                        if style.kind() == kind && value == expected
                            && next_style.kind() == ScalarKind::Plain && next_value == "foo"
                    ),
                    "{input:?}: {tokens:?}"
                );
            }

            // Separate tokens do not make two root nodes a valid YAML document.
            let error =
                scalars(&input, options! { block_scalar_indent_at_least_one: true }).unwrap_err();
            assert_eq!(error.kind(), &ErrorKind::ExpectedDocumentStart, "{input:?}");
        }
    }
}

#[test]
fn the_floor_leaves_column_zero_character_errors_for_the_next_token() {
    for header in ["|+", ">+"] {
        for (body, expected, error_line) in
            [("", "", 2), ("\n", "\n", 3), ("  text\n", "text\n", 3)]
        {
            for character in ['\u{1}', '\0'] {
                let input = format!("{header}\n{body}{character}");
                for tokens in scan_both_inputs(&input) {
                    let [Ok(start), Ok(scalar), Err(error)] = tokens.as_slice() else {
                        panic!("unexpected tokens for {input:?}: {tokens:?}");
                    };
                    assert!(matches!(start.token_type(), TokenType::StreamStart { .. }));
                    assert!(
                        matches!(scalar.token_type(), TokenType::Scalar { value, .. } if value == expected)
                    );
                    assert_eq!(error.kind(), &ErrorKind::UnexpectedCharacter { character });
                    assert_eq!(
                        (error.marker().line(), error.marker().col()),
                        (error_line, 0)
                    );
                }
            }
        }
    }
}

#[test]
fn the_floor_reports_column_zero_tabs_before_content_at_their_source_location() {
    for header in ["|", ">"] {
        for (body, error_line) in [("", 2), ("\n", 3), ("\r\n\r\n", 4)] {
            let input = format!("{header}\n{body}\t# comment\n");
            for tokens in scan_both_inputs(&input) {
                let [Ok(_), Err(error)] = tokens.as_slice() else {
                    panic!("unexpected tokens for {input:?}: {tokens:?}");
                };
                assert_eq!(error.kind(), &ErrorKind::TabAtBlockScalarStart, "{input:?}");
                assert_eq!(
                    (error.marker().line(), error.marker().col()),
                    (error_line, 0),
                    "{input:?}"
                );
            }
        }
    }
}

#[test]
fn a_column_zero_tab_after_indented_block_content_is_scanned_as_separation() {
    for input in [
        "|\n  text\n\t# comment\n",
        "--- |\n  text\n\t\n...\n",
        "a: |\n  text\n\t# comment\n",
        "|2\n  text\n\t# comment\n",
        ">\n  text\n\t# comment\n",
    ] {
        let options = options! { block_scalar_indent_at_least_one: true };
        let parsed = Parser::new_from_str_with_options(input, options.clone())
            .collect::<Result<Vec<_>, _>>();
        let streamed = Parser::new_from_iter_with_options(input.chars(), options).collect();
        for result in [parsed, streamed] {
            let events = result.unwrap_or_else(|error| panic!("{input:?}: {error}"));
            assert!(matches!(events.last(), Some((Event::StreamEnd { .. }, _))));
            let block_values = events
                .iter()
                .filter_map(|(event, _)| event.scalar())
                .filter(|(_, style)| {
                    matches!(style.kind(), ScalarKind::Literal | ScalarKind::Folded)
                })
                .map(|(value, _)| value);
            assert!(block_values.eq(["text\n"]), "{input:?}");
            #[cfg(feature = "comments")]
            {
                let comments = events.iter().filter_map(|(event, _)| match event {
                    Event::Comment { value, .. } => Some(value.as_ref()),
                    _ => None,
                });
                assert!(
                    comments.eq(input.contains('#').then_some(" comment")),
                    "{input:?}"
                );
            }
        }
    }
}

#[test]
fn the_floor_keeps_character_errors_inside_indented_scalar_content() {
    for character in ['\0', '\u{1}'] {
        for body in ["  ", "  text\n  "] {
            let input = format!("|\n{body}{character}");
            for tokens in scan_both_inputs(&input) {
                let [Ok(_), Err(error)] = tokens.as_slice() else {
                    panic!("unexpected tokens for {input:?}: {tokens:?}");
                };
                assert_eq!(error.kind(), &ErrorKind::UnexpectedCharacter { character });
            }
        }
    }
}

#[test]
fn the_option_preserves_indentation_validation() {
    for header in ["|", ">"] {
        for input in [
            format!("{header}1\nfoo\n"),
            format!("{header}\n \nfoo\n"),
            format!("{header}\n  \nfoo\n"),
            format!("key: {header}\n  \n foo\n"),
        ] {
            for enabled in [false, true] {
                let error = scalars(
                    &input,
                    options! { block_scalar_indent_at_least_one: enabled },
                )
                .unwrap_err();
                assert_eq!(
                    error.kind(),
                    &ErrorKind::InvalidBlockScalarIndent,
                    "{input:?}"
                );
            }
        }
    }
}

#[test]
fn the_option_preserves_indented_content_and_document_boundaries() {
    for header in ["|", ">"] {
        for (tail, expected) in [
            (" foo\n", vec!["foo\n"]),
            ("---\nnext\n", vec!["", "next"]),
            ("# comment\n---\nnext\n", vec!["", "next"]),
            ("...\nnext\n", vec!["", "next"]),
        ] {
            let input = format!("{header}\n{tail}");
            assert_eq!(
                scalars(&input, options! { block_scalar_indent_at_least_one: true }).unwrap(),
                expected,
                "{input:?}"
            );
        }
        let input = format!("key: {header}\nother: value\n");
        assert_eq!(
            scalars(&input, options! { block_scalar_indent_at_least_one: true }).unwrap(),
            ["key", "", "other", "value"]
        );
    }
}
