# Swift 绑定工具链

窄的值类型 API，没有 `uniffi::Object`。Swift 拿到的是这次调用返回的记录和枚举。`parse_document` 与 `apply_command` 接收 markdown 字符串，不持有可写的 Rust 文档，也不做文件 I/O。

已实现的操作是 `parse_document`、`StartWorkout`、`AddSet`、`EditSet`、`DeleteSet` 和 `FinishWorkout`。命令语义见 `evidence/SYN-N37/commands.md`。

错误只有三种：

| 类型 | 何时 |
| --- | --- |
| `unsupported_syntax` | 文档含有本原型不编辑的构造，命令被拒绝 |
| `validation` | 命令本身不成立，例如下标越界、标题不合法、重复开始、重复结束 |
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

## iOS XCFramework

CI job `ios-xcframework` 在 `macos-latest` 上用 Rust 1.100.0 编 release 静态库，合成 `SyntaxWorkoutFFI.xcframework`，再把 zip、生成的 Swift 和 `SHA256SUMS` 作为 artifact `SyntaxWorkoutFFI-xcframework` 上传，保留 90 天。pull request 和 push `master` 都会跑。切片是 `ios-arm64`（`aarch64-apple-ios`）和 `ios-arm64-simulator`（`aarch64-apple-ios-sim`）。`rust-toolchain.toml` 的 `targets` 列出这两个三元组。GitHub Release 的四个文件见 `bindings/RELEASE-ARTIFACTS.md`。

本地复现需要 macOS、Xcode（iPhoneOS 与 iPhoneSimulator SDK）。在仓库根目录：

```sh
bash bindings/swift/scripts/build-xcframework.sh
```

脚本先在宿主上编 debug 动态库，再执行与 `check.sh` 相同的生成命令：`uniffi-bindgen generate --library target/debug/libsyntax_workout_uniffi.dylib --language swift --no-format`。生成的 Swift、头文件和 module map 必须与 `bindings/swift/generated/` 逐字节相同，`diff` 不同则脚本失败。随后用 `cargo rustc --release --lib --crate-type staticlib` 编两个 iOS 静态库，`xcodebuild -create-xcframework` 把静态库和头文件（`module.modulemap` 来自生成的 module map）打成 framework。

产物目录是 `target/xcframework/`：

| 文件 | 内容 |
| --- | --- |
| `SyntaxWorkoutFFI.xcframework.zip` | `SyntaxWorkoutFFI.xcframework`（`ios-arm64` 与 `ios-arm64-simulator`）以及 `syntax_workout_uniffi.swift` |
| `syntax_workout_uniffi.swift` | 与 zip 内同一份生成结果，并与 `bindings/swift/generated/syntax_workout_uniffi.swift` 逐字节相同 |
| `SHA256SUMS` | `head_sha:` 与 `source_commit:`（同一个 40 位 SHA），后面两行是 zip 和 Swift 文件的 SHA-256 |

从一次成功的 CI run 取出 artifact（在 SDK 仓库的 clone 里执行，`<run-id>` 是 `gh run list` 打印的数字）：

```sh
gh run list --workflow ci.yml --branch master --status success --limit 5
gh run download <run-id> --name SyntaxWorkoutFFI-xcframework
unzip SyntaxWorkoutFFI.xcframework.zip
grep -E '^[0-9a-f]{64}  ' SHA256SUMS | shasum -a 256 -c -
```

`head_sha:` 是这份产物对应的提交，也是这次 checkout 的提交。`pull_request` 上 checkout 和 `head_sha` 都是 `pull_request.head.sha`，不是 merge ref，也不是 Actions 的 `github.sha`（那是 `refs/pull/N/merge`）。`push` 和 `workflow_dispatch` 上它是该次提交的 `github.sha`。`source_commit:` 与 `head_sha:` 相同，已有的 pin 检查仍读这一行。上传 artifact 之前，发布闸门要求 `head_sha` 等于这次要发布的提交；缺少 SHA、SHA 对不上、或写成 merge ref，都拒绝上传。本地工作区有未提交改动时，两个字段都在 SHA 后加上 `-dirty`；CI 上工作区不干净则脚本直接失败。
