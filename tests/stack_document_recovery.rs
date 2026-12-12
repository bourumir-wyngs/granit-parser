use granit_parser::{
    ErrorKind, Event, ParseResult, Parser, ParserStack, ParserTrait, ReplayParser, SourceId,
};

fn assert_healthy_document<'input>(mut events: impl Iterator<Item = ParseResult<'input>>) {
    assert!(matches!(
        events.next().unwrap().unwrap().0,
        Event::DocumentStart { explicit: true, .. }
    ));
    let (node, _) = events.next().unwrap().unwrap();
    assert_eq!(node.scalar().unwrap().0, "healthy");
    assert!(matches!(
        events.next().unwrap().unwrap().0,
        Event::DocumentEnd { .. }
    ));
    assert!(matches!(
        events.next().unwrap().unwrap().0,
        Event::StreamEnd { .. }
    ));
    assert!(events.next().is_none());
}

#[test]
fn explicit_recovery_keeps_consecutive_root_errors_and_source_positions() {
    let mut stack: ParserStack<'_> = ParserStack::new();
    stack.push_str_parser_with_source_id(
        Parser::new_from_str("ok\n---\nbad: [\n---\nalso_bad: [\n---\nhealthy\n"),
        "root".into(),
        SourceId(1),
    );
    for expected_line in [3, 5] {
        let error = stack.by_ref().find_map(Result::err).unwrap();
        assert_eq!(error.marker().line(), expected_line);
        assert!(stack.next().is_none());
        assert!(stack.proceed_next_document().unwrap());
        let next = stack.next_sourced().unwrap();
        assert_eq!(next.source_id, Some(SourceId(1)));
        assert!(matches!(next.value.unwrap().0, Event::DocumentStart { .. }));
    }
    let (node, span) = stack.next().unwrap().unwrap();
    assert_eq!(node.scalar().unwrap().0, "healthy");
    assert_eq!(span.start.line(), 7);
    assert!(stack.all(|event| event.is_ok()));
    assert!(!stack.proceed_next_document().unwrap());
}

#[test]
fn recovering_a_nested_source_abandons_the_whole_root_document() {
    let mut stack: ParserStack<'_> = ParserStack::new();
    stack.push_str_parser_with_source_id(
        Parser::new_from_str("value: child\n---\nhealthy\n"),
        "root".into(),
        SourceId(1),
    );
    assert!(stack
        .by_ref()
        .any(|item| item.unwrap().0.scalar().is_some_and(|s| s.0 == "child")));
    stack.push_str_parser_with_source_id(
        Parser::new_from_str("value: nested\n"),
        "child".into(),
        SourceId(2),
    );
    assert!(stack
        .by_ref()
        .any(|item| item.unwrap().0.scalar().is_some_and(|s| s.0 == "nested")));
    stack.push_str_parser_with_source_id(
        Parser::new_from_str("broken: [\n---\nwrong-document\n"),
        "nested".into(),
        SourceId(3),
    );
    let error = std::iter::from_fn(|| stack.next_sourced())
        .find(|item| item.value.is_err())
        .unwrap();
    assert_eq!(error.source_id, Some(SourceId(3)));
    assert_eq!(
        error.value.unwrap_err().source_stack(),
        ["root", "child", "nested"]
    );
    assert!(stack.proceed_next_document().unwrap());
    let remaining = std::iter::from_fn(|| stack.next_sourced())
        .filter_map(|item| {
            assert_eq!(item.source_id, Some(SourceId(1)));
            item.value.unwrap().0.scalar().map(|s| s.0.to_string())
        })
        .collect::<Vec<_>>();
    assert_eq!(remaining, ["healthy"]);
}

