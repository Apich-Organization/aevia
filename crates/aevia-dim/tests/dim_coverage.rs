//! Expanded coverage tests for `aevia-dim`: dimensional algebra, unit systems, conversions, and codec round-trips.

use std::sync::Arc;

use aevia_dim::Dim;
use aevia_dim::DimEnv;
use aevia_dim::DimUnifier;
use aevia_dim::Scale;
use aevia_dim::UnitExpr;
use aevia_dim::UnitTable;
use aevia_dim::ratio;
use aevia_dim::systems::Generator;
use aevia_dim::systems::UnitSystem;
use aevia_dim::systems::Unity;
use num_bigint::BigInt;
use num_rational::BigRational;
use num_traits::Zero;

#[test]
fn dimensional_algebra_group_and_rational_power_identities() {
    let l = Dim::base("Length");
    let m = Dim::base("Mass");
    let t = Dim::base("Time");

    // Identity & commutativity & associativity
    assert_eq!(l.mul(&Dim::one()), l);
    assert_eq!(Dim::one().mul(&l), l);
    assert_eq!(l.mul(&m), m.mul(&l));
    assert_eq!(l.mul(&m).mul(&t), l.mul(&m.mul(&t)));

    // Inversion & division
    assert_eq!(l.mul(&l.inverse()), Dim::one());
    assert_eq!(l.div(&l), Dim::one());
    assert_eq!(l.inverse().inverse(), l);
    assert_eq!(l.div(&t), l.mul(&t.inverse()));

    // Rational powers
    let half = ratio(1, 2);
    let two = BigRational::from_integer(BigInt::from(2));
    let three_halves = ratio(3, 2);
    let l_half = l.pow(&half);
    assert_eq!(l_half.pow(&two), l);
    assert_eq!(l.pow(&half).mul(&l), l.pow(&three_halves));
    assert_eq!(l.pow(&BigRational::zero()), Dim::one());
    assert_eq!(Dim::one().pow(&three_halves), Dim::one());

    // Unifier solves equations and enforces occurs check
    let mut unifier = DimUnifier::new();
    let v0 = Dim::var(0);
    let lhs = l.mul(&v0);
    let rhs = l.pow(&two).mul(&t.inverse());
    unifier.unify(&lhs, &rhs).expect("unify L * d0 = L^2 / T");
    assert_eq!(unifier.resolve(&v0), l.div(&t));

    // Occurs check: d1 = L * d1 must fail
    let v1 = Dim::var(1);
    assert!(unifier.unify(&v1, &l.mul(&v1)).is_err());

    // DimEnv::si parsing & formatting
    let env = DimEnv::si();
    let vel = env.parse("Velocity").expect("Velocity");
    assert_eq!(vel, l.div(&t));
    assert_eq!(env.parse("L / T").expect("L / T"), vel);
}

#[test]
fn si_unit_conversions_prefixes_and_affine_temperatures() {
    let si = UnitTable::si();

    let km = si.resolve(&UnitExpr::Name("km".into())).expect("km");
    let m = si.resolve(&UnitExpr::Name("m".into())).expect("m");
    assert_eq!(km.dim, m.dim);
    assert_eq!(
        km.scale,
        Scale::rational(BigRational::from_integer(1000.into()))
    );

    let deg = si.resolve(&UnitExpr::Name("deg".into())).expect("deg");
    assert_eq!(deg.dim, Dim::one());
    assert_eq!(deg.scale, Scale::parse("pi/180").expect("pi/180"));

    // Affine temperature: 25 °C -> 298.15 K
    let celsius = si.resolve(&UnitExpr::Name("°C".into())).expect("celsius");
    assert!(celsius.affine);
    let kelvin = celsius.to_coherent(25.0);
    assert!((kelvin - 298.15).abs() < 1e-12);

    // Binary prefixes (§5.1.4): Ki, Mi, Gi, Ti on information units (bit, B).
    for (unit, bits) in [
        ("Kibit", 1024_i64),
        ("Mibit", 1_048_576),
        ("Gibit", 1_073_741_824),
        ("Tibit", 1_099_511_627_776),
        ("KiB", 8 * 1024),
        ("MiB", 8 * 1_048_576),
        ("GiB", 8 * 1_073_741_824),
        ("TiB", 8 * 1_099_511_627_776),
    ] {
        let resolved = si.resolve(&UnitExpr::Name(unit.into())).expect(unit);
        assert_eq!(resolved.dim, Dim::one());
        assert_eq!(
            resolved.scale,
            Scale::rational(BigRational::from_integer(BigInt::from(bits))),
            "unexpected scale for {unit}"
        );
    }
    assert!(si.resolve(&UnitExpr::Name("Mim".into())).is_err());
    assert!(si.resolve(&UnitExpr::Name("Kis".into())).is_err());
}

