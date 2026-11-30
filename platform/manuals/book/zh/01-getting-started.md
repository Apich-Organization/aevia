# 开始使用 Aevia

Aevia 将物理量纲纳入程序的类型检查。本书从带量纲的值入手，用类型表达模型中的方程，对照已知结果验证模型，再将它打包供其他程序使用。[语言规范](/spec?lang=zh)定义语言规则，[标准库](/stdlib?lang=zh)说明可调用的功能。

## 使用工具链

从注册中心的[安装页面](/cli?lang=zh)安装工具链。将可执行文件添加到 PATH，再运行 `aevia --version`。CLI 和注册中心客户端是两个独立的可执行文件。本地运行示例只需要 `aevia`，下载或发布包还需要 `aevia-pkg`。

运行 `aevia` 启动 REPL。先输入 `2 m + 30 cm`，再输入 `:type 2 m + 30 cm`，查看结果的长度量纲。输入 `2 m + 30 s`，对照诊断中的预期量纲和实际量纲。用 `:help` 查看命令，用 `:quit` 结束会话。

## 编写并运行文件

将下列程序保存为 `fall.aev`，或在交互版中选择**运行**。

```aevia,run
fn main(): IO Unit = do
    let height: Float[Length] = 20.0 m
    let gravity: Float[Length/Time^2] = 9.80665 m/s^2
    let elapsed = sqrt(2.0 * height / gravity)
    println(elapsed)
```

先运行 `aevia check fall.aev`，再运行 `aevia run fall.aev`。中间值 `2h/g` 的量纲是时间的平方，开平方得到时间。在这个重力加速度恒定的模型中，下落 20 m 约需 2.02 s。

## 试着改两处

1. 将 `20.0 m` 改为 `80.0 m`。程序仍能通过检查。先预测下落时间，再运行验证。高度增至四倍，时间增至两倍，约为 4.04 s。
2. 将 `80.0 m` 改为 `80.0 s`，重新检查。诊断会指出变量声明要求长度，而给出的值是时间。把单位改回去，就能再次运行模型。

浏览器每次执行一个文件，并限制执行时间。多模块项目、需要输入文件的程序和耗时较长的计算可以用 CLI 运行。下载版教程包含相同的示例，供离线学习。

接下来阅读[值与函数](02-values-and-functions.md)。如遇到与 `Result` 或 `Option` 有关的诊断，可查阅[错误处理](23-error-handling-and-relax-result.md)。
