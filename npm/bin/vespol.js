#!/usr/bin/env node
// A thin wrapper: fetches the vespol binary for this machine once, then runs it.
const fs = require('fs');
const os = require('os');
const path = require('path');
const { spawnSync } = require('child_process');

const version = require('../package.json').version;
const targets = {
  'darwin-arm64': 'aarch64-apple-darwin',
  'darwin-x64': 'x86_64-apple-darwin',
  'linux-arm64': 'aarch64-unknown-linux-musl',
  'linux-x64': 'x86_64-unknown-linux-musl',
  'win32-x64': 'x86_64-pc-windows-msvc',
};

async function binary() {
  const target = targets[`${process.platform}-${process.arch}`];
  if (!target) throw new Error(`no vespol binary for ${process.platform} ${process.arch} yet`);
  const windows = process.platform === 'win32';
  const dir = path.join(os.homedir(), '.vespol', 'bin', version);
  const file = path.join(dir, windows ? 'vespol.exe' : 'vespol');
  if (fs.existsSync(file)) return file;

  const archive = `vespol-${target}.${windows ? 'zip' : 'tar.gz'}`;
  const url = `https://github.com/KarinaKKarinaK/vespol/releases/download/v${version}/${archive}`;
  process.stderr.write(`vespol: downloading ${archive}\n`);
  const res = await fetch(url);
  if (!res.ok) throw new Error(`could not download ${url} (${res.status})`);
  fs.mkdirSync(dir, { recursive: true });
  const packed = path.join(dir, archive);
  fs.writeFileSync(packed, Buffer.from(await res.arrayBuffer()));
  // tar ships with macOS, Linux and Windows 10 and later, and reads zip there.
  const unpack = spawnSync('tar', ['-xf', packed, '-C', dir], { stdio: 'inherit' });
  fs.rmSync(packed);
  if (unpack.status !== 0 || !fs.existsSync(file)) throw new Error('could not unpack the download');
  if (!windows) fs.chmodSync(file, 0o755);
  return file;
}

binary()
  .then((file) => {
    const run = spawnSync(file, process.argv.slice(2), { stdio: 'inherit' });
    process.exit(run.status === null ? 1 : run.status);
  })
  .catch((e) => {
    process.stderr.write(`vespol: ${e.message}\n`);
    process.exit(1);
  });
