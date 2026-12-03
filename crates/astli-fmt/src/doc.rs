//! The document IR, and the printer that decides where its lines break.
//!
//! A rule describes a construct as a [`Doc`]: text, the places a line may
//! break, and groups whose lines break together. The printer puts a group on
//! one line if all of it fits in the width, and breaks every line of it
//! otherwise. This is Wadler's "prettier printer", as Prettier uses it.
//!
//! Separation is requested rather than written. A space or a line break waits
//! for the next text, so two requests merge into the larger one, and nothing is
//! ever written at the end of a line: no trailing whitespace, and no indent on
//! an empty line.
//!
//! A [`Doc::Fill`] packs its parts instead, breaking only where the next one
//! would not fit.
//!
//! Alignment comes after: the printer notes where each [`Doc::Cell`] ended
//! up, and [`align`] pads the text it wrote.

use std::rc::Rc;

use crate::align::{Cell, Column, Continuation, align};
use crate::verbatim::columns;

/// A document to lay out.
#[derive(Debug, Clone)]
pub(crate) enum Doc {
    /// Text on one line.
    Text(String),
    /// At least one space, unless a line breaks here. Text that ends in one,
    /// an escaped identifier with the space that ends it, needs no other.
    Space,
    /// A space if the enclosing group is flat, a line break if it is broken.
    Line,
    /// Nothing if the enclosing group is flat, a line break if it is broken.
    SoftLine,
    /// A line break, which no enclosing group can be flat around.
    HardLine,
    /// A line break with one empty line after it. Two never make two empty
    /// lines: they merge like any other separation.
    BlankLine,
    /// Flat if all of it fits on the line, broken if not.
    Group(Box<Doc>),
    /// Flat however far it runs: only a line break no group can be flat
    /// around breaks inside it.
    Flat(Box<Doc>),
    /// Lines broken inside start one level further in.
    Indent(Box<Doc>),
    /// Lines broken inside start at column 0, however far in the rest is.
    Margin(Box<Doc>),
    /// Lines broken inside start at the column its first text does, under
    /// it.
    Align(Box<Doc>),
    /// The first, unless a line of it would pass the width or be aligned
    /// past half of it; then the second.
    /// The two are the same when flat.
    Prefer(Box<Doc>, Box<Doc>),
    /// Parts and the separators between them, alternating, each separator a
    /// line break only if the part after it does not fit on the line.
    /// Shared, since a [`Doc::Prefer`] holds the same parts in both of its
    /// layouts, and a copy for each would double with every level of nesting.
    Fill(Rc<[Doc]>),
    /// Rows whose cells line up, a row being the cells on one line. A strict
    /// table keeps a row that sticks out far past the others in its columns.
    Table(Box<Doc>, bool),
    /// The end of a cell in the given column of the innermost enclosing
    /// table. Outside one, it is nothing.
    Cell(usize),
    /// A comment that ends its line, which no group measures: it may pass
    /// the width, since breaking the code before it would not shorten it.
    /// It starts the last column of the innermost enclosing table.
    Trailing(Box<Doc>),
    /// A heading on a line of its own. What follows starts one level deeper.
    StartRegion(String),
    /// The end of one or more regions.
    EndRegions(usize),
    Concat(Vec<Doc>),
    Verbatim(Verbatim),
}

impl Doc {
    pub(crate) fn text(text: impl Into<String>) -> Doc {
        Doc::Text(text.into())
    }

    pub(crate) fn group(doc: Doc) -> Doc {
        Doc::Group(Box::new(doc))
    }

    pub(crate) fn flat(doc: Doc) -> Doc {
        Doc::Flat(Box::new(doc))
    }

    pub(crate) fn indent(doc: Doc) -> Doc {
        Doc::Indent(Box::new(doc))
    }

    pub(crate) fn margin(doc: Doc) -> Doc {
        Doc::Margin(Box::new(doc))
    }

    pub(crate) fn align(doc: Doc) -> Doc {
        Doc::Align(Box::new(doc))
    }

    pub(crate) fn prefer(first: Doc, otherwise: Doc) -> Doc {
        Doc::Prefer(Box::new(first), Box::new(otherwise))
    }

    pub(crate) fn table(doc: Doc) -> Doc {
        Doc::Table(Box::new(doc), false)
    }

    pub(crate) fn strict_table(doc: Doc) -> Doc {
        Doc::Table(Box::new(doc), true)
    }

    pub(crate) fn concat(docs: impl IntoIterator<Item = Doc>) -> Doc {
        Doc::Concat(docs.into_iter().collect())
    }

    /// Nothing at all.
    pub(crate) fn nil() -> Doc {
        Doc::Concat(Vec::new())
    }

    /// The text of one token, which may run over lines: a block comment, or a
    /// string continued with `\`. Its later lines are inside the token, so they
    /// are written as they were.
    pub(crate) fn token(text: &str) -> Doc {
        match text.split_once('\n') {
            None => Doc::text(text),
            Some((first, rest)) => Doc::Verbatim(Verbatim {
                // Only moved lines read them, and none is.
                column: 0,
                indent: 0,
                first: first.to_owned(),
                rest: rest
                    .split('\n')
                    .map(|line| VerbatimLine::Kept(line.to_owned()))
                    .collect(),
                continued: Vec::new(),
            }),
        }
    }
}

