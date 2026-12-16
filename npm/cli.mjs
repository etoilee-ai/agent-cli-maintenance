#!/usr/bin/env node
import { spawn, spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { constants } from 'node:os';
import { executablePath } from './index.mjs';
import { display, doctorPath, help, offerReport, palette, summary } from './terminal.mjs';

const [op, ...args] = process.argv.slice(2);
const ui = palette();
if (op === 'doctor' || op === 'fix') {
  // Scope the adjustment to this CLI process. Every probe, plan and update in
  // a repair must see the same PATH, including the per-launcher overrides.
  const original = doctorPath(process.env);
  if (original !== undefined) process.env.PATH = original;
}
if (op === 'fix') {
  const { interactiveFix } = await import('./fix.mjs');
  await interactiveFix(args);
} else if (op === 'doctor' && args.length === 1 && ['--help', '-h'].includes(args[0])) {
  console.log(help(ui));
} else if (op === 'doctor' && (args.includes('--human') || args.includes('--interactive'))) {
  await doctor();
} else if (
  ['--help', '-h'].includes(op) &&
  (!args.length || (args.length === 1 && ['--human', '--json'].includes(args[0])))
) {
  if (args[0] === '--human' || (!args.length && process.stdout.isTTY)) console.log(help(ui));
  else {
    try {
      const result = spawnSync(executablePath(), ['--help'], { encoding: 'utf8' });
      if (result.error) throw result.error;
      if (result.status !== 0) throw new Error('Unable to read native help.');
      console.log(
        JSON.stringify({
          ...JSON.parse(result.stdout),
          fix: 'fix <codex|claude-code> [--npm-target X.Y.Z] (interactive terminal only)',
          human: 'doctor [codex|claude-code] [--probe] --human',
          interactive: 'doctor <codex|claude-code> [--probe] --interactive',
        }),
      );
    } catch (error) {
      console.error(display(error.message));
      process.exitCode = 1;
    }
  }
} else {
  forward();
}

async function doctor() {
  const { run } = await import('./client.mjs');
  const agents = args.filter(a => !a.startsWith('--'));
  const probe = args.includes('--probe');
  const interactive = args.includes('--interactive');
  if (
    (interactive ? agents.length !== 1 : agents.length > 1) ||
    agents.some(a => !['codex', 'claude-code'].includes(a)) ||
    args.length !== agents.length + 1 + Number(probe)
  ) {
    console.error(interactive
      ? 'Usage: agent-cli-maintenance doctor <codex|claude-code> [--probe] --interactive'
      : 'Usage: agent-cli-maintenance doctor [codex|claude-code] [--probe] --human');
    process.exitCode = 2;
    return;
  }
  const controller = new AbortController();
  const cancel = () => controller.abort();
  process.on('SIGINT', cancel);
  process.on('SIGTERM', cancel);
  try {
    const reports = [];
    const { name, version } = JSON.parse(readFileSync(new URL('../package.json', import.meta.url)));
    for (const agent of agents.length ? agents : ['codex', 'claude-code']) {
      const result = await run('doctor', agent, { probe, signal: controller.signal });
      if (result.kind === 'error') throw new Error(result.error.error + ' — ' + result.error.detail);
      if (!result.ok) throw new Error('Doctor could not complete the check.');
      if (interactive) {
        if (!process.stdin.isTTY || !process.stdout.isTTY) return console.log(JSON.stringify(result.value));
        const { createInterface } = await import('node:readline/promises');
        const terminal = createInterface({ input: process.stdin, output: process.stdout });
        terminal.on('SIGINT', cancel);
        terminal.on('close', cancel);
        try {
          await offerReport(result.value, {
            ui, print: line => console.log(line),
            ask: question => terminal.question(question, { signal: controller.signal }),
          });
        } finally {
          terminal.close();
        }
        return;
      }
      reports.push(summary(result.value, ui, 'npx ' + name + '@' + version));
    }
    console.log(reports.join('\n\n'));
  } catch (error) {
    console.error(
      palette(process.stderr).error(controller.signal.aborted ? 'Cancelled.' : display(error.message)),
    );
    process.exitCode = 1;
  } finally {
    process.off('SIGINT', cancel);
    process.off('SIGTERM', cancel);
  }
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
    child.on('error', error => {
      console.error(error.message);
      process.exitCode = 1;
    });
    child.on('exit', (code, signal) => {
      process.exitCode = code ?? 128 + (constants.signals[signal] ?? 1);
    });
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
