//! Tabular alignment, a pass over the printed text.
//!
//! A rule marks the end of each cell of a row with [`Doc::Cell`], and the rows
//! that line up with each other with [`Doc::Table`]; a [`Doc::Trailing`]
//! comment starts a row's last column. Line breaking has already happened,
//! so this pass only pads: what follows the cells of one column starts at
//! the same place on every row, columns taken left to right. A row may leave
//! out a column, or leave one empty: a cell at the start of a line holds
//! nothing, and has no space after it either. An empty line ends a table and
//! starts another; any other line between two rows, such as a comment, leaves
//! it whole. Unless the table is strict, a column lines up only among
//! consecutive rows that need no more than `max_pad` of padding for it.
//!
//! A verbatim run moves as a block, and an aligned group's later lines stand
//! under something on its first, so when padding moves the first line of
//! either, its later lines move by as much.
//!
//! [`Doc::Cell`]: crate::doc::Doc::Cell
//! [`Doc::Table`]: crate::doc::Doc::Table
//! [`Doc::Trailing`]: crate::doc::Doc::Trailing

/// A column of a table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Column {
    /// The column a rule numbered, left to right.
    At(usize),
    /// A comment at the end of a line, after every other.
    Comment,
}

/// Where the printer wrote the end of a cell.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Cell {
    /// The table the cell is in, unique within one printing.
    pub table: usize,
    /// Whether the table keeps a row that sticks out.
    pub strict: bool,
    /// The column of the table the cell ends.
    pub index: Column,
    /// How many empty lines were printed before the cell.
    pub block: usize,
    /// The line it is on.
    pub line: usize,
    /// Where the padding goes, in bytes.
    pub offset: usize,
    /// The column of text it ends at.
    pub column: usize,
    /// Whether it holds nothing, at the start of its line. What follows it
    /// starts there, with no space after the cell as a cell with something
    /// in it has, so it lines up as if it ended a column further left.
    pub empty: bool,
}

/// A line the printer placed relative to text on an earlier line: a later
/// line of a verbatim run it moved, or of an aligned group.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Continuation {
    /// The line the text it is placed by is on.
    pub line: usize,
    /// Where that text starts, in bytes.
    pub start: usize,
    /// Where this line starts, in bytes.
    pub offset: usize,
    /// The most it moves, however far that text does.
    pub limit: usize,
}

/// `out` with its cells padded to line up. A row is padded cell by cell from
/// the left for as long as none of its lines goes past `width`, not counting
/// a comment at the end of one, so a long comment loses only its own
/// alignment, as [`comments`] says. Rows that cannot take their padding
/// before the comment split their table, as [`table`] says. A
/// cell with nothing after it on its line is left alone, since padding would
/// only give trailing whitespace. `continuations` are in the order of the
/// lines they are placed by.
pub(crate) fn align(
    out: String,
    mut cells: Vec<Cell>,
    continuations: &[Continuation],
    width: usize,
    max_pad: usize,
) -> String {
    // Stable, so each table's rows stay in the order they were printed.
    cells.sort_by_key(|cell| (cell.table, cell.block));
    cells.retain(|cell| !matches!(out.as_bytes().get(cell.offset), Some(b'\n' | b'\r')));
    let mut comments: Vec<usize> = (cells.iter())
        .filter(|cell| cell.index == Column::Comment)
        .map(|cell| cell.offset)
        .collect();
    comments.sort_unstable();

    let mut pads: Vec<(usize, usize)> = Vec::new();
    for run in cells.chunk_by(|a, b| (a.table, a.block) == (b.table, b.block)) {
        let rows: Vec<&[Cell]> = run.chunk_by(|a, b| a.line == b.line).collect();
        let text = Text {
            out: &out,
            continuations,
            comments: &comments,
            width,
            max_pad,
        };
        table(&rows, &text, &mut pads);
    }
    pads.retain(|&(_, pad)| pad > 0);
    if pads.is_empty() {
        return out;
    }

    pads.sort_unstable();
    let mut padded =
        String::with_capacity(out.len() + pads.iter().map(|(_, pad)| pad).sum::<usize>());
    let mut from = 0;
    for (offset, pad) in pads {
        padded.push_str(&out[from..offset]);
        padded.extend(std::iter::repeat_n(' ', pad));
        from = offset;
    }
    padded.push_str(&out[from..]);
    padded
}

/// What the rows of a table are padded within.
struct Text<'a> {
    out: &'a str,
    continuations: &'a [Continuation],
    /// Where each comment at the end of a line starts, in bytes, in order.
    comments: &'a [usize],
    width: usize,
    /// The most padding a cell other than a comment takes, unless its table
    /// is strict.
    max_pad: usize,
}

