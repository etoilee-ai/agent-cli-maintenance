import test from 'node:test';
import { compareStable, supportsFix } from '../src/advice.ts';
import assert from 'node:assert/strict';
import { readFileSync, existsSync } from 'node:fs';
const read = (file) => readFileSync('dist/' + file, 'utf8');
const cli = JSON.parse(readFileSync('../package.json', 'utf8'));
const origin = process.env.SITE_ORIGIN ?? 'https://etoilee-ai.github.io';
const base = process.env.SITE_BASE ?? '/agent-cli-maintenance/';
const sitemap = read('sitemap.xml');
const titles = new Set();
const checkers = ['claude-code/', 'codex/'];
for (const path of ['', ...checkers, 'developers/']) {
  test('static metadata and paths for ' + base + path, () => {
    const html = read(path + 'index.html');
    const url = new URL(base + path, origin).href;
    assert.ok(sitemap.includes('<loc>' + url + '</loc>'));
    assert.ok(html.includes('rel="canonical" href="' + url + '"'));
    assert.ok(html.includes('property="og:url" content="' + url + '"'));
    assert.equal(html.match(/<h1\b/g).length, 1);
    const title = html.match(/<title>(.*?)<\/title>/)[1];
    assert.ok(!titles.has(title));
    titles.add(title);
    assert.ok(html.includes('name="description"'));
    const schema = JSON.parse(
      html.match(/<script type="application\/ld\+json">(.*?)<\/script>/)[1],
    );
    assert.equal(schema.url, url);
    assert.ok(existsSync('dist/' + new URL(schema.image).pathname.slice(base.length)));
    assert.ok(html.includes('href="' + base + 'developers/"'));
    if (checkers.includes(path)) {
      const command = html.match(/<code id="command"[^>]*>([^<]+)<\/code>/)[1];
      const interactive = process.env.LOCAL_DOCTOR
        ? html.includes('data-guided="true"')
        : compareStable('0.6.5', cli.version) === 1;
      const suffix =
        ' doctor ' + path.slice(0, -1) + ' --probe' + (interactive ? ' --interactive' : '');
      assert.ok(command.endsWith(suffix));
      assert.ok(html.includes('id="recheck"'));
      // LOCAL_FIX can be scoped to the build command. Both local preview modes are valid.
      assert.match(html, /data-guided="(true|false)"/);
      if (!process.env.LOCAL_DOCTOR) {
        assert.ok(html.includes('data-guided="' + supportsFix(cli.version) + '"'));
        assert.equal(command, 'npx @etoilee-ai/agent-cli-maintenance@' + cli.version + suffix);
      }
      assert.match(html, /<input [^>]*id="probe"[^>]*\bchecked\b/);
      assert.ok(html.includes('Runs each available CLI.'));
      assert.match(html, /<span id="probe-off" hidden/);
    }
    for (const [, link] of html.matchAll(/(?:src|href)="(\/[^"]*)"/g)) {
      assert.ok(link.startsWith(base), link);
      const target = new URL(link, origin);
      const file = target.pathname.slice(base.length);
      const id = target.hash.slice(1);
      assert.ok(existsSync('dist/' + file), link);
      if (id) assert.ok(read(file + 'index.html').includes('id="' + id + '"'), link);
    }
  });
}

test('More tools lists Catch, OpenHoot and HeyDeer on every localized page', () => {
  for (const prefix of ['', 'zh-cn/']) {
    for (const path of ['', ...checkers, 'developers/']) {
      const html = read(prefix + path + 'index.html');
      const nav = html.match(/<nav\b[^>]*>(.*?)<\/nav>/s)[1];
      assert.ok(nav.includes('href="#tools"'));
      const title = prefix ? '更多工具' : 'More tools';
      assert.ok(nav.includes(title));
      assert.ok(nav.includes('src="' + base + 'openhoot.svg"'));
      const tools = html.match(/<section [^>]*id="tools"[^>]*>(.*?)<\/section>/s)[1];
      const links = [...tools.matchAll(/<a [^>]*href="([^"]+)".*?<\/a>/gs)];
      assert.equal(tools.match(/<h2\b[^>]*>(.*?)<\/h2>/s)[1], title);
      assert.equal(links.length, 3);
      assert.equal(links[0][1], 'https://github.com/etoilee-ai/catch');
      assert.equal(
        links[2][1].replaceAll('&amp;', '&'),
        'https://heydeer.ai/?utm_source=agent-doctor&utm_medium=referral&utm_content=review',
      );
      assert.ok(links[0][0].includes(prefix ? '对话搜索' : 'Chat search'));
      assert.equal(links[1][1], 'https://github.com/etoilee-ai/openhoot');
      assert.ok(links[1][0].includes(prefix ? '语音助手' : 'Voice assistant'));
      assert.ok(links[1][0].includes(prefix ? '右 Option' : 'Right Option'));
      assert.ok(links[1][0].includes('macOS 15+'));
      assert.ok(links[2][0].includes(prefix ? '代码审查' : 'Code review'));
    }
  }
});

