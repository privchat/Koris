# Koris 依赖核对与发布顺序

**正式状态**　八个包均已发布并完成公开验证。历史预演记录仅供追溯，不重复上传。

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
| openraft | 0.10.2 |  |  | 0.10.2 |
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

## 本地候选包

- REL-01 更新 Koris、独立 OpenRaft 和 msgtrans 锁中的 pin-project-lite 到 0.2.19，前两者的 validit 到 0.2.6，msgtrans 的 serde、serde_core、serde_derive 到 1.0.230。按照 msgtrans、validit、time 的最低要求声明 Rust 1.88。实际演练使用 stable，最低工具链另验。
- REL-02 msgtrans 2.1.0 候选包含 533505f 的 CA 与 mTLS 能力。msgtrans-ffi 跟随版本且不发布。线上 2.0.0 缺少所需 API。日常开发使用 crates.io 精确版本。
- REL-03 使用 crates.io 官方 openraft 和 openraft-legacy，均锁定 =0.10.2。后者仅用于分块快照接口适配。
- REL-04 在同一父目录准备 koris、koris-client、koris-protocol 和 msgtrans 的候选工作树。执行 `python3 tools/package-rehearsal.py --recovery`。脚本将候选源码复制进临时工作区，用精确版本的路径依赖替换外部版本依赖，交给 Cargo 的临时 registry 联合打包并验证。检查归一化 manifest，再用临时工作区源码编译 Release 执行恢复演练。归档输出在 target/rehearsal/package，仅供本地验证，不可直接上传。
- REL-05 Kotlin 2.5.0、coroutines 1.11.0、serialization-json 1.13.0、io 0.5.0、tls 0.4.0、openssl 4.1.0-1、msgtrans 0.5.1。签名演练见 koris-kotlin/SPEC.md。
- REL-06 区分已推送的 DR 基线与本地候选。正式上传前在干净提交核对所有权、名称、版本、许可、签名与校验清单，确认真实 registry 可解析。先发 msgtrans、koris-protocol、koris-domain，再发 koris-client、koris-storage，最后发 koris-raft、koris-migrate、koris。每一步等待上游可解析，检查 Cargo 归一化后的依赖仅引用 registry 且版本精确匹配，保持开发清单与发行版本一致，运行 cargo publish --dry-run 和新项目安装测试。Maven Central 统一使用 com.netonstream:koris-kotlin:0.1.0。签名前确认命名空间权限及公钥可发现性。

### P0 操作顺序

在同一父目录准备四个仓库，使用当前稳定 Cargo 并安装 Rust 1.88.0。旧版可执行文件须来自已核实的 KRP v1 构建，本地基线为 41de58a。保留其 SHA-256 与演练输出。

```sh
python3 tools/package-rehearsal.py --msrv
KORIS_PREVIOUS_SERVER=/absolute/path/to/v1/koris python3 tools/release-rust.py
(cd target/rehearsal/package && shasum -a 256 -c SHA256SUMS)
python3 tools/release-rust.py --registry msgtrans
```

默认合并演练只写本地。联合包用临时路径代替 Git 来源，Cargo 校验后直接从解包目录重建 Release。koris-migrate 是独立程序，不随服务链接。SHA256SUMS 仅对应本地演练包。正式包的提交信息和锁文件可能不同，须单独记录哈希。

正式发布前按 protocol → client → 服务的顺序同步 crates.io 精确版本与 Cargo.lock，确保 client 和服务使用同一 msgtrans。各自干净检出后执行 `cargo +1.88.0 check --locked --workspace --all-targets` 并复验 CI。发行顺序为 msgtrans、koris-protocol、koris-domain、koris-client、koris-storage、koris-raft、koris-migrate、koris。对每个包分别使用 `--registry 包名` 预演。只有获得上传授权才可再传 `--publish-at 完整提交哈希`，该选项执行真实发布。若上传后索引延迟，先查已发布记录，勿重复上传。每次确认版本可解析再进行下一包。最终在空目录从 crates.io 安装 koris 和 koris-migrate 并运行版本、建群、写读及恢复验收。