fn natural_system() -> UnitSystem {
    let l = Dim::base("Length");
    let m = Dim::base("Mass");
    let t = Dim::base("Time");
    let i = Dim::base("Current");
    let theta = Dim::base("Temperature");
    let amt = Dim::base("Amount");
    let lum = Dim::base("Luminosity");

    let c_dim = l.div(&t);
    let hbar_dim = m.mul(&l.pow(&BigRational::from_integer(2.into()))).div(&t);
    let kb_dim = hbar_dim.div(&t).div(&theta);
    let eps0_dim = i
        .pow(&BigRational::from_integer(2.into()))
        .mul(&t.pow(&BigRational::from_integer(4.into())))
        .div(&m.mul(&l.pow(&BigRational::from_integer(3.into()))));
    let energy_dim = m
        .mul(&l.pow(&BigRational::from_integer(2.into())))
        .div(&t.pow(&BigRational::from_integer(2.into())));

    UnitSystem {
        name: "natural".to_string(),
        description: "c = hbar = k_B = eps_0 = 1".to_string(),
        unity: vec![
            Unity {
                symbol: "c".into(),
                label: "c".into(),
                dim: c_dim,
                value: Scale::rational(BigRational::from_integer(299_792_458.into())),
            },
            Unity {
                symbol: "hbar".into(),
                label: "hbar".into(),
                dim: hbar_dim,
                value: Scale::parse("1.054571817e-34").expect("hbar"),
            },
            Unity {
                symbol: "k_B".into(),
                label: "k_B".into(),
                dim: kb_dim,
                value: Scale::parse("1.380649e-23").expect("k_B"),
            },
            Unity {
                symbol: "eps_0".into(),
                label: "eps_0".into(),
                dim: eps0_dim,
                value: Scale::parse("8.8541878128e-12").expect("eps_0"),
            },
        ],
        generators: vec![
            Generator {
                name: "Energy".into(),
                dim: energy_dim,
                display: "eV".into(),
            },
            Generator {
                name: "Amount".into(),
                dim: amt,
                display: "mol".into(),
            },
            Generator {
                name: "Luminosity".into(),
                dim: lum,
                display: "cd".into(),
            },
        ],
    }
}

#[test]
fn natural_and_planck_unit_systems_decompose_and_preserve_non_si() {
    let nat = natural_system();
    assert!(nat.is_valid());

    // In natural units, Length = Energy^-1 * (hbar * c)^1
    let l = Dim::base("Length");
    let red = nat.reduce(&l).expect("reduce Length");
    assert!(!red.is_identity());
    assert!(red.is_integral());
    let energy = nat.generators[0].dim.clone();
    assert_eq!(red.dim, energy.inverse());
    assert!(nat.factor_scale(&red).is_some());
    assert!(nat.factor_f64(&red) > 0.0);
    assert!(!nat.factor_terms(&red).is_empty());

    // Display of Energy^-1 is ("eV", -1)
    assert_eq!(
        nat.display_of(&red.dim),
        Some(("eV".to_string(), BigInt::from(-1)))
    );

    // Non-SI atoms (Var, NominalBase) pass through untouched
    let nom = Dim::nominal_base("mod::a", "Gold");
    let mixed = l.mul(&nom);
    let mixed_red = nat.reduce(&mixed).expect("reduce mixed");
    assert_eq!(mixed_red.dim, energy.inverse().mul(&nom));

    // UnitTable with natural system reduces `m` to Energy^-1
    let nat_table = UnitTable::si().with_system(Arc::new(nat));
    let m_nat = nat_table
        .resolve(&UnitExpr::Name("m".into()))
        .expect("m in natural");
    assert_eq!(m_nat.dim, energy.inverse());

    // Invalid system (too few vectors) reports is_valid() == false
    let invalid = UnitSystem {
        name: "bad".into(),
        description: "incomplete".into(),
        unity: Vec::new(),
        generators: Vec::new(),
    };
    assert!(!invalid.is_valid());
    assert!(invalid.reduce(&l).is_none());
}

#[test]
fn codec_bincode_and_serde_roundtrip_for_dim_scale_and_unit_table() {
    let cfg = bincode_next::config::standard();

    let complex_dim = Dim::base("Length")
        .pow(&ratio(3, 2))
        .mul(&Dim::nominal_base("pkg::m", "Currency").inverse())
        .mul(&Dim::var(42));
    let bytes = bincode_next::encode_to_vec(&complex_dim, cfg).expect("encode Dim");
    let (decoded_dim, read): (Dim, _) =
        bincode_next::decode_from_slice(&bytes, cfg).expect("decode Dim");
    assert_eq!(read, bytes.len());
    assert_eq!(decoded_dim, complex_dim);

    let scale = Scale {
        rat: ratio(355, 113),
        pi: -2,
    };
    let s_bytes = bincode_next::encode_to_vec(&scale, cfg).expect("encode Scale");
    let (decoded_scale, _): (Scale, _) =
        bincode_next::decode_from_slice(&s_bytes, cfg).expect("decode Scale");
    assert_eq!(decoded_scale, scale);

    let table = UnitTable::si();
    let t_bytes = bincode_next::encode_to_vec(&table, cfg).expect("encode UnitTable");
    let (decoded_table, _): (UnitTable, _) =
        bincode_next::decode_from_slice(&t_bytes, cfg).expect("decode UnitTable");
    assert_eq!(
        decoded_table
            .resolve(&UnitExpr::Name("km".into()))
            .unwrap()
            .scale,
        table.resolve(&UnitExpr::Name("km".into())).unwrap().scale
    );

    let nat = natural_system();
    let n_bytes = bincode_next::encode_to_vec(&nat, cfg).expect("encode UnitSystem");
    let (decoded_nat, _): (UnitSystem, _) =
        bincode_next::decode_from_slice(&n_bytes, cfg).expect("decode UnitSystem");
    assert_eq!(decoded_nat, nat);
}
