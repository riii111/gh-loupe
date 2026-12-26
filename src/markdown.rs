#[derive(Clone, Copy, PartialEq, Eq)]
enum TagKind {
    DetailsOpen,
    DetailsClose,
    SummaryOpen,
    SummaryClose,
}

#[derive(Clone, Copy)]
struct Tag {
    kind: TagKind,
    start: usize,
    end: usize,
    expanded: bool,
}

#[derive(Clone, Copy)]
struct DetailsBlock {
    start: usize,
    end: usize,
    expanded: bool,
}

pub fn omit_details(body: &str) -> (String, bool) {
    if !body.contains('<') {
        return (body.to_owned(), false);
    }
    let protected = code_mask(body);
    let tags = tags(body, &protected);
    let blocks = complete_details_blocks(&tags);
    let blocks = blocks
        .iter()
        .copied()
        .filter(|block| {
            !block.expanded
                && !blocks.iter().any(|ancestor| {
                    !ancestor.expanded && ancestor.start < block.start && block.end <= ancestor.end
                })
        })
        .collect::<Vec<_>>();

    if blocks.is_empty() {
        return (body.to_owned(), false);
    }

    let mut result = String::with_capacity(body.len());
    let mut cursor = 0;
    for block in blocks {
        result.push_str(&body[cursor..block.start]);
        if let Some((summary_start, summary_end)) = summary_content(&tags, block) {
            let result_ends_whitespace = result.chars().last().is_some_and(char::is_whitespace);
            if summary_start != summary_end && !result.is_empty() && !result_ends_whitespace {
                result.push('\n');
            }
            result.push_str(&body[summary_start..summary_end]);
        }

        let next_starts_whitespace = body[block.end..]
            .chars()
            .next()
            .is_some_and(char::is_whitespace);
        let result_ends_whitespace = result.chars().last().is_some_and(char::is_whitespace);
        if !body[block.end..].is_empty()
            && !result.is_empty()
            && !next_starts_whitespace
            && !result_ends_whitespace
        {
            result.push('\n');
        }
        cursor = block.end;
    }

    result.push_str(&body[cursor..]);
    (result, true)
}

fn complete_details_blocks(tags: &[Tag]) -> Vec<DetailsBlock> {
    let mut stack: Vec<(Tag, Vec<DetailsBlock>)> = Vec::new();
    let mut blocks = Vec::new();
    for tag in tags {
        match tag.kind {
            TagKind::DetailsOpen => stack.push((*tag, Vec::new())),
            TagKind::DetailsClose => {
                if let Some((open, mut children)) = stack.pop() {
                    let block = DetailsBlock {
                        start: open.start,
                        end: tag.end,
                        expanded: open.expanded,
                    };
                    if let Some((_, parent_children)) = stack.last_mut() {
                        parent_children.push(block);
                        parent_children.append(&mut children);
                    } else {
                        blocks.push(block);
                        blocks.append(&mut children);
                    }
                }
            }
            TagKind::SummaryOpen | TagKind::SummaryClose => {}
        }
    }

    blocks.sort_unstable_by_key(|block| block.start);
    blocks
}

fn summary_content(tags: &[Tag], block: DetailsBlock) -> Option<(usize, usize)> {
    let mut details_depth = 1;
    let mut summary_start = None;
    for tag in tags {
        if tag.start <= block.start || tag.end >= block.end {
            continue;
        }
        match tag.kind {
            TagKind::DetailsOpen => details_depth += 1,
            TagKind::DetailsClose => details_depth -= 1,
            TagKind::SummaryOpen if details_depth == 1 && summary_start.is_none() => {
                summary_start = Some(tag.end);
            }
            TagKind::SummaryClose if details_depth == 1 => {
                if let Some(start) = summary_start {
                    return Some((start, tag.start));
                }
            }
            TagKind::SummaryOpen | TagKind::SummaryClose => {}
        }
    }
    None
}

