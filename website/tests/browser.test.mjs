import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';

// Exercise the built page offline, including the state between reports. No
// browser package or live npm request is needed. Set DOCTOR_CHROME to opt in.
async function exercise(agent) {
  const codex = agent === 'codex';
  const provider = codex ? 'Codex' : 'Claude Code';
  const cmd = codex ? 'codex' : 'claude';
  const other = codex ? 'claude-code' : 'codex';
  const otherName = codex ? 'Claude Code' : 'Codex';
  const pkg = codex ? '@openai/codex' : '@anthropic-ai/claude-code';
  const query = (selector) => document.querySelector(selector);
  const text = () => query('.checker').innerText;
  const expect = (s) => {
    if (!text().includes(s)) throw Error('Missing ' + s + ' in ' + text());
  };
  const press = (s) => {
    const button = [...document.querySelectorAll('button')].find(
      (b) => b.getClientRects().length && b.textContent.trim().startsWith(s),
    );
    if (!button) throw Error('Missing button ' + s + ' in ' + text());
    button.click();
  };
  const chinese = document.documentElement.lang === 'zh-CN';
  const check = (value) => {
    if (query('#input-error').dataset.summary)
      press(chinese ? '粘贴新报告' : 'Paste a new report');
    if (query('#json').hidden) press(chinese ? '手动粘贴' : 'Paste manually');
    query('#json').value = value;
    query('#json').dispatchEvent(new Event('input'));
    press(chinese ? '分析结果' : 'Analyze results');
  };
  const npm = {
    path: '~/bin/' + cmd,
    method: 'npm',
    version: '1.0.0',
    selected: true,
    on_path: true,
    problem: null,
    owner: null,
  };
  const native = { ...npm, path: '~/.local/bin/' + cmd, method: 'native' };
  const json = (rows, extra = {}) =>
    JSON.stringify({
      provider,
      os: 'macos',
      arch: 'aarch64',
      probed: true,
      selection_problem: null,
      automatic_update: true,
      manual_reason: null,
      findings: [],
      launchers: rows,
      ...extra,
    });
  const report = (rows, extra) => check(json(rows, extra));
  const select = (i) => document.querySelectorAll('.shell-picker input')[i].click();
  let requests = 0;
  window.fetch = async (url) => {
    requests++;
    if (!url.endsWith(pkg.replace('/', '%2f') + '/latest')) throw Error(url);
    return Response.json({ name: pkg, version: '1.2.0' });
  };
  let clipboard;
  let reads = 0;
  Object.defineProperty(navigator, 'clipboard', {
    value: {
      readText: async () => {
        reads++;
        if (!clipboard) throw Error('permission denied');
        return clipboard;
      },
    },
  });
  const paste = async () => {
    press(chinese ? '粘贴并分析' : 'Paste & analyze');
    await new Promise((resolve) => setTimeout(resolve, 0));
  };
  await new Promise((resolve) => window.addEventListener('pageshow', resolve, { once: true }));
  if (reads) throw Error('Unrequested clipboard read');
  const entries = history.length;
  const route = location.pathname + location.search;
  query('nav a[href="#tools"]').click();
  await new Promise((resolve) => setTimeout(resolve, 0));
  if (location.hash !== '#tools' || location.pathname + location.search !== route)
    throw Error('Tools jump changed the checker or demo route');
  if (history.length !== entries) throw Error('Tools jump left a stale checker history entry');
  function checkWindowsNpm() {
    const path = 'C:/Users/dev/npm/node_modules/' + pkg + '/bin/' + cmd + '.exe';
    report([{ ...npm, path, on_path: false }], { os: 'windows', arch: 'x86_64' });
    expect('1.0.0 · ' + (chinese ? '版本检查成功' : 'Version check passed'));
    expect(chinese ? '请确认终端实际运行' : 'Confirm which copy your terminal runs');
    expect('Get-Command ' + cmd + ' -All');
    expect('node_modules');
    press(chinese ? '清空并重新开始' : 'Clear & start over');
  }
  if (chinese) {
    expect('选中了较旧版本');
    if (query('#sample-links').hidden || query('.language').search !== '?demo=1')
      throw Error('Missing demo links');
    press('查看完整报告');
    expect('已检查版本');
    press('检查本机安装');
    if (!query('#sample-links').hidden || query('.language').search)
      throw Error('Demo links not cleared');
    query('#example').click();
    expect('选中了较旧版本');
    press('检查本机安装');
    checkWindowsNpm();
    await paste();
    expect('无法读取剪贴板');
    check('Agent Doctor / ' + otherName + ' · 1 launcher\nFiles only.');
    expect('复制 ' + otherName + ' 的 JSON 命令');
    if (!query('#input-error code').textContent.endsWith('doctor ' + other))
      throw Error('Invalid retry command');
    query('#probe').click();
    check('invalid');
    expect('JSON 格式无效');
    report([npm]);
    expect('已就绪');
    press('检查更新');
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect('有可用更新');
    expect('1.2.0');
    press('预览更新');
    expect('哪条路径排在第一位');
    select(0);
    expect('fix ' + agent + ' --npm-target 1.2.0');
    expect('输入 UPDATE');
    expect('按回车键取消');
    press('已更新，验证版本');
    report([{ ...npm, version: '1.1.0' }]);
    expect('更新未完成');
    expect('目标版本');
    if (requests !== 1) throw Error('Unexpected registry requests');
    return;
  }
  checkWindowsNpm();
  await paste();
  expect('Clipboard unavailable');
  check('Agent Doctor / ' + otherName + ' · 1 launcher\nFiles only.');
  expect('Copy ' + otherName + ' JSON command');
  const retry = () => query('#input-error code').textContent;
  if (!retry().endsWith('doctor ' + other)) throw Error(retry());
  query('#probe').click();
  if (!retry().endsWith('doctor ' + other + ' --probe')) throw Error(retry());
  check('Agent Doctor / ' + otherName + '\n✓ Report ready · Files only\n~/bin/tool');
  expect('Copy ' + otherName + ' JSON command');
  if (!retry().endsWith('doctor ' + other) || query('#probe').checked) throw Error(retry());
  query('#probe').click();
  report([native]);
  expect('View full report');
  press('Review native update');
  select(1);
  press('Review PATH order');
  expect('Copy test command');
  if (text().includes('fix ' + agent)) throw Error('Wrong path unlocked the updater');
  select(2);
  press('Fix PATH');
  expect('This session only.');
  press('← Back');
  press('Start new check');
  report([{ ...native, on_path: false }]);
  press('Fix PATH');
  expect('type -a ' + cmd);
  press('Recheck setup');
  report([native]);
  select(0);
  expect('back on PATH');
  press('Finish');
  report([native, { ...npm, version: '1.2.0', selected: false }], {
    findings: [{ code: 'older_selected_version', severity: 'warning', launcher: null }],
  });
  press('Choose a version');
  select(1);
  expect('Your shell uses the newer version');
  expect('Keep npm 1.2.0');
  if (text().includes('Copy test command') || text().includes('fix ' + agent))
    throw Error('Alternate shell result exposed a repair');
  press('Review ' + (codex ? 'Standalone' : 'Native'));
  expect('Copy test command');
  select(0);
  expect('Which copy do you want to use?');
  select(1);
  press('Keep npm 1.2.0');
  clipboard = json([npm]);
  await paste();
  expect(provider + ' is ready');
  press('View full report');
  press('Recheck setup');
  report([npm]);
  expect('Same path and version');
  expect('Check for updates');
  press('View changes');
  if (text().includes('Expected a newer version')) throw Error('Unexpected update advice');
  press('Clear & start over');
  report([native], { automatic_update: false, manual_reason: 'custom_path' });
  press('Review native update');
  expect('AGENT_CLI_' + cmd.toUpperCase() + '_PATH');
  press('← Back');
  press('Start new check');
  await paste();
  if (reads !== 3) throw Error('Unexpected clipboard reads');
  if (requests) throw Error('Unexpected registry access');
  press('Check for updates');
  await new Promise((resolve) => setTimeout(resolve, 20));
  const checkFullReport = () => {
    press('View full report');
    query('.more-actions > summary').click();
    const update = [...document.querySelectorAll('.more-actions details summary')].find(
      (s) => s.textContent === 'Review an update',
    );
    update.click();
    expect('fix ' + agent + ' --npm-target 1.2.0');
    press('← Back to result');
  };
  checkFullReport();
  press('Preview update');
  select(2);
  press('Fix PATH');
  press('Recheck setup');
  report([native]);
  expect('Selected path changed');
  if (text().includes('wasn’t confirmed') || text().includes('--npm-target'))
    throw Error('Applied preview to a different launcher');
  press('Recheck setup');
  report([npm, { ...native, version: '2.0.0', selected: false }], {
    findings: [{ code: 'older_selected_version', severity: 'warning', launcher: null }],
  });
  expect('Older local version selected');
  expect('npm target · 1.2.0');
  if (text().includes('wasn’t confirmed')) throw Error('Preview reported a failed change');
  press('Recheck setup');
  report([npm]);
  expect('Ready to update');
  if (text().includes('Update incomplete')) throw Error('No update attempted');
  press('Preview update');
  select(0);
  expect('fix ' + agent + ' --npm-target 1.2.0');
  expect('type UPDATE');
  expect('press Enter to cancel');
  press('I updated · Verify version');
  report([{ ...npm, version: '1.1.0' }]);
  expect('Update incomplete');
  checkFullReport();
  press('Recheck against 1.2.0');
  query('#probe').click();
  report([{ ...npm, version: null }], { probed: false });
  press('Get version check command');
  report([{ ...npm, version: '1.2.0' }]);
  expect('Confirm in a new terminal');
  select(0);
  press('I see 1.2.0');
  expect('Update verified');
  if (requests !== 1) throw Error('Unexpected registry requests');
  press('Finish');
  report([npm], { automatic_update: false, manual_reason: 'missing_manager' });
  press('Check for updates');
  await new Promise((resolve) => setTimeout(resolve, 20));
  press('Review installer');
  expect('npm not found');
  expect('type -a npm');
  expect('Copy check command');
  if (text().includes('fix ' + agent)) throw Error('Manual plan exposed an update');
  press('← Back');
  press('Back to result');
  press('Start new check');
  clipboard = 'x'.repeat(1024 * 1024 + 1);
  await paste();
  expect('exceeds 1 MiB');
  if (query('#json').value) throw Error('Oversized report retained');
}

