#!/bin/bash
# 构建 openidea-vim-input 原生 helper（macOS 输入源读取/切换命令行工具）
# 用法: scripts/build-helper.sh   （从任意目录调用均可）
set -euo pipefail

# 仓库根目录 = 脚本所在目录的上一级；用绝对路径，避免依赖调用时的工作目录
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

# dist/ 已存在则复用，不存在则创建（mkdir -p 两种情况都覆盖）
mkdir -p "$ROOT/dist"

# -O 优化编译；单文件源码，只依赖系统框架 Carbon/Foundation，无第三方库
swiftc -O -o "$ROOT/dist/openidea-vim-input" "$ROOT/helper/main.swift"
