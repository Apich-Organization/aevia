# Aevia 示例

[English](README.md)

在仓库根目录使用 `aevia run examples/FILE.aev` 运行完整程序。包含断言的示例用 `aevia test examples/FILE.aev` 验证。

## 快速开始

| 示例 | 学习内容 |
|---|---|
| [运动学](kinematics.aev)与[单位](units.aev) | 精确与近似量、单位转换、仿射温度 |
| [张量](tensors.aev)与[稀疏张量](sparse.aev) | 矩阵乘积、归约、存储格式 |
| [矩阵运算](matrix_operations.aev) | 稠密矩阵构造（`fill`、`linspace`、`eye`、`diag`）、`trace`、`tril`/`triu` 与 `set` |
| [微积分](calculus.aev)与[符号表达式](symbolic.aev) | 求导、积分、极限、解方程 |
| [自动化证明与算子交换](automated_proving_and_interchange.aev) | `@theorem` 引理、`PolySign` SOS `prove_report`、作用域 `assuming` 与可核查 `swap_measure_integrals` |
| [模块](modules/main.aev)（[Geometry.Shapes](modules/Geometry/Shapes.aev)） | 跨多文件项目的导入 |
| [自然单位](natural.aev)与 [RSSN 算子](rssn.aev) | 自然单位下的量纲检查和带类型的内核接口 |
| [并行计算](parallel.aev) | 保序映射、归约、并行任务 |
| [绘制传感器测量结果](plot_series.aev) | 共用坐标轴、误差条、直方图和 SVG、HTML、GIF 动画导出 |
| [仿真 IO 与可视化](sim_io_visualization.aev) | 求解临界阻尼弹簧，将各采样点与解析解对照，再将同一组数据导出为 CSV、NumPy 及图形 |
| [点云持久同调](point_cloud_persistence.aev) | 从 CSV 读取测量坐标，找出环持续存在的距离区间，再加入中心点作对照 |
| [数值计算指南](NUMERICAL_GUIDE.zh-CN.md) | RSSN 示例、自适应求解器、随机轨迹和带量纲模型 |

## 单位、测量与校准

| 示例 | 演示内容 |
|---|---|
| [传感器校准](sensor_calibration.aev)与[弛豫拟合](relaxation_fit.aev) | 带量纲残差、质量阈值和模型拟合 |
| [多项式校准](polynomial_calibration.aev) | 拟合带量纲轨迹，复合时钟校准，再批量求值 |
| [带量纲向量更新](measured_vector_updates.aev) | 用速度和时间向量在单次向量调用中批量更新位置 |
| [带量纲网格](measured_mesh.aev) | 用带量纲坐标三角剖分，计算面积和体积，提取四面体边界面 |
| [带量纲状态空间仿真](measured_state_space.aev) | 离散化带量纲模型并仿真连续和离散响应 |
| [带量纲数值计算](dimensioned_numerics.aev) | PCHIP、归一化多项式拟合、带速度系数的 OLS、Schur/矩阵平方根、物理反向 AD、Romberg 与缩放 L-BFGS |
| [物理函数](physical_functions.aev) | 生成的 SI 物理契约、采样泛函内积/范数/投影及复制输入分位数 |
| [Option 数值接口](option_numerics.aev) | 原生带类型的 Option 带宽、统计结果字段与带单位几何求交 |

## 信号处理与控制

| 示例 | 演示内容 |
|---|---|
| [频谱分析](frequency_analysis.aev) | 将零频移至中心，并从半谱重建奇数长度的带量纲信号 |
| [Kalman 跟踪](kalman_tracking.aev) | 滤波和平滑带量纲观测、还原差分信号并计算滑动统计量 |
| [零相位滤波](zero_phase_filter.aev) | 平滑带量纲的压力脉冲，保留采样位置和单位 |
| [三对角弹簧链](tridiagonal_spring_chain.aev) | 只用对角线求解带量纲方程组 |

## 精确算术、代数与数论

