"""Aevia language tests and the smaller native release smoke suite."""

_BACKENDS = ["--backend=ast", "--backend=ir"]

# Discover the source suites from the same tree that supplies the CLI. The JIT
# stress case needs the IR backend's tail-call support.
def contract_plan(sources):
    return _BACKENDS + [
        "--example=" + example
        for example in ["sensor_calibration", "relaxation_fit", "complex_special_functions"]
    ] + ["--source=" + path for path in sources if path != "tests/jit_native.aev"] + [
        "--ir-source=tests/jit_native.aev",
    ]

RSSN_RELEASE_PLAN = _BACKENDS + [
    "--source=tests/domain_" + suite + ".aev"
    for suite in [
        "acoustic_storage",
        "cad_mesh",
        "complex_ball_certification",
        "complex_coordinate_maps",
        "complex_elliptic",
        "complex_extended_special",
        "complex_root_isolation",
        "complex_root_iterations",
        "conformal_kernels",
        "conformal_stencil",
        "conformal_szego",
        "contour_compatibility",
        "contour_deformation",
        "control_mpc",
        "control_trajectories",
        "control_transfer",
        "dense_economy",
        "finite_field_ntt",
        "glm_links",
        "holonomic_borel_laurent",
        "interpolation",
        "hyperelastic_observer",
        "krylov_csr",
        "linear_programming",
        "mcmc",
        "modular",
        "mp_bessel",
        "mp_complex_exp_log",
        "mp_complex_inverse",
        "mp_complex_root_power",
        "mp_complex_trigonometry",
        "mp_dirichlet",
        "mp_enclosures",
        "mp_error_functions",
        "mp_gamma_family",
        "multiprecision",
        "native_split_step",
        "numerical_transforms",
        "optimizer",
        "parallel_quadrature",
        "planar_meshgen",
        "real_polynomial",
        "riemann_covering",
        "riemann_hilbert",
        "riemann_hilbert_scalar",
        "schwarz_christoffel_solve",
        "sparse_exact",
        "sparse_sqp",
        "saddle",
        "survival_models",
        "univalent",
        "univalent_sampled",
    ]
]