/// Text no rule laid out, kept as written but moved as a block. A later line
/// that starts left of the first hangs off the indentation of the line the
/// first is on, so every later line shifts by as much as that indentation
/// did, unless that puts the leftmost right of the first line's start;
/// otherwise each is aligned under something on the first line, and shifts
/// by as much as the first line's start.
#[derive(Debug, Clone)]
pub(crate) struct Verbatim {
    /// The column the first line started at in the input.
    pub column: u32,
    /// The indentation of the line the first line is on, in the input.
    pub indent: u32,
    /// The first line, from where it started.
    pub first: String,
    pub rest: Vec<VerbatimLine>,
    /// The lines, 0 being the first, that end in a `` `define ``'s `\\` for
    /// the printer to line up. The space before it is left out.
    pub continued: Vec<usize>,
}

impl Verbatim {
    pub(crate) fn leftmost_moved_line(&self) -> Option<u32> {
        self.rest
            .iter()
            .filter_map(|line| match line {
                VerbatimLine::Moved { indent, text } if !text.is_empty() => Some(*indent),
                _ => None,
            })
            .min()
    }
}

#[derive(Debug, Clone)]
pub(crate) enum VerbatimLine {
    /// A line whose text starts at column `indent` in the input, `text` being
    /// what follows its leading whitespace.
    Moved { indent: u32, text: String },
    /// A line that starts inside a token or a `` `define ``, where leading
    /// whitespace is content. Written exactly as it was.
    Kept(String),
}

/// What the printer is told: the knobs D7 in `docs/plan.md` allows.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Layout {
    pub width: usize,
    pub indent: usize,
    pub max_pad: usize,
    /// What ends a line the printer breaks. A line break inside a token is
    /// the token's own, and written as it was.
    pub newline: &'static str,
}

/// Lays `doc` out, ending in exactly one newline unless it is empty.
pub(crate) fn print(doc: &Doc, layout: Layout) -> String {
    let mut printer = Printer::new(layout, 0);
    let command = Command {
        indent: 0,
        region_base: Some(0),
        anchor: None,
        mode: Mode::Break,
        table: None,
        doc: Work::Doc(doc),
    };
    printer.run(vec![command], 0);
    debug_assert_eq!(printer.region_indent, 0);
    if !printer.out.is_empty() {
        printer.out.push_str(layout.newline);
    }
    // Stable, so the lines placed by one line stay in order.
    printer.continuations.sort_by_key(|it| it.line);
    align(
        printer.out,
        printer.cells,
        &printer.continuations,
        layout.width,
        layout.max_pad,
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Flat,
    Break,
}

/// The separation requested since the last text.
#[derive(Debug, Clone, Copy)]
enum Gap {
    None,
    Space,
    /// `count` newlines, then `indent` columns, as the latest request asked.
    Lines {
        count: usize,
        indent: usize,
        anchor: Option<Anchor>,
    },
}

/// The text an aligned line is placed under: the line it is on, and where it
/// starts in bytes. Padding that moves it moves the aligned line too.
#[derive(Debug, Clone, Copy)]
struct Anchor {
    line: usize,
    start: usize,
}

/// A document still to print, and what it inherits from around it.
#[derive(Clone, Copy)]
struct Command<'a> {
    indent: usize,
    /// The region indentation already included in `indent`. At the margin,
    /// region indentation does not apply.
    region_base: Option<usize>,
    /// What the lines it breaks are aligned under, if anything.
    anchor: Option<Anchor>,
    mode: Mode,
    /// The innermost table it is in, and whether that is strict.
    table: Option<(usize, bool)>,
    doc: Work<'a>,
}