for (const path of ['codex', 'claude-code', 'zh-cn/codex', 'zh-cn/claude-code']) {
  const agent = path.split('/').at(-1);
  test(
    path + ' browser checks and update verification',
    { skip: !process.env.DOCTOR_CHROME },
    (t) => {
      const dir = mkdtempSync(join(tmpdir(), 'doctor-browser-'));
      t.after(() => rmSync(dir, { recursive: true, force: true }));
      const file = join(dir, 'index.html');
      const asset = (name) => readFileSync('dist/_astro/' + name, 'utf8');
      const html = readFileSync('dist/' + path + '/index.html', 'utf8')
        .replace(
          /<link rel="stylesheet" href="[^"]*\/_astro\/([^"/]+)">/g,
          (_, name) => '<style>' + asset(name) + '</style>',
        )
        .replace(
          /<script type="module" src="[^"]*\/_astro\/([^"/]+)"><\/script>/,
          (_, name) => '<script type="module">' + asset(name) + '</script>',
        );
      writeFileSync(
        file,
        html +
          '<script type="module">(async()=>{try {await (' +
          exercise +
          ')("' +
          agent +
          '");document.body.textContent="passed"} catch (err) {document.body.textContent="failed "+err.message+" "+err.stack}})()</script>',
      );
      const output = execFileSync(
        process.env.DOCTOR_CHROME,
        [
          '--headless',
          '--disable-background-networking',
          '--disable-gpu',
          '--user-data-dir=' + join(dir, 'profile'),
          '--virtual-time-budget=3000',
          '--dump-dom',
          pathToFileURL(file).href + (path.startsWith('zh-cn/') ? '?demo=1' : ''),
        ],
        { encoding: 'utf8', timeout: 20000, stdio: ['ignore', 'pipe', 'pipe'] },
      );
      const body = output.slice(output.lastIndexOf('<body'));
      assert.ok(body.includes('>passed</body>'), body.slice(0, 1200));
    },
  );
}
