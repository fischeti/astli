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

export interface Linted {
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

export interface Elaborated extends FromTop {
  tree: string;
}

/// A panic in the module, which is a bug in astli. The module may not be
/// called again after one.
export class Panic extends Error {}

let broken: Panic | null = null;

export async function load(): Promise<void> {
  await init({ module_or_path: new URL("astli_wasm_bg.wasm", import.meta.url) });
}

/// Calls `stage`, turning a trap into a [`Panic`] with what panicked.
function call<T>(stage: (files: string, name: string) => string, files: File[], file: string): T {
  if (broken) {
    throw broken;
  }
  try {
    return JSON.parse(stage(JSON.stringify(files), file));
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
export const lint = (files: File[], file: string) => call<Linted>(wasm.lint, files, file);
/// A design's stages take the top to elaborate from, empty for none.
export const check = (files: File[], top: string) => call<Checked>(wasm.check, files, top);
export const elab = (files: File[], top: string) => call<Elaborated>(wasm.elab, files, top);
