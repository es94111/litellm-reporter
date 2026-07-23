'use strict';

const assert = require('node:assert/strict');
const test = require('node:test');

const { runCli } = require('../npm/cli.cjs');
const { expectedReleaseUrls } = require('../npm/prepublish-check.cjs');
const { TARGETS } = require('../npm/postinstall.cjs');

test('reports a missing native binary with exit code one', () => {
  const messages = [];
  const status = runCli({
    binary: '/synthetic/missing/litellm-reporter',
    exists: () => false,
    report: (message) => messages.push(message),
  });
  assert.equal(status, 1);
  assert.match(messages[0], /native binary was not found/);
});

test('forwards the native process exit code and arguments', () => {
  let invocation;
  const status = runCli({
    binary: '/synthetic/litellm-reporter',
    args: ['generate', '--day', 'yesterday'],
    exists: () => true,
    spawn: (binary, args, options) => {
      invocation = { binary, args, options };
      return { status: 37 };
    },
  });
  assert.equal(status, 37);
  assert.deepEqual(invocation, {
    binary: '/synthetic/litellm-reporter',
    args: ['generate', '--day', 'yesterday'],
    options: { stdio: 'inherit' },
  });
});

test('requires an archive and checksum for all six targets', () => {
  assert.equal(Object.keys(TARGETS).length, 6);
  const urls = expectedReleaseUrls('0.1.0');
  assert.equal(urls.length, 12);
  for (const target of Object.values(TARGETS)) {
    assert.equal(urls.filter((url) => url.includes(target)).length, 2);
    assert.ok(urls.some((url) => url.endsWith(`${target}.${target.includes('windows') ? 'zip' : 'tar.xz'}`)));
    assert.ok(urls.some((url) => url.endsWith(`${target}.${target.includes('windows') ? 'zip' : 'tar.xz'}.sha256`)));
  }
});
