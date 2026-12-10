use pm_protocol::domain::ReviewSide;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Context,
    Add,
    Delete,
    Hunk,
}
#[derive(Debug)]
pub struct Row {
    pub kind: Kind,
    pub old: Option<u32>,
    pub new: Option<u32>,
    pub text: String,
}
impl Row {
    pub fn anchor(&self) -> Option<(u32, ReviewSide)> {
        self.new
            .map(|line| (line, ReviewSide::Right))
            .or_else(|| self.old.map(|line| (line, ReviewSide::Left)))
    }
}
#[derive(Default, Debug)]
pub struct Diff {
    pub rows: Vec<Row>,
    pub added: usize,
    pub removed: usize,
    pub binary: bool,
    pub new_file: bool,
    pub deleted_file: bool,
    pub unreadable: Option<String>,
}
fn hunk(line: &str) -> Option<(u32, u32)> {
    let mut parts = line.strip_prefix("@@ -")?.split_whitespace();
    let old = parts.next()?.split(',').next()?.parse().ok()?;
    let new = parts
        .next()?
        .strip_prefix('+')?
        .split(',')
        .next()?
        .parse()
        .ok()?;
    (parts.next()? == "@@").then_some((old, new))
}
pub fn parse(text: &str) -> Diff {
    let mut diff = Diff::default();
    let mut position = None;
    for line in text.lines() {
        if line.starts_with("new file") || line == "--- /dev/null" {
            diff.new_file = true;
        }
        if line.starts_with("deleted file") || line == "+++ /dev/null" {
            diff.deleted_file = true;
        }
        if line.starts_with("diff --git ") {
            position = None;
            continue;
        }
        if let Some(reason) = line.strip_prefix("Unreadable: ") {
            diff.unreadable = Some(reason.into());
            continue;
        }
        if line.starts_with("Binary files ") || line == "GIT binary patch" {
            diff.binary = true;
            continue;
        }
        if let Some((old, new)) = hunk(line) {
            position = Some((old, new));
            diff.rows.push(Row {
                kind: Kind::Hunk,
                old: None,
                new: None,
                text: line.into(),
            });
            continue;
        }
        let Some((old, new)) = position.as_mut() else {
            continue;
        };
        let (kind, left, right) = match line.as_bytes().first() {
            Some(b'+') => {
                diff.added += 1;
                let n = *new;
                *new = new.saturating_add(1);
                (Kind::Add, None, Some(n))
            }
            Some(b'-') => {
                diff.removed += 1;
                let n = *old;
                *old = old.saturating_add(1);
                (Kind::Delete, Some(n), None)
            }
            Some(b' ') => {
                let (a, b) = (*old, *new);
                *old = old.saturating_add(1);
                *new = new.saturating_add(1);
                (Kind::Context, Some(a), Some(b))
            }
            _ => continue,
        };
        diff.rows.push(Row {
            kind,
            old: left,
            new: right,
            text: line[1..].into(),
        });
    }
    diff
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unified_rows_track_each_side_across_hunks_without_counting_metadata() {
        let diff=parse("diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -2,2 +2,3 @@ fn\n same\n-old\n+new\n+日本語\n\\ No newline at end of file\n@@ -20 +21 @@\n-last\n+next\n");
        assert_eq!((diff.added, diff.removed), (3, 2));
        assert_eq!(diff.rows[0].anchor(), None);
        assert_eq!(diff.rows[2].anchor(), Some((3, ReviewSide::Left)));
        assert_eq!(diff.rows[4].anchor(), Some((4, ReviewSide::Right)));
        assert_eq!(
            diff.rows.last().unwrap().anchor(),
            Some((21, ReviewSide::Right))
        );
        assert!(diff.rows.iter().any(|row| row.text == "日本語"));
        assert!(parse("diff --git a/a b/a\nUnreadable: permission denied\n")
            .unreadable
            .is_some());
        assert!(parse("diff --git a/a b/a\nBinary files a/a and b/a differ\n").binary);
        assert!(parse("new file mode 100644\nBinary files /dev/null and b/a differ\n").new_file);
        assert!(
            parse("deleted file mode 100644\nBinary files a/a and /dev/null differ\n").deleted_file
        );
        let deleted =
            parse("diff --git a/picture.png b/picture.png\ndeleted file\nBinary files differ\n");
        assert!(deleted.deleted_file && deleted.binary);
        let added =
            parse("diff --git a/picture.png b/picture.png\nnew file\nBinary files differ\n");
        assert!(added.new_file && added.binary);
    }
}
