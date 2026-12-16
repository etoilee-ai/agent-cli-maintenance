export const base = import.meta.env.BASE_URL.replace(/\/?$/, '/');
export const repo = 'https://github.com/etoilee-ai/agent-cli-maintenance';
export const review = 'https://heydeer.ai/?utm_source=agent-doctor&utm_medium=referral';
export const providers = {
  'claude-code': {
    name: 'Claude Code',
    provider: 'Claude Code',
    command: 'claude',
    icon: 'sun',
    description:
      'Find Claude Code installations on macOS and Windows. Compare native, npm, Homebrew and Claude Desktop versions and troubleshoot an update that didn’t stick.',
    intro: 'Compare native, npm, Homebrew and Claude Desktop copies.',
    paths: [
      ['Native', '~/.local/bin/claude', '2.1.89'],
      ['Homebrew', '/opt/homebrew/bin/claude', '2.1.90'],
    ],
    faq: [
      [
        'Why does Claude Code still show an old version after an update?',
        'Homebrew may have updated its own copy while your terminal still finds the native launcher first. Run type -a claude on macOS or Get-Command claude -All in PowerShell. Compare the first path with the one you updated, then run claude --version in a new terminal.',
      ],
      [
        'Do I need to uninstall one of the copies?',
        'Multiple launchers can be intentional. Check the paths and versions first. A desktop app may rely on its own copy. If you want to change the terminal default, check the directory order in PATH and any alias for claude.',
      ],
      [
        'How do I update the Claude Desktop copy?',
        'On macOS, Claude Desktop can include both a bundled and a downloaded CLI. If the report identifies Claude Desktop as the owner, update through that application. A separate native install has its own update channel.',
      ],
    ],
  },
  codex: {
    name: 'Codex CLI',
    provider: 'Codex',
    command: 'codex',
    icon: 'cloud',
    description:
      'Find Codex CLI installations on macOS and Windows. Compare standalone, npm, Homebrew and app-bundled paths and find out why codex --version still looks old.',
    intro: 'Compare standalone, npm, Homebrew and app-bundled launchers.',
    paths: [
      ['Standalone', '~/.local/bin/codex', '0.113.0'],
      ['npm', '~/.npm-global/bin/codex', '0.115.0'],
    ],
    faq: [
      [
        'Why did npm update Codex but the version stayed the same?',
        'The standalone codex launcher may appear before npm in PATH. Run type -a codex on macOS or Get-Command codex -All in PowerShell. Compare the first result with your npm prefix and check codex --version again in a fresh terminal.',
      ],
      [
        'Why are there several Codex launchers inside one app?',
        'On macOS, Codex and ChatGPT can include both a wrapper and a native executable. They can belong to the same app. For an entry with a verified owner, update the parent app.',
      ],
      [
        'Why does my editor run a different Codex CLI?',
        'A graphical app may inherit a different PATH or remember a launcher. Check its executable setting and compare it with the selected path in your report. Restart the app after changing its environment.',
      ],
    ],
  },
} as const;
export type Agent = keyof typeof providers;
export const agents = Object.keys(providers) as Agent[];
export const url = (agent?: Agent) => (agent ? base + agent + '/' : base);

export const developers = base + 'developers/';
export const languages = ['TypeScript', 'Rust', 'Swift'] as const;