| 示例 | 演示内容 |
|---|---|
| [精确二进制多精度运算](dyadic_real.aev) | 以明确的舍入规则比较与计算二进制多精度值 |
| [多精度区间](multiprecision_interval.aev) | 用向相反方向舍入的二进数夹逼 $\sqrt{2}$ |
| [精确模向量](exact_modular_vectors.aev) | 使用全宽余数、模点积、批量逆元和宽整数模幂 |
| [精确同余方程](exact_congruences.aev) | 精确模同余与数论归约 |
| [宽整数同余方程](wide_congruences.aev) | 求解周期超过 128 位的广义中国剩余定理问题 |
| [模多项式乘法](modular_polynomials.aev) | 计算系数卷积，查看精确生成元和 Bézout 系数 |
| [精确矩阵标准形](exact_matrix_normal_form.aev) | 对带量纲系数做归一化并求出 Smith 标准形的两个变换矩阵 |
| [多项式根界](polynomial_root_bounds.aev) | 计算多项式根的圆盘或圆环界，以及单位圆盘内的 Koebe 增长界 |
| [组合与概率](combinatorial_probabilities.aev) | 用精确整数计数计算对数二项式系数、多项式系数和 Beta 分位数 |
| [RSSN 无平方因子分解](rssn_square_free_factors.aev) | 按重数分组的有理数域无平方因子分解 |
| [RSSN 符号验证](rssn_verification.aev) | 由 RSSN 验证并解码为 Aevia 布尔值的符号命题 |

## 符号数学与特殊函数

[作用域符号推理](SYMBOLIC_GUIDE.zh-CN.md) 介绍假设、类型化证明报告、测度换序和可调用契约。

| 示例 | 演示内容 |
|---|---|
| [矩阵 Riemann–Hilbert 跳跃问题](riemann_hilbert_jump.aev) | 从三角跳跃矩阵求解，在割线两侧求值，并与柯西积分的解析解对照。 |
| [复坐标映射](complex_coordinate_maps.aev) | 无量纲球极投影坐标、有限逆投影与两个逆 Joukowsky 分支 |
| [复特殊函数](complex_special_functions.aev) | 解析延拓多项式与具名复数结果 |
| [双曲坐标图](hyperbolic_charts.aev) | 上半平面与 Poincaré 圆盘中的测地距离 |
| [Weierstrass 周期](weierstrass_periods.aev) | 斜周期格的 Weierstrass 导数与不变量 |
| [符号 Bessel 根](symbolic_bessel_roots.aev) | 符号微分 Bessel 根计算 |
| [符号自举求值](symbolic_bootstrap.aev) | 符号数值自举求值 |
| [符号分布尾部](symbolic_distribution_tails.aev) | 来自生成 RSSN 分布接口的受检标量概率 |
| [符号 Hill 方程](symbolic_hill.aev) | Hill 方程的符号 PDE 分析 |
| [符号 Poisson 边界](symbolic_poisson_boundary.aev) | 微分封装校验与动态 RSSN 内核输出 |

## 数值插值、微分与线性代数

| 示例 | 演示内容 |
|---|---|
| [列插值分解](numerical_column_interpolation.aev) | 按输入顺序返回无量纲系数的插值分解 |
| [PCHIP 分段插值](numerical_pchip_segments.aev) | 带物理单位的分段三次 Hermite 插值多项式段 |
| [缩放 RBF 插值](numerical_rbf_scaled.aev) | 缩放径向基函数插值 |
| [Richardson 外推](numerical_richardson_extrapolation.aev) | 保持带量纲张量定义域的 Richardson 外推 |
| [Riemann 张量](numerical_riemann_tensor.aev) | 带量纲度量上的数值 Riemann 曲率张量求值 |
| [Shepard 反距离加权](numerical_shepard_idw.aev) | 保留纵坐标单位的反距离加权插值 |
| [重采样](resampling.aev) | 具有独立样本/统计量单位、随机种子和预算的自助法/刀切法回调 |
| [稀疏谱维数](sparse_spectral_dimensions.aev) | Lanczos、Arnoldi、移位求逆、AMG 与物理特征值/残差量纲 |

## 自适应 ODE、PDE 与 SDE 求解器

