#!/usr/bin/env node
import { spawn } from 'node:child_process';
import { constants } from 'node:os';
import { executablePath } from './index.mjs';

if (process.argv[2] === 'fix') {
  const { interactiveFix } = await import('./fix.mjs');
  await interactiveFix(process.argv.slice(3));
} else {
  forward();
}

function forward() {
  try {
    const child = spawn(executablePath(), process.argv.slice(2), { stdio: 'inherit' });
    // On Windows a console Ctrl-C already reaches the child. kill('SIGINT')
    // there would forcibly terminate it before its maintenance cleanup finishes.
    process.on('SIGINT', () => {
      if (process.platform !== 'win32') child.kill('SIGINT');
    });
    process.on('SIGTERM', () => child.kill('SIGTERM'));
    child.on('error', (error) => {
      console.error(error.message);
      process.exitCode = 1;
    });
    child.on('exit', (code, signal) => {
      process.exitCode = code ?? (128 + (constants.signals[signal] ?? 1));
    });
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