/// What a command prints.
#[derive(Clone, Copy)]
enum Work<'a> {
    Doc(&'a Doc),
    /// The parts of a [`Doc::Fill`] still to print, from a part on.
    Fill(&'a [Doc]),
}

impl<'a> Command<'a> {
    fn line_indent(self, region_indent: usize) -> usize {
        match self.region_base {
            Some(base) => self
                .indent
                .saturating_add(region_indent)
                .saturating_sub(base),
            None => self.indent,
        }
    }

    /// `doc`, inheriting what this command does.
    fn inner(self, doc: &'a Doc) -> Command<'a> {
        Command {
            doc: Work::Doc(doc),
            ..self
        }
    }
}

struct Printer {
    layout: Layout,
    out: String,
    column: usize,
    gap: Gap,
    /// The line being written, counting from 0.
    line: usize,
    /// The indentation of the line being written.
    indent: usize,
    /// The extra indentation inside all open comment regions.
    region_indent: usize,
    /// The empty lines that have split alignment tables so far.
    block: usize,
    /// The tables entered so far.
    tables: usize,
    /// What the line being written is aligned under, if anything.
    anchor: Option<Anchor>,
    /// Whether any text so far ended past the width, or any line was aligned
    /// to start past half of it.
    cramped: bool,
    cells: Vec<Cell>,
    /// The cells that end at the start of the line not yet written, each
    /// with nothing in it.
    leading: Vec<(usize, bool, Column)>,
    continuations: Vec<Continuation>,
    /// Whether this is a trial printing, which runs no trials of its own.
    trial: bool,
}

impl Printer {
    /// A printer with nothing written, whose first text starts at `column`.
    fn new(layout: Layout, column: usize) -> Printer {
        Printer {
            layout,
            out: String::new(),
            column,
            gap: Gap::None,
            line: 0,
            indent: 0,
            region_indent: 0,
            block: 0,
            tables: 0,
            anchor: None,
            cramped: false,
            cells: Vec::new(),
            leading: Vec::new(),
            continuations: Vec::new(),
            trial: false,
        }
    }

    /// Prints the commands on `stack` until only `until` of them are left.
    fn run(&mut self, mut stack: Vec<Command>, until: usize) {
        while stack.len() > until {
            let Some(command) = stack.pop() else {
                break;
            };
            let Command {
                indent,
                anchor,
                mode,
                ..
            } = command;
            let doc = match command.doc {
                Work::Doc(doc) => doc,
                Work::Fill(parts) => {
                    self.fill(command, parts, &mut stack);
                    continue;
                }
            };
            match doc {
                Doc::Text(text) => self.text(text),
                Doc::Space => self.space(),
                Doc::Line if mode == Mode::Flat => self.space(),
                Doc::SoftLine if mode == Mode::Flat => {}
                Doc::Line | Doc::SoftLine | Doc::HardLine => {
                    self.lines(1, command.line_indent(self.region_indent), anchor)
                }
                Doc::BlankLine => self.lines(2, command.line_indent(self.region_indent), anchor),
                Doc::Group(group) => {
                    let flat = mode == Mode::Flat || self.fits(std::slice::from_ref(group), &stack);
                    let mode = if flat { Mode::Flat } else { Mode::Break };
                    stack.push(Command {
                        mode,
                        ..command.inner(group)
                    });
                }
                Doc::Flat(doc) => stack.push(Command {
                    mode: Mode::Flat,
                    ..command.inner(doc)
                }),
                Doc::Indent(doc) => stack.push(Command {
                    indent: indent + self.layout.indent,
                    ..command.inner(doc)
                }),
                Doc::Margin(doc) => stack.push(Command {
                    indent: 0,
                    region_base: None,
                    anchor: None,
                    ..command.inner(doc)
                }),
                Doc::Align(doc) => {
                    // A group after an empty cell is placed by the start of
                    // its line, which padding the cell moves.
                    if !self.leading.is_empty() {
                        self.flush();
                    }
                    let (indent, anchor) = self.alignment();
                    stack.push(Command {
                        indent,
                        region_base: command.region_base.map(|_| self.region_indent),
                        anchor,
                        ..command.inner(doc)
                    });
                }
                Doc::Fill(parts) => self.fill(command, parts, &mut stack),
                Doc::Prefer(first, otherwise) => {
                    let first = command.inner(first);
                    let doc = match mode == Mode::Flat || self.fits_printed(first, &stack) {
                        true => first,
                        false => command.inner(otherwise),
                    };
                    stack.push(doc);
                }
                Doc::Table(doc, strict) => {
                    self.tables += 1;
                    stack.push(Command {
                        table: Some((self.tables, *strict)),
                        ..command.inner(doc)
                    });
                }
                Doc::Cell(index) => self.cell(command.table, Column::At(*index)),
                Doc::Trailing(doc) => {
                    self.cell(command.table, Column::Comment);
                    // What it passes the width by does not cramp a trial.
                    let cramped = self.cramped;
                    self.run(vec![command.inner(doc)], 0);
                    self.cramped = cramped;
                }
                Doc::StartRegion(text) => {
                    self.lines(1, command.line_indent(self.region_indent), anchor);
                    self.text(text);
                    self.region_indent += self.layout.indent;
                    self.lines(1, command.line_indent(self.region_indent), anchor);
                }
                Doc::EndRegions(count) => {
                    self.region_indent -= count * self.layout.indent;
                    self.lines(1, command.line_indent(self.region_indent), command.anchor);
                }
                Doc::Concat(docs) => stack.extend(docs.iter().rev().map(|doc| command.inner(doc))),
                Doc::Verbatim(verbatim) => self.verbatim(verbatim),
            }
        }
    }

    /// Queues the first of a fill's `parts`, flat if it fits, and the
    /// separator after it, broken unless the part after that fits on the line
    /// too; then the rest of the fill, to be decided when it is reached.
    fn fill<'a>(&self, command: Command<'a>, parts: &'a [Doc], stack: &mut Vec<Command<'a>>) {
        let queue = |mode, doc| Command {
            mode,
            ..command.inner(doc)
        };
        if command.mode == Mode::Flat {
            stack.extend(parts.iter().rev().map(|doc| queue(Mode::Flat, doc)));
            return;
        }
        let mode = |flat| if flat { Mode::Flat } else { Mode::Break };
        // Only the last part has what follows the fill after it on its line.
        let after = |last: bool| if last { &stack[..] } else { &[] };
        match parts {
            [] => {}
            [part] => {
                let flat = self.fits(&parts[..1], after(true));
                stack.push(queue(mode(flat), part));
            }
            [part, separator, rest @ ..] => {
                let flat = self.fits(&parts[..1], after(false));
                let both = match rest {
                    [] => flat,
                    [_, more @ ..] => self.starts(&parts[..3], after(more.is_empty())),
                };
                if !rest.is_empty() {
                    stack.push(Command {
                        doc: Work::Fill(rest),
                        ..command
                    });
                }
                stack.push(queue(mode(both), separator));
                stack.push(queue(mode(flat), part));
            }
        }
    }

    /// Where lines broken in an aligned group start: the column the next text
    /// does. Padding moves them with that text, or, if its line is aligned
    /// itself, with what that line is aligned under.
    fn alignment(&self) -> (usize, Option<Anchor>) {
        match self.gap {
            Gap::Lines { indent, anchor, .. } => (indent, anchor),
            Gap::None | Gap::Space => {
                let space = usize::from(self.writes_space());
                let anchor = self.anchor.unwrap_or(Anchor {
                    line: self.line,
                    start: self.out.len() + space,
                });
                (self.column + space, Some(anchor))
            }
        }
    }

    /// Whether `command`, printed from here as it would be, keeps every line
    /// within the width, along with whatever follows it on its last line,
    /// and aligns none past half the width, where what is under the first
    /// line is squeezed into a narrow column.
    ///
    /// Inside a trial it is taken not to, so that a nested [`Doc::Prefer`]
    /// takes its second layout untried: a trial printing the trials inside
    /// it would double the work with every level of nesting.
    fn fits_printed(&self, command: Command, rest: &[Command]) -> bool {
        if self.trial {
            return false;
        }
        let column = match self.gap {
            Gap::Lines { indent, .. } => indent,
            Gap::None | Gap::Space => self.column + usize::from(self.writes_space()),
        };
        let mut trial = Printer::new(self.layout, column);
        trial.indent = self.indent;
        trial.region_indent = self.region_indent;
        trial.trial = true;
        // What follows is below it, for its groups to measure against, but
        // is not printed.
        let mut stack = rest.to_vec();
        stack.push(command);
        trial.run(stack, rest.len());
        !trial.cramped && trial.fits(&[], rest)
    }

    /// Whether a space requested now would be written: not at the start of
    /// the output, and not after text that ends in one.
    fn writes_space(&self) -> bool {
        matches!(self.gap, Gap::Space) && !self.out.is_empty() && !self.out.ends_with(' ')
    }

    /// Whether `docs`, flat, fit in what is left of the line, along with
    /// whatever follows them up to the next line break.
    fn fits(&self, docs: &[Doc], rest: &[Command]) -> bool {
        self.measure(docs, rest, false)
    }

    /// Like [`Printer::fits`], except that what is never flat, text of
    /// several lines or a line break no group can be flat around, only needs
    /// what comes before its first break to fit: whether a fill's next part
    /// can start on this line.
    fn starts(&self, docs: &[Doc], rest: &[Command]) -> bool {
        self.measure(docs, rest, true)
    }

    fn measure(&self, docs: &[Doc], rest: &[Command], first_line: bool) -> bool {
        // The separation still to come merges as the printer would merge it.
        let mut gap = self.gap;
        let start = match gap {
            Gap::Lines { indent, .. } => indent,
            Gap::None | Gap::Space => self.column,
        };
        let mut left = self.layout.width as isize - start as isize;
        let mut todo: Vec<(Mode, &Doc)> = docs.iter().rev().map(|doc| (Mode::Flat, doc)).collect();
        let mut rest = rest.iter().rev();
        loop {
            let Some((mode, doc)) = todo.pop() else {
                let Some(command) = rest.next() else {
                    return true;
                };
                match command.doc {
                    Work::Doc(doc) => todo.push((command.mode, doc)),
                    Work::Fill(parts) => {
                        todo.extend(parts.iter().rev().map(|doc| (command.mode, doc)))
                    }
                }
                continue;
            };
            let text = match doc {
                Doc::Text(text) => text,
                Doc::Line | Doc::SoftLine if mode == Mode::Break => return true,
                Doc::Space | Doc::Line => {
                    if let Gap::None = gap {
                        gap = Gap::Space;
                    }
                    continue;
                }
                Doc::SoftLine | Doc::Cell(_) | Doc::Trailing(_) => continue,
                Doc::HardLine | Doc::BlankLine | Doc::StartRegion(_) | Doc::EndRegions(_) => {
                    return mode == Mode::Break || first_line;
                }
                Doc::Group(inner)
                | Doc::Prefer(inner, _)
                | Doc::Indent(inner)
                | Doc::Margin(inner)
                | Doc::Align(inner)
                | Doc::Table(inner, _) => {
                    todo.push((mode, inner));
                    continue;
                }
                Doc::Flat(inner) => {
                    todo.push((Mode::Flat, inner));
                    continue;
                }
                Doc::Concat(docs) => {
                    todo.extend(docs.iter().rev().map(|doc| (mode, doc)));
                    continue;
                }
                Doc::Fill(docs) => {
                    todo.extend(docs.iter().rev().map(|doc| (mode, doc)));
                    continue;
                }
                Doc::Verbatim(verbatim) if !verbatim.rest.is_empty() => {
                    left -= width(&verbatim.first) as isize + spaced(gap);
                    return left >= 0 && (mode == Mode::Break || first_line);
                }
                Doc::Verbatim(verbatim) => &verbatim.first,
            };
            if !text.is_empty() {
                left -= width(text) as isize + spaced(gap);
                gap = Gap::None;
            }
            if left < 0 {
                return false;
            }
        }
    }

    /// Notes where a cell of `table` ends: after the last text, and before
    /// any separation still pending. A cell at the start of a line is empty,
    /// and ends after the indentation once that is written.
    fn cell(&mut self, table: Option<(usize, bool)>, index: Column) {
        let Some((table, strict)) = table else {
            return;
        };
        if let Gap::Lines { .. } = self.gap {
            self.leading.push((table, strict, index));
            return;
        }
        // The space that ends an escaped identifier separates it from what
        // follows, so the padding goes before it.
        let space = usize::from(self.out.ends_with(' '));
        self.cells.push(Cell {
            table,
            strict,
            index,
            block: self.block,
            line: self.line,
            offset: self.out.len() - space,
            column: self.column - space,
            empty: false,
        });
    }

    /// The start of the line being written, if it starts with an empty cell,
    /// whose padding moves the whole line.
    fn empty_start(&self) -> Option<Anchor> {
        (self.cells.iter().rev())
            .take_while(|cell| cell.line == self.line)
            .find(|cell| cell.empty)
            .map(|cell| Anchor {
                line: cell.line,
                start: cell.offset,
            })
    }

    fn space(&mut self) {
        if let Gap::None = self.gap {
            self.gap = Gap::Space;
        }
    }

    fn lines(&mut self, count: usize, indent: usize, anchor: Option<Anchor>) {
        let count = match self.gap {
            Gap::Lines { count: before, .. } => before.max(count),
            Gap::None | Gap::Space => count,
        };
        self.gap = Gap::Lines {
            count,
            indent,
            anchor,
        };
    }

    fn text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        self.flush();
        self.out.push_str(text);
        self.column += width(text);
        self.cramped |= self.column > self.layout.width;
    }

    /// Writes the requested separation. None goes before the first text.
    fn flush(&mut self) {
        let space = self.writes_space();
        match std::mem::replace(&mut self.gap, Gap::None) {
            Gap::None => {}
            Gap::Space if !space => {}
            Gap::Space => {
                self.out.push(' ');
                self.column += 1;
            }
            Gap::Lines {
                count,
                indent,
                anchor,
            } => {
                if !self.out.is_empty() {
                    for _ in 0..count {
                        self.out.push_str(self.layout.newline);
                    }
                    self.line += count;
                    self.block += usize::from(count > 1);
                    if let Some(anchor) = anchor {
                        self.continuations.push(Continuation {
                            line: anchor.line,
                            start: anchor.start,
                            offset: self.out.len(),
                            limit: usize::MAX,
                        });
                    }
                }
                self.anchor = anchor;
                self.cramped |= anchor.is_some() && indent > self.layout.width / 2;
                self.out.extend(std::iter::repeat_n(' ', indent));
                self.column = indent;
                self.indent = indent;
                for (table, strict, index) in std::mem::take(&mut self.leading) {
                    self.cells.push(Cell {
                        table,
                        strict,
                        index,
                        block: self.block,
                        line: self.line,
                        offset: self.out.len(),
                        column: indent,
                        empty: true,
                    });
                }
            }
        }
    }

    fn verbatim(&mut self, verbatim: &Verbatim) {
        self.flush();
        let leftmost = verbatim.leftmost_moved_line();
        let first = Anchor {
            line: self.line,
            start: self.out.len(),
        };
        // A hanging line stays put when padding moves the first, unless the
        // line it hangs off moves.
        let (shift, anchor, limit) = match leftmost.map(i64::from) {
            Some(leftmost) if leftmost < i64::from(verbatim.column) => {
                let shift = self.indent as i64 - i64::from(verbatim.indent);
                // A run that now starts nearer its line's indentation than its
                // lines hang in from it would put them right of its start,
                // where the next pass reads them as aligned under the first
                // line and moves them with it. So they go no further right
                // than the start: printed under it, and moved with it by
                // padding only as far as they would have hung.
                let over = (leftmost + shift - self.column as i64).max(0);
                match (over, self.anchor.or_else(|| self.empty_start())) {
                    (0, anchor) => (shift, anchor, usize::MAX),
                    (over, None) => (shift - over, Some(first), over as usize),
                    (over, anchor) => (shift - over, anchor, usize::MAX),
                }
            }
            _ => (
                self.column as i64 - i64::from(verbatim.column),
                Some(self.anchor.unwrap_or(first)),
                usize::MAX,
            ),
        };
        let backslashes = self.backslashes(verbatim, shift);
        self.continued(&verbatim.first, backslashes[0]);
        for (line, backslash) in verbatim.rest.iter().zip(&backslashes[1..]) {
            // A kept line is inside a token, whose line breaks are its own.
            self.out.push_str(match line {
                VerbatimLine::Kept(_) => "\n",
                VerbatimLine::Moved { .. } => self.layout.newline,
            });
            self.column = 0;
            self.indent = 0;
            self.line += 1;
            self.anchor = None;
            match line {
                VerbatimLine::Kept(text) => self.continued(text, *backslash),
                VerbatimLine::Moved { text, .. } if text.is_empty() => self.block += 1,
                VerbatimLine::Moved { indent, text } => {
                    let indent = (i64::from(*indent) + shift).max(0) as usize;
                    if let Some(anchor) = anchor {
                        self.continuations.push(Continuation {
                            line: anchor.line,
                            start: anchor.start,
                            offset: self.out.len(),
                            limit,
                        });
                    }
                    self.anchor = anchor;
                    self.out.extend(std::iter::repeat_n(' ', indent));
                    self.column = indent;
                    self.indent = indent;
                    self.continued(text, *backslash);
                }
            }
        }
    }

    /// Where each line of `verbatim` ends and where its `\\` goes, if it is
    /// one of the `continued`: in the column after the longest line of its
    /// `` `define ``, as the guide requires. The guide also asks that they not
    /// pass the width, but a line already past it would then break the
    /// column, and authors keep the column 58 times in the corpus to 16.
    fn backslashes(&self, verbatim: &Verbatim, shift: i64) -> Vec<Option<(usize, usize)>> {
        let mut backslashes = vec![None; 1 + verbatim.rest.len()];
        let end = |at: usize| {
            let (start, text) = match at.checked_sub(1).map(|at| &verbatim.rest[at]) {
                None => (self.column, &verbatim.first),
                Some(VerbatimLine::Kept(text)) => (0, text),
                Some(VerbatimLine::Moved { indent, text }) => {
                    ((i64::from(*indent) + shift).max(0) as usize, text)
                }
            };
            let content = &text[..text.rfind('\\').unwrap_or(text.len())];
            start + columns(content) as usize
        };
        for run in verbatim.continued.chunk_by(|at, next| *next == at + 1) {
            let ends: Vec<_> = run.iter().map(|&at| end(at)).collect();
            let column = ends.iter().max().map_or(0, |end| end + 1);
            for (&at, &end) in run.iter().zip(&ends) {
                backslashes[at] = Some((end, column));
            }
        }
        backslashes
    }

    /// A line of a verbatim run, with its `\\` moved to `column` if it ends
    /// at `end` in one the printer places.
    fn continued(&mut self, text: &str, backslash: Option<(usize, usize)>) {
        let Some((end, column)) = backslash else {
            return self.text(text);
        };
        let (content, backslash) = text.split_at(text.rfind('\\').unwrap_or(text.len()));
        self.text(content);
        self.out.extend(std::iter::repeat_n(' ', column - end));
        self.column += column - end;
        self.text(backslash);
    }
}

