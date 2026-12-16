import { locales, translate, type Locale } from './locale';
export const base = import.meta.env.BASE_URL.replace(/\/?$/, '/');
export const repo = 'https://github.com/etoilee-ai/agent-cli-maintenance';
export const review = 'https://heydeer.ai/?utm_source=agent-doctor&utm_medium=referral';
export function site(locale: Locale) {
  const t = translate(locale);
  const providers = {
    'claude-code': {
      name: 'Claude Code',
      provider: 'Claude Code',
      command: 'claude',
      icon: 'sun',
      description: t(
        'Find Claude Code installations on macOS and Windows. Compare native, npm, Homebrew and Claude Desktop versions and troubleshoot an update that didn’t stick.',
        '在 macOS 和 Windows 上查找 Claude Code，对比原生安装、npm、Homebrew 和 Claude Desktop 的版本，排查更新后版本不变的问题。',
      ),
      intro: t(
        'Compare native, npm, Homebrew and Claude Desktop copies.',
        '对比原生安装、npm、Homebrew 和 Claude Desktop 中的 Claude Code。',
      ),
      paths: [
        [t('Native', '原生安装'), '~/.local/bin/claude', '2.1.89'],
        ['Homebrew', '/opt/homebrew/bin/claude', '2.1.90'],
      ],
      faq: [
        [
          t(
            'Why does Claude Code still show an old version after an update?',
            '为什么更新后 Claude Code 仍显示旧版本？',
          ),
          t(
            'Homebrew may have updated its own copy while your terminal still finds the native launcher first. Run type -a claude on macOS or Get-Command claude -All in PowerShell. Compare the first path with the one you updated, then run claude --version in a new terminal.',
            'Homebrew 可能只更新了自己安装的版本，而终端仍优先找到原生启动器。在 macOS 上运行 type -a claude，或在 PowerShell 中运行 Get-Command claude -All。将第一条路径与刚更新的路径对比，再打开新终端运行 claude --version。',
          ),
        ],
        [
          t('Do I need to uninstall one of the copies?', '需要卸载其中一份吗？'),
          t(
            'Multiple launchers can be intentional. Check the paths and versions first. A desktop app may rely on its own copy. If you want to change the terminal default, check the directory order in PATH and any alias for claude.',
            '多个启动器可以共存。先核对路径和版本，桌面应用可能依赖自己的那一份。要更改终端默认使用的版本，请检查 PATH 中的目录顺序以及 claude 的别名。',
          ),
        ],
        [
          t('How do I update the Claude Desktop copy?', '如何更新 Claude Desktop 中的版本？'),
          t(
            'On macOS, Claude Desktop can include both a bundled and a downloaded CLI. If the report identifies Claude Desktop as the owner, update through that application. A separate native install has its own update channel.',
            '在 macOS 上，Claude Desktop 可能同时包含随应用提供和后续下载的 CLI。如果报告显示由 Claude Desktop 管理，请通过该应用更新。单独安装的原生版本有自己的更新渠道。',
          ),
        ],
      ],
    },
    codex: {
      name: 'Codex CLI',
      provider: 'Codex',
      command: 'codex',
      icon: 'cloud',
      description: t(
        'Find Codex CLI installations on macOS and Windows. Compare standalone, npm, Homebrew and app-bundled paths and find out why codex --version still looks old.',
        '在 macOS 和 Windows 上查找 Codex CLI，对比独立安装、npm、Homebrew 和应用内置版本的路径，排查 codex --version 仍显示旧版本的原因。',
      ),
      intro: t(
        'Compare standalone, npm, Homebrew and app-bundled launchers.',
        '对比独立安装、npm、Homebrew 和应用内置的 Codex 启动器。',
      ),
      paths: [
        [t('Standalone', '独立安装'), '~/.local/bin/codex', '0.113.0'],
        ['npm', '~/.npm-global/bin/codex', '0.115.0'],
      ],
      faq: [
        [
          t(
            'Why did npm update Codex but the version stayed the same?',
            '为什么用 npm 更新 Codex 后版本没有变化？',
          ),
          t(
            'The standalone codex launcher may appear before npm in PATH. Run type -a codex on macOS or Get-Command codex -All in PowerShell. Compare the first result with your npm prefix and check codex --version again in a fresh terminal.',
            '在 PATH 中，独立安装的 codex 可能排在 npm 之前。在 macOS 上运行 type -a codex，或在 PowerShell 中运行 Get-Command codex -All。将第一条结果与 npm 安装前缀对比，再打开新终端运行 codex --version。',
          ),
        ],
        [
          t(
            'Why are there several Codex launchers inside one app?',
            '为什么同一个应用里有多个 Codex 启动器？',
          ),
          t(
            'On macOS, Codex and ChatGPT can include both a wrapper and a native executable. They can belong to the same app. For an entry with a verified owner, update the parent app.',
            '在 macOS 上，Codex 和 ChatGPT 都可能同时包含包装脚本和原生可执行文件。它们可以属于同一个应用。对于已验证归属的启动器，请通过所属应用更新。',
          ),
        ],
        [
          t(
            'Why does my editor run a different Codex CLI?',
            '为什么编辑器运行的是另一份 Codex CLI？',
          ),
          t(
            'A graphical app may inherit a different PATH or remember a launcher. Check its executable setting and compare it with the selected path in your report. Restart the app after changing its environment.',
            '图形界面应用可能继承了不同的 PATH，或记住了某个启动器。检查编辑器的可执行文件设置，与报告中选中的路径对比。修改环境后，请重启应用。',
          ),
        ],
      ],
    },
  } as const;

  const url = (agent?: Agent) => pageUrl(locale, agent);
  return { t, providers, url, developers: pageUrl(locale, 'developers') };
}

export const agents = ['claude-code', 'codex'] as const;
export type Agent = (typeof agents)[number];
export const languages = ['TypeScript', 'Rust', 'Swift'] as const;

function segment(locale: Locale) {
  return locale === 'en' ? undefined : locale.toLowerCase();
}

export function pageUrl(locale: Locale, page?: Agent | 'developers') {
  const lang = segment(locale);
  return base + (lang ? lang + '/' : '') + (page ? page + '/' : '');
}

export function localePaths() {
  return locales.map((locale) => ({
    params: { lang: segment(locale) },
    props: { locale },
  }));
}