impl Text<'_> {
    /// The columns from `offset` to the end of its line.
    fn width_at(&self, offset: usize) -> usize {
        let rest = self.out[offset..].split(['\r', '\n']).next().unwrap_or("");
        rest.chars().count()
    }

    /// The columns from `offset` to the end of its line or the comment that
    /// ends it, which may pass the width.
    fn code_width_at(&self, offset: usize) -> usize {
        let line = self.width_at(offset);
        let comment = self.comments[self.comments.partition_point(|&it| it < offset)..].first();
        match comment {
            Some(&comment) => line.min(self.out[offset..comment].chars().count()),
            None => line,
        }
    }

    /// The later lines placed by the line `row` is on.
    fn later(&self, row: &[Cell]) -> &[Continuation] {
        let line = row[0].line;
        let from = self.continuations.partition_point(|it| it.line < line);
        let to = self.continuations.partition_point(|it| it.line <= line);
        &self.continuations[from..to]
    }
}

/// Adds to `pads` what lines `rows` up. A row whose cells before its trailing
/// comment cannot all be padded within the width splits the table: the rows
/// on either side of it line up among themselves, and so do consecutive rows
/// that cannot, so no row is left out of the columns around it.
fn table(rows: &[&[Cell]], text: &Text, pads: &mut Vec<(usize, usize)>) {
    let row_pads = targets(rows, text.max_pad);
    let cells: Vec<usize> = (rows.iter().zip(&row_pads))
        .map(|(row, row_pads)| fitting(row, row_pads, text))
        .collect();
    let whole: Vec<bool> = (rows.iter().zip(&cells))
        .map(|(row, &cells)| cells >= row.iter().filter(|it| it.index != Column::Comment).count())
        .collect();
    if whole.iter().any(|&it| it) && whole.iter().any(|&it| !it) {
        let mut at = 0;
        for group in whole.chunk_by(|a, b| a == b) {
            table(&rows[at..at + group.len()], text, pads);
            at += group.len();
        }
        return;
    }
    let mut row_pads = row_pads;
    let mut cells = cells;
    comments(rows, &mut row_pads, &mut cells, text);
    for ((row, row_pads), cells) in rows.iter().zip(&row_pads).zip(cells) {
        let later = text.later(row);
        pads.extend(later.iter().map(|it| {
            (
                it.offset,
                moved(row, row_pads, cells, it.start).min(it.limit),
            )
        }));
        pads.extend(
            (row.iter().map(|cell| cell.offset))
                .zip(row_pads.iter().copied())
                .take(cells),
        );
    }
}

/// Lines up the trailing comments of `rows`, whose other cells have taken
/// their padding, in runs of consecutive rows: a comment joins the run above
/// it if every comment in the run still fits at the run's column, and starts
/// one otherwise. A comment that does not fit even a space after its code
/// stays there and ends the run, as it would end the table if it counted
/// towards the width: its code may stick out far past the others'.
/// `max_pad` does not apply.
fn comments(rows: &[&[Cell]], row_pads: &mut [Vec<usize>], cells: &mut [usize], text: &Text) {
    let mut runs: Vec<Run> = Vec::new();
    let mut open = false;
    for (row_at, row) in rows.iter().enumerate() {
        let Some(at) = row.iter().position(|cell| cell.index == Column::Comment) else {
            continue;
        };
        let Some(room) = (cells[row_at] == at)
            .then(|| room(row, &row_pads[row_at], at, text))
            .flatten()
        else {
            open = false;
            continue;
        };
        let end = end(row, &row_pads[row_at], at);
        match runs.last_mut() {
            Some(run) if open && end.max(run.column) <= run.limit.min(end + room) => {
                run.comments.push((row_at, at));
                run.column = run.column.max(end);
                run.limit = run.limit.min(end + room);
            }
            _ => runs.push(Run {
                comments: vec![(row_at, at)],
                column: end,
                limit: end + room,
            }),
        }
        open = true;
    }
    for run in runs {
        for (row_at, at) in run.comments {
            row_pads[row_at][at] = run.column - end(rows[row_at], &row_pads[row_at], at);
            cells[row_at] = at + 1;
        }
    }
}

/// Comments that line up together.
struct Run {
    /// The row each is in, and the cell it is.
    comments: Vec<(usize, usize)>,
    /// The column they start at.
    column: usize,
    /// The furthest right all of them fit.
    limit: usize,
}

/// The column the comment that is `row`'s cell `at` starts at, with the
/// cells before it padded.
fn end(row: &[Cell], row_pads: &[usize], at: usize) -> usize {
    row[at].column + row_pads[..at].iter().sum::<usize>()
}

