# RP-01～06 节点通信验收

Koris 基于 e5f94c5 的本地改动。最终依赖为 [msgtrans 533505f](https://github.com/zoujiaqing/msgtrans/actions/runs/52128528231) 和 [koris-client 1191156](https://github.com/privchat/koris-client/actions/runs/52128631740)，两仓 CI 通过。koris-kotlin 9d25990 提供 Native 客户端和联调夹具。

## 验证范围

- macOS ARM64 用 `cargo test --workspace --no-fail-fast -- --test-threads=2` 回归。OpenRaft 单独通过 192 项，koris-protocol 4 项、koris-client 5 项、msgtrans 241 项通过。停机计数额外重复 20 次。默认忽略的 quick_repair_child 由父进程驱动，two_phase_commit_cost 另跑 Release 通过。
- 最终 Git 引用用 `cargo test --locked -p koris --test peer_tls --test peer_dial --test multinode_msgtrans --test snapshot_transfer_msgtrans --test multinode_fastpath --test auth_replication` 复验 43 项通过。节点协议不兼容旧集群，切换步骤见 [SPEC](../../SPEC.md#peer-binary-1)。内部业务类型和测试夹具仍依赖 Protobuf，清理见 RP-07～11。
- Kotlin/Native macosArm64Test、Linux ARM64 测试链接、真实 SDK 互通、TLS 轮换和 SAN 验证通过。最终锁定版本的普通滚动重启 Leader 恢复耗时 1.669 秒（探测失败 1/10），计划移交 1.389 秒（0/7）。维护和强制断线分别核对 1082、1167 次写，最长业务间隔 457、3381 毫秒，失去多数派后 4.203 秒退出。较早的并发回归出现过未知写结果和读失败，故障期间仍须按业务键核对，禁止盲目重放。上述数据是单次观测，不能用作 SLA。

## Linux ARM64 Release

Colima 虚拟机内运行独立进程，使用独立目录与临时证书。执行以下命令，首轮 1800 秒使用开发中构建，后续收紧转发解码、复用连接并更新依赖后用 900 秒复测。每轮结束等待 15 秒，要求三个 revision 一致、Watch 为零、FD 至多高于基线 2，且均正常退出。

```sh
python3 tools/peer-soak.py "$KORIS_BIN" "$SDK/tools/koris-interop.py" "$NATIVE_TEST" 1800
```

| 秒 | 8 并发批次 | revision | applied | snapshot | purge | FD 初始 → 结束 | 结束 RSS KiB |
|---|---|---|---|---|---|---|---|
|1800|91200|92131|93175|89999|88999|23/22/25 → 22/21/24|47808/48952/40660|
|900|64800|65467|66186|64999|63999|22/23/25 → 22/21/24|44648/48972/39036|

两轮均通过。节点按顺序采样，运行中采样差值无法精确计量复制延迟。

## K-07 单机对照

开发中 Release 构建执行 koris-kotlin 的 `tools/k07.py`，六组并行，各 8 周期，每周期 25 轮，负载组 8 并发。RSS 为最后一次静置与主动 trim 后的读数，单位 KiB。所有组 FD 从 19 回到 19，Watch 清零，purged 与 synced 相等。

| 组 | 秒 | revision | compact | purge | RSS 静置 → trim |
|---|---|---|---|---|---|
|idle|2506|1|0|0|24452 → 20888|
|put|2887|160001|0|92601|255376 → 166684|
|put-compact|2884|160001|159001|91099|46540 → 37528|
|watch|3057|161745|0|98136|263052 → 158812|
|watch-compact|3050|161745|160745|98200|56472 → 50872|
|session-compact|3067|161729|160729|88690|54160 → 47884|

保留全部 MVCC 历史的两组 RSS 明显更高。主动 trim 只用于区分分配器保留量，不能作为生产常驻内存指标。这次观察支持压缩限制历史占用，不能据此排除所有慢泄漏。独占物理机 NVMe、尾延迟及 RP-07～11 完成后的全链路对比仍待验。