test('localized demo links and social previews', () => {
  const images = new Set();
  for (const prefix of ['', 'zh-cn/']) {
    const home = read(prefix + 'index.html');
    assert.ok(home.includes('href="' + base + prefix + 'codex/?demo=1"'));
    for (const path of ['', ...checkers, 'developers/']) {
      const html = read(prefix + path + 'index.html');
      const file = prefix + (path.slice(0, -1) || 'home') + '.png';
      const image = new URL(base + file, origin).href;
      assert.ok(html.includes('property="og:image" content="' + image + '"'));
      assert.ok(html.includes('name="twitter:card" content="summary_large_image"'));
      const schema = JSON.parse(
        html.match(/<script type="application\/ld\+json">(.*?)<\/script>/)[1],
      );
      assert.equal(schema.image, image);
      const png = readFileSync('dist/' + file);
      assert.equal(png.toString('hex', 0, 8), '89504e470d0a1a0a');
      assert.equal(png.readUInt32BE(16), 1200);
      assert.equal(png.readUInt32BE(20), 630);
      images.add(png.toString('base64'));
    }
  }
  assert.equal(images.size, 8);
});

test('home links both checkers and all quick starts before the PATH simulator', () => {
  const home = read('index.html');
  const [entries, simulator] = home.split('<main>')[1].split('id="simulator"');
  for (const path of checkers) {
    assert.ok(entries.includes('href="' + base + path + '"'));
    assert.ok(simulator.includes('data-demo="' + path.slice(0, -1) + '"'));
  }
  assert.ok(entries.includes('href="#simulator"'));
  const guides = read('developers/index.html').replaceAll('&#39;', "'");
  for (const lang of ['typescript', 'rust', 'swift']) {
    assert.ok(entries.includes('href="' + base + 'developers/#' + lang + '"'));
    assert.ok(guides.includes('href="#' + lang + '"'));
  }
  assert.match(guides, /run\('doctor', 'codex'\)/);
  assert.match(guides, /client\.doctor\(\s*providers::CODEX/);
  assert.match(guides, /try await client\.doctor\(\.codex\)/);
});

test('English and Chinese pages link to each other and keep navigation in the current language', () => {
  for (const path of ['', ...checkers, 'developers/']) {
    const english = read(path + 'index.html');
    const chinese = read('zh-cn/' + path + 'index.html');
    const englishUrl = new URL(base + path, origin).href;
    const chineseUrl = new URL(base + 'zh-cn/' + path, origin).href;
    for (const html of [english, chinese]) {
      assert.ok(html.includes('rel="alternate" hreflang="en" href="' + englishUrl + '"'));
      assert.ok(html.includes('rel="alternate" hreflang="zh-CN" href="' + chineseUrl + '"'));
    }
    assert.ok(english.includes('class="language" href="' + base + 'zh-cn/' + path + '"'));
    assert.ok(chinese.includes('class="language" href="' + base + path + '"'));
    assert.match(chinese, /<html lang="zh-CN">/);
    assert.match(chinese, /<title>[^<]*[\u4e00-\u9fff]/);
    assert.ok(chinese.includes('rel="canonical" href="' + chineseUrl + '"'));
    assert.ok(chinese.includes('property="og:url" content="' + chineseUrl + '"'));
    assert.ok(sitemap.includes('<loc>' + chineseUrl + '</loc>'));
    for (const destination of ['', ...checkers, 'developers/']) {
      assert.ok(chinese.includes('href="' + base + 'zh-cn/' + destination + '"'));
    }
    if (checkers.includes(path)) {
      for (const html of [english, chinese]) {
        const published = html.includes('data-prefix="npx ');
        assert.equal(html.includes('Ok to proceed?'), published);
        if (published) assert.ok(html.includes('<kbd>y</kbd>'));
      }
      assert.match(chinese, /会运行每个可用的 CLI/);
      assert.match(chinese, /粘贴并分析/);
      assert.match(chinese, /常见问题/);
    }
    // Translations must not change commands, SDK examples or example paths.
    const code = (page) => [...page.matchAll(/<code\b[^>]*>(.*?)<\/code>/gs)].map((m) => m[1]);
    assert.deepEqual(code(chinese), code(english));
  }
});

test('Chinese quick starts and simulator use localized destinations', () => {
  const home = read('zh-cn/index.html');
  assert.match(home, /id="simulator"/);
  assert.match(home, /模拟交换顺序/);
  for (const lang of ['typescript', 'rust', 'swift']) {
    assert.ok(home.includes('href="' + base + 'zh-cn/developers/#' + lang + '"'));
    assert.ok(read('zh-cn/developers/index.html').includes('id="' + lang + '"'));
  }
});
