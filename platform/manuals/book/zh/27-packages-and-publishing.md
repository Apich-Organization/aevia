# 包管理与发布

Aevia 将本地项目管理（`aevia`）与签名注册表操作（`aevia-pkg`）分开。每个包由 `aevia.toml` 描述，并由 `aevia.lock` 确定性锁定依赖版本。

## 初始化与管理包

使用 `aevia init` 创建新项目骨架：

```console
aevia init optics-lab
cd optics-lab
aevia test src/main.aev
```

`aevia init` 会生成 `aevia.toml`、`src/main.aev` 和 `aevia.lock`。使用 `aevia add` 和 `aevia update` 管理依赖：

```toml
[package]
name = "optics-lab"
version = "0.1.0"
edition = "2026"
license = "Apache-2.0"

[dependencies]
# 从稀疏注册表索引或本地路径解析
```

```console
aevia add physical-constants@^1.0
aevia update
```

将库模块与可执行入口清晰分离，这样下游调用方可以安全导入带量纲的函数，而不会触发副作用。

```aevia,run
module Optics

fn snell_sin_theta2(n1: Float, n2: Float, sin_theta1: Float): Result<Float, String> =
    let s = (n1 / n2) * sin_theta1
    if abs(s) <= 1.0 then Ok(s)
    else Err("total internal reflection")

test "air to glass refracts cleanly" =
    match snell_sin_theta2(1.0, 1.5, 0.6) with
    | Ok(v) -> abs(v - 0.4) < 1e-12
    | Err(_) -> false

fn main(): IO Unit = do
    println(snell_sin_theta2(1.0, 1.5, 0.6))
    println(snell_sin_theta2(1.5, 1.0, 0.9))
```

## 使用 `aevia-pkg` 签名与发布

向 Aevia 注册表发布包采用基于挑战-应答的签名声明（`aevia-publish-v1`），并写入 PostgreSQL 的追加式透明日志：

1. **身份认证**：运行 `aevia-pkg login` 完成设备登录流程并保存会话令牌。
2. **注册签名密钥**：通过 `aevia-pkg keys add` 上传你的 Ed25519 或 OpenPGP 公钥。
3. **打包与验证**：`aevia-pkg publish` 构建确定性归档包、计算 SHA-256 摘要、向注册表请求一次性 nonce 挑战、签署规范声明并一并上传。
4. **文档生成**：事务提交后，注册表后台文档队列（`docs_queue.rs`）会使用 `aevia-doc` 提取 `##` 文档注释并生成经清理的 HTML，全程不执行包内代码。

```console
aevia-pkg login
aevia-pkg publish --dry-run
aevia-pkg publish
```

> **实践建议：** 在打发布标签之前，在 CI 中依次运行 `aevia check`、`aevia test --doc`、`aevia lint` 和 `aevia-pkg publish --dry-run`，确保每个发布版本都附带经过验证的文档测试与清晰的文档。
