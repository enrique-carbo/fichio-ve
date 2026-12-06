import { writeFileSync } from "node:fs";

const tag = process.env.TAG ?? "v0.1.0-pre.1";
const version = tag.replace(/^v/, "");
writeFileSync("tauri.pre.json", JSON.stringify({ version }));
console.log(`Pre-release version: ${version}`);
