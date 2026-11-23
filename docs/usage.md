# 使用指南

以下示例假设 `geoip-extract` 已安装到 `PATH`。所有相对数据路径均相对于工作目录，而不是 shell 当前目录。

## 1. 无参数运行

```sh
geoip-extract
```

默认下载 Loyalsoldier `geoip.dat`，选择 `cn`，在可执行文件旁生成：

```text
_work/cn.v4.lst
_work/cn.v6.lst
```

默认前置内置 private/special-use 网段，不合并数据库条目。

## 2. 指定工作目录

```sh
geoip-extract --work-dir ./data
```

输入、名单、模板和输出都从 `./data` 读取或写入。工作目录自动创建，子目录需要预先存在。

## 3. 使用本地数据库

将数据库保存为 `data/geoip.dat`，然后运行：

```sh
geoip-extract --work-dir ./data --source geoip.dat
```

绝对路径也必须位于工作目录内部。

## 4. 选择标签和地址族

```sh
# 单标签，双栈
geoip-extract --tags cn

# 多标签，双栈
geoip-extract --tags cn,hk,us

# 参数可重复
geoip-extract -t cn -t hk -t us

# 单地址族
geoip-extract --tags cn --ipv4
geoip-extract --tags cn --ipv6
```

多标签默认生成 `cn-hk-us.v4.list` 和 `cn-hk-us.v6.list`。

`private` 等数据库标签也可以选择：

```sh
geoip-extract --tags cn,private --include-private no
```

这里仍会导出数据库中的 `private` 标签；`--include-private no` 只关闭内置固定列表，并显示 warning。

## 5. 自定义 CIDR 输出

```sh
geoip-extract --tags cn \
  --ipv4-output china.v4.lst \
  --ipv6-output china.v6.lst
```

只启用 IPv4 时不能指定 `--ipv6-output`，反之亦然。

## 6. 内置网段与优化

```sh
# 默认值
geoip-extract --include-private yes --optimize no

# 禁用内置网段并执行无损合并
geoip-extract --include-private no --optimize yes
```

优化在黑白名单处理后执行，只做去重、删除已覆盖子网和完整兄弟网段合并，不扩大地址集合。

## 7. 内联黑白名单

```sh
geoip-extract --tags cn \
  --whitelist '1.1.1.1 # DNS,223.5.5.5/24 # example' \
  --blacklist '114.114.114.114,2400:3200::/32'
```

裸 IP 自动作为 `/32` 或 `/128`。内联条目用逗号分隔，因此注释本身不要使用逗号。

## 8. 名单文件

`allow.lst`：

```text
# IPv4
1.1.1.1 # DNS
223.5.5.5/24 # example

# IPv6
2607:f130:0:10d::/64 # cloud server
```

`deny.lst`：

```text
114.114.114.114
2400:3200::/32
```

运行：

```sh
geoip-extract --work-dir ./data --tags cn \
  --whitelist-file allow.lst \
  --blacklist-file deny.lst \
  --optimize yes
```

文件可以混合双栈。空行、整行注释和无效地址忽略。黑名单命中时删除整个输出 CIDR，不围绕命中地址拆分。

黑白名单互相重叠时，双方规则都跳过并显示冲突日志。

## 9. 模板输出

模板文件名必须标明地址族，例如 `ros-v4.tpl` 和 `ros-v6.tpl`：

```sh
geoip-extract --work-dir ./data --tags cn \
  --template ros-v4.tpl,ros-v6.tpl \
  --template-output ros-v4.rsc,ros-v6.rsc
```

模板和输出按位置一一对应，数量必须相同。

## 10. 模板变量

```text
<!-- $geoip-extract-tags -->
<!-- $geoip-extract-date -->
<!-- $geoip-extract-timestamp -->
<!-- $geoip-extract-result-v4 -->
<!-- $geoip-extract-result-v6 -->
<!-- $geoip-extract-item -->
<!-- $geoip-extract-item-comment -->
```

`item` 和 `item-comment` 只能在循环内使用。

循环：

```text
<!-- geoip-extract-loop-begin -->
add address=<!-- $geoip-extract-item --> list=<!-- $geoip-extract-tags -->
<!-- geoip-extract-loop-end -->
```

带条件的注释：

```text
<!-- geoip-extract-loop-begin -->
add address=<!-- $geoip-extract-item --> list=<!-- $geoip-extract-tags --> <!-- if $geoip-extract-item-comment | 'comment="$geoip-extract-item-comment"' -->
<!-- geoip-extract-loop-end -->
```

条件变量非空时输出引号中的内容，并替换其中的已知变量；为空时不输出。

## 11. 完整示例

```sh
geoip-extract \
  --work-dir ./data \
  --source https://raw.githubusercontent.com/Loyalsoldier/geoip/release/geoip.dat \
  --tags cn,hk,us \
  --include-private yes \
  --whitelist-file allow.lst \
  --blacklist-file deny.lst \
  --optimize yes \
  --ipv4-output cn-hk-us.v4.list \
  --ipv6-output cn-hk-us.v6.list \
  --template ros-v4.tpl,ros-v6.tpl \
  --template-output ros-v4.rsc,ros-v6.rsc
```

## 12. 下载行为

默认先访问 GitHub Raw：

```text
https://raw.githubusercontent.com/Loyalsoldier/geoip/release/geoip.dat
```

失败后切换到 jsDelivr 重试一次：

```text
https://cdn.jsdelivr.net/gh/Loyalsoldier/geoip@release/geoip.dat
```

连接超时和读取无进展超时均为 30 秒，单次完整请求最长 600 秒。自定义 URL 失败时只重试该 URL。

## 13. 查看帮助

```sh
geoip-extract --help
geoip-extract --version
```
