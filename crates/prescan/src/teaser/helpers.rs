pub fn count_word_occurrences(haystack: &str, needle: &str) -> usize {
    let bytes = haystack.as_bytes();
    let mut count = 0usize;
    let mut pos = 0usize;
    while let Some(found) = haystack[pos..].find(needle) {
        let start = pos + found;
        let end = start + needle.len();
        let left_ok = start == 0 || !is_ident_byte(bytes[start - 1]);
        let right_ok = end == bytes.len() || !is_ident_byte(bytes[end]);
        if left_ok && right_ok {
            count += 1;
            if count > 1 {
                return count;
            }
        }
        pos = end;
    }
    count
}

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

pub fn find_block_end(lines: &[&str], start: usize) -> usize {
    let mut depth = 0i32;
    let mut saw_brace = false;
    let max_end = (start + 14).min(lines.len().saturating_sub(1));
    for (idx, line) in lines.iter().enumerate().take(max_end + 1).skip(start) {
        for ch in line.chars() {
            if ch == '{' {
                depth += 1;
                saw_brace = true;
            } else if ch == '}' {
                depth -= 1;
            }
        }
        if saw_brace && depth <= 0 {
            return idx;
        }
    }
    max_end
}

pub fn slice_lines(lines: &[&str], start: usize, end: usize) -> String {
    lines[start..=end.min(lines.len().saturating_sub(1))].join("\n")
}

pub fn make_deletion_diff(path: &str, lines: &[&str], start: usize, end: usize) -> String {
    let clamped_end = end.min(lines.len().saturating_sub(1));
    let count = clamped_end - start + 1;
    let mut diff = format!(
        "--- a/{path}\n+++ b/{path}\n@@ -{},{} +{},0 @@\n",
        start + 1,
        count,
        start + 1
    );
    for line in &lines[start..=clamped_end] {
        diff.push('-');
        diff.push_str(line);
        diff.push('\n');
    }
    diff
}
