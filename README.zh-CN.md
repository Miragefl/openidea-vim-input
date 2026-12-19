# openidea-vim-input

[OpenIDEA](https://github.com/l0ng-ai/openidea) 插件：在内置 Vim 模式下，离开 insert 模式自动把 macOS 输入源切到英文，回到 insert 再恢复成原来的输入源。对标 JetBrains IDEAVim 的 `keep-english-in-normal-and-restore-in-insert`，macOS 版。

[English](README.md)

## 效果

- 离开 `insert` / `replace`（进入 `normal` / `visual`）时记住当前输入源并切到英文，`dd`、`/` 这些按键不再被中文输入法吃掉。
- 进入 `insert` / `replace` 时恢复记住的输入源，不用手动切回。
- *上下文感知恢复*（可选）：光标前一个字符是 ASCII 时跳过恢复，比如刚在注释里敲完英文。
- 状态栏显示当前相位：`EN` / `中` / `未启用`（helper 不可用）/ `关`（已停用），点击可切换启停。
- helper 跑不起来（授权被撤销、二进制被替换）时只警告一次，并带一个直达权限页的按钮，不刷屏。

## 环境要求

- macOS——helper 用的是 Carbon 的 `TIS` 输入源 API。
- OpenIDEA ≥ 0.1.61（plugin API 1.24），并开启内置 Vim 模式。
- Rust stable + `wasm32-wasip2` 目标，以及 `openidea-plugin` CLI：
  `cargo install --locked --git https://github.com/l0ng-ai/openidea --tag v0.1.61 ide-host --bin openidea-plugin`
- Xcode Command Line Tools（`swiftc`），用来编译 helper。

## 安装

### 从 GitHub Release 安装

1. 在 [Releases](https://github.com/Miragefl/openidea-vim-input/releases) 下载 `viscum.vim-input-<版本>.oiplugin` 和 `openidea-vim-input-helper-<版本>-darwin-arm64.zip`，解压 helper（`unzip` 会保留可执行位）。
2. OpenIDEA → **Settings › Plugins → Install Plugin from Package File…** → 选那个 `.oiplugin` → 接受。包未签名，安装页会提示。
3. 授权 `process:openidea-vim-input`，可执行文件选解压出来的 `openidea-vim-input` → **Reload**。不需要改 `.ideavimrc`。

### 从源码安装

```sh
git clone https://github.com/Miragefl/openidea-vim-input
cd openidea-vim-input
scripts/build-helper.sh   # → dist/openidea-vim-input，输入源切换 helper
cargo test                # 可选：73 个用例，跑在 SDK 的 mock host 上
openidea-plugin build     # → dist/plugin.wasm
openidea-plugin link      # 把这个目录加载进 IDE
```

然后在 OpenIDEA：**Settings › Plugins** → 启用 *Vim Input* → 授权 `process:openidea-vim-input`，可执行文件选克隆目录里的 `dist/openidea-vim-input` → **Reload**。

## 命令（Find Action）

| 命令 | 作用 |
|---|---|
| Vim Input: Toggle | 启用 / 停用（点状态栏项同理） |
| Vim Input: Switch to English Now | 等价于离开 insert 模式 |
| Vim Input: Restore Input Source Now | 等价于进入 insert 模式 |
| Vim Input: Open Permissions | 打开插件权限页 |

## 设置（Settings › Plugins › Vim Input）

| 键 | 默认 | 含义 |
|---|---|---|
| `enabled` | `true` | 总开关 |
| `restoreInInsert` | `true` | 进入 insert / replace 时恢复记住的输入源 |
| `contextAware` | `false` | 光标前一个字符是 ASCII 时跳过恢复（需要 `editor.read`） |
| `englishSource` | `""` | 要切到的输入源 id；留空自动（优先 `com.apple.keylayout.ABC`） |
| `statusBar` | `true` | 是否显示状态栏项 |

## 已知限制

- 仅 macOS。
- insert 模式内手动切输入法不跟随。
- 远程项目窗口：不切换（插件在远端运行；至多通知一次）。
- 插件实例空闲约 5 分钟会被回收，下一次模式切换时从 `storage` 重建状态，行为不变。
- 用微信输入法（`wetype.pinyin`）验证过；搜狗、百度未测。
- helper 二进制作为独立的 Release 资产发布（包格式只带清单引用的文件），目前只有 Apple Silicon 版本。

## 开发

```
plugin.toml             清单：命令、权限、设置 schema
src/lib.rs              Plugin：input-mode-changed 事件 → 调 helper → 状态栏 / 通知
src/state.rs            设置、storage 键、相位逻辑（纯逻辑，单测覆盖）
src/helper.rs           HelperRunner trait：host::run_command 包装 + 测试假实现
helper/main.swift       macOS helper：read | english [--target id] | select <id> | version
scripts/                build-helper.sh、test-helper.sh
tests/                  基于 SDK MockHost 的集成测试
```

```sh
cargo test && cargo clippy --all-targets
openidea-plugin build && openidea-plugin check
scripts/test-helper.sh
```

## 致谢

- 行为对标 JetBrains IDEAVim `ideavim_extension` 的 `keep-english-in-normal-and-restore-in-insert`。
- [OpenIDEA](https://github.com/l0ng-ai/openidea) 插件 SDK。

## License

MIT © Miragefl
