# 包注册表与文档

Axum 服务器向客户端提供 API，向浏览器提供 HTML。PostgreSQL 保存目录、身份和追加式透明记录。独立归档存储按版本和校验和保留包内容。Leptos 依据视图模型生成 HTML，文档渲染器将包 README 和源码注释转换为经过清理的 HTML。

## 发布事务

```mermaid
sequenceDiagram
    participant CLI as aevia-pkg CLI
    participant Srv as Axum 注册中心
    participant DB as PostgreSQL (目录与透明日志)
    participant Store as 持久归档存储
    participant Docs as 文档队列工作线程

    CLI->>Srv: 请求挑战 (名称、版本、SHA-256)
    Srv-->>CLI: Nonce 挑战与规范声明
    CLI->>Srv: 已签名声明与归档包
    Srv->>Srv: 验签、消耗 nonce、检查所有者与依赖
    Srv->>Store: 写入持久归档 (SHA-256)
    Srv->>DB: 事务：插入版本、依赖、待生成文档并追加透明日志
    DB-->>Srv: 提交
    Srv-->>Docs: 唤醒文档工作线程
    Docs->>DB: 认领待处理版本并写入清理后的 HTML 文档
```

授权检查签名密钥、发布者和包所有者，包括明确授权的组织身份。解析源码前先检查归档结构和大小。只有存储成功，才提交版本、关系和透明日志。提交失败可能留下无引用的摘要，相同字节的重试可复用该归档。已消耗的挑战不能重放。下载使用记录的摘要，提供条件请求和 HEAD。计数在发布事务外单独批量提交。

文档工作线程在数据库事务中领取待处理版本。它核验归档，并在有资源边界的阻塞任务中渲染编译器提取的模块描述和可见声明。标有 `@hidden` 或 `@doc(hidden)` 的声明不会出现在 HTML 或统计中，仍可见的私有声明带有标记。渲染器对包中的 Markdown 应用同一套清理规则。生成页面与构建结果一同提交。错误记录到相应版本，其他任务仍可继续。数据库事务中断后释放待处理任务。

简单 Markdown 段落直接从已转义文本及行内格式事件生成。含链接、表格或原生 HTML 的内容经过完整渲染和清理。未启用编译器渲染器的构建也识别常用的单行声明可见性属性。

## 签名校验采用哪个时间点

注册表处理新操作时，用当前 UTC Unix 时间调用 `verify_current`，检查 OpenPGP 证书、签名子密钥和签名对本次操作是否有效。未设过期时间就没有到期限制。明确设置了有效期时，到期瞬间即失效。创建时间晚于当前时间也会被拒绝。

历史归档用 `verify_detached` 核验原始签名字节。应一起保留原始声明、密钥和归档摘要。排查时先把下载文件的摘要与声明比对，再检查签名者和正在授权的操作。历史归档仍可验证，不代表持有者有权发布新版本。

## 公共阅读与私有执行

官方 Markdown 与标准库 JSON 目录来自公共 HTML 使用的同一份受验证快照。读者可经 `/llms.txt` 或网页响应链接发现这些入口。站点地图列出已发布章节与译本。包有独立的 JSON 搜索、解析和索引入口。这些接口供读取数据。

```mermaid
flowchart LR
    Browser["浏览器 POST /api/v1/playground/run"] --> Checks["来源、速率与大小检查 (limits.rs)"]
    Checks --> Worker["认证的私有工作服务 (playground.rs)"]
    Worker --> Container["Rootless Podman: 无网络、只读镜像、受限 /work (sandbox.rs)"]
    Container --> Result["截断输出、超时或退出 -> 浏览器文本"]
```

注册中心没有容器控制 socket。工作服务接收源码，并以本地镜像执行固定入口。用户命名空间、丢弃能力以及 CPU、内存、进程和输出限制独立于语言权限约束子进程。

## 源码入口

从 `aevia-registry-server/src/api/publish.rs` 追踪发布，经 `aevia-registry-core/src/{statement,tarball}.rs` 查看签名格式与归档规则。`aevia-registry-db`、`docs_queue.rs` 与 `storage.rs` 实现目录、队列和存储。`http.rs`、`limits.rs`、`playground.rs` 与 `sandbox.rs` 实现请求边界。`seo.rs` 管理数据发现和规范链接。 [部署生命周期](06-operations.md)
