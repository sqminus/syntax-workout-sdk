# Swift 绑定工具链

窄的值类型 API，没有 `uniffi::Object`。Swift 拿到的是这次调用返回的记录和枚举。`parse_document` 与 `apply_command` 接收 markdown 字符串，不持有可写的 Rust 文档，也不做文件 I/O。

已实现的操作是 `parse_document` 和 `AddSet`。`StartWorkout`、`EditSet`、`DeleteSet`、`FinishWorkout` 在命令枚举里，调用时返回 `validation` / `command_not_in_prototype`。

错误只有三种：

| 类型 | 何时 |
| --- | --- |
| `unsupported_syntax` | 文档含有本原型不编辑的构造，`AddSet` 被拒绝 |
| `validation` | 命令本身不成立，或原型还没有实现该命令 |
| `internal_failure` | Rust panic 在边界内被接住。panic hook 被临时换掉，栈不会打到 stderr |

`probe_panic_is_internal` 只给对照测试用，故意 panic，证明进程还在，并且 Swift 收到的是 `internal_failure`。

## 固定版本

机器可读的同一份数字在 `toolchain.toml`。仓库根的 `rust-toolchain.toml` 使用同一个 Rust 版本。

| 工具 | 版本 |
| --- | --- |
| rustc | 1.100.0（`0ef1bc386`，2026-11-09），host `x86_64-unknown-linux-gnu`，panic 策略 `unwind` |
| uniffi | 0.32.2（`bindings/swift/Cargo.toml` 写 `=0.32.2`） |
| Swift | 6.3.3，`swift-6.3.3-RELEASE`，Ubuntu 24.04 x86_64 |

Swift 压缩包：

`https://download.swift.org/swift-6.3.3-release/ubuntu2404/swift-6.3.3-RELEASE/swift-6.3.3-RELEASE-ubuntu24.04.tar.gz`

sha256 `da8272a5fddccd65b1529ed0e52e04526e2eadd4237d58d6220efeb973c6cd19`

安装：`bash bindings/swift/scripts/install-swift.sh`

生成并对照：`bash bindings/swift/scripts/check.sh`

生成命令是 `uniffi-bindgen generate --library target/debug/libsyntax_workout_uniffi.so --language swift --no-format`。`bindings/swift/generated/` 里的 Swift、头文件和 module map 必须与这次输出逐字节相同。`--no-format` 避免本机有没有 `swift-format` 造成差异。

UniFFI 生成的 module map 链接 Darwin。Linux 对照程序用同一份生成的头文件另建 clang module，不改生成结果。

对照报告是 JSONL。Rust 直接调用边界函数，Swift 调用生成的绑定，两边各自把 `Double` / `f64` 打成 16 位小写十六进制的 IEEE-754 位型。报告必须逐字节相同，并且两边的 stderr 都是空的。
