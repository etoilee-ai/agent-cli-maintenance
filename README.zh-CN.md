# Agent CLI Maintenance

[English](README.md) · **简体中文**

[![npm](https://img.shields.io/npm/v/%40etoilee-ai%2Fagent-cli-maintenance)](https://www.npmjs.com/package/@etoilee-ai/agent-cli-maintenance)
[![crates.io](https://img.shields.io/crates/v/agent-cli-maintenance)](https://crates.io/crates/agent-cli-maintenance)
[![CI](https://github.com/etoilee-ai/agent-cli-maintenance/actions/workflows/release.yml/badge.svg?branch=main)](https://github.com/etoilee-ai/agent-cli-maintenance/actions/workflows/release.yml)
[![MIT](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

**明明升级了，为什么还是旧版本？** Agent Doctor 帮你找出终端运行的 Claude Code 或 Codex CLI，对比本机的多份安装，验证更新是否生效。

[官网](https://etoilee-ai.github.io/agent-cli-maintenance/zh-cn/) · [免安装体验 Codex 示例](https://etoilee-ai.github.io/agent-cli-maintenance/zh-cn/codex/?demo=1) · [体验 Claude Code 示例](https://etoilee-ai.github.io/agent-cli-maintenance/zh-cn/claude-code/?demo=1) · [模拟 PATH](https://etoilee-ai.github.io/agent-cli-maintenance/zh-cn/#simulator) · [接入 SDK](https://etoilee-ai.github.io/agent-cli-maintenance/zh-cn/developers/)

例如，已用 npm 把 Codex 更新到 0.115.0，但终端可能仍优先找到独立安装的 0.113.0。以下是模拟报告节选。

```text
Agent Doctor  /  Codex · 2 launchers
! An older local version is selected.

› native  0.113.0  Selected by Doctor
  ~/.local/bin/codex

  npm  0.115.0
  ~/.npm-global/bin/codex
```

## 排查本机 CLI

支持 macOS（Apple 芯片和 Intel）和 Windows x64。请在出现问题的终端使用 Node.js 20+，按需选择下列一种方式和一条命令。

`npx` 会下载工具。**`--probe` 会运行可用的启动器来读取版本。** 如果不确定是否信任它们，去掉 `--probe` 先检查文件。

### 直接在终端查看

`--human` 输出易读的摘要。只想在终端排查时，运行到这里即可。

```sh
npx @etoilee-ai/agent-cli-maintenance@0.6.7 doctor claude-code --probe --human
npx @etoilee-ai/agent-cli-maintenance@0.6.7 doctor codex --probe --human
```

### 在网页中分析

打开 [Claude Code 检查器](https://etoilee-ai.github.io/agent-cli-maintenance/zh-cn/claude-code/) 或 [Codex CLI 检查器](https://etoilee-ai.github.io/agent-cli-maintenance/zh-cn/codex/)，运行对应的 `--interactive` 命令。按 **C** 再按回车键复制 JSON，在网页点击 **粘贴并分析**。报告含本机路径，仅在当前标签页分析。

```sh
npx @etoilee-ai/agent-cli-maintenance@0.6.7 doctor claude-code --probe --interactive
npx @etoilee-ai/agent-cli-maintenance@0.6.7 doctor codex --probe --interactive
```

<details>
<summary>排查 PATH 和预览修复</summary>

如果要手动复制 JSON，请省略 `--interactive`。再省略 `claude-code` 或 `codex` 可同时检查两者。

按结果卡上的提示操作，或点 **查看完整报告** 查看详情。对于通过 npm 安装的稳定版，点击 **检查更新** 后，网页只用官方包名向 npm 查询最新版。其他安装方式沿用各自的更新渠道。

如果终端找到了另一份安装或找不到命令，请选择对应结果并检查 PATH。先在当前会话中测试信任的目录，再决定是否保存。npm 更新未达目标时，**更新未完成** 会同时显示当前版本和目标版本，可继续复查。

要更改安装，请先核对路径。用 macOS 的 `type -a claude` 或 PowerShell 的 `Get-Command claude -All` 查看实际顺序。检查 Codex 时把 `claude` 换成 `codex`。再任选一条命令[预览修复](docs/node.md#interactive-repair-in-the-npm-cli)。

```sh
npx @etoilee-ai/agent-cli-maintenance@0.6.7 fix claude-code
npx @etoilee-ai/agent-cli-maintenance@0.6.7 fix codex
```

本地检查正常时会自动结束。运行 `fix` 后，确认信任所列路径再按 **y**。按 **d** 查看其他安装和更新预览等操作。查询 npm 版本可自行选择。输入 `UPDATE` 才会执行更新，输入 `MOVE` 才会备份符合条件的失效链接。回车可取消。

</details>

## 更多工具

[<img src="https://raw.githubusercontent.com/etoilee-ai/agent-cli-maintenance/main/website/public/catch.png" width="22" height="22" align="absmiddle" alt=""> **Catch**](https://github.com/etoilee-ai/catch) · 按项目搜索 Claude Code 和 Codex 的历史对话，找回上次的决定。

[<img src="https://raw.githubusercontent.com/etoilee-ai/agent-cli-maintenance/main/website/public/openhoot.svg" width="22" height="22" align="absmiddle" alt=""> **OpenHoot**](https://github.com/etoilee-ai/openhoot) · 在 macOS 15+ 上离线听写，或向 Codex、Claude Code 口述任务。

[<img src="https://raw.githubusercontent.com/etoilee-ai/agent-cli-maintenance/main/website/public/deer.svg" width="22" height="22" align="absmiddle" alt=""> **HeyDeer**](https://heydeer.ai/?utm_source=agent-cli-maintenance&utm_medium=referral&utm_content=readme) · 自动审查 GitHub PR，在合并前发现潜在问题。开源项目免费。

## 开发者接入

[TypeScript](https://etoilee-ai.github.io/agent-cli-maintenance/zh-cn/developers/#typescript) · [Rust](https://etoilee-ai.github.io/agent-cli-maintenance/zh-cn/developers/#rust) · [Swift](https://etoilee-ai.github.io/agent-cli-maintenance/zh-cn/developers/#swift) · [JSON 协议](docs/protocol.md) · [示例](docs/examples.md)

执行 `npm install @etoilee-ai/agent-cli-maintenance` 后，用 [TypeScript 客户端](docs/node.md#typed-asynchronous-client) 列出应用环境中的 Codex 启动器。此检查不会运行它们。

```js
import { run } from '@etoilee-ai/agent-cli-maintenance/client';

const result = await run('doctor', 'codex');
if (result.kind === 'error') {
  console.error(result.error);
} else {
  console.log(result.value.launchers);
}
```

[诊断报告](docs/protocol.md#doctor-reports)中的路径仅供展示。选择启动器时请使用 `discover`。

**更新应用实际调用的那一份 CLI。** 查看计划，获得用户确认，再复查同一路径和版本。

[crates.io](https://crates.io/crates/agent-cli-maintenance) · [npm](https://www.npmjs.com/package/@etoilee-ai/agent-cli-maintenance) · [桌面示例](https://github.com/etoilee-ai/agent-cli-maintenance/tree/main/examples/desktop) · [发布版本](https://github.com/etoilee-ai/agent-cli-maintenance/releases) · [MIT 许可证](LICENSE)

**支持平台**为搭载 Apple 芯片或 Intel 处理器的 Mac，以及 Windows x64。嵌入 Rust 库需要 Rust 1.97 或更高版本，使用 npm 客户端需要 Node.js 20 或更高版本。也可以把提供 JSON 接口的原生可执行文件随应用分发，用户无需安装 Node.js。

![桌面示例检查模拟的 Claude Code 安装，设置最低版本，确认更新并复查同一路径](https://raw.githubusercontent.com/etoilee-ai/agent-cli-maintenance/main/media/desktop-update.gif)

*[桌面示例](https://github.com/etoilee-ai/agent-cli-maintenance/tree/main/examples/desktop) 使用模拟 CLI。示例检测到当前版本为 2.1.89，将最低版本设为 2.1.90，等用户确认后执行更新并验证结果。*

## 为什么要先确认应用调用的是哪一份 CLI

同一台电脑上可能既有独立安装的 CLI，也有通过 npm 安装的版本。即使 npm 报告升级成功，桌面应用仍可能启动独立安装的旧版本。

1. 在应用启动 CLI 的环境中**检查实际选中的可执行文件**。
2. 为这份安装**生成更新计划**，向用户展示拟执行的操作或手动更新说明。
3. 等待用户在应用中**确认更新**。Rust 的计划对象会在执行前重新核对目标。如果目标已变，请展示新计划，让用户重新确认。
4. 更新后**验证路径和版本**。最低版本和发布渠道的目标版本均由应用按需指定。

应用决定何时安装、更新或登录，负责征得用户同意、处理会话冲突以及失败后的恢复。库负责报告进度、响应取消请求，并跟踪自己启动的子进程是否已退出。

## 平台与安装方式

| 平台 | Codex CLI | Claude Code |
| --- | --- | --- |
| macOS arm64 / x64 | 官方独立版安装与更新、npm、Homebrew | 官方原生版安装与更新（stable/latest）、指定前缀下的 npm 安装、两种 Homebrew Cask |
| Windows x64 | 官方独立版安装与更新、npm | 官方原生版安装与更新（stable/latest）、npm、按用户安装的官方 WinGet 包 |

首次安装使用官方独立版或原生版安装程序。表中其余方式适用于已有安装。通过 WinGet 为所有用户安装的版本需要手动更新。使用自定义路径、无法识别安装来源或需要提升权限时，库也可能返回手动更新计划。

从 0.4.0 起，npm 包包含上表中三种系统与架构组合的可执行文件，不包含 Windows arm64 或 Linux 版本。npm 会分别检查操作系统和 CPU 架构，因此即使安装成功，当前组合也可能不受支持。遇到这种情况，`executablePath()` 会抛出异常。

## 以 JSON 查看一个启动器

在受支持的平台上，如果已有 Node.js 20 或更高版本，并且已安装相应的 CLI，可以任选一条命令运行。`npx` 会下载维护工具包。检查只会调用目标 CLI 查询版本，不会安装或更新它，也不会启动登录流程。

```sh
npx @etoilee-ai/agent-cli-maintenance inspect codex
npx @etoilee-ai/agent-cli-maintenance inspect claude-code
```

返回的 JSON 包含可执行文件路径、解析后的实际路径和版本。可用 `AGENT_CLI_CODEX_PATH` 或 `AGENT_CLI_CLAUDE_PATH` 指定要使用的副本。如果找不到 CLI，可使用 `install-plan` 预览安装计划。

### Rust

```sh
cargo add agent-cli-maintenance
```

```rust no_run
use agent_cli_maintenance::{MaintenanceClient, OperationOptions, providers};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let client = MaintenanceClient::from_process()?;
    let cli = client.inspect(providers::CODEX, &OperationOptions::default())?;
    println!("{} at {}", cli.version, cli.executable.display());
    Ok(())
}
```

这个示例采用同步调用。在 Tokio 中，请用 `client.spawn` 执行阻塞操作。通过 `prepare_update` 创建一次性计划，在等待用户确认期间保留它。通过 `with_shutdown` 让客户端和宿主共用关闭机制，退出时调用 `shutdown(deadline)` 取消任务并等待清理完成。详见 [Rust 接入指南](docs/rust.md)。Cargo 会自动引入间接依赖 [agent-cli-contract](https://crates.io/crates/agent-cli-contract)。

### Node.js 和 TypeScript

```sh
npm install @etoilee-ai/agent-cli-maintenance
```

```js
import { run } from '@etoilee-ai/agent-cli-maintenance/client';

const result = await run('inspect', 'codex');
if (result.kind === 'error') {
  console.error(result.error);
} else {
  console.log(result.value.version, result.value.executable);
}
```

[带类型定义的客户端](docs/node.md) 支持进度通知、输出校验和协作式取消。更新时，请保留计划返回的 `target_key`，在用户确认后通过 `expectedTarget` 传入。规划和执行应使用相同的环境与版本要求。此包没有运行时 npm 依赖，也没有安装脚本。

### Swift Package Manager

只需发现桌面应用内置 CLI 的 macOS 应用可以试用独立的
[`AgentCLIDiscovery` 产品](docs/examples.md#swift-desktop-inventory)。它只调用系统 API，无需打包维护工具。请锁定包含此实验模块的提交。

[Swift 应用示例](https://github.com/etoilee-ai/agent-cli-maintenance/tree/main/examples/swift-app) 演示如何锁定发布产物、校验目标架构并签名内置工具。

在 Swift 6、macOS 13 或更高版本中，将本仓库作为 SwiftPM 依赖，链接 `AgentCLIMaintenance`。建议锁定与随应用打包的原生工具对应的提交。客户端仅依赖 Foundation 和系统 API。

```swift
import AgentCLIMaintenance

let client = MaintenanceClient(executable: bundledTool)
let inventory = try await client.discover(.codex, probe: true)
if let choice = inventory.value.candidates.first(where: { $0.probe.status == .ok && !$0.requiresPin }) {
    let selection = try Selection(.codex, candidate: choice)
    let status = try await client.check(selection)
    let plan = try await client.loginPlan(selection)
    if let key = plan.targetKey {
        let auth = try await client.authStatus(selection, expectedTarget: key)
        // Use status.value and auth.authentication to decide what to offer.
    }
}
```

频繁调用 `resolve` 时，可在初始化客户端时传入 `preflightPolicy: .reuseForResolve`，[复用协议和能力预检](https://github.com/etoilee-ai/agent-cli-maintenance/tree/main/examples/swift#reuse-preflight-for-frequent-resolution)。默认策略为 `.always`。每次调用仍会实时解析启动路径并校验已保存的选择。

[Swift 示例](https://github.com/etoilee-ai/agent-cli-maintenance/tree/main/examples/swift) 演示如何选择并复核同一份 CLI、确认升级、接管登录交互和响应取消。取消 Swift 任务后，请等待原生清理结果。验证、升级和登录即使返回退出码 1，也可能带有有效的结构化结果。

客户端检查协议版本 2，并保留未知枚举值。使用 `swift test` 验证通信层。更新协议模型后，执行 `node scripts/generate-swift.mjs` 同步生成 Swift 类型。

## 原生可执行文件与 JSON 协议

构建桌面应用时，可从 npm 包的 `native/darwin-arm64/`、`native/darwin-x64/` 或 `native/win32-x64/` 目录把对应的可执行文件复制到应用资源目录。在 Unix 上请保留执行权限。需要直接启动进程时，可调用 npm 包根入口导出的 `executablePath()` 获取路径。

运行 `agent-cli-maintenance --help` 查看命令，使用 `--version` 查看软件包和协议版本。每次调用向标准输出写入一个 JSON 结果，向标准错误输出写入进度事件。即使退出码非零，也请读取标准输出，获取结构化错误或未满足的版本要求。

| 命令 | 用途 |
| --- | --- |
| [`doctor`](docs/protocol.md#doctor-reports) | 诊断本机的启动入口。加 `--probe` 比较版本，省略提供方可同时检查两种 CLI。 |
| [`discover`](docs/protocol.md#choosing-among-installations) | 列出候选启动器和来源。添加 `--probe` 逐个检查版本。 |
| `capabilities` | 查看当前平台和适配器支持的操作。 |
| `check` | 一次读取启动信息、版本要求、认证状态和可用的维护操作。 |
| `resolve` | 不运行 CLI，查看启动路径、运行时依赖和结构化的问题原因。 |
| `inspect` | 查看选中的路径、解析后的实际路径、更新方式和版本。 |
| `plan` / `update` | 预览更新计划。用户授权后，通过 `--expect-target KEY` 将更新绑定到已确认的目标。 |
| `verify` | 使用原始环境重新查找并验证 CLI。可按需传入 `--minimum VERSION` 和 `--channel-version VERSION`。 |
| `install-plan` / `install` | 预览首次安装计划，收到明确安装请求后，使用相同的版本要求执行安装。 |
| `login-plan` | 为[宿主自行执行登录](docs/protocol.md#host-owned-login)提供启动信息，配合 `auth-status` 复核同一份 CLI。 |
| `auth-status` / `login` | 查询登录状态，或显式启动官方登录流程。 |

在命令后加上 `codex` 或 `claude-code`。交互式登录请使用终端，以便查看服务商提供的备用登录链接。嵌入式宿主只能收到认证结果。如果需要粘贴验证码，或浏览器未能打开，请取消当前操作，改用服务商提供的终端登录命令，再运行 `auth-status` 复查。

库会在查询版本前后核对目标身份，包括能识别的 npm 包所指向的实际文件。其他应用仍可能在验证后修改文件，因此请在启动时再次解析 CLI 路径。详见 [JSON 协议](docs/protocol.md)和[进程管理与清理指南](docs/design.md)。

## 示例与验证

- [运行 Swift、Rust、Node.js 和桌面示例](docs/examples.md)，体验进度通知、取消与失败恢复。
- [发布 CI](https://github.com/etoilee-ai/agent-cli-maintenance/actions/workflows/release.yml) 在三种系统与架构组合上执行测试，并用独立调用方验证已发布的软件包。
- [每日兼容性检查](https://github.com/etoilee-ai/agent-cli-maintenance/actions/workflows/upstream-compatibility.yml) 在临时环境中实际执行两种 CLI 的首次安装和原生版升级，无需登录凭据。

[贡献指南](CONTRIBUTING.md) · [安全政策](SECURITY.md) · [更新日志](CHANGELOG.md) · [发布与验证指南](docs/releasing.md)
