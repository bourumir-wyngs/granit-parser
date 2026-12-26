# Changelog

## Unreleased

- **Compatibility change for verbatim tags (`!<...>`).** Relative names and
  malformed URIs accepted in 3.1.1 now produce `ErrorKind::InvalidVerbatimTag`.
  In addition to `!<!>` and `!<$:?>` (YAML 1.2.2, example 6.25), this affects
  the following inputs.

  - `!<foo>`, `!<int>` and `!<python/object:mod.Cls>` lack a valid URI scheme.
    For a local name, write `!<!foo>` with a literal `!`. An escaped `!` in
    `!<%21foo>` does not introduce a local tag.
  - `!<java:java.util.Map[]>` and `!<tag:a[0]>` contain raw brackets in the URI
    path. Escape the brackets as in `!<tag:a%5B0%5D>`.

  Bare `!` remains a valid non-specific tag. This validation applies only to
  verbatim tags and leaves `%TAG` directive prefixes unchanged.

## 3.1.1

- Raised the default `Options::max_buffered_comment_events` from 96 to 1024.
  Collection lookahead and document recovery now share one compact comment
  buffer that grows on demand.
- Fixed an explicit entry with an empty key in a flow sequence, such as `[? :]` or
  `[? : value]`, failing with "unexpected EOF while parsing an implicit flow mapping".
  It now reads as a single-pair mapping with an empty key, as the same entry does in a
  flow mapping.
- Buffered character iterators now refill a full lookahead window in place and
  represent end-of-input padding implicitly. This removes the `arraydeque` dependency.
- Streamed plain scalars consisting of one to three ASCII digits now share static
  text and reuse scanner scratch space, including with custom lookahead sizes.
  Scalar values retain their exact spelling, including leading zeros.

## 3.1.0

- Added `ParserStack::proceed_next_document()` to skip a root document or resume
  after a parse error or failed `push_include()`. Recovery discards active includes
  and preserves comments between root documents within the configured buffer
  limit. Input failures remain terminal.
- Fixed `proceed_next_document()` skipping an implicit document after `...` when
  retrying after `TooManyComments` during lookahead. Both `Parser` and `ParserStack`
  discard the overflowing comments on retry and resume at the next document.
- After a root syntax error, iteration still stops, but the stack now retains the
  root parser and its input for recovery. `depth()` stays at 1 and source queries
  still identify the root. Drop the stack to release its resources immediately.

## 3.0.1 (breaking changes)

**Block scalar parsing and packaging**

- Exclude CI workflows and coverage configuration from published crates, and exclude
  these paths plus the CI-only API contract test crate from Socket repository scans.
- Add opt-in `Options::block_scalar_indent_at_least_one` (default `false`). When set, an
  auto-detected block scalar gets at least one column of indentation, as in libyaml: a
  column-0 line after a top-level `|` or `>` ends the scalar and is scanned as the next token.
  YAML 1.2.2 (9.1.3, example 9.3) permits column-0 block scalar content.
- With the indentation floor enabled, a column-0 tab before the first content line is
  diagnosed at the tab, including after leading blank lines. After indented content, a
  tab-prefixed comment or blank line terminates the scalar normally. The scanner emits
  the scalar before reporting an invalid character on the next column-0 line and reports
  a minimum content indentation of one for a root header ending at EOF.

**Source syntax and API migration**

- Add `Event::into_owned()` and `as_borrowed()` to preserve all event metadata while changing
  payload ownership. Generalize buffered streaming inputs to implement `BorrowedInput` for
  any output lifetime, without forwarding adapters.
- Add allocation-free stack depth/source queries and optional caller-supplied `SourceId`s.
  `ParserStack::next_sourced()` retains event and error provenance across parser pops and
  lookahead. Existing iteration and parser-stack APIs remain available.
- Pushing a custom parser with an already-read event preserves pending lookahead and the
  child's next anchor ID. The stack applies its usual nested boundary and comment handling
  to that event.
- Reading a primed child's anchor or alias below the stack's offset at push time returns
  `ErrorKind::AnchorIdCollision`.

- Add `extended_details` (default off) for new block-header metadata and the document-end
  `explicit` flag. Without it, the fields and their
  metadata capture code are absent; decoding, existing spans, and basic styles stay available.
  `BlockScalarSyntax`, the public `Chomping` type, and detail accessors/builders require it.
