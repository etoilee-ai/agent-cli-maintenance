import { fileURLToPath } from 'node:url';

export function executablePath() {
  const target = process.platform + '-' + process.arch;
  const binary = {
    'darwin-arm64': 'darwin-arm64/agent-cli-maintenance',
    'darwin-x64': 'darwin-x64/agent-cli-maintenance',
    'win32-x64': 'win32-x64/agent-cli-maintenance.exe',
  }[target];
  if (!binary) throw new Error('Unsupported maintenance target: ' + target);
  return fileURLToPath(new URL('../native/' + binary, import.meta.url));
}