/// The columns a pending gap adds in front of text on the same line.
fn spaced(gap: Gap) -> isize {
    isize::from(matches!(gap, Gap::Space))
}

/// Columns, counting a character as one.
fn width(text: &str) -> usize {
    text.chars().count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn print_in(width: usize, docs: impl IntoIterator<Item = Doc>) -> String {
        print(
            &Doc::concat(docs),
            Layout {
                width,
                indent: 2,
                max_pad: 12,
                newline: "\n",
            },
        )
    }

    fn text(text: &str) -> Doc {
        Doc::text(text)
    }

    /// `name (a, b, …);`, broken one per line when it does not fit.
    fn list(name: &str, items: &[&str]) -> Doc {
        let mut inner = vec![Doc::SoftLine];
        for (at, item) in items.iter().enumerate() {
            if at > 0 {
                inner.extend([text(","), Doc::Line]);
            }
            inner.push(text(item));
        }
        Doc::group(Doc::concat([
            text(name),
            Doc::Space,
            text("("),
            Doc::indent(Doc::concat(inner)),
            Doc::SoftLine,
            text(");"),
        ]))
    }

    #[test]
    fn a_group_that_fits_stays_on_one_line() {
        assert_eq!(print_in(20, [list("m", &["a", "b"])]), "m (a, b);\n");
    }

    #[test]
    fn a_group_that_does_not_fit_breaks_every_line() {
        let printed = print_in(12, [list("m", &["alpha", "beta"])]);
        assert_eq!(printed, "m (\n  alpha,\n  beta\n);\n");
    }

    #[test]
    fn a_line_exactly_the_width_fits() {
        assert_eq!(print_in(9, [list("m", &["a", "b"])]), "m (a, b);\n");
        assert_eq!(
            print_in(8, [list("m", &["a", "b"])]),
            "m (\n  a,\n  b\n);\n"
        );
    }

    #[test]
    fn what_follows_a_group_on_its_line_counts_against_it() {
        let docs = [list("m", &["a", "b"]), text("// note")];
        assert_eq!(print_in(12, docs), "m (\n  a,\n  b\n);// note\n");
    }

    #[test]
    fn a_trailing_comment_does_not_count_against_its_line() {
        let comment = || Doc::Trailing(Box::new(text("// a long note")));
        let docs = [list("m", &["a", "b"]), Doc::Space, comment(), Doc::HardLine];
        assert_eq!(print_in(12, docs), "m (a, b); // a long note\n");
        // What does not fit without it breaks as it would.
        let docs = [list("m", &["a", "b"]), Doc::Space, comment(), Doc::HardLine];
        assert_eq!(print_in(8, docs), "m (\n  a,\n  b\n); // a long note\n");
    }

    #[test]
    fn a_trailing_comment_does_not_cramp_a_trial() {
        let parts = || Doc::Fill(vec![text("aa,"), Doc::Line, text("b")].into());
        let first = Doc::concat([text("f("), Doc::align(parts()), text(")")]);
        let second = Doc::concat([
            text("f("),
            Doc::indent(Doc::concat([Doc::Line, parts()])),
            Doc::Line,
            text(")"),
        ]);
        let call = Doc::group(Doc::prefer(first, second));
        let comment = Doc::Trailing(Box::new(text("// note")));
        let docs = [call, text(";"), Doc::Space, comment, Doc::HardLine];
        assert_eq!(print_in(8, docs), "f(aa,\n  b); // note\n");
    }

    #[test]
    fn text_that_ends_in_a_space_takes_no_other() {
        let docs = [text("\\a+b "), Doc::Space, text("=")];
        assert_eq!(print_in(80, docs), "\\a+b =\n");
    }

    #[test]
    fn a_space_before_a_group_and_one_opening_it_count_once() {
        let group = Doc::group(Doc::concat([
            Doc::Space,
            text("c"),
            Doc::SoftLine,
            text("d"),
        ]));
        assert_eq!(print_in(5, [text("ab"), Doc::Space, group]), "ab cd\n");
    }

    #[test]
    fn an_inner_group_that_fits_stays_flat_inside_a_broken_one() {
        let inner = list("u", &["x", "y"]);
        let outer = Doc::group(Doc::concat([
            text("begin"),
            Doc::indent(Doc::concat([Doc::Line, inner])),
            Doc::Line,
            text("end"),
        ]));
        let printed = print_in(14, [outer]);
        assert_eq!(printed, "begin\n  u (x, y);\nend\n");
    }

    #[test]
    fn a_line_at_the_margin_ignores_the_indentation() {
        let docs = [
            text("module m;"),
            Doc::indent(Doc::concat([
                Doc::margin(Doc::concat([Doc::HardLine, text("`ifdef X")])),
                Doc::HardLine,
                text("a;"),
            ])),
        ];
        assert_eq!(print_in(80, docs), "module m;\n`ifdef X\n  a;\n");
    }

    #[test]
    fn a_hard_line_breaks_its_group() {
        let group = Doc::group(Doc::concat([
            text("a"),
            Doc::HardLine,
            text("b"),
            Doc::Line,
            text("c"),
        ]));
        assert_eq!(print_in(80, [group]), "a\nb\nc\n");
    }

    #[test]
    fn nothing_is_written_at_the_end_of_a_line() {
        let docs = [
            Doc::indent(Doc::concat([
                text("a"),
                Doc::Space,
                Doc::HardLine,
                Doc::BlankLine,
            ])),
            text("b"),
            Doc::Space,
        ];
        // The break was requested inside the indent, so `b` takes it.
        assert_eq!(print_in(80, docs), "a\n\n  b\n");
    }

    #[test]
    fn requested_lines_merge_into_the_largest() {
        let docs = [
            text("a"),
            Doc::BlankLine,
            Doc::BlankLine,
            Doc::HardLine,
            text("b"),
            Doc::HardLine,
            Doc::Space,
            text("c"),
        ];
        assert_eq!(print_in(80, docs), "a\n\nb\nc\n");
    }

    #[test]
    fn spaces_merge_and_the_file_starts_with_text() {
        let docs = [
            Doc::BlankLine,
            Doc::Space,
            text("a"),
            Doc::Space,
            Doc::Space,
            text("b"),
        ];
        assert_eq!(print_in(80, docs), "a b\n");
    }

    #[test]
    fn an_empty_document_prints_nothing() {
        assert_eq!(print_in(80, [Doc::HardLine]), "");
    }

    /// `rows`, each on a line of its own, its cells split at `|`.
    fn table(rows: &[&str]) -> Doc {
        let mut docs = Vec::new();
        for row in rows {
            docs.push(Doc::HardLine);
            for (at, cell) in row.split('|').enumerate() {
                if at > 0 {
                    docs.extend([Doc::Cell(at - 1), Doc::Space]);
                }
                docs.push(text(cell));
            }
        }
        Doc::table(Doc::concat(docs))
    }

    #[test]
    fn cells_line_up_column_by_column() {
        let rows = table(&["logic|a|= 0;", "logic [7:0]|bb|= 1;", "int|c;"]);
        assert_eq!(
            print_in(80, [rows]),
            "logic       a  = 0;\nlogic [7:0] bb = 1;\nint         c;\n"
        );
    }

    #[test]
    fn a_cell_outside_a_table_is_nothing() {
        let docs = [
            text("a"),
            Doc::Cell(0),
            Doc::HardLine,
            text("bbb"),
            Doc::Cell(0),
            text("c"),
        ];
        assert_eq!(print_in(80, docs), "a\nbbbc\n");
    }

    #[test]
    fn a_cell_at_the_end_of_its_line_is_not_padded() {
        let rows = table(&["a|", "bbb|c"]);
        assert_eq!(print_in(80, [rows]), "a\nbbb c\n");
    }

    #[test]
    fn tables_align_apart() {
        let docs = [table(&["a|x", "bbb|y"]), table(&["cc|z"])];
        assert_eq!(print_in(80, docs), "a   x\nbbb y\ncc z\n");
    }

    #[test]
    fn broken_lines_align_under_the_first_text() {
        let call = Doc::group(Doc::concat([
            text("x ="),
            Doc::Space,
            Doc::align(Doc::concat([
                text("alpha &&"),
                Doc::Line,
                text("f("),
                Doc::align(Doc::concat([text("beta,"), Doc::Line, text("gamma")])),
                text(")"),
            ])),
            text(";"),
        ]));
        assert_eq!(
            print_in(16, [Doc::indent(call)]),
            "x = alpha &&\n    f(beta,\n      gamma);\n"
        );
    }

    #[test]
    fn aligned_lines_move_with_what_they_align_under() {
        // `g(` starts on a line aligned under `p`, so `s` moves with `p`.
        let aligned = Doc::align(Doc::concat([
            text("p,"),
            Doc::HardLine,
            text("g("),
            Doc::align(Doc::concat([text("r,"), Doc::HardLine, text("s)")])),
            text(");"),
        ]));
        let rows = Doc::table(Doc::concat([
            text("int"),
            Doc::Cell(0),
            Doc::Space,
            text("a = f("),
            aligned,
            Doc::HardLine,
            text("logic"),
            Doc::Cell(0),
            Doc::Space,
            text("b;"),
        ]));
        assert_eq!(
            print_in(80, [rows]),
            "int   a = f(p,\n            g(r,\n              s));\nlogic b;\n"
        );
    }

    /// `f(` and `parts`, packed under the first, then `);`.
    fn packed(parts: &[&str]) -> Doc {
        let mut fill = Vec::new();
        for (at, part) in parts.iter().enumerate() {
            if at > 0 {
                fill.push(Doc::Line);
            }
            fill.push(text(part));
        }
        Doc::concat([text("f("), Doc::align(Doc::Fill(fill.into())), text(");")])
    }

    #[test]
    fn a_fill_breaks_only_before_a_part_that_does_not_fit() {
        let parts = ["alpha,", "beta,", "gamma,", "delta"];
        assert_eq!(
            print_in(16, [packed(&parts)]),
            "f(alpha, beta,\n  gamma, delta);\n"
        );
        // What follows the last part counts against it.
        assert_eq!(
            print_in(15, [packed(&parts)]),
            "f(alpha, beta,\n  gamma,\n  delta);\n"
        );
    }

    #[test]
    fn a_part_that_ends_its_line_still_starts_on_the_one_before() {
        // As a trailing comment makes it once it has been printed.
        let ended = Doc::concat([text("bb, /* c */"), Doc::HardLine]);
        let fill = Doc::Fill(vec![text("aa,"), Doc::Line, ended, Doc::Line, text("dd")].into());
        assert_eq!(print_in(20, [fill]), "aa, bb, /* c */\ndd\n");
    }

    #[test]
    fn a_part_too_long_for_a_line_starts_one_and_breaks_inside() {
        let part = Doc::group(Doc::concat([
            text("bbbb("),
            Doc::indent(Doc::concat([Doc::SoftLine, text("cccc")])),
            Doc::SoftLine,
            text(")"),
        ]));
        let fill = Doc::Fill(vec![text("a,"), Doc::Line, part].into());
        assert_eq!(print_in(8, [fill]), "a,\nbbbb(\n  cccc\n)\n");
    }

    #[test]
    fn the_second_is_taken_if_the_first_passes_the_width_or_aligns_past_half() {
        let call = |width, before: &str| {
            let parts = || Doc::Fill(vec![text("aaa,"), Doc::Line, text("b")].into());
            let first = Doc::concat([text("f("), Doc::align(parts()), text(")")]);
            let second = Doc::concat([
                text("f("),
                Doc::indent(Doc::concat([Doc::Line, parts()])),
                Doc::Line,
                text(")"),
            ]);
            print_in(
                width,
                [text(before), Doc::group(Doc::prefer(first, second))],
            )
        };
        assert_eq!(call(8, ""), "f(aaa,\n  b)\n");
        // Aligned, it would start its second line at 6 of 8.
        assert_eq!(call(8, "x = "), "x = f(\n  aaa, b\n)\n");
    }

    #[test]
    fn a_trial_measures_against_what_follows() {
        let parts = || Doc::Fill(vec![text("aa,"), Doc::Line, text("b")].into());
        let first = Doc::concat([text("f("), Doc::align(parts()), text(")")]);
        let second = Doc::concat([
            text("f("),
            Doc::indent(Doc::concat([Doc::Line, parts()])),
            Doc::Line,
            text(")"),
        ]);
        // Packed without the `;` in view, `f(aa, b)` would fill the line, and
        // the `;` would then push the first past the width.
        let call = Doc::group(Doc::prefer(first, second));
        assert_eq!(print_in(8, [call, text(";")]), "f(aa,\n  b);\n");
    }

    #[test]
    fn a_verbatim_run_moves_as_a_block() {
        let verbatim = Doc::Verbatim(Verbatim {
            column: 4,
            indent: 4,
            first: "covergroup cg;".into(),
            rest: vec![
                VerbatimLine::Moved {
                    indent: 8,
                    text: "coverpoint a;".into(),
                },
                VerbatimLine::Moved {
                    indent: 0,
                    text: String::new(),
                },
                VerbatimLine::Moved {
                    indent: 1,
                    text: "// far left".into(),
                },
                VerbatimLine::Kept("    in a string  ".into()),
                VerbatimLine::Moved {
                    indent: 4,
                    text: "endgroup".into(),
                },
            ],
            continued: Vec::new(),
        });
        let docs = [
            text("module m;"),
            Doc::indent(Doc::concat([Doc::HardLine, verbatim])),
            Doc::HardLine,
            text("endmodule"),
        ];
        assert_eq!(
            print_in(80, docs),
            "module m;\n  covergroup cg;\n      coverpoint a;\n\n// far left\n    in a string  \n  endgroup\nendmodule\n"
        );
    }

    #[test]
    fn later_lines_hang_off_the_indentation_or_align_under_the_first() {
        // `x = {` at column 10 of a line indented 4; its later lines were
        // written at 6 and 4, or under the `{` at 11.
        let run = |rest: &[(u32, &str)]| {
            Doc::Verbatim(Verbatim {
                column: 10,
                indent: 4,
                first: "{".into(),
                rest: (rest.iter())
                    .map(|&(indent, text)| VerbatimLine::Moved {
                        indent,
                        text: text.into(),
                    })
                    .collect(),
                continued: Vec::new(),
            })
        };
        let line = |verbatim| Doc::indent(Doc::concat([Doc::HardLine, text("a = "), verbatim]));
        assert_eq!(
            print_in(80, [line(run(&[(6, "b,"), (4, "}")]))]),
            "  a = {\n    b,\n  }\n"
        );
        assert_eq!(
            print_in(80, [line(run(&[(11, "b}")]))]),
            "  a = {\n       b}\n"
        );
    }

    #[test]
    fn a_verbatim_run_of_several_lines_breaks_its_group() {
        let verbatim = Doc::Verbatim(Verbatim {
            column: 0,
            indent: 0,
            first: "x".into(),
            rest: vec![VerbatimLine::Kept("y".into())],
            continued: Vec::new(),
        });
        let group = Doc::group(Doc::concat([text("a"), Doc::Line, verbatim]));
        assert_eq!(print_in(80, [group]), "a\nx\ny\n");
    }
}
