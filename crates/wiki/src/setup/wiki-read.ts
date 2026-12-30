// Answers the first whole read of a long code file with its wiki outline (installed by wiki setup --read-outline).
// Asked for the same file again, it gives the text. A read with an offset and no limit gives LINES lines;
// a read with a limit is never touched. Without a wiki, or on any failure, the read stays as it was.
import { execFileSync } from "node:child_process";
import { readFileSync, statSync } from "node:fs";
import path from "node:path";
import type { ExtensionAPI } from "@earendil-works/pi-coding-agent";

const LINES = 400;
const OUTLINE_TOKENS = "4000";
const CODE = /\.(<ext>)$/;
// A symbol line of an outline.
const SYMBOL = /^\s*\d+-\d+  /gm;
// A symbol line of a wiki search answer.
const RANGE = /^\s+(?:also defined: )?([\w./+@-]+\.\w+):(\d+)-(\d+)  (.*)$/gm;

export default function (pi: ExtensionAPI) {
  const asked = new Set<string>(); // files already answered once: the next read gets the text
  const found = new Map<string, Map<string, string>>(); // file -> line range -> symbol, from searches

  pi.on("tool_result", (event, ctx) => {
    // A read by a script of the model (`parentToolCallId`) is data, not something to look at.
    if (event.isError || event.parentToolCallId || event.content.some((c) => c.type !== "text")) return;
    const text = event.content.map((c) => (c.type === "text" ? c.text : "")).join("");
    if (/wiki.*search$/.test(event.toolName)) {
      for (const [, file, from, to, symbol] of text.matchAll(RANGE)) {
        if (!found.has(file)) found.set(file, new Map());
        found.get(file)!.set(`${from}-${to}`, symbol.slice(0, 120));
      }
      return;
    }
    if (!["read", "edit", "write"].includes(event.toolName)) return;
    const full = path.resolve(ctx.cwd, String(event.input.path));
    const file = path.relative(ctx.cwd, full).split(path.sep).join("/");
    if (event.toolName !== "read") {
      found.delete(file); // its lines may have moved
      return;
    }
    if (event.input.limit) return;
    if (!CODE.test(file) || file.startsWith("../") || path.isAbsolute(file)) return;
    let indexed: number;
    try {
      indexed = statSync(path.join(ctx.cwd, "<out>", "items.json")).mtimeMs;
    } catch {
      return;
    }
    const answer = (t: string) => ({ content: [{ type: "text" as const, text: t }] });

    const offset = Number(event.input.offset ?? 0);
    if (offset > 1) {
      const lines = text.split("\n");
      if (lines.length <= LINES + 50) return;
      const next = offset + LINES;
      return answer(
        `${lines.slice(0, LINES).join("\n")}\n\n[wiki: cut] Lines ${offset}-${next - 1} of ${file}. ` +
          `Use offset=${next} to continue, with limit for more than ${LINES} lines.`,
      );
    }
    if (asked.has(file)) return;
    asked.add(file);
    try {
      // The outline may be older than the file. ctime: a copy or a move can bring an old mtime along.
      if (statSync(full).ctimeMs > indexed) return;
      const count = readFileSync(full, "utf8").split("\n").length;
      if (count <= LINES) return;
      const page = execFileSync(
        "<cmd>",
        ["page", file, "--max-tokens", OUTLINE_TOKENS, "--dir", path.join(ctx.cwd, "<out>")],
        { encoding: "utf8", timeout: 5000, stdio: ["ignore", "pipe", "ignore"] },
      );
      // For a file it does not know, wiki may answer with another one whose path ends the same.
      if (!page.split("\n")[1]?.startsWith(`${file}  `)) return;
      if ((page.match(SYMBOL) ?? []).length < 2) return; // nothing to choose from
      const outline = page.replace(/ — pass max_tokens: \d+ for all$/m, "; read on from there with offset and limit");
      const ranges = [...(found.get(file) ?? [])].map(([range, symbol]) => `  ${range}  ${symbol}\n`).join("");
      const out =
        `[wiki: outline] ${file} has ${count} lines, so here is its outline. Read the lines you need with ` +
        `offset and limit; read the file again without them to get the text.\n` +
        (ranges && `Listed by wiki search:\n${ranges}`) +
        outline;
      if (out.length < text.length * 0.7) return answer(out);
    } catch {
      return;
    }
  });
}
