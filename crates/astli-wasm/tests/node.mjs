// The module as the page calls it: built with `wasm-bindgen --target web`
// into the directory the first argument names, as `scripts/explorer.sh`
// builds it, and each export run over each SystemVerilog file under the
// directories after it.
//
//     node crates/astli-wasm/tests/node.mjs site/explorer/pkg <dir>...
//
// What each stage says is the native tests' to check; this holds the
// boundary to what they cannot see: that the exports are there and return
// JSON, that bad input throws, and that no file traps the module, which a
// stack too small for deep input would.

import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { test } from "node:test";
import { pathToFileURL } from "node:url";

const [pkg, ...dirs] = process.argv.slice(2);
const astli = await import(pathToFileURL(resolve(pkg, "astli_wasm.js")).href);
astli.initSync({ module: readFileSync(resolve(pkg, "astli_wasm_bg.wasm")) });

// Each stage, the key its result always has, and whether it reads the
// design, which takes a top rather than a file.
const STAGES = {
  tokens: ["tokens", false],
  preprocess: ["text", false],
  tree: ["root", false],
  format: ["refusal", false],
  lint: ["diagnostics", false],
  check: ["tops", true],
  elab: ["tree", true],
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
  for (const [stage, [key, design]] of Object.entries(STAGES)) {
    const result = JSON.parse(astli[stage](files, design ? "" : "top.sv", ""));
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
      for (const [stage, [, design]] of Object.entries(STAGES)) {
        try {
          JSON.parse(astli[stage](files, design ? "" : path, ""));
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
