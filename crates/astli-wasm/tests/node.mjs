// The module as the page calls it: built with `wasm-bindgen --target
// nodejs` into the directory the first argument names, and each export run
// over each SystemVerilog file under the directories after it.
//
//     node crates/astli-wasm/tests/node.mjs <pkg> <dir>...
//
// What each stage says is the native tests' to check; this holds the
// boundary to what they cannot see: that the exports are there and return
// JSON, that bad input throws, and that no file traps the module, which a
// stack too small for deep input would.

import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { join, resolve } from "node:path";
import { test } from "node:test";

const [pkg, ...dirs] = process.argv.slice(2);
const astli = createRequire(import.meta.url)(resolve(pkg, "astli_wasm.js"));

const STAGES = {
  tokens: "tokens",
  preprocess: "text",
  tree: "root",
  format: "refusal",
  lint: "diagnostics",
};

/// Every `.sv`, `.svh`, `.v` and `.vh` file under `dir`.
function* sources(dir) {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) {
      yield* sources(path);
    } else if (/\.(sv|svh|v|vh)$/.test(entry.name)) {
      yield path;
    }
  }
}

test("each stage returns JSON with its diagnostics", () => {
  const files = JSON.stringify([
    { path: "top.sv", text: '`include "defs.svh"\nmodule top; wire [`W-1:0] w; endmodule\n' },
    { path: "inc/defs.svh", text: "`define W 8\n" },
  ]);
  for (const [stage, key] of Object.entries(STAGES)) {
    const result = JSON.parse(astli[stage](files, "top.sv"));
    assert.ok(key in result, `${stage} has no \`${key}\``);
    assert.deepEqual(result.diagnostics.filter((it) => it.severity === "error"), [], stage);
  }
});

test("input that is not files throws", () => {
  assert.throws(() => astli.tree("{}", "top.sv"), Error);
  assert.throws(() => astli.tree("[]", "top.sv"), /no such file/);
});

test("no file traps the module", () => {
  let read = 0;
  for (const dir of dirs) {
    for (const path of sources(dir)) {
      const files = JSON.stringify([{ path, text: readFileSync(path, "utf8") }]);
      for (const stage of Object.keys(STAGES)) {
        try {
          JSON.parse(astli[stage](files, path));
        } catch (err) {
          const panic = astli.panic_message();
          assert.fail(`${stage} ${path}: ${panic ?? err}`);
        }
      }
      read += 1;
    }
  }
  assert.ok(read > 0 || dirs.length === 0, "no file under the directories given");
  assert.equal(astli.panic_message(), undefined);
});
