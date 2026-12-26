import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdtemp, readFile, rm, unlink, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const script = fileURLToPath(new URL("../bin/release-checksums.mjs", import.meta.url));

function run(...args) {
  return spawnSync(process.execPath, [script, ...args], { encoding: "utf8" });
}

function sha256(value) {
  return createHash("sha256").update(value).digest("hex");
}

async function fixture(t) {
  const dir = await mkdtemp(join(tmpdir(), "lieshees-release-"));
  t.after(() => rm(dir, { recursive: true, force: true }));
  await writeFile(join(dir, "b.txt"), "bravo");
  await writeFile(join(dir, "a.bin"), "alpha");
  return dir;
}

test("generate writes deterministic sorted checksums and verify accepts them", async (t) => {
  const dir = await fixture(t);
  const first = run("generate", dir);
  assert.equal(first.status, 0, first.stderr);
  const manifestPath = join(dir, "SHA256SUMS");
  const firstText = await readFile(manifestPath, "utf8");
  assert.equal(
    firstText,
    `${sha256("alpha")}  a.bin\n${sha256("bravo")}  b.txt\n`,
  );

  const second = run("generate", dir);
  assert.equal(second.status, 0, second.stderr);
  assert.equal(await readFile(manifestPath, "utf8"), firstText);
  assert.equal(firstText.includes("SHA256SUMS"), false);

  const verified = run("verify", manifestPath);
  assert.equal(verified.status, 0, verified.stderr);
  assert.match(verified.stdout, /verified 2 artifact\(s\)/);
});

test("verify fails on tampered or missing artifacts", async (t) => {
  const dir = await fixture(t);
  assert.equal(run("generate", dir).status, 0);
  const manifestPath = join(dir, "SHA256SUMS");

  await writeFile(join(dir, "a.bin"), "tampered");
  const tampered = run("verify", manifestPath);
  assert.notEqual(tampered.status, 0);
  assert.match(tampered.stderr, /a\.bin: checksum mismatch/);

  await unlink(join(dir, "b.txt"));
  const missing = run("verify", manifestPath);
  assert.notEqual(missing.status, 0);
  assert.match(missing.stderr, /b\.txt: missing or not a regular file/);
});

test("verify rejects unsafe, duplicate, and malformed manifest entries", async (t) => {
  const dir = await fixture(t);
  const manifestPath = join(dir, "custom-checksums");
  const digest = sha256("alpha");

  await writeFile(manifestPath, `${digest}  ../outside.txt\n`);
  const traversal = run("verify", manifestPath);
  assert.notEqual(traversal.status, 0);
  assert.match(traversal.stderr, /unsafe manifest path|escapes artifact directory/);

  await writeFile(manifestPath, `${digest}  a.bin\n${digest}  a.bin\n`);
  const duplicate = run("verify", manifestPath);
  assert.notEqual(duplicate.status, 0);
  assert.match(duplicate.stderr, /duplicate path a\.bin/);

  await writeFile(manifestPath, "not-a-checksum\n");
  const malformed = run("verify", manifestPath);
  assert.notEqual(malformed.status, 0);
  assert.match(malformed.stderr, /malformed checksum line/);
});
