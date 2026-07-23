#!/usr/bin/env node
'use strict';

const { spawnSync } = require('node:child_process');
const { existsSync } = require('node:fs');
const { join } = require('node:path');

const BINARY_NAME = "litellm-reporter";
const exe = process.platform === 'win32' ? `${BINARY_NAME}.exe` : BINARY_NAME;
const bin = join(__dirname, `${BINARY_NAME}-bin`, exe);

function runCli({
  binary = bin,
  args = process.argv.slice(2),
  exists = existsSync,
  spawn = spawnSync,
  report = (message) => console.error(message),
} = {}) {
  if (!exists(binary)) {
    report(`${BINARY_NAME} native binary was not found. Try reinstalling ${BINARY_NAME}.`);
    return 1;
  }

  const result = spawn(binary, args, { stdio: 'inherit' });
  if (result.error) {
    report(result.error.message);
    return 1;
  }
  return result.status ?? 1;
}

if (require.main === module) {
  process.exit(runCli());
}

module.exports = {
  binaryPath: bin,
  runCli,
};
