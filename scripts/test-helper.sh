#!/bin/bash
# test-helper.sh：helper 命令契约的只读冒烟测试。
# 只跑不触发真实输入源切换的命令与错误分支（read / --help / version / 用法错误 / 找不到目标），
# 绝不执行会改变输入源状态的 english（成功路径）/ select <真实ID>。
# 用法: scripts/test-helper.sh [helper二进制路径]（默认 dist/openidea-vim-input）
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
HELPER="${1:-$ROOT/dist/openidea-vim-input}"

[ -x "$HELPER" ] || { echo "FAIL: helper 不存在或不可执行: $HELPER（先跑 scripts/build-helper.sh）"; exit 1; }

# 断言 helper 按期望退出码结束；失败打印用例名并终止
# 用法: expect_exit <用例名> <期望退出码> <参数...>
expect_exit() {
  local name="$1" want="$2"
  shift 2
  local got
  set +e
  "$HELPER" "$@" >/dev/null 2>&1
  got=$?
  set -e
  if [ "$got" -ne "$want" ]; then
    echo "FAIL: $name（期望退出 $want，实际 $got）"
    exit 1
  fi
  echo "ok: $name"
}

# read：退出 0 且 stdout 非空（当前输入源 ID）
read_out="$("$HELPER" read)" || { echo "FAIL: read 退出码非 0"; exit 1; }
if [ -z "$read_out" ]; then
  echo "FAIL: read stdout 为空"
  exit 1
fi
echo "ok: read 退出 0 且 stdout 非空（${read_out}）"

# --help / version：退出 0
expect_exit "--help 退出 0" 0 --help
expect_exit "version 退出 0" 0 version
# version 忽略多余参数（按现行行为退 0）
expect_exit "version extra 退出 0" 0 version extra

# 未知命令：退出 2
expect_exit "bogus 退出 2" 2 bogus
# select 无参：退出 2
expect_exit "select 无参 退出 2" 2 select
# select 一个不存在的 ID：退出 3（只枚举不切换）
expect_exit "select com.example.not-exist 退出 3" 3 select com.example.not-exist
# english --target 不存在的 ID：退出 3（找不到目标，不切换）
expect_exit "english --target __nope__ 退出 3" 3 english --target __nope__

echo "全部通过：$HELPER"