## 0.1.0 发布前历史核对结果（2026-12-30）

八个包均声明 Apache-2.0，Cargo 元数据未禁止发布。按上文顺序执行，下表列出真实索引上的前置条件。除 msgtrans 2.1.0 外版本均为 0.1.0。服务使用官方 openraft 和 openraft-legacy 0.10.2。korisctl 是 koris 默认功能中的二进制，不单独注册包名。

| 包 | 需要先在 crates.io 可解析 | 本轮单包预演 |
|---|---|---|
| msgtrans | 无内部依赖 | 通过，公开最新 2.0.0 |
| koris-protocol | 无 | 通过 |
| koris-domain | 无 | 通过 |
| koris-client | msgtrans、koris-protocol | 等待 |
| koris-storage | 无 | 通过 |
| koris-raft | msgtrans、koris-storage | 等待 |
| koris-migrate | koris-domain、koris-storage | 等待 |
| koris | msgtrans、koris-client、koris-protocol、koris-domain、koris-storage、koris-raft | 等待 |

crates.io 的 msgtrans 所有者为 zoujiaqing，本机未发现可用 Cargo 发布令牌。七个新包及相应下划线别名的索引均未查到。首次发布需具有创建新包权限，后续核对各包 owners。八个本地演练包的 SHA256SUMS 复核通过，目录另有旧版归档，禁止整目录上传。

Maven 独立于 Rust 的索引发布顺序。com.netonstream 下的 koris-kotlin 及 -macosarm64、-linuxx64、-linuxarm64 四个 0.1.0 POM 均返回 404。候选 POM 引用的 25 个不同依赖 POM 全部返回 200。现有签名包三端离线消费通过，ZIP SHA-256 为 `d57f798bf0a1d3ecbd96f31e6877623c90998e8fc904cdc415e72a1e4399bf04`。从 keys.openpgp.org 获取公钥 `AA93E367430D0F9FC4CCB7AB4EC1381BAA4F649B` 验签 22/22。Central 可读取该组历史部署，命名空间查询返回 403，尚不能确认当前发布授权。发布前在 Portal 复核账号与 namespace 授权，核对候选包来源，重新生成时重新验签和记录摘要。授权后四坐标同批部署，再移除 staging 从公开仓库复验三端消费。

## 正式制品 SHA-256

每行依次为包名、版本、源码提交、公开下载摘要。

```text
koris-client 0.1.0 7f9b834f3dc5ffaf1e03d2ebb93b0fe7a49888ab 43b5da81cb307312cd8c0a0f6cdbb6b544cf4ac1860eb229785b72e119d0644e
koris-domain 0.1.0 18a2834ef25aeaedacc1753e0ea41999a8008f28 86057765e2bacf37c7c095f0b94445cbb1c1ed3fb5a428c48e4f8afa35dced51
koris-migrate 0.1.0 18a2834ef25aeaedacc1753e0ea41999a8008f28 d74975a29b05e084c1faba5f56b3e0d9fb21e4c144c6a9198497465aa97fdf80
koris-protocol 0.1.0 2f1d4a10977f0807b70c5c4e5ba42451960d0e4d 0b50f538c3c81a80c71d7091e0bfcf15806ff07d59bbce36e27ae47215679b23
koris-raft 0.1.0 18a2834ef25aeaedacc1753e0ea41999a8008f28 0a254e5f4688a46d60107ad62523adcebfff85f938e4e87a94d5962422f0ae67
koris-storage 0.1.0 18a2834ef25aeaedacc1753e0ea41999a8008f28 439e2d2197ff7ba09e21720e85ab81ad1c44fd5744d8727fee1a92d73641d5bb
koris 0.1.0 18a2834ef25aeaedacc1753e0ea41999a8008f28 57f4958d3dc22e9cb2b3855d20afeab51b1868af52356b9ac5c40e43d779f59f
msgtrans 2.1.0 f4d167471b4873d52f3b88d584979faad0136d1e 2841bc75d74f0bda97c814c26b5fdb55058f0f48ab77b80c214564ca0f0fbb4d
```
