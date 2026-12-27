// Writes THIRD-PARTY.txt: every open source part of Diver, with its licence.
// Run from the project folder: node tools/credits.mjs
import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

const texts = (dir) =>
  readdirSync(dir)
    .filter((f) => /^(licen[cs]e|copying|notice|unlicense)/i.test(f) && !/\.(rs|js|ts|json)$/i.test(f))
    .flatMap((f) => {
      try {
        return [readFileSync(join(dir, f), "utf8").replace(/\r\n/g, "\n").trim()];
      } catch {
        return []; // A folder of licences.
      }
    });

const parts = [];
const args = ["metadata", "--format-version", "1", "--offline", "--filter-platform", "x86_64-pc-windows-gnu"];
const meta = JSON.parse(execFileSync("cargo", args, { encoding: "utf8", maxBuffer: 1 << 28 }));
for (const p of meta.packages) {
  if (!p.source) continue; // Our own crates.
  parts.push({ name: `${p.name} ${p.version}`, licence: p.license ?? "see text", link: p.repository ?? "", texts: texts(dirname(p.manifest_path)) });
}
const modules = "apps/desktop/node_modules";
for (const name of ["react", "react-dom", "scheduler", "@tauri-apps/api", "tailwindcss"]) {
  const dir = join(modules, name);
  if (!existsSync(dir)) continue;
  const p = JSON.parse(readFileSync(join(dir, "package.json"), "utf8"));
  const link = typeof p.repository === "string" ? p.repository : (p.repository?.url ?? "");
  parts.push({ name: `${name} ${p.version}`, licence: p.license, link: link.replace(/^git\+/, ""), texts: texts(dir) });
}
parts.sort((a, b) => a.name.localeCompare(b.name));

const seen = new Map();
for (const p of parts) for (const t of p.texts) if (t) seen.set(t, [...(seen.get(t) ?? []), p.name]);
const line = "-".repeat(78);
const list = parts.map((p) => `${p.name}\n    ${p.licence}${p.link ? `\n    ${p.link}` : ""}`).join("\n");
const body = [...seen].map(([t, names]) => `${line}\n${names.join(", ")}\n${line}\n\n${t}\n`).join("\n");
writeFileSync(
  "THIRD-PARTY.txt",
  `Diver uses the open source software below. Thank you to everyone who made it.\nThe source of each part is at the address next to it.\n\n${list}\n\n\nLICENCE TEXTS\n\n${body}`,
);
const bare = parts.filter((p) => !p.texts.length).length;
console.log(`${parts.length} parts, ${seen.size} different texts, ${bare} without a text of their own`);
console.log([...new Set(parts.map((p) => p.licence))].sort().join(" | "));
