#!/usr/bin/env node
import { createHash, timingSafeEqual } from "node:crypto";
import { createReadStream } from "node:fs";
import { lstat, readFile, readdir, rename, writeFile } from "node:fs/promises";
import {
  dirname,
  isAbsolute,
  join,
  relative,
  resolve,
  sep,
} from "node:path";
import process from "node:process";

const MANIFEST_NAME = "SHA256SUMS";
const IGNORED = new Set([
  MANIFEST_NAME,
  `${MANIFEST_NAME}.sig`,
  `${MANIFEST_NAME}.asc`,
  ".DS_Store",
]);
const LINE = /^([0-9a-f]{64})  (.+)$/;

function usage() {
  return `Usage:
  node bin/release-checksums.mjs generate <artifact-dir> [--output <file>]
  node bin/release-checksums.mjs verify <SHA256SUMS> [--dir <artifact-dir>]

generate writes deterministic SHA-256 lines sorted by artifact filename.
verify checks every listed artifact, fails on missing/tampered files and rejects
absolute, parent-traversal, duplicate or malformed manifest entries.`;
}

function parseArgs(argv) {
  const [command, ...rest] = argv;
  const positional = [];
  let output = null;
  let dir = null;
  for (let index = 0; index < rest.length; index += 1) {
    const arg = rest[index];
    if (arg === "--help" || arg === "-h") {
      return { help: true };
    }
    if (arg === "--output" || arg === "--dir") {
      const value = rest[index + 1];
      if (!value) throw new Error(`${arg} requires a value`);
      if (arg === "--output") output = value;
      else dir = value;
      index += 1;
      continue;
    }
    if (arg.startsWith("-")) throw new Error(`unknown option: ${arg}`);
    positional.push(arg);
  }
  return { command, positional, output, dir };
}

async function sha256File(path) {
  return await new Promise((resolveHash, reject) => {
    const hash = createHash("sha256");
    const stream = createReadStream(path);
    stream.on("error", reject);
    stream.on("data", (chunk) => hash.update(chunk));
    stream.on("end", () => resolveHash(hash.digest("hex")));
  });
}

function sortNames(names) {
  return [...names].sort((left, right) =>
    left < right ? -1 : left > right ? 1 : 0,
  );
}

async function generate(artifactDir, outputArg) {
  if (!artifactDir) throw new Error("generate requires an artifact directory");
  const directory = resolve(artifactDir);
  const info = await lstat(directory).catch(() => null);
  if (!info?.isDirectory()) {
    throw new Error(`artifact directory does not exist: ${artifactDir}`);
  }
  const output = resolve(outputArg ?? join(directory, MANIFEST_NAME));
  const entries = await readdir(directory, { withFileTypes: true });
  const names = sortNames(
    entries
      .filter((entry) => !IGNORED.has(entry.name))
      .filter((entry) => resolve(directory, entry.name) !== output)
      .map((entry) => entry.name),
  );
  if (names.length === 0) {
    throw new Error("artifact directory contains no release artifacts");
  }
  const lines = [];
  for (const name of names) {
    const path = join(directory, name);
    const fileInfo = await lstat(path);
    if (fileInfo.isSymbolicLink() || !fileInfo.isFile()) {
      throw new Error(`release artifacts must be regular files: ${name}`);
    }
    lines.push(`${await sha256File(path)}  ${name}`);
  }
  const content = `${lines.join("\n")}\n`;
  const temporary = `${output}.tmp-${process.pid}`;
  await writeFile(temporary, content, { encoding: "utf8", mode: 0o644 });
  await rename(temporary, output);
  console.log(`wrote ${output} (${lines.length} artifact(s))`);
}

function safeRelativePath(base, value) {
  if (!value || value.includes("\0") || isAbsolute(value)) {
    throw new Error(`unsafe manifest path: ${JSON.stringify(value)}`);
  }
  const normalized = value.replaceAll("\\", "/");
  const segments = normalized.split("/");
  if (segments.some((segment) => !segment || segment === "." || segment === "..")) {
    throw new Error(`unsafe manifest path: ${JSON.stringify(value)}`);
  }
  const target = resolve(base, ...segments);
  const checked = relative(base, target);
  if (!checked || checked.startsWith(`..${sep}`) || checked === ".." || isAbsolute(checked)) {
    throw new Error(`manifest path escapes artifact directory: ${JSON.stringify(value)}`);
  }
  return target;
}

async function verify(manifestArg, directoryArg) {
  if (!manifestArg) throw new Error("verify requires a SHA256SUMS path");
  const manifestPath = resolve(manifestArg);
  const directory = resolve(directoryArg ?? dirname(manifestPath));
  const manifestInfo = await lstat(manifestPath).catch(() => null);
  if (!manifestInfo?.isFile()) {
    throw new Error(`manifest does not exist: ${manifestArg}`);
  }
  const text = await readFile(manifestPath, "utf8");
  const seen = new Set();
  const failures = [];
  let count = 0;
  for (const [index, raw] of text.split(/\r?\n/).entries()) {
    const line = raw.trimEnd();
    if (!line) continue;
    const match = LINE.exec(line);
    if (!match) {
      failures.push(`line ${index + 1}: malformed checksum line`);
      continue;
    }
    const [, expectedHex, relativePath] = match;
    let target;
    try {
      target = safeRelativePath(directory, relativePath);
    } catch (error) {
      failures.push(`line ${index + 1}: ${error.message}`);
      continue;
    }
    if (seen.has(relativePath)) {
      failures.push(`line ${index + 1}: duplicate path ${relativePath}`);
      continue;
    }
    seen.add(relativePath);
    count += 1;
    const info = await lstat(target).catch(() => null);
    if (!info?.isFile() || info.isSymbolicLink()) {
      failures.push(`${relativePath}: missing or not a regular file`);
      continue;
    }
    const actualHex = await sha256File(target);
    const expected = Buffer.from(expectedHex, "hex");
    const actual = Buffer.from(actualHex, "hex");
    if (expected.length !== actual.length || !timingSafeEqual(expected, actual)) {
      failures.push(`${relativePath}: checksum mismatch`);
    }
  }
  if (count === 0 && failures.length === 0) {
    failures.push("manifest contains no checksum entries");
  }
  if (failures.length > 0) {
    for (const failure of failures) console.error(`ERROR: ${failure}`);
    throw new Error(`verification failed (${failures.length} error(s))`);
  }
  console.log(`verified ${count} artifact(s) in ${directory}`);
}

try {
  const parsed = parseArgs(process.argv.slice(2));
  if (parsed.help || !parsed.command) {
    console.log(usage());
    process.exitCode = parsed.help ? 0 : 2;
  } else if (parsed.command === "generate") {
    if (parsed.positional.length !== 1) throw new Error("generate expects one artifact directory");
    await generate(parsed.positional[0], parsed.output);
  } else if (parsed.command === "verify") {
    if (parsed.positional.length !== 1) throw new Error("verify expects one manifest path");
    await verify(parsed.positional[0], parsed.dir);
  } else {
    throw new Error(`unknown command: ${parsed.command}`);
  }
} catch (error) {
  console.error(`ERROR: ${error.message}`);
  if (!process.exitCode) process.exitCode = 1;
}
