use granit_parser::{
    BorrowedInput, BufferedInput, ErrorKind, Event, FallibleBufferedInput, Parser, ParserStack,
};
use std::borrow::Cow;
use std::iter::Empty;

fn collect_scalars<'input, T: BorrowedInput<'input>>(
    root: &'input str,
    streamed: T,
) -> Vec<Cow<'input, str>> {
    let mut stack: ParserStack<'input, Empty<char>, T> = ParserStack::new();
    stack.push_str_parser(Parser::new_from_str(root), "root.yaml".into());
    stack.push_custom_parser(Parser::new(streamed), "streamed.yaml".into());
    stack
        .filter_map(
            |result| match result.expect("stacked input should parse").0 {
                Event::Scalar { value, .. } => Some(value),
                _ => None,
            },
        )
        .collect()
}

fn assert_mixed_ownership(values: &[Cow<'_, str>], root: &str) {
    let [Cow::Owned(streamed), Cow::Borrowed(borrowed)] = values else {
        panic!("expected owned streamed text followed by borrowed root text: {values:?}");
    };
    assert_eq!(streamed, "streamed");
    assert_eq!(*borrowed, root);
    assert_eq!(borrowed.as_ptr(), root.as_ptr());
}

#[test]
fn buffered_input_shares_a_stack_with_nonstatic_borrowed_input() {
    let root = String::from("borrowed");
    let values = {
        // The streamed source can disappear before the resulting events are used.
        let source = String::from("streamed");
        collect_scalars(&root, BufferedInput::new(source.chars()))
    };
    assert_mixed_ownership(&values, &root);
}

#[test]
fn fallible_buffered_input_shares_a_stack_with_nonstatic_borrowed_input() {
    let root = String::from("borrowed");
    let values = {
        let source = String::from("streamed");
        collect_scalars(
            &root,
            FallibleBufferedInput::new(source.chars().map(Ok::<_, ErrorKind>)),
        )
    };
    assert_mixed_ownership(&values, &root);
}

#[test]
fn streamed_short_decimals_share_text_and_preserve_every_spelling() {
    let spellings: Vec<_> = [(1, 10), (2, 100), (3, 1000)]
        .into_iter()
        .flat_map(|(width, limit)| (0..limit).map(move |n| format!("{n:0width$}")))
        .collect();
    let values = {
        let yaml = format!("[{}]", spellings.join(", "));
        Parser::new_from_iter(yaml.chars())
            .filter_map(|result| match result.unwrap().0 {
                Event::Scalar { value, .. } => Some(value),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(values.len(), spellings.len());
    for (value, spelling) in values.iter().zip(&spellings) {
        assert!(matches!(value, Cow::Borrowed(_)));
        assert_eq!(value.as_ref(), spelling);
    }
}

#[test]
fn decimal_prefixes_keep_the_full_scalar_value_and_source_span() {
    let yaml = "- !!str 007\n- 42\n  more\n- [7x, 1:2, -3, +4, 9.0, １２, 1000]";
    let streamed = Parser::new_from_iter(yaml.chars());
    let from_str = Parser::new_from_str(yaml);
    let expected = [
        "007", "42 more", "7x", "1:2", "-3", "+4", "9.0", "１２", "1000",
    ];
    let mut scalars = Vec::new();

    for (a, b) in streamed.zip(from_str) {
        let (event, span) = a.unwrap();
        let (from_source, source_span) = b.unwrap();
        assert_eq!(event, from_source);
        assert_eq!(span.start.index(), source_span.start.index());
        assert_eq!(span.end.index(), source_span.end.index());
        if let Event::Scalar { value, .. } = event {
            if value == "007" {
                let Event::Scalar {
                    value: Cow::Borrowed(slice),
                    ..
                } = from_source
                else {
                    panic!("contiguous text must still borrow the input");
                };
                assert_eq!(slice.as_ptr(), yaml[yaml.find("007").unwrap()..].as_ptr());
                assert!(matches!(value, Cow::Borrowed(_)));
            } else {
                assert!(matches!(value, Cow::Owned(_)));
            }
            scalars.push(value);
        }
    }
    assert_eq!(scalars, expected);
}
