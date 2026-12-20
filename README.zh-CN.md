# Aevia

[English](README.md) · [在线试用](https://aevia.apich.org/playground?lang=zh) · [Aevia 教程](https://aevia.apich.org/book?lang=zh)

[![Discord Server](https://img.shields.io/discord/1459399539403522074.svg?label=Discord&logo=discord&color=blue)](https://discord.gg/D5e2czMTT9)
[![Zulip Chat](https://img.shields.io/badge/chat-on%20Zulip-5e7ce2?logo=zulip&logoColor=white)](https://apich.zulipchat.com/)
[![License](https://img.shields.io/crates/l/aevia)](https://opensource.org/license/apache-2.0)
[![Scc Count Badge Code](https://sloc.xyz/github/Apich-Organization/aevia/?category=code)](https://github.com/Apich-Organization/aevia/)
[![DOI](https://zenodo.org/badge/DOI/10.6084/m9.figshare.35156686.svg)](https://doi.org/10.6084/m9.figshare.35156686)
[![OpenSSF Best Practices](https://www.bestpractices.dev/projects/17322/badge)](https://www.bestpractices.dev/projects/17322)
[![OpenSSF Scorecard](https://api.scorecard.dev/projects/github.com/Apich-Organization/aevia/badge)](https://securityscorecards.dev/viewer/?uri=github.com/Apich-Organization/aevia)

Aevia 是面向科学计算的函数式语言。若一个函数把位移映射为势能，它对位移的导数就具有力的量纲，取负号得到回复力。Aevia 在符号求导、数值求解和张量运算中追踪这些量纲。[RSSN 内核](https://github.com/Apich-Organization/rssn)提供代数与数值算法。

```aevia,test
fn energy(x: Real[Length]): Real[Energy] = (2 N/m) * x^2 / 2

test "位移三米时的回复力" =
    let gradient = diff(energy)
    approx(-gradient(3 m)) == Ok(-6.0 N)
```

[自适应积分示例](examples/native_adaptive_quadrature.aev) 展示了如何处理跳跃间断点、向稀疏网格被积函数传入向量，并恢复积分结果的物理单位。

## 在作用域内推理符号公式

用 `assuming` 在局部化简符号表达式。`prove_report` 列出证明目标所用的前提和方法。下例中，`x^2 > y` 保证第一个因子为正。第二个因子等于 $(y-1)^2+1$，恒为正。若前提改为 `x^2 >= y`，则乘积可能为零。

多项式证明报告可列出 Bernstein、TPK+SOS、SOS 或 CAD。未决目标附有诊断。用 `explain_interchange` 和 `swap_measure_integrals` 核查并执行经认证的微积分变换。可调用契约能经别名和泛型调用传播受检条件。

```aevia,test
let x: Real = symbol("x")
let y: Real = symbol("y")
fn refined_sqrt(t: Real): Real = assuming t > 0 { simplify(sqrt(t^2)) }

test "自动 SOS 证明与作用域化简" =
    let sos = match prove_report(x^4 + 2 * y^2 + 1 > 0) with
        | Ok(r) -> r.status == "Proven"
        | Err(_) -> false
    sos && approx(refined_sqrt(3)) == Ok(3.0)

test "严格非线性约束保证乘积为正" =
    let p = (x^2 - y)*(y^2 - 2*y + 2)
    match assuming x^2 > y { prove_report(p > 0) } with
    | Ok(r) -> r.status == "Proven"
    | Err(_) -> false
```

```console
aevia test examples/automated_proving_and_interchange.aev
aevia run examples/automated_proving_and_interchange.aev
```

[自动化证明与算子交换示例](examples/automated_proving_and_interchange.aev) · [符号推理指南](examples/SYMBOLIC_GUIDE.zh-CN.md)

## 用 18 次采样恢复矩阵跳跃

[矩阵 Riemann–Hilbert 示例](examples/riemann_hilbert_jump.aev)在线段 [−1, 1] 上给出一个上三角矩阵跳跃条件。RSSN 在 16 个 Gauss–Legendre 配点和两个端点采样。程序复用所得的解，在四个复数点计算矩阵右上角元素，并与独立求得的柯西积分解析值比较。

| 计算位置 | 数值结果 | 解析对照 |
|---|---:|---|
| `z = i` 处的矩阵右上角元素 | 0.18169011381620936 | 与 ½ − 1/π 的绝对误差为 5.56 × 10⁻¹⁷ |
| `z = ±10⁻⁸ i` 处的右上角元素，上侧减下侧 | 0.9999999872676045 | 线段中点的边界跳跃量为 1 |

```console
aevia test examples/riemann_hilbert_jump.aev
aevia run examples/riemann_hilbert_jump.aev
```

![矩阵跳跃的 18 个采样点，以及虚轴上解的两个分支](examples/figures/riemann-hilbert-jump.png)

左图为跳跃矩阵的 18 个采样点。右图将同一个解在 48 处的数值与解析曲线对照。这 48 处的最大绝对误差为 $3.89 \times 10^{-16}$。

## 浮点求和只舍入一次

Aevia 将每个 binary64 输入按 $2^{-1074}$ 的整数倍精确累加。正负总量相消后，按最接近、相等时取偶的规则舍入一次。连续缓冲区、跨步视图和装箱浮点的整张量及按轴求和都走这条路径；并行部分和可以按任意顺序合并。

```aevia,test
let samples = [1.7e308 m, 1.7e308 m, -1.7e308 m]

test "带量纲的求和可跨越中间溢出" =
    sum(samples) == samples[0] && sum(reverse(samples)) == samples[0]
```

两个巨大正数与负项相消后，精确总和仍可表示，结果也保留长度量纲。[超累加器论文](https://arxiv.org/abs/1505.05571)

## 从物理模型到测量数据

把一个临界阻尼弹簧从静止状态释放。一秒后它在哪里？八次模拟传感器读数与模型吻合吗？[完整程序](examples/sim_io_visualization.aev)以米表示位置、以米每秒表示速度。自适应 Runge–Kutta 求解器为这两个状态分量分别接受带量纲的绝对容差。

在源码仓库或解压后的发布目录运行以下命令。最后一条命令会将结果写入当前目录。

```console
aevia check examples/sim_io_visualization.aev
aevia test examples/sim_io_visualization.aev
aevia run examples/sim_io_visualization.aev
```

![3.5 秒内的数值解与八次模拟读数，以及以毫米表示的残差](examples/figures/damped-spring.png)

初始位置为 1 m，一秒后模型预测的位置为 **0.735759 m**。程序将八个时刻的数值解与解析解逐一比较，要求误差低于 1 µm，再检查传感器残差是否小于 15 mm。导出的 CSV 和 NumPy 文件包含相同的八行数据。程序还会生成 SVG 对比图、HTML 残差图和 GIF 动画。

## 在点云中找出一个环

[点云工作流](examples/point_cloud_persistence.aev)从 CSV 读取八个模拟测点，为坐标赋予毫米单位，再计算 Vietoris–Rips 持久同调。寿命最长的环从 **0.771 m** 持续到 **1.848 m**。连接距离为 **1.2 m** 时，增加一个中心测点便可填上这个环。测试用正八边形的独立几何计算核对区间两端，以及加入中心点后的变化。

```console
aevia test examples/point_cloud_persistence.aev
aevia run examples/point_cloud_persistence.aev
```

![有无中心测点时，1.2 m 内的连接关系及对应的持久区间](examples/figures/point-cloud-persistence.png)

| 示例 | 可以复现的计算 |
|---|---|
| [精确算术](examples/multiprecision_interval.aev) | 用向下、向上舍入得到的两个二进有理数包围 √2。 |
| [自然单位制](examples/natural.aev) | 在 ℏ = c = 1 下计算康普顿波长，再换回 SI 单位。 |
| [稀疏系统](examples/sparse.aev) | 组装热传导差分矩阵，对比共轭梯度法与稀疏 LU 分解的解。 |
| [全部示例](examples/README.zh-CN.md) | 信号处理、符号代数、多精度运算，以及 ODE、PDE 和 SDE 求解器。 |
| [自动化证明与算子交换](examples/automated_proving_and_interchange.aev) | 通过 SOS 证明非线性多项式不等式、在 `assuming` 下化简并交换经认证的测度积分。 |

## 安装与运行

安装脚本默认选择最新稳定版。你可以运行以下命令将其安装到你的系统中。

```console
curl -fsSL https://aevia.apich.org/install.sh | sh
```

```powershell
& ([scriptblock]::Create((irm 'https://aevia.apich.org/install.ps1')))
```

两个安装脚本都会验证归档校验和。若已安装支持 `gh release verify-asset` 的 GitHub CLI 并完成登录，脚本还会验证发布证明。归档内含 `aevia`、`aevia-lsp`、`aevia-pkg`、示例与语言规范。[手动安装和每日构建](https://aevia.apich.org/cli?lang=zh)

运行 `aevia` 进入 REPL。输入 `2 m + 30 cm` 求值，再用 `:type 2 m + 30 cm` 查看类型。运行 `aevia init model` 可建立一个包，进入新目录后即可用 `aevia run` 运行或用 `aevia test` 测试。[包指南](platform/manuals/book/zh/10-modules-and-packages.md)

## 从源码构建

使用 Rust 1.100 或更新版本，将配套的 RSSN 仓库放在 Aevia 的同级目录。Aevia v0.1.0 正式版配套 RSSN v0.3.0。默认原生工具链包含 Cranelift、wgpu 和 NumPy IO。用 `aevia devices` 查看可用后端，用 `--jobs` 限制并行工作线程数。

```console
bazel build //:toolchain //:platform_cli
bazel test //:rust_all_features_test
```

[Bazel 构建指南](BAZEL.zh-CN.md)涵盖与 RSSN 联合测试、源码生成和发布归档。[平台指南](platform/README.zh-CN.md)介绍包签名与发布、浏览器求值，以及平台部署。

[标准库](https://aevia.apich.org/stdlib?lang=zh) · [语言规范](spec/README.md) · [编辑器](editors/README.zh-CN.md) · [架构](ARCHITECTURE.zh-CN.md) · [变更日志](CHANGELOG.zh-CN.md) · [参与贡献](CONTRIBUTING.zh-CN.md) · [Apache 许可证 2.0](LICENSE)