fn tags(body: &str, protected: &[bool]) -> Vec<Tag> {
    let bytes = body.as_bytes();
    let mut result = Vec::new();
    let mut cursor = 0;

    while cursor < bytes.len() {
        if bytes[cursor] == b'<'
            && !protected[cursor]
            && !is_escaped(bytes, cursor)
            && let Some(tag) = parse_tag(bytes, cursor)
        {
            cursor = tag.end;
            result.push(tag);
            continue;
        }
        cursor += 1;
    }
    result
}

fn parse_tag(bytes: &[u8], start: usize) -> Option<Tag> {
    let (kind, mut cursor) = if bytes.get(start + 1) == Some(&b'/') {
        let (kind, cursor) = tag_name(bytes, start + 2)?;
        (kind.close(), cursor)
    } else {
        let (kind, cursor) = tag_name(bytes, start + 1)?;
        (kind, cursor)
    };

    if !matches!(
        bytes.get(cursor),
        Some(b'>' | b'/' | b' ' | b'\t' | b'\r' | b'\n')
    ) {
        return None;
    }
    if kind.is_close() {
        while matches!(bytes.get(cursor), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            cursor += 1;
        }
        return (bytes.get(cursor) == Some(&b'>')).then_some(Tag {
            kind,
            start,
            end: cursor + 1,
            expanded: false,
        });
    }

    if bytes.get(cursor) == Some(&b'/') {
        return None;
    }

    let attributes_start = cursor;
    let mut quote = None;
    while let Some(byte) = bytes.get(cursor) {
        match (quote, byte) {
            (Some(expected), byte) if *byte == expected => quote = None,
            (None, b'"' | b'\'') => quote = Some(*byte),
            (None, b'<') => return None,
            (None, b'>') => {
                return Some(Tag {
                    kind,
                    start,
                    end: cursor + 1,
                    expanded: kind == TagKind::DetailsOpen
                        && has_open_attribute(bytes, attributes_start, cursor),
                });
            }
            _ => {}
        }
        cursor += 1;
    }
    None
}

fn has_open_attribute(bytes: &[u8], start: usize, end: usize) -> bool {
    let mut cursor = start;
    while cursor < end {
        while cursor < end && is_attribute_whitespace(bytes[cursor]) {
            cursor += 1;
        }
        if cursor >= end || bytes[cursor] == b'/' {
            break;
        }

        let name_start = cursor;
        while cursor < end
            && !is_attribute_whitespace(bytes[cursor])
            && !matches!(bytes[cursor], b'=' | b'/' | b'>')
        {
            cursor += 1;
        }
        let name_end = cursor;
        if bytes[name_start..name_end].eq_ignore_ascii_case(b"open") {
            return true;
        }

        while cursor < end && is_attribute_whitespace(bytes[cursor]) {
            cursor += 1;
        }

        if bytes.get(cursor) != Some(&b'=') {
            continue;
        }
        cursor += 1;
        while cursor < end && is_attribute_whitespace(bytes[cursor]) {
            cursor += 1;
        }
        if let Some(quote @ (b'"' | b'\'')) = bytes.get(cursor).copied() {
            cursor += 1;
            while cursor < end && bytes[cursor] != quote {
                cursor += 1;
            }
            if cursor < end {
                cursor += 1;
            }
        } else {
            while cursor < end && !is_attribute_whitespace(bytes[cursor]) {
                cursor += 1;
            }
        }
    }
    false
}

fn is_attribute_whitespace(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\r' | b'\n')
}

fn tag_name(bytes: &[u8], start: usize) -> Option<(TagKind, usize)> {
    for (name, kind) in [
        (b"details".as_slice(), TagKind::DetailsOpen),
        (b"summary".as_slice(), TagKind::SummaryOpen),
    ] {
        let end = start + name.len();
        if bytes
            .get(start..end)
            .is_some_and(|value| value.eq_ignore_ascii_case(name))
        {
            return Some((kind, end));
        }
    }
    None
}

