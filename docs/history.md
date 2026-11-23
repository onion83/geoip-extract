# 更新历史

本文件记录面向使用者的变化。以后每次 Git 提交涉及功能、参数、输出格式或行为变化时，应在提交前更新这里。

当前目录尚未初始化为 Git 仓库，因此以下内容按实现日期记录，不对应现有 commit hash。

## 2026-11-23

### 下载和文档

- 默认数据源改为 Loyalsoldier `release/geoip.dat`；
- 增加 30 秒读取无进展超时和一次失败重试；
- 主源使用 GitHub Raw，备用源使用 jsDelivr；
- README 改为简洁项目入口；
- 新增设计说明、使用指南和更新历史。

### CLI

- 参数统一为 `--source`、`--tags`、`--ipv4-output`、`--ipv6-output`；
- 黑白名单统一为 `--whitelist`、`--whitelist-file`、`--blacklist`、`--blacklist-file`；
- 模板参数统一为 `--template`、`--template-output`；
- 完善 `--help` 分组、备注和示例；
- 删除旧参数兼容入口。

### 模板与规则

- 增加 `$geoip-extract-tags` 和 `$geoip-extract-item-comment`；
- 数据变量统一使用 `$geoip-extract-*`，控制指令不带 `$`；
- 增加简单条件语法和未知变量 warning；
- 支持内置特殊用途网段、多标签、无损合并、黑白名单、注释、冲突检查和整段删除；
- 增加 `_work` 工作目录机制。

## 2026-11-22

- 建立 Rust 项目；
- 实现 V2Ray/Xray GeoIP Protobuf 解码；
- 实现本地文件和 URL 输入；
- 实现 IPv4、IPv6 CIDR 输出；
- 验证结果与 Go 工具 v2dat 一致。
