# `Units.Planck`

Source: `stdlib/Units/Planck.aev`

Physical constants in Planck units: c = hbar = G = k_B = 4 pi epsilon_0 = 1 (Gaussian charge); mechanical, thermal and electromagnetic quantities are pure numbers.

Use `module Example with units planck` to apply the same convention
to your module's unit literals and dimension annotations.

## `let F`

```aevia
let F: Float[1/Amount]
```

Faraday constant (SI 2019 definition, exact).
The conversion uses a fractional power, so this constant is a `Float` in these units.
## `let G`

```aevia
let G: Real[Length^3/(Mass*Time^2)]
```

Newtonian constant of gravitation (CODATA 2022, measured)
## `let G_0`

```aevia
let G_0: Real[Current^2*Time^3/(Length^2*Mass)]
```

conductance quantum (SI 2019 definition, exact)
## `let K_J`

```aevia
let K_J: Float
```

Josephson constant (SI 2019 definition, exact).
The conversion uses a fractional power, so this constant is a `Float` in these units.
## `let K_cd`

```aevia
let K_cd: Real[Luminosity*Time^3/(Length^2*Mass)]
```

luminous efficacy (SI 2019 definition, exact)
## `let M_u`

```aevia
let M_u: Float[1/Amount]
```

molar mass constant (SI 2019 definition, exact).
The conversion uses a fractional power, so this constant is a `Float` in these units.
## `let N_A`

```aevia
let N_A: Real[1/Amount]
```

Avogadro constant (SI 2019 definition, exact)
## `let Phi_0`

```aevia
let Phi_0: Float
```

magnetic flux quantum (SI 2019 definition, exact).
The conversion uses a fractional power, so this constant is a `Float` in these units.
## `let R`

```aevia
let R: Real[Length^2*Mass/(Amount*Temperature*Time^2)]
```

molar gas constant (SI 2019 definition, exact)
## `let R_K`

```aevia
let R_K: Real[Length^2*Mass/(Current^2*Time^3)]
```

von Klitzing constant (SI 2019 definition, exact)
## `let R_inf`

```aevia
let R_inf: Float
```

Rydberg constant (CODATA 2022, measured).
The conversion uses a fractional power, so this constant is a `Float` in these units.
## `let T_tp`

```aevia
let T_tp: Float
```

triple point of water (CGPM 1954, exact).
The conversion uses a fractional power, so this constant is a `Float` in these units.
## `let a_0`

```aevia
let a_0: Float
```

Bohr radius (CODATA 2022, measured).
The conversion uses a fractional power, so this constant is a `Float` in these units.
## `let alpha`

```aevia
let alpha: Real
```

fine-structure constant (CODATA 2022, measured)
## `let atm`

```aevia
let atm: Real[Mass/(Length*Time^2)]
```

standard atmosphere (CGPM 1954, exact)
## `let c`

```aevia
let c: Real[Length/Time]
```

speed of light in vacuum (SI 2019 definition, exact)
## `let dnu_Cs`

```aevia
let dnu_Cs: Float
```

caesium hyperfine frequency (SI 2019 definition, exact).
The conversion uses a fractional power, so this constant is a `Float` in these units.
## `let e`

```aevia
let e: Float
```

elementary charge (SI 2019 definition, exact).
The conversion uses a fractional power, so this constant is a `Float` in these units.
## `let epsilon_0`

```aevia
let epsilon_0: Real[Current^2*Time^4/(Length^3*Mass)]
```

vacuum electric permittivity (CODATA 2022, measured)
## `let g_n`

```aevia
let g_n: Float
```

standard acceleration of gravity (CGPM 1901, exact).
The conversion uses a fractional power, so this constant is a `Float` in these units.
## `let h`

```aevia
let h: Real[Length^2*Mass/Time]
```

Planck constant (SI 2019 definition, exact)
## `let hbar`

```aevia
let hbar: Real[Length^2*Mass/Time]
```

reduced Planck constant (SI 2019 definition, exact)
## `let k_B`

```aevia
let k_B: Real[Length^2*Mass/(Temperature*Time^2)]
```

Boltzmann constant (SI 2019 definition, exact)
## `let m_e`

```aevia
let m_e: Float
```

electron mass (CODATA 2022, measured).
The conversion uses a fractional power, so this constant is a `Float` in these units.
## `let m_n`

```aevia
let m_n: Float
```

neutron mass (CODATA 2022, measured).
The conversion uses a fractional power, so this constant is a `Float` in these units.
## `let m_p`

```aevia
let m_p: Float
```

proton mass (CODATA 2022, measured).
The conversion uses a fractional power, so this constant is a `Float` in these units.
## `let m_u`

```aevia
let m_u: Float
```

atomic mass constant (CODATA 2022, measured).
The conversion uses a fractional power, so this constant is a `Float` in these units.
## `let mu_0`

```aevia
let mu_0: Real[Length*Mass/(Current^2*Time^2)]
```

vacuum magnetic permeability (CODATA 2022, measured)
## `let mu_B`

```aevia
let mu_B: Float
```

Bohr magneton (CODATA 2022, measured).
The conversion uses a fractional power, so this constant is a `Float` in these units.
## `let sigma_SB`

```aevia
let sigma_SB: Real[Mass/(Temperature^4*Time^3)]
```

Stefan-Boltzmann constant (CODATA 2022, measured)