impl TagKind {
    fn close(self) -> Self {
        match self {
            Self::DetailsOpen => Self::DetailsClose,
            Self::SummaryOpen => Self::SummaryClose,
            Self::DetailsClose | Self::SummaryClose => self,
        }
    }

    fn is_close(self) -> bool {
        matches!(self, Self::DetailsClose | Self::SummaryClose)
    }
}

fn code_mask(body: &str) -> Vec<bool> {
    let bytes = body.as_bytes();
    let mut protected = vec![false; bytes.len()];
    for (event, range) in pulldown_cmark::Parser::new(body).into_offset_iter() {
        if matches!(
            event,
            pulldown_cmark::Event::Code(_)
                | pulldown_cmark::Event::Start(pulldown_cmark::Tag::CodeBlock(_))
                | pulldown_cmark::Event::End(pulldown_cmark::TagEnd::CodeBlock)
        ) {
            mark(&mut protected, range.start, range.end);
        }
    }
    html_comment_mask(bytes, &mut protected);
    protected
}

fn html_comment_mask(bytes: &[u8], protected: &mut [bool]) {
    let mut cursor = 0;
    while cursor + 4 <= bytes.len() {
        if !protected[cursor]
            && bytes[cursor..].starts_with(b"<!--")
            && !is_escaped(bytes, cursor)
            && (cursor..cursor + 4).all(|index| !protected[index])
        {
            let end = bytes[cursor + 4..]
                .windows(3)
                .position(|window| window == b"-->")
                .map_or(bytes.len(), |offset| cursor + 4 + offset + 3);
            mark(protected, cursor, end);
            cursor = end;
        } else {
            cursor += 1;
        }
    }
}

fn is_escaped(bytes: &[u8], position: usize) -> bool {
    let mut backslashes = 0;
    let mut cursor = position;
    while cursor > 0 && bytes[cursor - 1] == b'\\' {
        backslashes += 1;
        cursor -= 1;
    }
    backslashes % 2 == 1
}

fn mark(protected: &mut [bool], start: usize, end: usize) {
    protected[start..end].fill(true);
}

#[cfg(test)]
mod tests {
    use super::omit_details;

    fn assert_omitted(input: &str, expected: &str) {
        assert_eq!(omit_details(input), (expected.to_owned(), true));
    }

    #[test]
    fn keeps_outer_text_and_summary() {
        assert_omitted(
            "before\n<details class=\"evidence\">\n<summary>判断</summary>\nsecret\n</details>\nafter",
            "before\n判断\nafter",
        );
    }

    #[test]
    fn handles_multiple_nested_attribute_case_and_japanese_blocks() {
        assert_omitted(
            "<DETAILS open>\n<SUMMARY>外側</SUMMARY>\nouter\n<details data-x='1'>\n<summary>内側</summary>\ninner\n</details>\n</DETAILS>\n<details>\n<summary>二つ目</summary>\n本文\n</details>",
            "<DETAILS open>\n<SUMMARY>外側</SUMMARY>\nouter\n内側\n</DETAILS>\n二つ目",
        );
    }

    #[test]
    fn preserves_expanded_details_and_treats_open_as_boolean_attribute() {
        for body in [
            "<details open><summary>shown</summary>body</details>",
            "<details OPEN><summary>shown</summary>body</details>",
            "<details open=\"\"><summary>shown</summary>body</details>",
            "<details open=\"false\"><summary>shown</summary>body</details>",
        ] {
            assert_eq!(omit_details(body), (body.to_owned(), false));
        }
    }

    #[test]
    fn only_exact_open_attribute_expands_details() {
        for body in [
            "<details data-open><summary>hidden</summary>body</details>",
            "<details notopen><summary>hidden</summary>body</details>",
            "<details class=\"open\"><summary>hidden</summary>body</details>",
        ] {
            assert_omitted(body, "hidden");
        }
    }

    #[test]
    fn closed_outer_details_still_hides_expanded_inner_details() {
        assert_omitted(
            "<details><summary>outer</summary><details open><summary>inner</summary>shown</details></details>",
            "outer",
        );
    }