#[test]
fn source_failures_prevent_document_recovery_even_for_custom_error_kinds() {
    let input = ['o', 'k', '\n']
        .into_iter()
        .map(Ok)
        .chain(std::iter::once(Err(ErrorKind::Custom("cancelled".into()))));
    let parser = Parser::new_from_fallible_iter(input);
    let mut stack: ParserStack<'_, std::iter::Empty<char>, _> = ParserStack::new();
    stack.push_str_parser_with_source_id(
        Parser::new_from_str("parent\n---\nnext"),
        "root".into(),
        SourceId(1),
    );
    stack.push_custom_parser_with_source_id(parser, "child".into(), SourceId(2));
    let error = stack.by_ref().find_map(Result::err).unwrap();
    assert!(matches!(error.kind(), ErrorKind::Custom(_)));
    assert_eq!(stack.depth(), 1);
    assert_eq!(stack.current_source_id(), Some(SourceId(1)));
    assert!(!stack.proceed_next_document().unwrap());
    assert!(stack.next().is_none());
}

#[test]
fn eager_include_failure_can_abandon_the_rest_of_the_root_document() {
    let mut stack: ParserStack<'_> = ParserStack::new();
    stack.set_resolver(|_| Ok("broken: [\n".to_owned()));
    stack.push_str_parser(
        Parser::new_from_str("a: inc\nb: tail\n---\nhealthy\n"),
        "root".into(),
    );
    assert!(stack
        .by_ref()
        .any(|item| item.unwrap().0.scalar().is_some_and(|s| s.0 == "inc")));
    let error = stack.push_include("inc").unwrap_err();
    assert_eq!(error.source_stack(), ["root", "inc"]);
    assert_eq!(stack.depth(), 1);
    assert!(stack.proceed_next_document().unwrap());
    assert_healthy_document(stack);
}

#[test]
fn skipping_a_healthy_iterator_root_discards_lookahead_and_active_children() {
    let mut stack: ParserStack<'_, _> = ParserStack::new();
    let parser = Parser::new_from_iter("[first, tail]\n---\nhealthy\n".chars());
    stack.push_iter_parser(parser, "root".into());
    let (first, _) = stack.nth(3).unwrap().unwrap();
    assert_eq!(first.scalar().unwrap().0, "first");
    let (tail, _) = stack.peek().unwrap().unwrap();
    assert_eq!(tail.scalar().unwrap().0, "tail");
    stack.push_str_parser(Parser::new_from_str("child"), "child".into());
    assert!(stack.proceed_next_document().unwrap());
    assert_eq!(stack.depth(), 1);
    assert_healthy_document(stack);
}

#[test]
fn recovery_discards_a_peeked_error_on_a_custom_root() {
    let mut stack: ParserStack<'_> = ParserStack::new();
    let parser = Parser::new_from_str("bad: *missing\n---\nhealthy\n");
    stack.push_custom_parser(parser, "root".into());
    while stack.peek().unwrap().is_ok() {
        stack.next().unwrap().unwrap();
    }
    let error = stack.peek().unwrap().unwrap_err();
    assert_eq!(error.kind(), &ErrorKind::UnknownAnchor);
    assert!(stack.proceed_next_document().unwrap());
    assert_healthy_document(stack);
}

#[test]
fn primed_root_event_is_discarded_when_recovering_before_the_first_read() {
    let mut stack: ParserStack<'_> = ParserStack::new();
    let mut parser = Parser::new_from_str("first\n---\nhealthy\n");
    let current = parser.next().unwrap().unwrap();
    stack.push_custom_parser_with_current(parser, "root".into(), current);
    assert!(stack.proceed_next_document().unwrap());
    assert_healthy_document(stack);
}

#[test]
fn primed_comment_or_stream_end_after_a_document_keeps_its_span() {
    for (source, has_next) in [
        ("first\n...\n", false),
        #[cfg(feature = "comments")]
        ("first\n...\n# between\n---\nhealthy\n", true),
    ] {
        let mut stack: ParserStack<'_> = ParserStack::new();
        let mut parser = Parser::new_from_str(source);
        while !matches!(parser.next().unwrap().unwrap().0, Event::DocumentEnd { .. }) {}
        let current = parser.next().unwrap().unwrap();
        stack.push_custom_parser_with_current(parser, "root".into(), current.clone());
        assert_eq!(stack.proceed_next_document().unwrap(), has_next);
        assert_eq!(stack.next().unwrap().unwrap(), current);
        if has_next {
            assert_healthy_document(stack);
        } else {
            assert!(stack.next().is_none());
        }
    }
}