| 示例 | 演示内容 |
|---|---|
| [自适应几何 ODE](ode_adaptive_geometric.aev) | RK4、Verlet、Ruth4、隐式中点与 Gauss–Legendre 方法（含误差控制、稠密输出和终止事件） |
| [自适应 DAE](ode_adaptive_dae.aev) | 带显式量纲与无量纲化尺度的残差型和半显式 DAE |
| [自适应 DDE](ode_adaptive_dde.aev) | 带历史函数与已接受步插值的时滞微分方程 |
| [自适应热传导 PDE](pde_adaptive_heat.aev) | 1D–3D 网格上的显式、后向 Euler、Crank–Nicolson 与 ADI 扩散 |
| [自适应波动 PDE](pde_adaptive_wave_event.aev) | 分离位移/速度量纲与终止事件 |
| [高级自适应 PDE](pde_adaptive_advanced.aev) | FEM theta 方法、FVM 重构、DG SSPRK3 与谱 ETDRK4 |
| [隐式自适应 SDE](sde_adaptive_implicit.aev) | 自适应隐式 Brownian 方法与可复现路径 |
| [跳跃扩散 SDE](sde_adaptive_jump.aev) | 保留到达时间与标记的自适应跳跃扩散 |
| [Lévy 驱动 SDE](sde_adaptive_levy.aev) | 带显式参考时间约定的稳定 Lévy 噪声 |
| [Yee 平面波](yee_plane_wave.aev) | 保持电场与磁场样本交错的垂直入射 TF/SF 线 |

## 原生内核对象与物理模型

| 示例 | 演示内容 |
|---|---|
| [可移植模型](portable_models.aev) | 不透明 k-d 树/B 样条适配器、带量纲最近距离、缩放 RBF 与夹紧斜率 |
| [原生自动微分](native_autodiff.aev) | 原生 Dual 回调、作用域反向磁带、物理导数与参考尺度不变性 |
| [原生后端](native_backend.aev) | 会话级解释器编译、混合物理参考尺度与单位拒绝 |
| [原生代数模型](native_algebra_models.aev) | 可移植 Float/精确矩阵、归一化多项式微积分、样条/Chebyshev 方法与原生因子 |
| [原生 B 样条](native_bspline.aev) | 原生 B 样条求值与求导 |
| [原生回调槽](native_callback_slots.aev) | 带物理单位的带类型回调槽调用 |
| [原生内核族](native_kernel_families.aev) | 编码、有限域、置换、拓扑、整同调、持续同调、分形与稳健统计 |
| [原生执行](native_execution.aev) | 混合单位磁带值/梯度、物理设备列与几何化相对论 |
| [原生离散对象](native_discrete_objects.aev) | 有状态随机流、精确群/李代数模型、带量纲图形与复数包围 |
| [原生线性张量](native_linear_tensors.aev) | 显式张量列（TT）与压缩线性代数对象 |
| [原生力学](native_mechanics.aev) | 原生有限元材料、模型与物理应力 |
| [原生 Jacobian](native_jacobian.aev) | 原生 Jacobian 提供器与受检结构化回调 |
| [原生 ODE 对象](native_ode_objects.aev) | 混合位置/速度状态、保留原生轨迹与求解器预算 |
| [原生粒子引擎](native_particle_engines.aev) | 原生分子动力学几何、SI 粒子能量、带量纲多重网格、GPE 归一化与分步波函数范数 |
| [原生流守恒](native_flow_conservation.aev) | DG/FV 守恒与预备精确气体 Riemann 采样 |
| [原生 EPD Goursat](native_epd_goursat.aev) | 有序场点处的带量纲采样特征数据 |
| [原生三维 FVM 对流](native_fvm_advection3.aev) | 带量纲场与边界掩码的三维有限体积对流 |
| [原生连续介质模型](native_continuum_models.aev) | BEM 几何、周期 Helmholtz 批处理、Ricci 曲率、气体通量、超弹性应力与有限元 |

[教程](https://aevia.apich.org/book?lang=zh)按顺序介绍小程序，并提供改变输入和验证结果的练习。