    #[test]
    fn leaves_code_and_malformed_details_untouched() {
        let body = "`<details>inline</details>`\n\n```markdown\n<details>fenced</details>\n```\n\n    <details>indented</details>\n\n<details>\n<summary>open</summary>\nnot closed";
        assert_eq!(omit_details(body), (body.to_owned(), false));
        assert_eq!(
            omit_details("```foo`bar\n<details><summary>valid</summary>hidden</details>"),
            ("```foo`bar\nvalid".to_owned(), true)
        );
        let unclosed_outer = "<details><details><summary>inner</summary>hidden</details>";
        assert_eq!(
            omit_details(unclosed_outer),
            (unclosed_outer.to_owned(), false)
        );
    }

    #[test]
    fn leaves_container_fences_and_escaped_tags_literal() {
        assert_eq!(
            omit_details(
                "- ```markdown\n  <details>literal</details>\n  ```\n<details><summary>valid</summary>hidden</details>"
            ),
            (
                "- ```markdown\n  <details>literal</details>\n  ```\nvalid".to_owned(),
                true
            )
        );

        assert_eq!(
            omit_details(
                "\\<details>literal\\</details>\n<details><summary>valid</summary>hidden</details>"
            ),
            ("\\<details>literal\\</details>\nvalid".to_owned(), true)
        );
        assert_eq!(
            omit_details(
                "```markdown\n- ```\n<details>literal</details>\n```\n<details><summary>valid</summary>hidden</details>"
            ),
            (
                "```markdown\n- ```\n<details>literal</details>\n```\nvalid".to_owned(),
                true
            )
        );
    }

    #[test]
    fn leaves_html_comments_literal() {
        assert_eq!(
            omit_details(
                "<!-- <details><summary>literal</summary>hidden</details> -->\n<details><summary>valid</summary>hidden</details>"
            ),
            (
                "<!-- <details><summary>literal</summary>hidden</details> -->\nvalid".to_owned(),
                true
            )
        );

        assert_eq!(
            omit_details("\\<!--\n<details><summary>valid</summary>hidden</details>\n-->"),
            ("\\<!--\nvalid\n-->".to_owned(), true)
        );
    }

    #[test]
    fn respects_ordered_list_content_indent_and_escaped_backticks() {
        assert_eq!(
            omit_details("10. item\n    <details><summary>valid</summary>hidden</details>"),
            ("10. item\n    valid".to_owned(), true)
        );

        assert_eq!(
            omit_details(
                "10. ```markdown\n    literal\n    ```\n<details><summary>valid</summary>hidden</details>"
            ),
            (
                "10. ```markdown\n    literal\n    ```\nvalid".to_owned(),
                true
            )
        );
        assert_eq!(
            omit_details("10. item\n\n    <details><summary>valid</summary>hidden</details>"),
            ("10. item\n\n    valid".to_owned(), true)
        );
        assert_eq!(
            omit_details("- item\n      <details><summary>valid</summary>hidden</details>"),
            ("- item\n      valid".to_owned(), true)
        );

        let body = r"\`
<details>
<summary>valid</summary>
hidden
</details>
\`";

        assert_eq!(
            omit_details(body),
            (
                r"\`
valid
\`"
                .to_owned(),
                true
            )
        );
    }

    #[test]
    fn keeps_block_boundary_when_details_are_inline() {
        assert_omitted(
            "before<details><summary>heading</summary>hidden</details>after",
            "before\nheading\nafter",
        );
        assert_omitted("before<details>hidden</details>after", "before\nafter");
    }

    #[test]
    fn leaves_unmatched_closing_tag_and_removes_valid_block() {
        assert_omitted(
            "</details>\n<details><summary>kept</summary>hidden</details>",
            "</details>\nkept",
        );
    }

    #[test]
    fn keeps_details_text_inside_inline_code_with_longer_backtick_runs() {
        let body = "`` `<details>literal</details>` ``";
        assert_eq!(omit_details(body), (body.to_owned(), false));
    }
}