/// How far right the comment that is `row`'s cell `at` can move with every
/// line of it within the width, the cells before it padded, if it fits at
/// all.
fn room(row: &[Cell], row_pads: &[usize], at: usize, text: &Text) -> Option<usize> {
    let first = row[0];
    let line = first.column + text.width_at(first.offset) + row_pads[..at].iter().sum::<usize>();
    // The comment's own later lines are placed by text after its cell.
    let later = (text.later(row).iter())
        .filter(|it| it.start >= row[at].offset)
        .map(|it| text.width_at(it.offset) + moved(row, row_pads, at, it.start).min(it.limit));
    text.width.checked_sub(later.fold(line, usize::max))
}

/// The padding of each cell of each row that lines its columns up, taken
/// left to right. Unless the table is strict, a column lines up in runs of
/// consecutive rows whose cells end within `max_pad` of each other, so that
/// no cell but a comment takes more, and a run that starts in one column
/// starts in every column after it. An empty cell joins the run it is in
/// however far it ends from the others: its padding only indents its line,
/// and without it what follows would stand in the empty cell's column.
fn targets(rows: &[&[Cell]], max_pad: usize) -> Vec<Vec<usize>> {
    let mut indices: Vec<Column> = rows
        .iter()
        .flat_map(|row| row.iter().map(|cell| cell.index))
        .collect();
    indices.sort_unstable();
    indices.dedup();
    let strict = rows.first().is_some_and(|row| row[0].strict);

    // How far each row's text has moved right, and each cell's padding.
    let mut shifts = vec![0; rows.len()];
    // The rows a run starts at in some column, which starts one in every
    // column after it.
    let mut starts = vec![false; rows.len()];
    let mut row_pads: Vec<Vec<usize>> = rows.iter().map(|row| vec![0; row.len()]).collect();
    for index in indices {
        // The rows with a cell in the column, where it is, and where it ends.
        let ends: Vec<(usize, usize, usize)> = (rows.iter().zip(&shifts).enumerate())
            .filter_map(|(row_at, (row, shift))| {
                let at = row.iter().position(|cell| cell.index == index)?;
                // Each end one further right, the space after it, so that an
                // empty cell's needs no column left of the line.
                let space = usize::from(!row[at].empty);
                Some((row_at, at, row[at].column + space + shift))
            })
            .collect();
        let mut from = 0;
        while from < ends.len() {
            // Where the run's cells end, and those of them with something in.
            let mut last = 0;
            let mut held: Option<(usize, usize)> = None;
            let mut to = from;
            while let Some(&(row_at, at, end)) = ends.get(to) {
                let empty = rows[row_at][at].empty;
                let limited = !strict && index != Column::Comment && !empty;
                if to > from && limited {
                    let started = starts[ends[to - 1].0 + 1..=row_at].contains(&true);
                    let far =
                        held.is_some_and(|(first, last)| last.max(end) - first.min(end) > max_pad);
                    if started || far {
                        break;
                    }
                }
                if !empty {
                    held = Some(
                        held.map_or((end, end), |(first, last)| (first.min(end), last.max(end))),
                    );
                }
                last = last.max(end);
                to += 1;
            }
            starts[ends[from].0] |= from > 0;
            // A wholly empty column has no text to line up with. Padding
            // it would turn the deepest row's indentation into every row's.
            if held.is_some() {
                for &(row_at, at, end) in &ends[from..to] {
                    row_pads[row_at][at] = last - end;
                    shifts[row_at] += last - end;
                }
            }
            from = to;
        }
    }
    row_pads
}

/// How many of `row`'s cells, from the left, can take their padding with
/// none of its lines going past the width, its trailing comment left to
/// [`comments`]. A row already too wide takes none. A comment at the end of
/// a line is not measured, since it may pass the width as the printer lets
/// it: a long comment costs only its own alignment.
fn fitting(row: &[Cell], row_pads: &[usize], text: &Text) -> usize {
    let first = row[0];
    let code = (row.iter())
        .position(|cell| cell.index == Column::Comment)
        .unwrap_or(row.len());
    // The comment's own later lines are placed by text after its cell.
    let comment = row.get(code).map_or(usize::MAX, |cell| cell.offset);
    let later = text.later(row);
    let fits = |cells: usize| {
        first.column + text.code_width_at(first.offset) + row_pads[..cells].iter().sum::<usize>()
            <= text.width
            && later.iter().filter(|it| it.start < comment).all(|it| {
                text.code_width_at(it.offset) + moved(row, row_pads, cells, it.start).min(it.limit)
                    <= text.width
            })
    };
    (0..=code).rev().find(|&cells| fits(cells)).unwrap_or(0)
}

/// How far text that starts at `offset` moves when the first `cells` of `row`
/// are padded.
fn moved(row: &[Cell], row_pads: &[usize], cells: usize, offset: usize) -> usize {
    (row.iter().zip(row_pads).take(cells))
        .take_while(|(cell, _)| cell.offset <= offset)
        .map(|(_, pad)| pad)
        .sum()
}
