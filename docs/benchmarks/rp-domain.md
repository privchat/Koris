# RP-07～11 · 普通 Rust 服务类型与无协议生成器构建

[RP-01～06 基线 605013e](https://github.com/privchat/Koris/actions/runs/52168916106) 的 GitHub Actions 已通过。下列数据来自该提交之后的本地工作区。两组证据分开记录。

## 构建检查

Cargo.lock 的包条目由 437 降为 400。删除生成代码工程、编译脚本、旧 gRPC 测试客户端和 Dockerfile、Actions 的协议编译器安装步骤。三个 feature 组合分别验证。锁文件覆盖所有目标，CI 同时检查 normal、build、dev 依赖树。

```sh
export PROTOC=/no-protoc-in-koris
cargo tree --locked --workspace --target all -e normal,build,dev --prefix none > /tmp/domain-tree
! grep -E '^(koris-proto|etcd-client|prost|tonic|pbjson|protobuf|protoc)(-| )' /tmp/domain-tree
cargo check --locked -p koris --no-default-features --lib
cargo check --locked -p koris --no-default-features --features client --bin korisctl
cargo check --locked -p koris --no-default-features --features server --bin koris
cargo test --locked --workspace --no-fail-fast -- --test-threads=2
```

## 行为检查

- 普通服务类型使用 Serde 适配已有 Binary 1 值表示。三个边界测试覆盖空字节值、零版本比较、互斥分支及 Watch 枚举的名称、数值和非法输入。客户端协议、节点协议、持久化版本未变。
- 首轮 Watch 测试沿用了旧版 1.5 MiB 分片预期。8 条 400 KiB 事件在 Binary 1 下分为四片。新断言逐片调用正式 push / read_push，校验上限、订阅身份、顺序、末片标记和 revision，实时与历史重放一致。Watch 专项 8 项通过。
- 真实 Rust 客户端 8 项通过，覆盖读写、前缀、删除前值、嵌套事务、Lease、Watch、拒绝越权以及成员与状态查询。证书 CN 的权限映射在进程内验证，真实 mTLS 由节点套件覆盖。
- 迁移工具 8 项通过。独立夹具写入带 SHA-256 校验的 bbolt 快照、历史版本、墓碑、用户、角色和租约。即使允许覆盖，损坏记录也不能替换现有目录。未将离线读取器接入运行时。
- OpenRaft 192 项通过。存储 two_phase_commit_cost 单独以 Release 运行，通过。现场同时运行其他工作负载，不用这些数值评估独占存储性能。
- macOS ARM64 的跨 SDK 联调验证 Rust/Kotlin 读写、TLS 和 SAN、成员切换及维护。普通滚动 Leader 恢复 2.808 秒，探测失败 1/8。计划移交恢复 1.102 秒，失败 0/8。计划维护核对 1058 次写，最长间隔 359 ms。强制断线核对 1180 次，间隔 3561 ms，4 个未知写结果中查到 1 个已提交，读失败 0 次。失去多数派后 4.179 秒退出。故障时不可盲目重放。

## Linux ARM64 Release

Colima Ubuntu 虚拟机，4 vCPU、4 GiB。Kotlin/Native 以 8 并发运行。单机 K-07 使用 8 周期、每周期 25 轮和 6 组对照。三节点使用独立临时目录和证书，要求所有节点 revision 收敛、Watch 回零、FD 不高于启动基线加 2、进程正常退出。只验证稳定性，不将并行运行的虚拟机数据外推为独占物理机吞吐、P99.9 或 NVMe 验收。

最终复验使用同一 Linux Release 文件，SHA-256 为 `fdd6dc5097317ed44c888c06bafe419ee0e793485050d5c03ab59f91d6537e48`。K-07 设置 K07_RATE_WINDOW=1、KORIS_ROUNDS=25、KORIS_WORKERS=8。六组均完成 rest8 和 trim，最终每组 Watch 为 0，FD 为 19。RSS 单位 KiB。

| 组 | 秒 | revision | compact revision | rest8 RSS | trim RSS |
|---|---:|---:|---:|---:|---:|
| idle |2505|1|0|23564|19960|
| put |2512|160001|0|261728|186052|
| put-compact |2511|160001|159001|39084|34824|
| watch |2692|161745|0|296600|205168|
| watch-compact |2688|161745|160745|44960|37568|
| session-compact |2726|161729|160729|53952|47676|

非压缩对照的 RSS 随历史增长，trim 后仍远高于压缩组。此结果支持限制历史窗口，不能证明任意运行时长都无泄漏。trim 是诊断操作。

三节点 mTLS 负载 1800 秒，8 workers 完成 132300 批，1830 秒末次采样三个节点 revision 133642、applied 135091、snapshot 134999、purge 133999，Watch 全为 0。FD 从 22/22/25 回到 22/21/24，RSS 为 43708/41324/41744 KiB。进程正常退出。

早期重叠运行时一组三节点完成，另外两组三节点与四组单机负载同时中断。put-compact 的截断日志含附带异常 DeadlineExceeded，主异常未知。共享虚拟机有较高 I/O 压力，未确认因果关系。保留失败记录，扩大失败日志范围，复验时限制同时运行的三节点集群数为一，未放宽超时。多集群竞争下的中断仍需单独复现。

## 最终回归

锁定工作区 585 通过、0 失败、2 默认忽略（quick_repair_child 由父测试驱动，成本测试另跑）。收尾后复跑服务库 91 项、Watch 8 项、真实客户端 8 项和迁移 8 项通过。Linux TLS、移交和集群冒烟通过。

macOS 跨 SDK 复验普通滚动恢复 0.941 秒（探测失败 1/9），计划移交 1.001 秒（0/7）。计划维护确认 1257 次写，最长间隔 365 ms，读失败 1 次。强制断线确认 1276 次写，最长间隔 3599 ms，读失败 0 次。两组均无未知写结果。失去多数派后 4.235 秒退出。
