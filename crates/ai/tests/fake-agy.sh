#!/bin/sh
# 测试用的假 agy（见 src/cli.rs 的测试）：经临时目录中的符号链接运行，从那个目录读取回复，并记下每次调用。
dir=$(dirname "$0")
cat >/dev/null
echo x >>"$dir/calls"
case "$*" in
*--json-schema*) cat "$dir/retry" ;;
*) cat "$dir/first" ;;
esac
