// node read_outline.mjs <extension.ts> <project>: drives the pi extension with made-up read results.
import assert from "node:assert/strict";
import { readFileSync, utimesSync, writeFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

const [ext, cwd] = process.argv.slice(2);
const { default: load } = await import(pathToFileURL(ext));
let handler;
const fresh = () => load({ on: (_, h) => (handler = h) });
const result = (toolName, input, text) => {
  const r = handler({ toolName, input, content: [{ type: "text", text }], isError: false }, { cwd });
  return r ? r.content[0].text : text;
};
const text = (p) => readFileSync(`${cwd}/${p}`, "utf8");
const read = (p, extra = {}, body = text(p)) => result("read", { path: p, ...extra }, body);
const long = "src/long.rs";

fresh();
result("mcp__wiki__search", {}, "long  src/long.rs  Long\n  src/long.rs:5-7  step_1  pub fn step_1()\n");
const outline = read(long);
assert.match(outline, /^\[wiki: outline\] src\/long\.rs has \d+ lines/);
assert.match(outline, /Listed by wiki search:\n  5-7  step_1/);
assert.match(outline, /pub fn step_9\b/);
assert.equal(read(long), text(long)); // asked again: the text
assert.equal(read("src/lib.rs"), text("src/lib.rs")); // short
assert.equal(read("notes.md"), text("notes.md")); // no code

fresh();
assert.match(read(`${cwd}/${long}`, {}, text(long)), /^\[wiki: outline\] src\/long\.rs/); // absolute path
assert.equal(read(long, { offset: 9, limit: 900 }), text(long)); // a limit is never touched
const rest = text(long).split("\n").slice(8).join("\n");
const cut = read(long, { offset: 9 }, rest).split("\n");
assert.equal(cut.length, 402);
assert.match(cut[401], /^\[wiki: cut\] Lines 9-408 of src\/long\.rs\. Use offset=409 to continue/);
const end = "x\n".repeat(440);
assert.equal(read(long, { offset: 9 }, end), end); // little is left: all of it

fresh();
{
  const r = handler(
    { toolName: "read", input: { path: long }, content: [{ type: "text", text: text(long) }], isError: false },
    { cwd: `${cwd}/src` },
  );
  assert.equal(r, undefined); // no wiki there: the read as it was
}
fresh();
assert.equal(read("src/regs.h"), text("src/regs.h")); // macros stand in no outline: the text
assert.match(read("src/huge.rs"), /more items from line \d+; read on from there with offset and limit/);
const asked = (input, extra, where = cwd) =>
  handler({ toolName: "read", input, content: [{ type: "text", text: rest }], isError: false, ...extra }, { cwd: where });
assert.ok(asked({ path: long, offset: 9 }, {}));
assert.equal(asked({ path: long, offset: 9 }, { parentToolCallId: "1" }), undefined); // a script's read
assert.equal(asked({ path: long }, { parentToolCallId: "1" }), undefined);
assert.equal(asked({ path: "long.rs", offset: 9 }, {}, `${cwd}/src`), undefined); // no wiki there
assert.equal(asked({ path: `../${long}`, offset: 9 }, {}, `${cwd}/other`), undefined); // outside the project

assert.equal(read("long.rs"), text("long.rs")); // ignored by git: not src/long.rs's outline

fresh();
const search = "long  src/long.rs  Long\n  src/long.rs:5-7  step_1  pub fn step_1()\n";
result("mcp__wiki__search", {}, search);
result("edit", { path: long }, "ok");
assert.doesNotMatch(read(long), /Listed by wiki search/); // the lines may have moved

fresh();
writeFileSync(`${cwd}/${long}`, `// new\n${text(long)}`);
utimesSync(`${cwd}/${long}`, 1e9, 1e9);
assert.equal(read(long), text(long)); // changed since the index, whatever its mtime says
console.log("ok");
