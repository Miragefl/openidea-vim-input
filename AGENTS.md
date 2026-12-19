# openidea-vim-input

OpenIDEA 插件：内置 Vim 模式下，离开 insert/replace 自动切到英文输入源，回到 insert/replace 恢复切走前的输入源。对标 JetBrains 的 ideavim_extension（`keep-english-in-normal-and-restore-in-insert`）。

- 插件 id：`viscum.vim-input`
- 平台：macOS（helper 用 Carbon TIS API）
- 仓库：https://github.com/Miragefl/openidea-vim-input（默认分支 `main`）
- 架构：Rust WASM 插件（wasm32-wasip2，OpenIDEA plugin API）+ 自带 Swift helper 二进制（`process:openidea-vim-input` 授权）
- 目标 IDE：OpenIDEA ≥ 0.1.61（plugin API 1.24）；Rust SDK 固定 tag `v0.1.61`

## 知识库归属

- 业务项目：openidea-vim-input（OpenIDEA Vim 输入法自动切换插件）
- 知识库位置：`~/Obsidian/10-Projects/openidea-vim-input/<分支尾段>/`
- 分支映射：feature/vim-input → vim-input
- 分支映射：main → vim-input（main 即本需求；新需求从 main 开分支）

## 开发约束

- 源码/测试/构建配置的改动派发给 `coder` 子代理；设计、计划、评审由主会话负责
- skill 产物（计划、设计、评审、测试日志）一律进知识库需求目录，代码仓库内不留
- 提交前另起 glm-5.4 会话审 diff