- Keep basic constructor signatures the same with or without the feature. `literal()`,
  `folded()`, and `document_end()` take no arguments. With details enabled, synthetic block
  styles default to `syntax: None` and document ends to `explicit: false`. Use
  `with_block_syntax` and `with_explicit_end` to set optional metadata; parsed block scalars
  contain `Some(syntax)` when representable. Plain styles default to `implicit: false` in
  every build; `implicit_plain()`, `with_implicit()`, and `is_omitted()` are always available.

- With `extended_details`, expose optional `BlockScalarSyntax` on `ScalarStyle::Literal { syntax }` and
  `ScalarStyle::Folded { syntax }`, addressing the block-header metadata proposal in
  [#42, section 3](https://github.com/bourumir-wyngs/granit-parser/issues/42).
  Retain chomping, the explicit indentation digit, their order, and effective content
  indentation. Compute indicator offsets from these values instead of storing redundant
  positions. Header positions use compact backward character/byte distances from
  the accompanying span, rather than an additional `Marker`. Store both distances and content
  indentation as `u32`; unrepresentable details yield `syntax: None` without changing decoding
  or spans. Preserve the constructor's `usize` indentation parameter with checked conversion.
  Checked range accessors locate
  headers and individual indicators without rescanning; byte ranges are unavailable for
  character-iterator inputs. Existing event spans and decoded scalar values are preserved.
- Convert public `Event` and `TokenType` payloads to named fields. Make every variant of
  `Event`, `TokenType`, and `ScalarStyle` non-exhaustive, including variants currently without
  fields. Use `matches!`, `if let`, or `match` with `{ .. }` so future fields do not break
  consumers. Normal builds omit whole-value comparison/hash/order traits, including for
  `Token` and `BlockScalarSyntax`. Keep constructors for synthetic styles, tokens, and events,
  supporting custom parsers, ownership conversions, and replay. `Event::scalar()` remains an
  accessor; construct a scalar with `Event::new_scalar(value, style, anchor_id, tag)`.
  Unit-only enums such as `Chomping`, `ScalarKind`, and `StructureStyle` remain comparable.
- Add the opt-in `test_equality` feature for `PartialEq`/`Eq` on real output types, enabling
  integration and downstream regression tests without mirrored test enums. Hashing and ordering
  remain unavailable for these types. Output equality ignores optional `extended_details`
  metadata so feature unification cannot change comparisons with synthetic values. Tests of
  source syntax must compare metadata explicitly. Direct block-header equality ignores optional byte coordinates
  and irrelevant indicator order; exhaustive field destructuring requires an explicit equality
  decision whenever new block-header fields are added.
- Add unconditional `ScalarStyle::Plain { implicit }` to distinguish an omitted node from explicitly
  written plain text, retaining the existing decoded representation of empty nodes.
  Replace `style == ScalarStyle::Plain` with `matches!(style, ScalarStyle::Plain { .. })`
  to cover both cases. Tags and anchors do not affect whether scalar content was omitted.
  Add `ScalarKind` and optional style predicates for category checks independent of metadata.
- With `extended_details`, add `Event::DocumentEnd { explicit }` to distinguish a written
  `...` marker from an implicit document end.

## 3.0.0 Retracted

## 2.2.0

**Support user cases**

- Add `Options::bom_inside_document_as_content` (default `false`) to read a byte-order mark
  inside a document as the start of a plain scalar, as libyaml does, instead of reporting
  `ErrorKind::BomInsideDocument`. A BOM in a document prefix is still skipped.
- Accept under-indented quoted scalar continuations in block context by default, matching
  `PyYAML` and `ruamel.yaml`. `strict_indentation: true` still rejects them.
- Accept tabs before quoted scalar continuations by default, matching libyaml, `PyYAML` and
  `ruamel.yaml`. `strict_indentation: true` still rejects them (`ErrorKind::TabInIndentation`).
- Add `Options::block_scalar_eof_without_line_feed` (default `false`) to add no line feed after
  the last line of a block scalar that ends the input without a line break, as libyaml does.
  This also covers whitespace-only final scalars with keep chomping (`|+` and `>+`).
  By default that line still gets one, as the YAML test suite expects (`L24T`).

## 2.1.0

**Performance**

- Avoid temporary allocations when moving post-colon comments, folding quoted-scalar
  newlines, resolving common tag components, and tracking block-scalar line breaks.
- Reuse parser comment buffers when collecting comments and ordering them around empty nodes.
- Batch long literal and folded scalar lines for character and fallible iterator inputs.
- Scan unescaped Unicode quoted-scalar runs in chunks for string input, preserving borrowed
  values, printable-character validation, and character and byte positions.
- Add the defaulted `Input::take_quoted_scalar_chunk` hook, returning consumed text and its
  Unicode character count. Existing custom inputs retain their ASCII chunk behavior without
  implementing the new method.
- Extend CodSpeed coverage with scalar and comment workloads, including Unicode, iterator
  inputs, common tags, multiline quotes, chomping, and comments around empty nodes.

**Support user cases**

- Add `Options::emit_anchor_events` (default `false`) to emit `Event::Anchor(id, name)`
  immediately after the anchored scalar or collection-start event. Its span covers the complete
  `&name` token, and its ID matches the node and resolved aliases without relying on allocation
  order. Anchor events are presentation metadata (`is_node()` is `false`); existing node payloads
  and default event streams are unchanged. Together with alias-token spans and `Span::tag_span()`,
  this exposes original property spellings without separate anchor and tag scans.
  `Event::anchor_id()` also recognizes nonzero IDs on `Event::Anchor`; filter with `is_node()`
  when counting anchored nodes to avoid counting each definition twice.
- Add `Span::tag_span()` for the complete raw explicit-tag token range on parser node events
  (we only had tag start but no end).
- Deprecate `Span::with_tag_start`, retaining it for compatibility. Use `Span::tag_span()` on
  parser-emitted spans to obtain complete tag-token ranges.
- Add `Parser::proceed_next_document()` for explicit document-boundary recovery after a syntax
  error or skipping the remainder of a document. It returns `Result<bool, ScanError>`: `true` when
  another document remains, without guaranteeing its validity, and `false` at clean EOF. Pending
  comments and an unread `StreamEnd` remain available with original source positions. Comment
  lookahead respects the configured buffer limit and can return `TooManyComments`. Abandoned
  collections and document-scoped state are discarded without synthetic closing events. Source
  failures remain terminal; ordinary parsing remains fail-fast unless recovery is requested.
- Clarify in documentation and emphasize in tests that `Parser::new_from_str` supplies byte offsets for every event span.
- Add boolean option `emit_unresolved_aliases` (default `false`). When enabled, unknown anchors
  produce `Event::UnresolvedAlias(name)` with the alias token's span and structural parsing
  continues. Unresolved references remain invalid YAML and are never resolved by later definitions;
  other errors still stop parsing. Consumers enabling this option must handle unresolved aliases
  as nodes. Omitting the option or setting it to `false` preserves the existing `UnknownAnchor`
  error and termination. Add `Event::is_alias()` for recognizing resolved and unresolved aliases.
- Add option `disallow_directives`. Projects like `morphir` disallow all directives and write the
  code around to enforce this. Directives are allowed by default.

**Fixed**

- Track anchor-property presence independently of its numeric ID, including across comments.
  With `set_anchor_offset(0)`, duplicate anchor properties now return a scan error instead of
  panicking when anchor events and comments are enabled, and empty anchored nodes parse correctly.
- Fix a panic when a parser is used again after `Parser::load` or `Parser::try_load` returned a
  scan error. The error could interrupt the transition into an indentless sequence entry, as with
  the input `":\n- !%"`. A later `load` also no longer re-emits `StreamEnd` after an error raised
  at the end of the stream, such as `ExpectedDocumentStart` for a directive-only document.
- MSRV check is restricted to library only (tools are no longer included). 

## 2.0.0 (breaking changes)

- Added the default-enabled `comments` feature. Disabling it compiles out scanner comment capture,
  parser and stack comment state, and the public comment types, variants, and
  `Options::max_buffered_comment_events`, improving parsing performance by about 13%.
  YAML comments are still skipped and validated. Applications using `default-features = false`
  must enable `comments` to access
  `Comment`, `Placement`, comment token/event variants, or `Options::max_buffered_comment_events`.
  `Options::emit_comments` remains available and defaults to `true` with the feature enabled and
  `false` without it. Setting it to `true` has no effect without the feature.
- Made `Span` non-exhaustive so future releases can add source metadata. Construct spans with
  `Span::new`, `Span::empty`, or `Span::default`, use the metadata builders or field assignment,
  and include `..` when destructuring. External struct literals and struct-update syntax are
  no longer supported.
- Split the input whitespace API into the `SkipTabs::{Yes, No}` policy and `WhitespaceResult`
  output. Custom `Input` implementations must return `(usize, Result<WhitespaceResult, ErrorKind>)`
  from `skip_ws_to_eol` and `(usize, WhitespaceResult)` from `skip_ws_to_eol_blanks`.
  Replace `SkipTabs::Result(found_tabs, has_valid_yaml_ws)` with
  `WhitespaceResult::new(found_tabs, has_valid_yaml_ws)`; its result accessors are unchanged.
  Consumed-character counts, comment separation errors, and tab behavior are preserved.
- Added `Options::strict_indentation` (default `false`) to require strict YAML-compliant indentation
  for flow entries, delimiters, and scalar continuations (compliant with case 9C9N). Default behavior
  is compatible with `PyYAML` and `ruamel.yaml`.
- Accept an explicit key indicator `?` as the last character of the input (it was rejected with
  "expected whitespace", while `?` followed by a line break was accepted).
- Accept quoted scalar continuation lines indented one column past the enclosing block
  (`a: "one\n two"`). They were rejected with "invalid indentation in multiline quoted scalar".
- A block scalar ending in an indentation-only line with no line break at the end of input
  (`|\n  a\n  `) no longer gains an extra line break (`"a\n\n"`, now `"a\n"`).
- The `SequenceEnd` span of an indentless sequence (`key:\n- a`) is empty at the next token,
  instead of covering that token (`? ` of the next key).
- Accept tabs as separation after an explicit key indicator `?` in flow collections
  (`{?\ta: b}`) and before block mapping scalar keys (`?\tkey\n: value\n` and
  `? \tkey\n: value\n`), as permitted by YAML 1.2.2. Tabs used as required indentation,
  including before compact block collections (`?\t-` and `?\tkey:`), remain invalid.
- With `strict_indentation` enabled, keep explicit-key tab indentation checks active across anchor
  and tag properties, including intervening comments. A key such as `?\t&a\n\tkey\n: value\n`
  is rejected in strict mode because its content line lacks the required space indentation after
  the anchor. The default relaxed mode preserves its acceptance of this input.
- Preserve the physical end-of-input line and column for stream-end and block-end spans when
  the last line has no line break, instead of moving them to column zero of a nonexistent next line.
- Report the physical source-error position when fallible input fails during a suppressed trailing
  comment without a final line break. Comment emission no longer changes these error coordinates.
- `strict_indentation` also checks the line after an escaped line break (`\` at the end of a
  line) in a double-quoted scalar in block context (`key: "a\` then `b"` at column 0).

## 1.3.0

**API Additions**:

- Added public `Input::fetch_block_scalar_line(&mut self, out: &mut String) -> usize`.
  It appends a complete block-scalar content line, leaves CR/LF/NUL unconsumed, and returns
  the number of Unicode characters consumed. The default reads characters directly;
  `StrInput` overrides it to copy a source slice in bulk.
- Added public `Input::take_quoted_scalar_ascii_chunk(&mut self, single: bool) -> &str`.
  It optionally consumes and returns an ordinary ASCII prefix inside a quoted scalar,
  stopping before whitespace, Unicode, controls, the matching quote, or a double-quoted
  escape. The default returns an empty slice without consuming input; `StrInput` provides
  the optimized implementation.
- Both methods have defaults, so existing custom `Input` implementations need not add
  implementations. Their contracts and examples are documented on the trait.

**Performance**:

- Batch ordinary ASCII runs in quoted scalars for string-backed input, preserving borrowed
  scalar contents and the existing handling of escapes, folding, Unicode, and invalid controls.
- Read block-scalar content lines in bulk for string-backed input and append directly for
  streaming inputs, removing the temporary line buffer while preserving validation and spans.
- Track the oldest possible simple key to avoid repeated scans of nested flow levels,
  preserving lookahead limits, required-key errors, and comment ordering.

**Fixes**:

- Refine #33 (under-indented flow sequence)

## 1.2.1

- Accept under-indented entries in multiline flow collections for compatibility with PyYAML
  and ruamel.yaml, extending the existing relaxation for flow delimiters (#33). Reject
  under-indented implicit keys spanning lines even when preceded by anchors or tags.
- Accept trailing dashes before flow delimiters in plain scalar content, such as `[a -, after]`.
- Recognize separated comments after reserved directives, emit them according to comment options,
  and exclude them from directive parameter and byte limits.
- Forward trailing comments after included documents through `ParserStack` with default options,
  while continuing to reject additional documents in an included source.
- Preserve the non-specific `!` tag when `%TAG !` overrides the primary tag handle; continue
  expanding shorthand tags such as `!foo` with the overridden prefix.
- Allow tabs as separation whitespace after `:` in block and flow mappings, including JSON,
  while retaining tab indentation checks.
- Stop zero-indented root block scalars at `---` document markers, preserving the next document
  and the preceding scalar's content.
- Reject | and > when they appear as the first character of an unquoted scalar inside a flow collection. 
- Do not reject every | or > encountered by scan_plain_scalar. These characters are legal after the 
   first character of a plain scalar ([a|b, a>b] ok, [|, >]) not. This is consistent with serde-yaml, also seems
   correct by YAML specs.
 
## 1.2.0

**Security**:

- Bounded scanner memory retained for directives with configurable directive-byte and
  reserved-parameter limits.
- Added a configurable block-collection nesting limit.

## 1.1.0

**API Additions**:

- Added the non-exhaustive `Options` type and `options!` macro for configuring buffered-comment,
  simple-key-lookahead, and flow-nesting limits through `Parser::with_options` and
  `Scanner::with_options`. Existing constructors use `Options::default()`, whose buffered-comment
  limit is 96 events.
- Added `Options::emit_comments`. Disabling it makes scanners recognize and validate comments
  without capturing their text or emitting comment tokens/events, bypassing comment-event
  buffering. `ParserStack::with_options` propagates this behavior to included sources and filters
  replayed comment events.
- Added `Parser::new_from_str_with_options`, `Parser::new_from_iter_with_options`, and
  `Parser::new_from_fallible_iter_with_options` for configuring common input sources without
  constructing input adapters directly.
- Fuzz testing hardening.

**Fixes**:

- Reduced the cost of validating large plain and block scalar contents by using an ASCII fast path
  while retaining the scanner-level validation backstop required by custom `Input`
  implementations.

## v1.0.0

**Breaking Changes**:

- Made `Scanner` a fallible, fused iterator with
  `Item = Result<Token<'input>, ScanError>`. Scanner failures are now emitted once and cannot be
  mistaken for clean EOF. Use `scanner.next()` for incremental scanning or
  `scanner.collect::<Result<Vec<_>, _>>()` to collect tokens. Removed the public `get_error`,
  `next_token`, `fetch_next_token`, and `fetch_more_tokens` methods; queue management is now an
  implementation detail.
- Removed the internal-only `Event::Nothing` variant.
- Marked `Event`, `TokenType`, and `Placement` as non-exhaustive. Downstream matches must include a
  wildcard arm so new variants can be added in compatible releases.
- Removed the redundant UTF-8-only `TEncoding` payload. `TokenType::StreamStart` is now a unit
  variant; the scanner consumes decoded Rust `char` values regardless of their original encoding.
- Removed the duplicated `Span` from scanner `Comment`. The companion `Token` remains the sole
  source span, and `Comment::new` now accepts only the comment text.
- Made `Comment` and `Token` fields private. Use `Comment::text`, `Comment::placement`, and
  `Comment::into_text`, or `Token::span`, `Token::token_type`, and `Token::into_parts` to inspect
  them; use their `new` constructors to create values.
- Made `Tag` fields private. Use `Tag::handle`, `Tag::suffix`, `Tag::original_handle`, `Tag::parts`,
  and `Tag::original_parts` to inspect them, and use the existing constructors to create tags.
- Changed `ScanError::kind` to return `&ErrorKind` instead of cloning the error category.
- Consolidated the old `ScanError::new` and convenience `ScanError::new_str` constructors into
  `ScanError::new(marker, impl Into<String>)` and removed `new_str`.
- `ScanError` now stores a structured `ErrorKind`, and `ScanError::info` renders and returns an owned
  `String` instead of borrowing a stored message.
- With `std` enabled, retaining arbitrary `std::io::Error` values means `InputIoError` and public
  types containing it no longer guarantee the `UnwindSafe` or `RefUnwindSafe` auto traits.
- Renamed `Parser::get_anchor_offset` and `ReplayParser::get_anchor_offset` to `anchor_offset`.
- Removed the duplicate `ParserStack::resolve` method; use `ParserStack::push_include`. Also removed
  the internal `AnyParser` enum from the public API.
- Made the `parser_stack` module private. Import `ParserStack` and `ReplayParser` directly from the
  crate root.

**API Additions**:

- Re-exported `ParseResult` at the crate root.
- Re-exported `ParserStack` and `ReplayParser` at the crate root.
- Implemented `FusedIterator` for `Parser`, `Scanner`, `ReplayParser`, and `ParserStack`, and made
  `ReplayParser` directly iterable.
- Added `#[must_use]` to parser, scanner, and buffered-input constructors, scanner state accessors,
  and the value-returning `Input` predicate helpers.
- Added `#[track_caller]` to caller-precondition checks so panic locations point to the invalid
  call.

**Features and Fixes**:

- Added `FallibleBufferedInput` and `Parser::new_from_fallible_iter` for
  `Iterator<Item = Result<char, ErrorKind>>` sources. Clean iterator exhaustion remains EOF, while
  an error item now terminates parsing as a `ScanError` without polling the source again. Existing
  `BufferedInput` and `Parser::new_from_iter` APIs remain unchanged.
- Added `ErrorKind::InputIo`, `ErrorKind::InputDecoding`, and
  `ErrorKind::InputByteLimitExceeded` for machine-readable streaming source failures. The provided
  `examples/fallible_reader.rs` defines a documented `CheckedChars` iterator adapter demonstrating
  per-character I/O handling, UTF-8 byte limits, clean EOF, and terminal source errors.
- Added the optional `std` feature and the stable `InputIoError` wrapper. Message-only construction
  remains available under `no_std`; with `std`, construction from `std::io::Error` retains the
  original error through `InputIoError::io_error()` and the standard error source chain.
- Made `debug_prints` enable the new `std` feature explicitly.
- Added the default `Input::take_source_error` hook so existing custom `Input` implementations stay
  source-compatible while fallible inputs can distinguish source failure from EOF.
- Fixed literal NUL being treated as end-of-input and rejected raw DEL and C0/C1 controls other
  than TAB, LF, CR, and NEL in scalars and comments. The valid double-quoted `"\0"` escape remains
  supported.
- Added the public, non-exhaustive `ErrorKind` enum and `ScanError::kind()` for matching errors
  without relying on human-readable text. Variants carry relevant structured details where needed,
  such as the opening and closing characters for mismatched flow collections. `ScanError` now
  stores its marker and `ErrorKind`, while descriptions are rendered by `ErrorKind`'s `Display`
  implementation.
- `ScanError::new(marker, message)` constructs externally supplied errors for parser adapters and
  `ParserStack` include resolvers, copying the message into `ErrorKind::Custom(String)`.
- `ParserStack` errors now retain their nested source names in `ScanError::source_stack()` and
  include that context in human-readable error messages.
- Added the default `error_messages` feature. Disabling default features removes human-readable
  error text: `ErrorKind`'s `Display` implementation and `ScanError::info()` return an empty string,
  while structured error kinds and source markers remain available.


## v0.0.7
- Added `YamlVersion` and changed `Event::DocumentStart` to
  `DocumentStart(bool, Option<YamlVersion>)`, emitting the `%YAML` directive
  version for each document start when present.
- Added `Tag::suffix_in_namespace`, which returns the type name a tag resolves to within
  an arbitrary namespace prefix (matching the resolved `handle ++ suffix` URI across every
  spelling, including `%TAG` mid-name splits). This generalizes `Tag::core_suffix`, which
  now delegates to it.
- Add Tag::suffix_in_namespace: resolved type name within an arbitrary namespace
- Summarizing results of automated fuzzing and static analysis, robustness against malformed (bad intent) 
  YAML input was further hardened.

## v0.0.6
- Added `Tag::core_suffix` and made core-tag helpers match the resolved YAML 1.2.2
  Core Schema tags (`null`, `bool`, `int`, `float`, `map`, `seq`, and `str`)
  instead of checking only the resolved handle.
- Added `Span::indent` hints for non-empty block scalar content while leaving
  whitespace-only block scalar spans unannotated.

## v0.0.5
- Performance improvements on comment parsing
- Added `Span::tag_start` metadata for parser-emitted tagged node events, so diagnostics can point
  at the explicit tag token even when the node span starts on a later line.
- Added `Tag::original_handle`, `Tag::original_parts`, and `Tag::original` so consumers can inspect
  the tag handle as written before `%TAG` directive resolution and reconstruct normalized
  author-facing tag spelling, including verbatim tags (breaking change).

## v0.0.4
  Retracted

## v0.0.3

- Added `Span::slice(&str)` for convenient source extraction from parser-emitted
  spans when byte offsets are available.
- Added small `Tag` inspection helpers (`is_yaml_core_schema_tag`, `is_custom`,
  `parts`) for YAML-core-namespace and non-core-namespace tag consumers.
- Added `Event` inspection helpers (`anchor_id`, `alias_id`, `tag`, `scalar`,
  `is_node`) for ergonomic access to per-event node metadata. `anchor_id`
  returns `Option<usize>` for events that define an anchor; `alias_id` returns
  `Option<usize>` for aliases that reference an anchor; `is_node` returns `true`
  for any event that produces a value in the document tree.
- Added comment events. Comments are emitted as parser
  `Event::Comment(text, placement)` events with normal companion spans, and as
  scanner comment tokens carrying `Placement` metadata. This is an event-stream
  change: consumers building YAML data trees should ignore comment events, while
  formatting/linting tools can use the placement hint and comment span.
- Added `StructureStyle` metadata for sequences and mappings, exposed on
  `Event::SequenceStart(style, anchor_id, tag)` and
  `Event::MappingStart(style, anchor_id, tag)` events.
- Added `ParserStack::push_include` as an include-oriented alias for
  `ParserStack::resolve`.
- Added a custom-tag example showing how to inspect application tags such as
  `!degrees` from the event stream.
- Added an include-stack example demonstrating `!include`-style resolution
  through `ParserStack`.
- Updated the README minimal example to show `Span::slice` alongside byte
  ranges.
- Fixed the span of quoted (single- and double-quoted) scalars to end at the
  closing quote rather than after trailing whitespace and an optional
  end-of-line comment. This makes `Span::slice` return only the scalar source.
- Fixed pedantic Clippy warnings and switched into pedantic mode.

## v0.0.2

**Features**:

- Added `TryEventReceiver`, `TrySpannedEventReceiver`, `TryLoadError`,
  `Parser::try_load`, and `ParserTrait::try_load` for receiver-style parsing
  that can fail fast with an application error. The existing `load` API remains
  unchanged for infallible receivers.

## v0.0.1

Initial `granit-parser` release after splitting the parser into its own
standalone package.

**Breaking Changes**:

- Renamed the package to `granit-parser` and the Rust crate path to
  `granit_parser`.
- Raised MSRV to `1.81.0`.
- Made the library `no_std` by default, with `alloc` enabled internally.
- Changed parser events, scanner tokens, receivers, and parse-result aliases to
  carry an input lifetime.
- Changed scalar, tag, anchor, alias, and tag-directive payloads to use
  `Cow<'input, ...>` so `&str` input can avoid allocations.
- Renamed `TScalarStyle` to `ScalarStyle`.
- Changed `Marker::index()` and error messages to report character positions.
  Byte positions are now optional and available through `Marker::byte_offset()`
  and `Span::byte_range()`.
- Added `Span::indent` for parser-emitted indentation hints.
- `debug_prints` no longer reads environment variables. Debug output is now
  controlled by the feature and a local compile-time toggle in `src/debug.rs`.

**Features**:

- Added `BorrowedInput` and byte-slicing support for inputs that can safely
  borrow from stable source storage.
- Added zero-copy scanning for `StrInput` across plain scalars, quoted scalars,
  anchors, aliases, tags, and tag directives when no decoding is needed.
- Added `Parser::new_from_iter` as the iterator-backed constructor.
- Added `ParserTrait`, `ParserStack`, and `ReplayParser` for stacked parser
  workflows and replayed event streams.
- Added anchor offset management for stacked/replayed parser use cases.
- Added `Tag::is_yaml_core_schema()` and `Display` for `Tag`.
- Exported the input module and scanner/token types needed by downstream tools.

**Fixes**:

- Reject unclosed and misplaced flow brackets with diagnostics pointing at the
  relevant opening or closing marker.
- Reject unclosed quoted scalars with an `unclosed quote` diagnostic.
- Reject comment-interrupted multiline plain scalars instead of silently
  truncating the scalar.
- Handle reserved directives according to YAML rules while still rejecting
  malformed `%YAML` directives.
- Handle JSON-style surrogate pairs in quoted scalars and reject unpaired,
  reversed, or invalid surrogate escapes.
- Fix several flow mapping and flow sequence edge cases, including empty
  implicit keys and nested implicit mappings.
- Fix plain-scalar handling around `---`, `...`, `:`, `-`, tabs, and flow
  indicators.
- Fix block scalar indentation, chomping, kept trailing lines, tabs in scalar
  bodies, and non-ASCII span accounting.
- Fix document marker spans so `---` and `...` are emitted at the marker that
  triggered them.
- Fix spans for empty scalars, null values, mapping keys, non-ASCII input,
  comments, and block scalars.
- Avoid parser hangs and panic paths found by regression and fuzz tests.

**Performance**:

- Added fast ASCII paths for `StrInput`.
- Added chunked plain-scalar scanning and faster comment skipping.
- Switched several small parser/scanner stacks from `Vec` to `smallvec`.

**Build and Package**:

- Made the root crate standalone instead of relying on workspace-inherited
  package metadata.
- Removed unused root dependencies and dev-dependencies, including the old
  high-level YAML loader, `hashlink`, `miette`, `quickcheck`, `rustyline`, and
  `thiserror`.
- Added `smallvec` and disabled default features for `arraydeque`.
- Forbid unsafe code through crate attributes and Cargo lints.
- Renamed root tool binaries to `time_parser` and `run_parser`.

**Tests and CI**:

- Updated tests to use `granit_parser` and the lifetime/Cow-based event API.
- Run parser regression tests against both `StrInput` and `BufferedInput`.
- Replaced the YAML test-suite loader with a local fixture reader so the root
  crate no longer needs a high-level YAML parser as a dev-dependency.
- Added regression coverage for flow brackets, comments, document markers,
  block scalars, indentation hints, tabs, plain scalar indicators, surrogate
  escapes, non-ASCII positions, parser stacks, and fuzz-discovered inputs.
- Added a README example regression test.
- Added CI coverage for clippy, formatting, host library tests without default
  features, and `wasm32v1-none` `no_std` library checks.

**Documentation and Tools**:

- Rewrote crate docs and README examples for `granit-parser`.
- Added README coverage for repository tools.
- Added the standalone `tools/walk` helper crate for navigating parsed YAML
  spans.

## v0.0.6

**Fixes**:
- Fix emitting of tags with empty handles. `!tag` no longer emits as `!!tag`.

## v0.0.5

**Breaking Changes**:

- Emit `Cow<'input, Tag>` instead of `Tag` to avoid copies.

**Fixes**:

- 8ef76dcc: Fix `Marker`s for `null` and empty values.
- Fix `Span`s for collections to correctly mark the end of the collection.

**Changes**

- Exclude `yaml-test-suite` from the Cargo package.
- Bump `libtest-mimic` to `0.8.1`.

## v0.0.4

**Breaking Changes**:

- Allow events to borrow from the input.
- Rename `TScalarStyle` to `ScalarStyle`.

## v0.0.3

**Breaking Changes**:

- 926fdfb: Events now use spans rather than markers, allowing for tracking both
  the beginning and the end of scalars.
- 6c57b5b: Add a boolean to `DocumentStart` to know whether the start was
  explicit (`---`) or implicit.

**Features**:

- Add an `Input` interface to prepare the ground to future input-specific.
  optimizations (such as returning `Cow`'d strings when possible). This also
  potentially allows for user-defined optimizations.
- Add `Parser::new_from_iter` to load from an iterator. This automatically
  wraps using `BufferedInput`, which implements the new `Input` trait the
  `Parser` needs.

**Fixes**:

- 750c992: Add support for nested implicit flow mappings.
- 11cffc6: Fix error with deeply indented block scalars.
- d3b9641: Fix assertion that could erroneously trigger with multibyte
  characters.
- 95fe3fe: Fix parse errors when `---` appeared in the middle of plain scalars.
- 3358629: Fix infinite loop with `...` in plain scalars in flow contexts.
- Fix panics on other various erroneous inputs found while fuzzing.

**Internal changes**:

- Run all tests with both `Input` backends
- #15: Add fuzzing

## v0.0.2

This release does not provide much but is needed for the `saphyr` library to
depend on the new features.

**Breaking Changes**:

**Features**:
- Add `Marker::default()`
- Rework string handling in `ScanError`

**Fixes**:
- [yaml-rust2 #21](https://github.com/Ethiraric/yaml-rust2/issues/21#issuecomment-2053513507)
  Fix parser failing when a comment immediately follows a tag.

**Internal changes**:
- Various readability improvements and code cleanups
