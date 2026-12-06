// The CodeMirror views: the editor the files are written in, and the
// read-only views each stage's output is shown in.
//
// Neither has a CodeMirror language. The editor is highlighted from the
// tokens astli's own lexer reads, so what is coloured as a keyword is what
// astli takes for one.

import { EditorState, RangeSetBuilder, StateEffect, StateField, type Extension } from "@codemirror/state";
import { Decoration, type DecorationSet, EditorView } from "@codemirror/view";
import { basicSetup } from "codemirror";

/// A range to mark in a view, with the class that styles it.
export interface Mark {
  from: number;
  to: number;
  class: string;
}

/// The class a token of `kind` is highlighted with, or null for none.
export function tokenClass(kind: string): string | null {
  if (kind.endsWith("_KW")) {
    return "tok-keyword";
  }
  switch (kind) {
    case "LINE_COMMENT":
    case "BLOCK_COMMENT":
      return "tok-comment";
    case "STRING_LITERAL":
      return "tok-string";
    case "TICK_IDENT":
      return "tok-directive";
    case "SYSTEM_IDENT":
      return "tok-system";
    case "LEX_ERROR":
      return "tok-error";
  }
  return kind.endsWith("_LITERAL") ? "tok-number" : null;
}

/// A layer of marks, replaced whole by its effect and moved through edits
/// until the next replaces it.
function layer() {
  const effect = StateEffect.define<Mark[]>();
  const field = StateField.define<DecorationSet>({
    create: () => Decoration.none,
    update(marks, tr) {
      marks = marks.map(tr.changes);
      for (const e of tr.effects) {
        if (e.is(effect)) {
          marks = decorations(e.value, tr.state.doc.length);
        }
      }
      return marks;
    },
    provide: (field) => EditorView.decorations.from(field),
  });
  return { effect, field };
}

function decorations(marks: Mark[], length: number): DecorationSet {
  const sorted = marks
    .filter((it) => it.from < it.to && it.to <= length)
    .sort((a, b) => a.from - b.from || a.to - b.to);
  const builder = new RangeSetBuilder<Decoration>();
  for (const mark of sorted) {
    builder.add(mark.from, mark.to, Decoration.mark({ class: mark.class }));
  }
  return builder.finish();
}

/// Lines to style whole, such as a diff's.
function lineLayer() {
  const effect = StateEffect.define<Map<number, string>>();
  const field = StateField.define<DecorationSet>({
    create: () => Decoration.none,
    update(lines, tr) {
      lines = lines.map(tr.changes);
      for (const e of tr.effects) {
        if (e.is(effect)) {
          const builder = new RangeSetBuilder<Decoration>();
          for (const [number, style] of [...e.value].sort((a, b) => a[0] - b[0])) {
            if (number <= tr.state.doc.lines) {
              const line = tr.state.doc.line(number);
              builder.add(line.from, line.from, Decoration.line({ class: style }));
            }
          }
          lines = builder.finish();
        }
      }
      return lines;
    },
    provide: (field) => EditorView.decorations.from(field),
  });
  return { effect, field };
}

/// The syntax colours, from the latest tokens.
const syntax = layer();
/// What the page points at: the range an output row stands for, a branch
/// not taken.
const pointed = layer();
const lines = lineLayer();

/// The extensions every view has, editor or output.
export const marking: Extension = [syntax.field, pointed.field, lines.field];

export function colour(view: EditorView, marks: Mark[]): void {
  view.dispatch({ effects: syntax.effect.of(marks) });
}

export function point(view: EditorView, marks: Mark[]): void {
  view.dispatch({ effects: pointed.effect.of(marks) });
}

export function styleLines(view: EditorView, styles: Map<number, string>): void {
  view.dispatch({ effects: lines.effect.of(styles) });
}

/// The editor's extensions: CodeMirror's basic setup, the marks, and
/// `listen` told of each edit and each move of the cursor.
export function editing(listen: (view: EditorView, edited: boolean) => void): Extension {
  return [
    basicSetup,
    marking,
    EditorView.updateListener.of((update) => {
      if (update.docChanged || update.selectionSet) {
        listen(update.view, update.docChanged);
      }
    }),
  ];
}

/// A read-only view for a stage's output, `clicked` told of the position
/// the user puts the cursor at.
export function output(parent: HTMLElement, clicked: (at: number) => void): EditorView {
  return new EditorView({
    parent,
    extensions: [
      basicSetup,
      marking,
      EditorState.readOnly.of(true),
      EditorView.updateListener.of((update) => {
        if (update.selectionSet && update.transactions.some((tr) => tr.isUserEvent("select"))) {
          clicked(update.state.selection.main.head);
        }
      }),
    ],
  });
}

/// Replaces what `view` shows with `text`, keeping its scroll if the text is
/// the same.
export function show(view: EditorView, text: string): void {
  if (view.state.doc.toString() !== text) {
    view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: text } });
  }
}

/// Scrolls `at` into view in `view` without moving its cursor or focus.
export function reveal(view: EditorView, at: number): void {
  view.dispatch({ effects: EditorView.scrollIntoView(Math.min(at, view.state.doc.length), { y: "nearest" }) });
}
