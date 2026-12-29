# Koris 依赖核对与发布顺序

本地核对日期 2026-12-30。以下记录 Koris 工作区、Rust SDK 和协议库直接声明的 registry 包名在各 Cargo.lock 中出现的版本（含开发依赖，同名传递版本也可能列出）。右栏为核对时 crates.io 索引非撤回稳定版，未验证全部升级组合或 MSRV。未列出完整传递依赖树。

| 包 | Koris | client | protocol | registry |
|---|---|---|---|---|
| anyhow | 1.0.102 | 1.0.105 |  | 1.0.105 |
| argon2 | 0.5.3 |  |  | 0.6.0 |
| async-trait | 0.1.89 |  |  | 0.1.95 |
| axum | 0.7.9 |  |  | 0.8.9 |
| base64 | 0.22.1 | 0.22.1 | 0.22.1 | 0.23.1 |
| bbolt-rs | 1.3.10 |  |  | 1.3.10 |
| bcrypt | 0.15.1 |  |  | 0.19.3 |
| bincode | 1.3.3 |  |  | 3.0.0 |
| bytes | 1.11.1 |  |  | 1.12.2 |
| clap | 4.6.1 |  |  | 4.6.10 |
| criterion | 0.5.1 |  |  | 0.8.2 |
| futures | 0.3.32 |  |  | 0.3.34 |
| futures-util |  | 0.3.34 |  | 0.3.34 |
| http | 1.4.0 |  |  | 1.6.0 |
| hyper | 1.9.0 |  |  | 1.13.1 |
| hyper-util | 0.1.20 |  |  | 0.1.23 |
| libc | 0.2.186 |  |  | 0.2.192 |
| openraft | 0.9.24 |  |  | 0.10.2 |
| prometheus-client | 0.22.3 |  |  | 0.26.0 |
| rand | 0.8.6, 0.9.4 |  |  | 0.10.5 |
| rcgen | 0.13.2 |  |  | 0.14.12 |
| redb | 2.6.3 |  |  | 5.0.1 |
| reqwest | 0.12.28 |  |  | 0.13.6 |
| rustls | 0.23.40 |  |  | 0.23.49 |
| rustls-pemfile | 2.2.0 |  |  | 2.2.0 |
| serde | 1.0.228 | 1.0.230 | 1.0.230 | 1.0.230 |
| serde_json | 1.0.149 | 1.0.157 | 1.0.157 | 1.0.157 |
| sha2 | 0.10.9 | 0.10.9 |  | 0.11.3 |
| tempfile | 3.27.0 | 3.27.0 |  | 3.27.0 |
| thiserror | 1.0.69, 2.0.18 |  |  | 2.0.27 |
| tokio | 1.52.3 | 1.55.0 |  | 1.55.1 |
| tokio-stream | 0.1.18 |  |  | 0.1.19 |
| tower | 0.5.3 |  |  | 0.5.3 |
| tracing | 0.1.44 |  |  | 0.1.45 |
| tracing-subscriber | 0.3.23 |  |  | 0.3.24 |
| x509-parser | 0.16.0, 0.18.1 |  |  | 0.18.1 |

## Rust 验收顺序

1. 优先更新已撤回的 pin-project-lite 0.2.17 锁定项，复查 Koris 和 msgtrans。其他升级分批验证，尤其保留存储格式、重启和选主回归。
2. 单独打包 koris-protocol。Rust msgtrans 固定 533505f，已发布的 2.0.0 缺少所需 CA 和双向 TLS 改动。先发布包含这些改动的新版本，再给 client、raft 和 server 指定可解析的 registry 版本。禁止用同名旧版本代替。
3. 处理 vendor/openraft/FASTETCD.md 所列补丁。工作区 patch 无法保证外部消费方使用相同修复。先上游合入或发布独立补丁包，脱离工作区复验 leader flush、崩溃恢复和滚动维护。
4. 本地 cargo package --offline --locked --allow-dirty 已验证 protocol、domain、storage。client、raft 和 server 被 msgtrans 阻断，migrate 无法离线解析 registry 中的 domain。按依赖顺序复核 protocol → client 和 domain → storage → raft → koris，migrate 在依赖就绪后单独验收。最终从干净提交执行 cargo publish --dry-run，逐包核对所有权、版本和下游安装。

## Kotlin 验收

Maven Central 元数据核对时，Kotlin 插件 2.5.0、coroutines 1.11.0、serialization-json 1.13.0、com.netonstream 的 io 0.5.0、tls 0.4.0、openssl 4.1.0-1 和 msgtrans 0.5.1 未发现更新稳定版。koris-kotlin 默认 0.1.0-SNAPSHOT，本地 staging 仅验证构建，正式签名、命名空间和上传另验。
