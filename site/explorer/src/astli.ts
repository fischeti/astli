// The astli-wasm module, typed: each stage's JSON as the page reads it.
//
// Every offset counts UTF-16 code units, as a JavaScript string does, so
// it indexes the editor's document directly.

import init, * as wasm from "../pkg/astli_wasm.js";

export interface File {
  path: string;
  text: string;
}

/// A span in one of the files; `path` is null for text no file holds.
export interface Place {
  path: string | null;
  start: number;
  end: number;
}

export interface Diagnostic extends Place {
  severity: "error" | "warning" | "note";
  code: string;
  message: string;
  label: string | null;
  labels: (Place & { message: string })[];
  notes: string[];
  help: string[];
  spelled: Place | null;
  expansion: (Place & { macro: string })[];
  included_from: Place[];
  fix: (Place & { text: string })[];
}

export interface Token {
  kind: string;
  start: number;
  end: number;
  trivia: boolean;
}

export interface Tokens {
  tokens: Token[];
  diagnostics: Diagnostic[];
}

export interface Preprocessed {
  text: string;
  tokens: { kind: string; start: number; end: number; from: Place; spelled: Place | null }[];
  skipped: Place[];
  diagnostics: Diagnostic[];
}

/// A node, or a token when it has no `children`.
export interface Node {
  kind: string;
  start: number;
  end: number;
  children?: Node[];
}

export interface Tree {
  root: Node;
  diagnostics: Diagnostic[];
}

export interface Formatted {
  text: string | null;
  refusal: { message: string; start: number } | null;
  diagnostics: Diagnostic[];
}


/// What a design's stage says besides its result: the modules and programs
/// no unit uses, which could be tops, the top it elaborated from, and why
/// it could not, if it could not.
export interface FromTop {
  tops: string[];
  top: string | null;
  refused: string | null;
  diagnostics: Diagnostic[];
}

export type Checked = FromTop;
export type Linted = FromTop;

export interface Elaborated extends FromTop {
  tree: string;
  /// The bodies the tree builds, null without a tree.
  design: Outline | null;
}

/// Each body the top builds once, which an instance names by its place in
/// `bodies`, as `astli elab --json` writes them.
export interface Outline {
  tops: number[];
  bodies: Body[];
}

export interface Body {
  /// Null for a body that is no definition's.
  definition: {
    name: string;
    keyword: string;
    at: Place | null;
    extern: boolean;
    parameters: Parameter[];
    ports: Port[];
  } | null;
  children: Child[];
}

export interface Parameter {
  name: string;
  local: boolean;
  kind: "type" | "value";
  /// A value's type; null for a type parameter.
  type: string | null;
  /// The value, or the type a type parameter names; null where astli
  /// cannot evaluate it.
  value: string | null;
  /// Whether it is the value the definition's defaults give it.
  default: boolean;
}

export interface Port {
  name: string;
  direction: string | null;
  /// The type, or for an interface port the interface as written.
  type: string | null;
  width: number | null;
  interface: boolean;
}

export type Child = { name: string } & (
  | {
      kind: "instance";
      definition: string;
      /// Null past the depth astli walks.
      body: number | null;
      dims: [number, number][] | null;
      at: Place | null;
      connections: { port: string; text: string | null }[];
    }
  | { kind: "missing"; definition: string; at: Place | null }
  | { kind: "gate"; gate: string; at: Place | null }
  | { kind: "block"; children: Child[] }
  | { kind: "undecided" }
);

/// A panic in the module, which is a bug in astli. The module may not be
/// called again after one.
export class Panic extends Error {}

let broken: Panic | null = null;

export async function load(): Promise<void> {
  await init({ module_or_path: new URL("astli_wasm_bg.wasm", import.meta.url) });
}

/// Calls `stage`, turning a trap into a [`Panic`] with what panicked.
function call<T>(stage: (files: string, ...names: string[]) => string, files: File[], ...names: string[]): T {
  if (broken) {
    throw broken;
  }
  try {
    return JSON.parse(stage(JSON.stringify(files), ...names));
  } catch (err) {
    if (err instanceof WebAssembly.RuntimeError) {
      broken = new Panic(wasm.panic_message() ?? String(err));
      throw broken;
    }
    throw err;
  }
}

export const tokens = (files: File[], file: string) => call<Tokens>(wasm.tokens, files, file);
export const preprocess = (files: File[], file: string) =>
  call<Preprocessed>(wasm.preprocess, files, file);
export const tree = (files: File[], file: string) => call<Tree>(wasm.tree, files, file);
export const format = (files: File[], file: string) => call<Formatted>(wasm.format, files, file);
/// The stages that read the design take the top to elaborate from, empty
/// for none.
export const lint = (files: File[], file: string, top: string) => call<Linted>(wasm.lint, files, file, top);
export const check = (files: File[], top: string) => call<Checked>(wasm.check, files, top);
export const elab = (files: File[], top: string) => call<Elaborated>(wasm.elab, files, top);