fn root_stack(source: &'static str, replay: bool) -> ParserStack<'static> {
    let mut stack = ParserStack::new();
    let mut parser = Parser::new_from_str(source);
    if replay {
        let events = parser.by_ref().collect::<Result<Vec<_>, _>>().unwrap();
        let recording = ReplayParser::new(events, parser.anchor_offset());
        stack.push_replay_parser(recording, "root".into());
    } else {
        stack.push_str_parser(parser, "root".into());
    }
    stack
}

#[test]
fn nested_multiple_documents_before_first_root_event_skip_the_first_document() {
    for replay in [false, true] {
        let mut stack = root_stack("first\n...\n# between\n---\nhealthy\n", replay);
        stack.push_str_parser(
            Parser::new_from_str("one\n...\n# trailing\n---\ntwo\n"),
            "child".into(),
        );
        let error = stack.by_ref().find_map(Result::err).unwrap();
        assert_eq!(error.kind(), &ErrorKind::MultipleDocumentsUnsupported);
        assert_eq!(error.source_stack(), ["root", "child"]);
        assert!(stack.proceed_next_document().unwrap());
        #[cfg(feature = "comments")]
        {
            let (comment, span) = stack.next().unwrap().unwrap();
            assert!(matches!(comment, Event::Comment { value, .. } if value == " between"));
            assert_eq!(span.start.line(), 3);
        }
        assert_healthy_document(stack);
    }
}

#[test]
fn proceeding_after_document_end_keeps_the_next_document_then_skips_it() {
    for replay in [false, true] {
        let mut stack = root_stack("first\n---\nsecond\n---\nhealthy\n", replay);
        while !matches!(stack.next().unwrap().unwrap().0, Event::DocumentEnd { .. }) {}
        assert!(stack.proceed_next_document().unwrap());
        assert!(stack.proceed_next_document().unwrap());
        assert_healthy_document(stack);
    }
}

#[cfg(feature = "comments")]
#[test]
fn peeked_comments_after_document_end_survive_lookahead_even_at_eof() {
    for replay in [false, true] {
        for (source, has_next) in [
            ("first\n...\n# between\n---\nhealthy\n", true),
            ("first\n...\n# trailing\n", false),
        ] {
            let mut stack = root_stack(source, replay);
            while !matches!(stack.next().unwrap().unwrap().0, Event::DocumentEnd { .. }) {}
            let comment = stack.peek().unwrap().unwrap().clone();
            assert!(matches!(comment.0, Event::Comment { .. }));
            stack.push_str_parser(Parser::new_from_str("child"), "child".into());
            assert_eq!(stack.proceed_next_document().unwrap(), has_next);
            if !has_next {
                assert!(!stack.proceed_next_document().unwrap());
            }
            assert_eq!(stack.next().unwrap().unwrap(), comment);
            if has_next {
                assert_healthy_document(stack);
            } else {
                let (end, _) = stack.next().unwrap().unwrap();
                assert!(matches!(end, Event::StreamEnd { .. }));
                assert!(stack.next().is_none());
            }
        }
    }
}

#[cfg(feature = "comments")]
#[test]
fn a_peeked_child_comment_is_discarded_even_when_the_root_is_between_documents() {
    let mut stack = root_stack("first\n...\n---\nhealthy\n", false);
    while !matches!(stack.next().unwrap().unwrap().0, Event::DocumentEnd { .. }) {}
    let child = Parser::new_from_str("# from child\nchild\n");
    stack.push_str_parser(child, "child".into());
    let (event, _) = stack.peek().unwrap().unwrap();
    assert!(matches!(event, Event::Comment { .. }));
    assert!(stack.proceed_next_document().unwrap());
    assert_healthy_document(stack);
}

#[cfg(feature = "comments")]
#[test]
fn comment_limit_during_recovery_leaves_the_root_available_for_retry() {
    let parser = Parser::new_from_str_with_options(
        "broken: *missing\n...\n# one\n# two\n---\nhealthy\n",
        granit_parser::options! { max_buffered_comment_events: 1 },
    );
    let mut stack: ParserStack<'_> = ParserStack::new();
    stack.push_str_parser(parser, "root".into());
    let error = stack.by_ref().find_map(Result::err).unwrap();
    assert_eq!(error.kind(), &ErrorKind::UnknownAnchor);
    let error = stack.proceed_next_document().unwrap_err();
    assert_eq!(error.kind(), &ErrorKind::TooManyComments);
    assert_eq!(stack.depth(), 1);
    assert!(stack.next().is_none());
    assert!(stack.proceed_next_document().unwrap());
    assert_healthy_document(stack);
}

#[cfg(feature = "comments")]
#[test]
fn retry_after_root_error_preserves_an_implicit_document() {
    let count = granit_parser::Options::default().max_buffered_comment_events + 1;
    let comments = "# between\n".repeat(count);
    let source = format!("broken: *missing\n...\n{comments}healthy\n");
    let mut stack: ParserStack<'_> = ParserStack::new();
    stack.push_str_parser(Parser::new_from_str(&source), "root".into());
    let error = stack.by_ref().find_map(Result::err).unwrap();
    assert_eq!(error.kind(), &ErrorKind::UnknownAnchor);
    let error = stack.proceed_next_document().unwrap_err();
    assert_eq!(error.kind(), &ErrorKind::TooManyComments);

    assert!(stack.proceed_next_document().unwrap());
    assert!(matches!(
        stack.next().unwrap().unwrap().0,
        Event::DocumentStart {
            explicit: false,
            ..
        }
    ));
    let (node, span) = stack.next().unwrap().unwrap();
    assert_eq!(node.scalar().unwrap().0, "healthy");
    assert_eq!(span.start.line(), count + 3);
}

#[test]
fn source_failure_during_recovery_releases_the_root() {
    let failure = ErrorKind::Custom("cancelled".into());
    let input = "broken: *missing\nmore: discarded\n"
        .chars()
        .map(Ok)
        .chain(std::iter::once(Err(failure.clone())));
    let mut stack: ParserStack<'_, std::iter::Empty<char>, _> = ParserStack::new();
    stack.push_custom_parser(Parser::new_from_fallible_iter(input), "root".into());
    let error = stack.by_ref().find_map(Result::err).unwrap();
    assert_eq!(error.kind(), &ErrorKind::UnknownAnchor);
    assert_eq!(stack.proceed_next_document().unwrap_err().kind(), &failure);
    assert_eq!(stack.depth(), 0);
    assert!(!stack.proceed_next_document().unwrap());
    assert!(stack.next().is_none());
}

#[test]
fn recovery_in_the_last_document_leaves_one_stream_end() {
    let mut stack: ParserStack<'_> = ParserStack::new();
    let parser = Parser::new_from_str("bad: [");
    stack.push_str_parser_with_source_id(parser, "root".into(), SourceId(1));
    assert!(stack.by_ref().find_map(Result::err).is_some());
    assert!(!stack.proceed_next_document().unwrap());
    assert!(matches!(
        stack.peek().unwrap().unwrap().0,
        Event::StreamEnd { .. }
    ));
    assert!(!stack.proceed_next_document().unwrap());
    let end = stack.next_sourced().unwrap();
    assert_eq!(end.source_id, Some(SourceId(1)));
    assert!(matches!(end.value.unwrap().0, Event::StreamEnd { .. }));
    assert!(stack.next().is_none());
}

#[test]
fn every_constructor_retains_the_root_until_explicit_recovery() {
    let stacks: [ParserStack<'_>; 3] = [
        ParserStack::new(),
        ParserStack::default(),
        ParserStack::with_options(granit_parser::Options::default()),
    ];
    for mut stack in stacks {
        let parser = Parser::new_from_str("bad: [\n---\nhealthy\n");
        stack.push_str_parser_with_source_id(parser, "root".into(), SourceId(1));
        let err = stack.by_ref().find_map(Result::err).unwrap();
        assert_eq!(err.kind(), &ErrorKind::UnclosedFlowCollection { open: '[' });
        assert!(stack.next().is_none());
        assert!(stack.peek().is_none());
        assert_eq!(stack.depth(), 1);
        assert_eq!(stack.current_source_id(), Some(SourceId(1)));
        assert!(stack.proceed_next_document().unwrap());
        assert_healthy_document(&mut stack);
        assert_eq!(stack.depth(), 0);
    }
}
