// The explorer: files on the left, what one astli stage makes of the
// active file on the right, and between them, what each part of the output
// stands for in the source.

import { setDiagnostics, type Diagnostic as Underline } from "@codemirror/lint";
import { EditorSelection, EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";

import * as astli from "./astli";
import type { Diagnostic, File, Node, Place } from "./astli";
import { diff } from "./diff";
import { colour, editing, type Mark, output, point, reveal, show, styleLines, tokenClass } from "./editor";
import { link, linked, type Saved, store, stored } from "./share";

/// The command's version the page was built from, which `site.sh` defines.
declare const ASTLI_VERSION: string;

type Stage = "tokens" | "preprocess" | "tree" | "format" | "lint" | "check" | "elab";

const STAGES: { id: Stage; title: string; about: string }[] = [
  { id: "tokens", title: "Tokens", about: "What the lexer reads, as `astli lex` prints it." },
  { id: "preprocess", title: "Preprocessed", about: "What a compiler reads: macros substituted, includes followed, conditionals decided." },
  { id: "tree", title: "Tree", about: "The syntax tree of the file as written, which the formatter and the lint rules read." },
  { id: "format", title: "Formatted", about: "The file as `astli fmt` writes it, with no `astli.toml`." },
  { id: "lint", title: "Lint", about: "What `astli lint` finds in the file, with the design every .sv and .v file makes, from the top if one is chosen, at the rules' default levels." },
  { id: "check", title: "Check", about: "What `astli check` finds in the design every .sv and .v file makes, from the top if one is chosen." },
  { id: "elab", title: "Elab", about: "The instance tree `astli elab` prints from the top; with values, each instance's parameters and ports." },
];

const EXAMPLE: Saved = {
  astli: ASTLI_VERSION,
  file: "counter.sv",
  tab: "lint",
  files: [
    {
      path: "counter.sv",
      text: `\`include "registers.svh"

// Counts up by the step its mode picks, while enabled.
module counter
  import counter_pkg::*;
#(
  parameter int unsigned Width = 8,
  parameter Step = 1
) (
input logic clk_i,
  input   logic rst_ni,
  input step_e mode_i,
  input logic enable,
    output logic [Width-1:0] count_o
);
  logic [7:0] count_d, count_q;
  reg [Width-1:0] step;
  logic overflow;

  always @* begin
    case (mode_i)
      StepOne: step = Step;
      StepTwo: step = Step*2;
      StepFour: step = Step*4;
    endcase
  end

  always_comb
  begin
    count_d = count_q;
    overflow = 1'b0;
    if(enable) {overflow,count_d} = count_q+step;
  end

  \`FF(count_q, count_d, '0)

  assign count_o = count_q;
endmodule
`,
    },
    {
      path: "top.sv",
      text: `\`include "registers.svh"

module top
  import counter_pkg::*;
#(
  parameter int unsigned NumCounters = 3
) (
  input  logic        clk_i,
  input  logic        rst_ni,
  output logic [15:0] sum_o
);
  if (NumCounters > 2) begin : g_check
    $warning("only the first two of %0d counters are summed", NumCounters);
  end

  for (genvar i = 0; i < 2; i++) begin : g_counter
    localparam int unsigned Width = 8 * (i + 1);
    logic [Width-1:0] count;
    counter #(
      .Width(Width),
      .Step (i + 1)
    ) u_counter (
      .clk_i,
      .rst_ni,
      .mode_i (i),
      .enable (1'b1),
      .count_o(count)
    );
  end

  logic [15:0] sum_d, sum_q;
  assign sum_d = 16'(g_counter[0].count) + g_counter[1].count;
  \`FF(sum_q, sum_d, '0)
  assign sum_o = sum_q;

  // A spare counter, tied off until it is needed.
  logic [7:0] spare;
  counter u_spare (
    .clk_i,
    .rst_ni,
    .mode_i (StepOne),
    .enable (1'b0),
    .count_o(spare)
  );
  assign spare = '0;
endmodule
`,
    },
    {
      path: "counter_pkg.sv",
      text: `package counter_pkg;
  typedef enum logic [1:0] {
    StepOne,
    StepTwo,
    StepFour
  } step_e;
endpackage
`,
    },
    {
      path: "registers.svh",
      text: `// A flip-flop with an asynchronous active-low reset, written once.
\`define FF(q, d, reset_value, clk = clk_i, rst_n = rst_ni) \\
  always_ff @(posedge (clk) or negedge (rst_n)) begin      \\
    if (!(rst_n)) (q) <= (reset_value);                    \\
    else (q) <= (d);                                       \\
  end
`,
    },
  ],
};

// The page's elements.
const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const fileTabs = $("files");
const stageTabs = $("stages");
const about = $("about");
const outputPane = $("output");
const listPane = $("list");
const problemsPane = $("problems");
const triviaToggle = $<HTMLInputElement>("trivia");
const diffToggle = $<HTMLInputElement>("diff");
const valuesToggle = $<HTMLInputElement>("values");
const topChoice = $<HTMLSelectElement>("top");
const notice = $("notice");

// What the page holds: each file's editor state, by path in tab order, the
// file the stages start from, and the stage shown.
const states = new Map<string, EditorState>();
let active = "";
let stage: Stage = "lint";
/// The top a design's stage elaborates from; empty for none, which `elab`
/// takes as the first candidate.
let top = "";

const editor = new EditorView({ parent: $("editor") });
const shown = output(outputPane, clickedOutput);

/// The extensions of a file's editor state.
const extensions = editing((_, edited) => {
  if (edited) {
    unlink();
    schedule();
  } else {
    followCursor();
  }
});

function stateOf(text: string): EditorState {
  return EditorState.create({ doc: text, extensions });
}

function files(): File[] {
  states.set(active, editor.state);
  return [...states].map(([path, state]) => ({ path, text: state.doc.toString() }));
}

function saved(): Saved {
  return { astli: ASTLI_VERSION, files: files(), file: active, tab: stage, top };
}

function open(session: Saved): void {
  states.clear();
  for (const file of session.files) {
    states.set(file.path, stateOf(file.text));
  }
  active = session.file;
  stage = STAGES.some((it) => it.id === session.tab) ? (session.tab as Stage) : "lint";
  top = session.top ?? "";
  editor.setState(states.get(active)!);
  drawTabs();
  run();
}

function switchTo(path: string): void {
  if (path === active || !states.has(path)) {
    return;
  }
  states.set(active, editor.state);
  active = path;
  editor.setState(states.get(path)!);
  drawTabs();
  run();
}

// File tabs: a click opens a file, a double click renames it, × closes it.

function drawTabs(): void {
  fileTabs.replaceChildren(
    ...[...states.keys()].map((path) => {
      const tab = document.createElement("button");
      tab.className = path === active ? "tab active" : "tab";
      tab.textContent = path;
      tab.title = "Double-click to rename";
      tab.onclick = () => switchTo(path);
      tab.ondblclick = () => rename(path);
      if (states.size > 1) {
        const close = document.createElement("span");
        close.className = "close";
        close.textContent = "×";
        close.title = `Close ${path}`;
        close.onclick = (event) => {
          event.stopPropagation();
          remove(path);
        };
        tab.append(close);
      }
      return tab;
    }),
    button("+", "Add a file", add),
  );
  stageTabs.replaceChildren(
    ...STAGES.map(({ id, title }) => {
      const tab = button(title, "", () => {
        stage = id;
        drawTabs();
        run();
      });
      tab.className = id === stage ? "tab active" : "tab";
      return tab;
    }),
  );
  about.textContent = STAGES.find((it) => it.id === stage)!.about.replace(/`/g, "");
  triviaToggle.parentElement!.hidden = stage !== "tokens" && stage !== "tree";
  diffToggle.parentElement!.hidden = stage !== "format";
  valuesToggle.parentElement!.hidden = stage !== "elab";
  topChoice.parentElement!.hidden = stage !== "lint" && stage !== "check" && stage !== "elab";
}

function button(text: string, title: string, onclick: () => void): HTMLButtonElement {
  const it = document.createElement("button");
  it.className = "tab";
  it.textContent = text;
  it.title = title;
  it.onclick = onclick;
  return it;
}

/// A path for a file, asked of the user: none that another file has.
function askPath(question: string, current: string): string | null {
  const path = prompt(question, current)?.trim();
  if (!path || path === current) {
    return null;
  }
  if (states.has(path)) {
    alert(`There is already a file named ${path}.`);
    return null;
  }
  return path;
}

function add(): void {
  const path = askPath("Name the new file, such as pkg.sv or include/defs.svh:", "");
  if (path) {
    states.set(active, editor.state);
    states.set(path, stateOf(""));
    active = path;
    unlink();
    editor.setState(states.get(path)!);
    drawTabs();
    run();
    editor.focus();
  }
}

/// Drops a share link from the address once the files differ from it, so
/// that a reload opens them as they are now, from storage.
function unlink(): void {
  if (location.hash) {
    history.replaceState(null, "", location.pathname);
  }
}

function rename(from: string): void {
  const to = askPath(`Rename ${from} to:`, from);
  if (!to) {
    return;
  }
  states.set(active, editor.state);
  const renamed = new Map([...states].map(([path, state]) => [path === from ? to : path, state]));
  states.clear();
  renamed.forEach((state, path) => states.set(path, state));
  if (active === from) {
    active = to;
  }
  unlink();
  drawTabs();
  schedule();
}

function remove(path: string): void {
  if (!confirm(`Close ${path}? Its text is lost.`)) {
    return;
  }
  states.set(active, editor.state);
  states.delete(path);
  if (active === path) {
    active = states.keys().next().value!;
    editor.setState(states.get(active)!);
  }
  unlink();
  drawTabs();
  schedule();
}

// Running the stages, a moment after the last keystroke.

let timer: number | undefined;

function schedule(): void {
  clearTimeout(timer);
  timer = window.setTimeout(run, 120);
}

/// What the shown output's rows stand for in the active file, so that a
/// click on one points at its source and the cursor finds its row.
interface Row {
  /// Where the row starts in the output.
  at: number;
  /// What it stands for: a range of the active file, or of another for an
  /// expansion's token.
  source: Place;
}
let rows: Row[] = [];
/// Whether a row's source holds another's, as a tree's nodes do, so the
/// cursor finds the innermost.
let nested = false;

function run(): void {
  clearTimeout(timer);
  const given = files();
  store(saved());
  try {
    // The editor's colours, whatever the stage.
    const lexed = astli.tokens(given, active);
    colour(editor, lexed.tokens.flatMap(({ kind, start, end }) => marked(kind, start, end)));
    point(editor, []);
    const trivia = new Set(lexed.tokens.filter((it) => it.trivia).map((it) => it.kind));
    const found = render(given, lexed, trivia);
    underline(found);
    problems(found);
    followCursor();
  } catch (err) {
    if (err instanceof astli.Panic) {
      panicked(err);
    } else {
      throw err;
    }
  }
}

/// The colours of `tokens`, of `text`, by line, each from its line's start;
/// a token over several lines is cut at each line's end.
function byLine(text: string, tokens: astli.Token[]): Mark[][] {
  const starts = [0];
  for (let at = text.indexOf("\n"); at !== -1; at = text.indexOf("\n", at + 1)) {
    starts.push(at + 1);
  }
  const lines: Mark[][] = starts.map(() => []);
  let line = 0;
  for (const { kind, start, end } of tokens) {
    const style = tokenClass(kind);
    if (!style) {
      continue;
    }
    while (line + 1 < starts.length && starts[line + 1] <= start) {
      line++;
    }
    for (let at = line; at < starts.length && starts[at] < Math.max(end, start + 1); at++) {
      const lineEnd = at + 1 < starts.length ? starts[at + 1] - 1 : text.length;
      const from = Math.max(start, starts[at]);
      const to = Math.min(end, lineEnd);
      if (from < to) {
        lines[at].push({ from: from - starts[at], to: to - starts[at], class: style });
      }
    }
  }
  return lines;
}

function marked(kind: string, from: number, to: number): Mark[] {
  const style = tokenClass(kind);
  return style ? [{ from, to, class: style }] : [];
}

/// Shows what the stage makes of the active file, and returns its
/// diagnostics.
function render(given: File[], lexed: astli.Tokens, trivia: Set<string>): Diagnostic[] {
  const text = editor.state.doc.toString();
  const here = (start: number, end: number): Place => ({ path: active, start, end });
  const showList = (list: boolean) => {
    outputPane.hidden = list;
    listPane.hidden = !list;
    problemsPane.hidden = list;
  };
  showList(false);
  rows = [];
  nested = false;
  styleLines(shown, new Map());
  colour(shown, []);

  switch (stage) {
    case "tokens": {
      const lines = new Listing();
      for (const token of lexed.tokens) {
        if (!token.trivia || triviaToggle.checked) {
          const line = `${token.kind} ${token.start}..${token.end} ${quote(text.slice(token.start, token.end))}`;
          rows.push({ at: lines.add(line), source: here(token.start, token.end) });
        }
      }
      show(shown, lines.text());
      return lexed.diagnostics;
    }
    case "tree": {
      const parsed = astli.tree(given, active);
      const lines = new Listing();
      const walk = (node: Node, depth: number) => {
        if (!node.children && trivia.has(node.kind) && !triviaToggle.checked) {
          return;
        }
        const range = `${node.kind} ${node.start}..${node.end}`;
        const leaf = node.children ? "" : ` ${quote(text.slice(node.start, node.end))}`;
        rows.push({ at: lines.add(`${"  ".repeat(depth)}${range}${leaf}`), source: here(node.start, node.end) });
        node.children?.forEach((child) => walk(child, depth + 1));
      };
      walk(parsed.root, 0);
      nested = true;
      show(shown, lines.text());
      return parsed.diagnostics;
    }
    case "preprocess": {
      const expanded = astli.preprocess(given, active);
      show(shown, expanded.text);
      colour(shown, expanded.tokens.flatMap(({ kind, start, end }) => marked(kind, start, end)));
      rows = expanded.tokens.map(({ start, from }) => ({ at: start, source: from }));
      // What the expansion left out is dimmed where it is written.
      point(
        editor,
        expanded.skipped.filter((it) => it.path === active).map(({ start, end }) => ({ from: start, to: end, class: "skipped" })),
      );
      return expanded.diagnostics;
    }
    case "format": {
      const formatted = astli.format(given, active);
      if (formatted.text === null) {
        const refusal = formatted.refusal!;
        show(shown, `The formatter left the file as it is: ${refusal.message}.\nThis is a bug in the formatter; please report it.`);
        point(editor, [{ from: refusal.start, to: Math.min(refusal.start + 1, text.length), class: "pointed" }]);
        return formatted.diagnostics;
      }
      // The output is lexed as the file it would be, for its colours.
      const output = given.map((it) => (it.path === active ? { ...it, text: formatted.text! } : it));
      const relexed = astli.tokens(output, active).tokens;
      const lines = diffToggle.checked ? diff(text, formatted.text) : null;
      if (lines) {
        show(shown, lines.map((it) => `${it.sign} ${it.text}`).join("\n"));
        const styles = new Map<number, string>();
        lines.forEach((it, at) => it.sign !== " " && styles.set(at + 1, it.sign === "+" ? "added" : "removed"));
        styleLines(shown, styles);
        // Each row is coloured as the line it shows is, after its sign.
        const before = byLine(text, lexed.tokens);
        const after = byLine(formatted.text, relexed);
        const marks: Mark[] = [];
        let at = 0;
        for (const line of lines) {
          const own = (line.sign === "+" ? after : before)[line.line] ?? [];
          marks.push(...own.map((it) => ({ ...it, from: it.from + at + 2, to: it.to + at + 2 })));
          at += line.text.length + 3;
        }
        colour(shown, marks);
      } else {
        show(shown, formatted.text);
        colour(shown, relexed.flatMap(({ kind, start, end }) => marked(kind, start, end)));
      }
      return formatted.diagnostics;
    }
    case "lint": {
      const linted = astli.lint(given, active, top);
      offerTops(linted, "no top: every unit");
      showList(true);
      listPane.replaceChildren(
        ...(linted.refused
          ? [element("p", "refused", linted.refused)]
          : entries(linted.diagnostics, "Nothing to report.")),
      );
      return linted.diagnostics;
    }
    case "check": {
      const checked = astli.check(given, top);
      offerTops(checked, "no top: every unit");
      showList(true);
      listPane.replaceChildren(
        ...(checked.refused
          ? [element("p", "refused", checked.refused)]
          : entries(checked.diagnostics, "Nothing to report.")),
      );
      return checked.diagnostics;
    }
    case "elab": {
      const elaborated = astli.elab(given, top);
      offerTops(elaborated, null);
      if (elaborated.design && valuesToggle.checked) {
        show(shown, outline(elaborated.design));
      } else {
        show(shown, elaborated.refused ?? elaborated.tree.trimEnd());
      }
      return elaborated.diagnostics;
    }
  }
}

/// The tree `design` makes, each instance with its body's parameters and
/// ports beneath it; a row for each instance points at where it is written.
function outline(design: astli.Outline): string {
  const lines = new Listing();
  const line = (depth: number, text: string, at: Place | null = null) => {
    const start = lines.add(`${"  ".repeat(depth)}${text}`);
    if (at) {
      rows.push({ at: start, source: at });
    }
  };
  const body = (id: number, depth: number) => {
    const { definition, children } = design.bodies[id];
    for (const it of definition?.parameters ?? []) {
      const keyword = it.local ? "localparam" : "parameter";
      const type = it.kind === "type" ? "type" : it.type;
      const note = it.default ? "" : "  // overridden";
      line(depth, `${keyword} ${type} ${it.name} = ${it.value ?? "?"}${note}`);
    }
    for (const it of definition?.ports ?? []) {
      line(depth, [it.direction, it.type ?? "?", it.name].filter(Boolean).join(" "));
    }
    walk(children, depth);
  };
  const walk = (children: astli.Child[], depth: number) => {
    for (const child of children) {
      switch (child.kind) {
        case "instance": {
          const dims = child.dims ? child.dims.map(([l, r]) => ` [${l}:${r}]`).join("") : " [?]";
          line(depth, `${child.name}: ${child.definition}${dims}`, child.at);
          if (child.body === null) {
            line(depth + 1, "...");
          } else {
            body(child.body, depth + 1);
          }
          break;
        }
        case "missing":
          line(depth, `${child.name}: ${child.definition}, declared nowhere`, child.at);
          break;
        case "gate":
          line(depth, `${child.name}: ${child.gate}`, child.at);
          break;
        case "block":
          line(depth, child.name);
          walk(child.children, depth + 1);
          break;
        case "undecided":
          line(depth, `${child.name}, undecided`);
          break;
      }
    }
  };
  for (const top of design.tops) {
    const definition = design.bodies[top].definition;
    line(0, definition?.name ?? "$unit", definition?.at ?? null);
    body(top, 1);
  }
  return lines.text();
}

/// Offers the candidate tops a design's stage found, and the one chosen,
/// with `none` for elaborating from no top, where the stage allows it.
function offerTops(found: astli.FromTop, none: string | null): void {
  const names = [...found.tops];
  if (found.top && !names.includes(found.top)) {
    names.unshift(found.top);
  }
  const option = (value: string, text: string) => {
    const it = document.createElement("option");
    it.value = value;
    it.textContent = text;
    return it;
  };
  topChoice.replaceChildren(
    ...(none !== null ? [option("", none)] : []),
    ...names.map((name) => option(name, name)),
  );
  topChoice.value = found.top ?? "";
}

/// Lines of a listing, each added where the last ended.
class Listing {
  private lines: string[] = [];
  private length = 0;

  /// Adds `line`, and returns where it starts.
  add(line: string): number {
    const at = this.length;
    this.lines.push(line);
    this.length += line.length + 1;
    return at;
  }

  text(): string {
    return this.lines.join("\n");
  }
}

function quote(text: string): string {
  return JSON.stringify(text.length > 60 ? `${text.slice(0, 57)}...` : text);
}

/// Underlines the diagnostics in the active file where it is written.
function underline(found: Diagnostic[]): void {
  const length = editor.state.doc.length;
  const underlines: Underline[] = found
    .filter((it) => it.path === active)
    .map((it) => ({
      from: Math.min(it.start, length),
      to: Math.min(Math.max(it.end, it.start), length),
      severity: it.severity === "note" ? "info" : it.severity,
      source: it.code,
      message: [it.message, it.label ?? "", ...it.notes.map((note) => `note: ${note}`), ...it.help.map((help) => `help: ${help}`)]
        .filter(Boolean)
        .join("\n"),
    }));
  editor.dispatch(setDiagnostics(editor.state, underlines));
}

function problems(found: Diagnostic[]): void {
  problemsPane.replaceChildren(...entries(found, null));
  problemsPane.hidden = !listPane.hidden || found.length === 0;
}

/// A list entry for each diagnostic, each a link to where it is; `empty`
/// for none.
function entries(found: Diagnostic[], empty: string | null): HTMLElement[] {
  if (found.length === 0) {
    return empty ? [element("p", "empty", empty)] : [];
  }
  return found.map((it) => {
    const entry = element("button", `entry ${it.severity}`, "");
    const head = element("div", "head", "");
    head.append(
      element("span", "severity", it.severity),
      element("span", "code", it.code),
      element("span", "where", `${it.path ?? "<expansion>"}:${lineCol(it)}`),
    );
    entry.append(head, element("div", "message", it.message));
    for (const note of it.notes) {
      entry.append(element("div", "note", `note: ${note}`));
    }
    for (const help of it.help) {
      entry.append(element("div", "note", `help: ${help}`));
    }
    entry.onclick = () => go(it);
    return entry;
  });
}

function element(tag: string, className: string, text: string): HTMLElement {
  const it = document.createElement(tag);
  it.className = className;
  it.textContent = text;
  return it;
}

/// The line and column `place` starts at, counted from one, in its file.
function lineCol(place: Place): string {
  const state = place.path === active ? editor.state : place.path ? states.get(place.path) : undefined;
  if (!state) {
    return "?";
  }
  const at = Math.min(place.start, state.doc.length);
  const line = state.doc.lineAt(at);
  return `${line.number}:${at - line.from + 1}`;
}

/// Selects `place` in the editor, opening its file.
function go(place: Place): void {
  if (!place.path || !states.has(place.path)) {
    return;
  }
  switchTo(place.path);
  const length = editor.state.doc.length;
  const range = EditorSelection.range(Math.min(place.start, length), Math.min(place.end, length));
  editor.dispatch({ selection: range, scrollIntoView: true });
  editor.focus();
}

// Between the two: a click in the output selects what it stands for, and
// the editor's cursor marks the rows that stand for what it is on.

function clickedOutput(at: number): void {
  const row = rowAt(at);
  if (row) {
    go(row.source);
  }
}

/// The row the output's position `at` is in.
function rowAt(at: number): Row | undefined {
  let found: Row | undefined;
  for (const row of rows) {
    if (row.at > at) {
      break;
    }
    found = row;
  }
  return found;
}

function followCursor(): void {
  if (rows.length === 0) {
    return;
  }
  const cursor = editor.state.selection.main.head;
  const holds = (row: Row) =>
    row.source.path === active && row.source.start <= cursor && cursor < Math.max(row.source.end, row.source.start + 1);
  const held = rows.filter(holds);
  // The innermost of nested rows is the last that holds the cursor.
  const marked = nested ? held.slice(-1) : held;
  const length = shown.state.doc.length;
  point(
    shown,
    marked.map((row) => {
      const line = shown.state.doc.lineAt(Math.min(row.at, length));
      // A listing marks the row's line; an expansion, the token.
      const to = stage === "preprocess" ? rowEnd(row) : line.to;
      return { from: row.at, to, class: "pointed" };
    }),
  );
  if (marked.length > 0) {
    reveal(shown, marked[0].at);
  }
}

/// Where an expansion's token ends: where the next row starts, or the end.
function rowEnd(row: Row): number {
  const next = rows[rows.indexOf(row) + 1];
  const end = next ? next.at : shown.state.doc.length;
  const text = shown.state.sliceDoc(row.at, end);
  return row.at + text.trimEnd().length;
}

// Sharing, the version, and what a panic leaves.

$("share").onclick = async () => {
  const url = await link(saved());
  history.replaceState(null, "", url);
  try {
    await navigator.clipboard.writeText(url);
    say("Copied a link to these files. It holds them, and no server sees them.");
  } catch {
    say("The address bar now holds a link to these files.");
  }
};

triviaToggle.onchange = run;
diffToggle.onchange = run;
valuesToggle.onchange = run;
topChoice.onchange = () => {
  top = topChoice.value;
  run();
};

function say(text: string): void {
  notice.textContent = text;
  notice.hidden = false;
}

function panicked(panic: astli.Panic): void {
  outputPane.hidden = true;
  problemsPane.hidden = true;
  listPane.hidden = false;
  const report = element("a", "", "report it");
  report.setAttribute("href", "https://github.com/fischeti/astli/issues/new");
  const told = element("div", "panic", "");
  told.append(
    element("p", "", "astli panicked, which is a bug. Reload the page to go on: these files are kept."),
    element("pre", "", panic.message),
  );
  const ask = element("p", "", "Please ");
  ask.append(report, document.createTextNode(", with a share link to these files."));
  told.append(ask);
  listPane.replaceChildren(told);
}

async function start(): Promise<void> {
  $("version").textContent = `astli ${ASTLI_VERSION}`;
  await astli.load();
  const fromLink = await linked();
  if (fromLink && fromLink.astli !== ASTLI_VERSION) {
    say(`This link was made with astli ${fromLink.astli}; the page runs astli ${ASTLI_VERSION}, which may read the files differently.`);
  }
  open(fromLink ?? stored() ?? EXAMPLE);
  $("reset").onclick = () => {
    if (confirm("Replace every file with the example?")) {
      history.replaceState(null, "", location.pathname);
      open(EXAMPLE);
    }
  };
}

start().catch((err) => {
  say(`The explorer could not start: ${err}`);
});
