'use strict';

const assert = require('node:assert/strict');
const { mkdtempSync, writeFileSync } = require('node:fs');
const { tmpdir } = require('node:os');
const { join } = require('node:path');
const test = require('node:test');

const {
  artifactName,
  cargoTarget,
  platformKey,
  releaseBaseUrl,
  sha256,
  verifyChecksum,
} = require('../npm/postinstall.cjs');

test('maps supported platforms to Rust targets', () => {
  assert.equal(platformKey('darwin', 'arm64'), 'darwin-arm64');
  assert.equal(cargoTarget('darwin', 'arm64'), 'aarch64-apple-darwin');
  assert.equal(cargoTarget('darwin', 'x64'), 'x86_64-apple-darwin');
  assert.equal(cargoTarget('linux', 'x64'), 'x86_64-unknown-linux-musl');
  assert.equal(cargoTarget('linux', 'arm64'), 'aarch64-unknown-linux-musl');
  assert.equal(cargoTarget('win32', 'x64'), 'x86_64-pc-windows-msvc');
  assert.equal(cargoTarget('win32', 'arm64'), 'aarch64-pc-windows-msvc');
});

test('rejects unsupported platforms', () => {
  assert.throws(() => cargoTarget('linux', 'arm'), /Unsupported platform/);
});

test('formats artifact names and release URLs', () => {
  assert.equal(artifactName('x86_64-unknown-linux-musl'), 'litellm-reporter-x86_64-unknown-linux-musl.tar.xz');
  assert.equal(artifactName('aarch64-unknown-linux-musl'), 'litellm-reporter-aarch64-unknown-linux-musl.tar.xz');
  assert.equal(artifactName('x86_64-pc-windows-msvc'), 'litellm-reporter-x86_64-pc-windows-msvc.zip');
  assert.equal(artifactName('aarch64-pc-windows-msvc'), 'litellm-reporter-aarch64-pc-windows-msvc.zip');
  assert.equal(releaseBaseUrl('1.2.3'), 'https://github.com/doggy8088/litellm-reporter/releases/download/v1.2.3');
});

test('verifies sha256 checksums', () => {
  const dir = mkdtempSync(join(tmpdir(), 'litellm-reporter-'));
  const file = join(dir, 'sample.txt');
  writeFileSync(file, 'hello');
  const digest = sha256(file);
  verifyChecksum(file, `${digest}  sample.txt`);
  assert.throws(() => verifyChecksum(file, '0'.repeat(64)), /Checksum mismatch/);
  assert.throws(() => verifyChecksum(file, 'not-a-checksum'), /Invalid checksum file format/);
});
