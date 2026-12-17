mod support;
use granit_parser::ScalarStyle;
use granit_parser::{Event, Parser, ScanError, StructureStyle};

fn parse_events(input: &str) -> Result<Vec<Event<'_>>, ScanError> {
    Parser::new_from_str(input)
        .map(|event| event.map(|(event, _)| event))
        .collect()
}

fn first_error_info(input: &str) -> String {
    for event in Parser::new_from_str(input) {
        if let Err(error) = event {
            return error.info();
        }
    }
    panic!("expected parser error");
}

fn scalar_values(events: &[Event<'_>]) -> Vec<String> {
    events
        .iter()
        .filter_map(|event| {
            if let Event::Scalar { value, .. } = event {
                Some(value.to_string())
            } else {
                None
            }
        })
        .collect()
}

#[test]
fn explicit_block_mapping_empty_key_is_null() {
    let events = parse_events("?\n: value\n").unwrap();

    support::assert_events_eq!(
        events,
        [
            Event::stream_start(),
            Event::document_start(false, None),
            Event::mapping_start(StructureStyle::Block, 0, None),
            Event::new_scalar("~".into(), support::implicit_plain(), 0, None),
            Event::new_scalar("value".into(), ScalarStyle::plain(), 0, None),
            Event::mapping_end(),
            support::document_end(false),
            Event::stream_end(),
        ]
    );
}

#[test]
fn flow_mapping_entry_without_colon_gets_null_value() {
    let events = parse_events("{foo}").unwrap();

    assert_eq!(scalar_values(&events), vec!["foo", "~"]);
    assert!(matches!(events.get(2), Some(Event::MappingStart { .. })));
    assert!(events
        .iter()
        .any(|event| matches!(event, Event::MappingEnd { .. })));
}

#[test]
fn flow_sequence_explicit_mapping_can_omit_key_and_value() {
    let events = parse_events("[? ]").unwrap();

    assert_eq!(scalar_values(&events), vec!["~", "~"]);
    assert!(events
        .iter()
        .any(|event| matches!(event, Event::SequenceStart { .. })));
    assert!(events
        .iter()
        .any(|event| matches!(event, Event::MappingStart { .. })));
}

#[test]
fn flow_sequence_explicit_mapping_can_omit_value() {
    let events = parse_events("[? foo]").unwrap();

    assert_eq!(scalar_values(&events), vec!["foo", "~"]);
    assert!(events
        .iter()
        .any(|event| matches!(event, Event::MappingEnd { .. })));
}

#[test]
fn flow_sequence_explicit_mapping_can_omit_key_before_value() {
    for (input, expected) in [
        ("[? :]", "+SEQ +MAP ~ ~ -MAP -SEQ"),
        ("[ ? : ]", "+SEQ +MAP ~ ~ -MAP -SEQ"),
        ("[? : bar]", "+SEQ +MAP ~ bar -MAP -SEQ"),
        ("[foo, ? :]", "+SEQ foo +MAP ~ ~ -MAP -SEQ"),
        ("[? :, foo]", "+SEQ +MAP ~ ~ -MAP foo -SEQ"),
    ] {
        let events = parse_events(input).unwrap_or_else(|error| panic!("{input:?}: {error}"));
        let outline: Vec<String> = events
            .iter()
            .filter_map(|event| match event {
                Event::SequenceStart { .. } => Some("+SEQ".to_owned()),
                Event::SequenceEnd { .. } => Some("-SEQ".to_owned()),
                Event::MappingStart { .. } => Some("+MAP".to_owned()),
                Event::MappingEnd { .. } => Some("-MAP".to_owned()),
                Event::Scalar { value, .. } => Some(value.to_string()),
                _ => None,
            })
            .collect();
        assert_eq!(outline.join(" "), expected, "input: {input:?}");
    }
}

#[test]
fn flow_sequence_entry_requires_comma_before_next_collection() {
    assert_eq!(
        first_error_info("[a [b]]"),
        "while parsing a flow sequence, expected ',' or ']'"
    );
}

#[test]
fn repeated_document_end_markers_do_not_start_empty_documents() {
    let events = parse_events("...\n...\n").unwrap();

    support::assert_events_eq!(events, [Event::stream_start(), Event::stream_end()]);
}

#[test]
fn block_mapping_rejects_unkeyed_content_after_nested_sequence() {
    assert_eq!(
        first_error_info("a:\n  - b\n c\n"),
        "while parsing a block mapping, did not find expected key"
    );
}

#[test]
fn flow_mapping_requires_comma_between_pairs() {
    assert_eq!(
        first_error_info("{a: b c: d}"),
        "while parsing a flow mapping, did not find expected ',' or '}'"
    );
}

#[test]
fn block_sequence_rejects_explicit_mapping_entry_without_dash() {
    assert_eq!(
        first_error_info("- a\n? b\n"),
        "while parsing a block collection, did not find expected '-' indicator"
    );
}
