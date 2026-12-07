# Formatter

The style `astli-fmt` produces, and the machinery behind it. The formatter is
the first consumer of the tree, and whatever it finds wrong with the tree's
shape, the trivia placement or the crate APIs is fixed where it is found. The
verbatim fallback lets it run ahead of the grammar: anything the parser does
not cover is passed through byte for byte. Rules lay out 92.0% of the corpus's
tokens (`cargo run --release -p astli-fmt --example unformatted` shows what
is left, by node kind).

## Style

The target is
[lowRISC's style guide](https://github.com/lowRISC/style-guides/blob/master/VerilogCodingStyle.md),
which PULP follows too.

- **Comment regions add one indentation level when `comment-regions` is
  enabled.** A standalone `// > Heading` before a declaration groups
  sibling ports or parameters in a module or interface header, or port,
  signal, or parameter declarations in its body. In a list, put the heading
  after the separating comma, including a leading comma in a preprocessor
  branch. The relative indentation of headings sets the nesting. A heading
  at or left of an open heading ends its region. A change of declaration
  kind, a branch boundary, the end of the enclosing construct, or a blank
  line before an item without a heading also ends a marked region.
  A standalone `//` preserves an existing fold when the next nonblank
  sibling is already deeper. In a header list, every port must state
  its direction (`input`, `output`, `inout`, or `ref`), and every parameter
  must state `parameter` or `localparam`. Use a marked
  heading for lists with omitted directions or keywords. An existing fold
  ends at the first nonblank line at or left of the heading, at a sibling or
  the boundary of the enclosing construct. Tabs in the input use
  eight-column tab stops. An ordinary heading whose fold would include a
  sibling statement, macro call, or skipped item uses the usual layout.
  An empty line starts a new alignment table, and a heading alone lets the
  table continue.
- **Branching directives sit at column 0**, nested or not: `` `ifdef ``,
  `` `ifndef ``, `` `elsif ``, `` `else ``, `` `endif ``. A branch's contents
  are indented as if the directives were absent. What follows a conditional
  starts a line of its own, but a comma, which follows the `` `endif `` as
  it would an entry; a branch that opens with a comma starts its first
  entry's line with it. Every other directive, and every macro call, is
  indented like code.
- **A verbatim run moves as a block.** Its first line takes the indentation of
  where it stands, and every later line shifts by as much, stopping at column
  0. A run that starts mid-line and has a later line left of its start hangs
  off its line's indentation instead, and shifts by as much as that did, but
  never so far that its leftmost line passes the run's start: there, the next
  pass would read it as aligned under the first line and move it with that.
  A line that starts inside a token (a string, a block comment) or inside a
  `` `define ``'s body stays where it is; one its formals continue on moves.
- **Named connections align**, ports and parameters alike: every `(` in the
  column after the longest name, nothing inside the parentheses. A `.name`
  without parentheses stays in the table with nothing to pad.
- **Declaration names align** within a run of consecutive declarations; any
  other item ends the run. Initialisers are not aligned. A space goes around
  packed dimensions, and none between dimensions or before unpacked ones.
- **Assignments align** on their operator within a run of `assign`s, of
  `force`s, or of statements with one operator. The corpus aligns 64% of
  `<=` runs but 23% of `assign` runs; we align both, as we do declarations.
- **No cell takes more than 12 spaces of padding**, or `max-pad`. A column
  lines up in runs of consecutive rows whose cells end within 12 of each
  other, and a run that starts in one column starts in every column after it.
  Tables authors align spread 11 to 14 columns at p90. Trailing comments and named connections are
  exempt, the latter since the guide requires them aligned, and so is an
  empty cell, a port's missing direction: its padding only indents the line,
  and without it the type would stand in the direction's column. So one list
  can split into runs that line up apart, the first entry alone if its type is
  long: that is intended, since one long cell would otherwise pad every
  other row past 12, or cost them all their alignment.
- **Parameter declarations align** in four columns, as the guide's header
  example does: the keyword, the type, the name, and the `=`. A name that
  takes the keyword and type of the one before it leaves their cells
  empty, and stands under the other names.
- **A header's imports go on lines of their own**, one level in, and the
  parameter or port list starts the line after, as the guide has it and 231
  headers in the corpus do to 148 with the import on the `module` line.
- **An attribute on a design unit or class goes on a line of its own**, as
  all 20 in the corpus do. One on an item stays on the item's line.
- **Ports align** in four columns: the direction, the type, the name, and a
  default's `=`. The direction is padded so that types start together, as
  1223 port lists in the corpus have it to 362 that follow it with one space.
  An entry with no direction, an interface port or an argument that takes
  the direction of the one before it, leaves that cell empty, and its type
  and name stand in the columns the others' do. A list in which no entry
  has a direction has no such column.
- **Every broken list is a table**, whether or not a directive stands in it:
  a module's, interface's or program's ports and parameters, a function's,
  task's, covergroup's, property's, sequence's or checker's arguments, a
  class's parameters, and a modport's ports, laid out as a block's items
  are. A blank line between entries is kept and ends the run, and so does a
  modport's subroutine. A module's lists always break; any other stays on
  its line if it fits, where a table of one row pads nothing.
- **An `enum`, `struct` or `union` has one entry per line**, as 1253 enums
  and 5474 structs in the corpus do to 84 and 27 on one line. Members line up
  as declarations do, variants on their `=`, and the name follows the `}`.
- **Trailing comments align** as the last column of their table, among the
  rows that have one. A run of other items of a line or so each (calls,
  imports, macro calls) is a table of its comments alone; an item with a
  body, such as an `always` block, ends it. A line comment right below one,
  in the same column, continues it and moves with it. Comments line up in
  runs of consecutive rows: one joins the run above it if all of them fit in
  the width at the run's column, and starts a run otherwise. One that passes
  the width even a space after its code stays there and ends the run, so
  that code sticking out past the others' does not push their column right.
- **A comment at the end of a line does not count towards the width.** Every
  break the printer decides, and the padding of every cell but the comment,
  is measured without it, so code that fits on its own stays on one line,
  aligned, and the comment runs past the width: breaking the code would not
  shorten the comment, only split a statement that reads as one line. Code
  that does not fit even without its comment breaks as it would, with the
  comment after its last line.
- **A constraint block has one constraint per line**, as 1523 of 2111
  `constraint`s in the corpus are written. Its `{` stays on the line of the
  `constraint`, `if`, `foreach` or `->` that opens it, and `} else` shares a
  line, as `end else` does.
- **An assertion's `else` shares its line**, as 518 immediate assertions in
  the corpus have it to 241 that start a line with it, unless the line would
  not fit; then it starts the next, one level in. After a statement other
  than `;` or a block it starts one, as an `if`'s does.
- **A property keeps the lines it was written on**, moved as a verbatim run
  is; the assertion or declaration around it is laid out. Properties are
  broken by hand around their operators, in no way a rule could say.
- **Bins line up on their `=`**, as 1503 pairs of consecutive bins in the
  corpus do to 1183. A cover point's label goes against its `:`, 2657 to
  875, and a covergroup's arguments against its name, as a function's do.
- **`(* astli_fmt_skip *)` keeps the item it stands on as written**, moved
  as a verbatim run is: an item, a statement, a member. An attribute rather
  than a comment, as lint's waivers are: it belongs to its node, so no
  layout can part them. A macro call or a directive takes no attribute, so
  it cannot be kept.
- **A file with an encrypted envelope is written as it is.** Ciphertext has
  no layout to improve, and a line of it moved may no longer decrypt.
- **A `` `define ``'s `\`s line up**, in the column after its longest
  line with one, as the guide requires, even past the width: 58 defines in
  the corpus with a line past it keep the column to 16 that do not.
- **Line endings are kept.** A file is written back with the ending it came
  with, since a CRLF `` `define `` body must stay byte for byte.

## Expressions

A statement first breaks inside itself at an expression. The guide allows two
forms: indent the continuation by four (two levels), or align it with the open
`(` or `{`.
We take the second, and the first only where the second cannot fit.

- **A continued line aligns with what it continues**: under the first operand
  after the innermost open `(`, `{` or `'{`, or, with none open, under the
  start of the expression (after `assign x = `, or `if (`). The closer stays
  on the last line.
- **Too far right, the group indents instead.** If a line of the aligned
  layout would pass the width, or be aligned past half of it, that group
  breaks after its opener, indents by four and puts its closer on a line of
  its own, the guide's other form.
- **Inside `[…]`, binary operators take no space**, unless the tokens would
  run together: 27606 `[W-1:0]` to 181 `[W - 1:0]` in the corpus. Nor does
  `:`, 17732 to 72; `+:` and `-:` take one on either side, 927 to 618. A
  replication's count is written the same way (`{W-1{a}}`), since in
  `{W - 1{a}}` the `1` reads as the count; the corpus is split, 173 to 158.
- **A parameter's value of a name and ranges keeps a space before them**
  if it was written with one, `.data_t(nib_t [N-1:0])`, as a declaration's
  type has it. It parses as a part-select, which takes none, and only the
  name's declaration, which the formatter does not read, says it is a type.
- **Breaks go after an operator or a comma**, never before. The corpus puts
  `&&` at the end of a line 2830 times and at the start 140.
- **A chain of one operator is one group** (`a && b && c` breaks at every
  `&&`). An operand that binds tighter is a group of its own, and breaks only
  if it does not fit alone.
- **A broken list is packed**: arguments and the elements of a
  concatenation, as many on a line as fit, as the guide's examples do. An
  item that does not fit on a line of its own starts one and breaks inside.
  An assignment pattern instead ends its line with `'{`, puts one item per
  line a continuation in and closes on a line of its own, as a struct's body
  is laid out: 975 broken patterns in the corpus go one per line to 122
  packed, and 761 break after `'{` to 336 aligned under the first item. Its
  values line up after the keys' `:`, as a struct's members do.
- **Nothing breaks inside `[…]`, around `.` or `::`, or between a callee and
  its `(`.** Index, field and scope expressions are atoms.
- **A `for` header breaks at its `;`s**, all of them, each clause under the
  first, or a continuation in if that would pass the width: 26 broken
  headers in the corpus align after `(` to 15 that break after it.
- **A ternary chain through its else arms is one group**, a priority mux with
  `c ? a :` on each line and the final value on a line of its own, 274 broken
  chains in the corpus to 224 that keep it with the last condition. One
  ternary breaks the same way, after its `:`. A chain the input broke stays
  broken even if it fits, since that layout is what lets the guide drop its
  parentheses. Conditions are not padded to line up their `?`s: the corpus
  is split, 192 to 192.
- **A line comment inside an expression breaks every group around it**,
  except inside `[…]`, where it breaks only the line it ends: what follows
  starts under the first entry of the select, call, ternary or
  concatenation it is in, as it would in that layout broken.

## Design

- **Line breaking uses a document IR**, Wadler/Prettier style: groups,
  indentation, soft and hard lines. The gap model in
  [`plan.md`](plan.md#3-formatter-model) handles separation between tokens,
  but not whether a 140-column port list breaks and where. `ruff_formatter`
  and `biome_formatter` are Rust implementations worth reading.
- **A header is laid out from its parts.** Each kind of scope names its
  header, as do a property, a sequence, a modport and the subroutines it
  names, and `rules/header.rs` writes it: its attributes, its words (the
  tokens and the types among them, up to a name or a base class), and the
  imports and lists among them. The header tells each list where it is
  written whether it breaks an entry per line and whether it follows the
  word before it with no space, as a call's arguments do, so `separation`
  is about tokens alone. A header of a shape it does not know is written as
  it was read.
- **Alignment comes after line breaking** ([D4](plan.md#4-decisions)), after
  gofmt's `text/tabwriter`. A rule marks the ends of cells with `Doc::Cell`,
  numbering their columns left to right, and the rows that align together
  with `Doc::Table`; the printer notes where each cell landed, and
  `align.rs` pads. A comment that ends its line is a row's last column,
  `Column::Comment` after every numbered one: the printer notes it where it
  prints a `Doc::Trailing`, so no rule writes it. This needs alignable
  constructs (connections, declarations) one per line, which the house
  styles require anyway.
- **Comment placement belongs to the formatter.** `comments.rs` maps each
  comment to the node it leads or trails, as Biome and ruff do, instead of
  relying on the same-line rule in `astli-parse`'s tree builder. The tree
  keeps its trivia tokens as they are.

What the printer has for expressions, in `doc.rs`:

- **`Doc::Align`**: lines broken inside start at the column the printer is at.
  When padding moves the line an aligned group starts on, its later lines move
  by as much, recorded as `Continuation`s like a verbatim run's.
- **`Doc::Fill`**, Wadler's `fill`: each separator breaks only if the part
  after it does not fit. Whether it fits is measured up to its first break
  that cannot be flat, so a multi-line argument or what follows a trailing
  comment does not push its part onto the next line.
- **`Doc::Trailing`**: a comment at the end of a line, which no measure
  counts, and whose overflow does not fail a trial print of `Doc::Prefer`.
- **`Doc::Flat`**: what it holds printed flat however long, so that only a
  line break no group can be flat around, after a line comment, breaks
  inside. What is inside `[…]` is one, and its rules build the layout they
  would anywhere else.
- **`Doc::Prefer`**: the aligned form, unless a trial print of it passes the
  width or aligns a line past half of it; then the indented form.
- A verbatim run that starts on an aligned line hangs off the alignment
  column, which is that line's indentation, so the hanging rule needed no
  change.
