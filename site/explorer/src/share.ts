// What the page holds, kept across a reload and carried by a share link.
//
// A link holds the files in its fragment, deflated and base64url-encoded,
// so the server never sees them; the browser keeps the last session in
// local storage.

import type { File } from "./astli";

export interface Saved {
  /// The astli the files were explored with, for a link opened later.
  astli: string;
  files: File[];
  /// The file the stages start from.
  file: string;
  /// The output tab open.
  tab: string;
  /// The top a design's stage elaborates from, empty for none.
  top?: string;
}

const STORED = "astli-explorer";
const FRAGMENT = "#code=";

async function bytes(stream: ReadableStream<Uint8Array>): Promise<Uint8Array> {
  return new Uint8Array(await new Response(stream).arrayBuffer());
}

/// A link to the page holding `saved`.
export async function link(saved: Saved): Promise<string> {
  const json = new Blob([JSON.stringify(saved)]).stream();
  const packed = await bytes(json.pipeThrough(new CompressionStream("deflate-raw")));
  let binary = "";
  for (const byte of packed) {
    binary += String.fromCharCode(byte);
  }
  const encoded = btoa(binary).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
  return `${location.origin}${location.pathname}${FRAGMENT}${encoded}`;
}

/// What the link the page was opened at holds, or null without one.
export async function linked(): Promise<Saved | null> {
  if (!location.hash.startsWith(FRAGMENT)) {
    return null;
  }
  try {
    const encoded = location.hash.slice(FRAGMENT.length).replace(/-/g, "+").replace(/_/g, "/");
    const packed = Uint8Array.from(atob(encoded), (c) => c.charCodeAt(0));
    const json = new Blob([packed]).stream().pipeThrough(new DecompressionStream("deflate-raw"));
    return valid(JSON.parse(new TextDecoder().decode(await bytes(json))));
  } catch {
    return null;
  }
}

/// The last session in this browser, or null.
export function stored(): Saved | null {
  try {
    return valid(JSON.parse(localStorage.getItem(STORED) ?? "null"));
  } catch {
    return null;
  }
}

export function store(saved: Saved): void {
  try {
    localStorage.setItem(STORED, JSON.stringify(saved));
  } catch {
    // Storage full or refused: the session is not kept, and nothing else changes.
  }
}

/// `value` if it is a session the page can open: a link may be cut short or
/// written by hand.
function valid(value: unknown): Saved | null {
  const saved = value as Saved | null;
  const ok =
    saved !== null &&
    typeof saved === "object" &&
    Array.isArray(saved.files) &&
    saved.files.length > 0 &&
    saved.files.every((it) => typeof it?.path === "string" && typeof it?.text === "string") &&
    saved.files.some((it) => it.path === saved.file);
  return ok ? saved : null;
}
