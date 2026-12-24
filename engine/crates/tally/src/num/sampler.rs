//! One path's sample at an address: the uniform u of its hash, and a normal's or a lognormal's
//! quantile at u in 128-bit fixed point.
//! Spec: L §5.16 (a sample is `quantile(D, u)`), §7.3 (correctly rounded to the step); E §7.
//! Twin: engine/tools/refcore/dists.py (`uniform_of`, `sample`).
//! Invariants: a sample is given only where both ends of an interval round to one step, and the
//! true quantile lies strictly between them; else the exact quantile answers.
//! PERF: P8-4, P8-L1 (a sample's cost a path); plain twin: quantile.rs.
//!
//! u is never ½, so z = Φ⁻¹(u) is ζ or −ζ with ζ > 0 and Q(ζ) = v, v = min(u, 1 − u) and Q the
//! upper tail. ζ = (j + t)/8 for the row j of [`ROWS`] with Q((j + 1)/8) < v ≤ Q(j/8), and t
//! from 0 to 1 solves K(t) = ∫₀ᵗ g = 8·(Q(j/8) − v)/φ(j/8), g(s) = e^(−js/64 − s²/128). A unit
//! is 2^−62 and every rounding goes to the nearest one. For every j ≤ 73:
//!
//! - S1: a coefficient of g is off by at most 0.802 units, up to the power [`TERMS`];
//! - S2: K(t) by Horner's rule is off by at most 24.20;
//! - S3: its target, the row's own rounding included, by 2.011;
//! - S4: the powers past [`TERMS`] add up to at most 0.002;
//! - S5: 1/g(t) ≤ 3.154;
//! - S6: so t is off by at most (24.20 + 0.002 + 2.011 + [`NEAR`]) × 3.154 < 89 < [`FAR`].
//!
//! A lognormal is e^y with y = m + s·z, and r = y − n·ln 2 for the n that leaves |r| ≤ 0.3466:
//!
//! - S7: r is off by at most Δ = 2 + ⌈[`FAR`]·s/8⌉: a floor, the rounding of n·ln 2, and z's
//!   own, s times;
//! - S8: e^r is off by at most e^0.3466·Δ·(1 + 2^−21) + 1.31 < 1.5·Δ + 3, for a Δ below 2^40.
//!
//! None of it rests on how t was found, only on the rest it leaves in the sum. A change of a
//! constant here needs S1 to S8 again.

use super::big::{Big, BigRat, Side};
use super::bound::{Approx, Function, Precision};
use super::hull::{Family, Law, Reading};
use super::rational::{Num, NumError};
use super::real::two_to;
use sha2::{Digest, Sha256};

/// The bits after the point of a number held in units.
const POINT: u32 = 62;
/// 1, in units.
const ONE: i128 = 0x4000_0000_0000_0000;
/// 1 in what u and z are held in, 2^−65.
const WHOLE: u128 = 0x2_0000_0000_0000_0000;
/// The bits that eight times a row's tail has past a unit's.
const PAST: u32 = 35;
/// The last power of t in the series of g.
const TERMS: i128 = 22;
/// The most units K(t) may be off its target for the t to stand.
const NEAR: u128 = 2;
/// More than z is off by, in 2^−65 (S6).
const FAR: i128 = 98;
/// The most rounds of Newton's rule; past them the exact quantile answers.
const ROUNDS: u32 = 8;
/// The last term of the series of e^r.
const EXP_TERMS: i128 = 18;
/// ln 2 × 2^100, to the nearest whole number.
const LN_2: i128 = 0xb_1721_7f7d_1cf7_9abc_9e3b_3980;
/// The bits [`LN_2`] has past a unit's.
const FINER: u32 = 38;
/// The farthest y may be from 0, in units: 4 096.
const WIDEST: u128 = 0x400_0000_0000_0000_0000;
/// S8 holds for a Δ below it.
const LOOSEST: i128 = 0x100_0000_0000;

/// For ζ = j/8, each j from 0: e + 35, Q(ζ) × 2^(e + 100) and 2^62/(φ(ζ) × 2^e), both to the
/// nearest whole number, e the least for which φ(ζ) × 2^e is ½ or more. The last Q is below
/// 2^−65, so every v has a row and the one under it.
const ROWS: [(u32, u128, u64); 75] = [
    (
        36,
        0x10_0000_0000_0000_0000_0000_0000,
        0x5036_4c7f_d89c_1659,
    ),
    (36, 0xe_688b_61df_cb53_3f36_a8e5_3081, 0x50d7_59f0_99ec_9d7d),
    (36, 0xc_d765_d4e9_1293_caf4_d6a7_cea1, 0x52c2_209f_fb10_d515),
    (36, 0xb_5293_c80f_4121_8ca7_4a41_9318, 0x560e_1639_6925_e210),
    (36, 0x9_df8a_1dcd_5389_2197_e386_f7ac, 0x5ae4_68b0_e5c1_3f4c),
    (36, 0x8_82f4_158f_264f_e9d6_f059_b52f, 0x6183_5bd9_e6d6_0de1),
    (36, 0x7_4088_015a_ce93_6d4b_1e83_c068, 0x6a43_86af_829e_9a49),
    (36, 0x6_1aed_3d60_292e_7c1e_2850_c2c8, 0x759f_8efa_1f68_76cd),
    (37, 0xa_2768_5dbe_5905_96d0_3745_8435, 0x421f_aae9_91c2_288c),
    (37, 0x8_56be_d07c_d85c_4089_e122_2db1, 0x4b84_00d3_8705_c787),
    (37, 0x6_c2f7_44ae_a70a_513d_184c_6482, 0x5799_841d_5210_9890),
    (37, 0x5_6986_58f7_2481_7e20_7206_f1a1, 0x6737_b72a_61d1_fb21),
    (37, 0x4_4691_b625_91fb_a78a_b6a9_2ced, 0x7b89_0bee_c28e_7986),
    (38, 0x6_aa99_6fe9_3e0b_830d_0596_d0f0, 0x4b17_23bc_3348_ccc1),
    (38, 0x5_20a8_9051_55b7_2a29_cf36_8a7e, 0x5cb9_68b0_e01e_7d49),
    (38, 0x3_e407_29d9_7ecf_5d8f_908d_cc0a, 0x744d_618b_59d6_87d4),
    (39, 0x5_d2f3_e0b2_7617_e673_a260_d672, 0x4a16_22c0_5079_725e),
    (39, 0x4_4c90_edfc_e009_eb6a_6045_9bb3, 0x5fe0_00d8_90e2_9649),
    (39, 0x3_2124_9e43_a6c2_49c2_021c_34b0, 0x7e06_7bd3_c7a9_d27f),
    (40, 0x4_7e16_8726_ca5f_73f2_8015_d609, 0x5422_089d_49eb_bb3a),
    (40, 0x3_2de9_cafc_939c_8b2a_8219_c2e7, 0x7219_e7cb_22e2_ebb2),
    (41, 0x4_6fb9_b01f_7c51_8ffc_9bdf_0116, 0x4e97_2c11_f299_135a),
    (41, 0x3_0d20_8693_d900_59d4_a22a_a657, 0x6df7_c87f_5c0f_7070),
    (42, 0x4_2322_439f_36fd_bb5a_9044_32df, 0x4e25_e031_75df_ff44),
    (42, 0x2_c3bc_3f30_b6ba_d88a_b212_59ee, 0x70d1_dab1_bacb_cec2),
    (43, 0x3_a435_e95c_1bad_a9cc_b28a_cf30, 0x52b8_383b_25fb_585b),
    (43, 0x2_5d0d_fafa_0680_cc00_9fa6_b523, 0x7b35_e27f_c3ee_d754),
    (44, 0x3_0603_7c81_2f57_f33f_53e1_c7bd, 0x5d34_ac7f_c03e_da74),
    (45, 0x3_cfb7_9256_efba_9705_267e_6904, 0x479e_4513_0ec2_fee3),
    (45, 0x2_5dfe_ff86_23cf_0828_b584_56be, 0x6fcb_63f5_aa11_d3dd),
    (46, 0x2_e5b2_ac96_5b9b_fedc_56b7_8a47, 0x58a0_e076_7078_6dda),
    (47, 0x3_7e6e_cc74_9487_6494_588f_19ca, 0x475e_8b1f_6e99_b362),
    (47, 0x2_135a_f2a9_5ffe_f17c_bd93_8f27, 0x74c0_9d42_f9df_5257),
    (48, 0x2_6dfd_5d9b_1a3c_58be_b414_515e, 0x6100_3e3d_7f6a_623b),
    (49, 0x2_cd4b_797e_489d_4103_91b2_4f89, 0x51dc_2c46_0b8c_c9ee),
    (50, 0x3_2eeb_68b8_4d17_77dc_ee33_44cb, 0x462b_9e97_7309_6001),
    (50, 0x1_c807_28dd_3b03_a5ac_d44b_8aaa, 0x7a31_c9b7_47b8_39ce),
    (51, 0x1_f6c7_07d2_4b09_9291_6c4a_7f53, 0x6c11_ebf6_0f22_9743),
    (52, 0x2_220a_db40_7970_a062_3c85_1781, 0x6115_5441_cc04_3bab),
    (53, 0x2_4829_33b6_3642_f80e_714e_3787, 0x5896_4429_084c_38bb),
    (54, 0x2_6794_5e42_6706_1fe4_23c6_3204, 0x521b_6ea2_e123_f947),
    (55, 0x2_7ef5_1b1d_a4e0_22a1_5e5a_5d98, 0x4d4c_bb52_47bf_455e),
    (56, 0x2_8d42_d9af_6eaa_99b9_94ac_39f4, 0x49eb_7883_2476_28ec),
    (57, 0x2_91d7_1955_6f98_cb18_123c_60e6, 0x47cd_03b4_6eea_9dd7),
    (58, 0x2_8c79_f538_ff9c_ee98_ca41_7943, 0x46d7_44f8_f36b_f9f5),
    (59, 0x2_7d66_8a48_e0d8_b47c_545d_ae40, 0x46fe_94a3_8a11_ab23),
    (60, 0x2_6546_bc66_bc25_680e_d0ba_7960, 0x4844_ce30_ddc9_7701),
    (61, 0x2_4526_c6ef_0a20_1bb0_3e64_6e2f, 0x4ab9_75eb_2224_3ef5),
    (62, 0x2_1e61_de01_25a9_07c3_eaa4_f8d0, 0x4e7a_f579_3550_03b0),
    (63, 0x1_f289_d487_0f46_633c_31d1_8118, 0x53b9_12da_5e0a_1923),
    (64, 0x1_c34c_28f3_5ea2_6227_cbe5_9b73, 0x5ab8_e9c5_2a54_a553),
    (65, 0x1_9256_fc30_ef21_2317_1a29_005b, 0x63da_de70_ae35_faca),
    (66, 0x1_6140_4b2d_a019_106a_6d1f_d095, 0x6fa3_41dc_fee6_0e3a),
    (67, 0x1_3171_56a7_7fb3_ac6e_2648_b975, 0x7ec6_bd72_4de3_9367),
    (69, 0x2_082f_13d6_e934_0fc4_b7dd_cd3c, 0x491e_133d_9368_11e9),
    (70, 0x1_b437_009e_a26d_d141_ff32_92db, 0x55ab_1557_b425_52ee),
    (71, 0x1_683c_3675_9a44_435b_a18c_64ac, 0x65f4_4299_84bc_86ab),
    (72, 0x1_24f6_0a25_8d23_57d3_b900_9873, 0x7b3f_2af2_6a42_5c84),
    (74, 0x1_d53e_3e82_da9c_5de7_01be_c98b, 0x4baa_8c26_39a1_ddcf),
    (75, 0x1_7212_78ef_40b1_eb1e_120d_ac13, 0x5e5f_4ab3_4faa_c042),
    (76, 0x1_1f68_f3db_b818_9ced_a6a6_d312, 0x778e_684b_2eb5_1a29),
    (78, 0x1_b79c_ff2b_8cab_963b_876b_daf2, 0x4cec_4be6_8dbe_c3b9),
    (79, 0x1_4b13_ea9a_9f5c_3126_e079_82c5, 0x648b_4518_499e_cf61),
    (81, 0x1_eb0f_ed11_9b10_193d_52a7_cf4f, 0x42be_742e_aafa_2336),
    (82, 0x1_669d_2c90_d55c_e40a_f6f6_c39b, 0x5a02_2d2c_6f52_a6ce),
    (83, 0x1_01e3_0a1d_54c7_7883_d46c_69b4, 0x7b4b_3105_1066_d022),
    (85, 0x1_6d3b_a010_ac79_9555_f08e_8fa8, 0x55c6_1214_522e_84c2),
    (86, 0xfeac_d71f_b8a1_6e55_31ef_0cc9, 0x7938_f769_a93e_f913),
    (88, 0x1_5dbb_accf_1a4e_074f_da72_5ede, 0x5702_83e9_5d74_4aba),
    (89, 0xec75_ccfb_fbb9_30c4_9dbb_e3bc, 0x7edf_7b19_b644_6eb0),
    (91, 0x1_3ada_639c_abc7_9ddd_83d5_d831, 0x5df4_ce61_9f0a_9055),
    (93, 0x1_9cd0_6322_6c86_7bba_fd40_278d, 0x46ac_e763_82ab_ff36),
    (94, 0x1_0a7a_fbb1_ee67_c707_0184_25c8, 0x6c00_2fad_feca_4c75),
    (96, 0x1_52c3_d0bd_1021_49cd_2bd9_a155, 0x53d1_9627_c96f_0de1),
    (98, 0x1_a80d_feb2_b1c6_46cf_6845_b5a6, 0x4213_5939_3c54_6dfe),
];

/// The uniform of one path at one address: u = (k + ½)/2^64. L §5.16.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Uniform {
    /// Which of the 2^64 it is.
    k: u64,
}

impl Uniform {
    /// The uniform at `address` on this path of the seed: k is the first 8 bytes, big-endian,
    /// of the SHA-256 of `address|seed|path`, the seed and the path in plain decimal digits, as
    /// an integer key of the address is (`x[1000]|-2026|4`). L §5.16.
    ///
    /// # Errors
    ///
    /// `NumError::Invariant` for a seed that isn't a whole number.
    pub fn of(address: &str, seed: &Num, path: u64) -> Result<Uniform, NumError> {
        let seed = seed.integer_text().ok_or(NumError::Invariant)?;
        let mut hasher = Sha256::new();
        for part in [address, "|", &seed, "|", &path.to_string()] {
            hasher.update(part.as_bytes());
        }
        let digest: [u8; 32] = hasher.finalize().into();
        let first = digest.first_chunk().ok_or(NumError::Invariant)?;
        Ok(Uniform {
            k: u64::from_be_bytes(*first),
        })
    }

    /// u itself, as an answer prints it. L §5.16.
    ///
    /// # Errors
    ///
    /// A number error of the kernel's own.
    pub fn value(self) -> Result<Num, NumError> {
        let parts = (i128::try_from(self.odd()?), i128::try_from(WHOLE));
        let (Ok(odd), Ok(whole)) = parts else {
            return Err(NumError::Invariant);
        };
        Num::from_big(BigRat::from_reduced_i128(odd, whole))
    }

    /// u × 2^65, an odd number. L §5.16.
    fn odd(self) -> Result<u128, NumError> {
        let twice = u128::from(self.k).checked_mul(2);
        let odd = twice.and_then(|twice| twice.checked_add(1));
        odd.ok_or(NumError::Invariant)
    }
}

/// The sample at `u` of the family with these valid parameters, its quantile there: exact for a
/// count, correctly rounded to `step` for a continuous family, with its bound. L §5.16, §7.3.
///
/// # Errors
///
/// [`Function::rounded`]'s; `NumError::Invariant` for a continuous family with no step, which
/// load refuses.
pub fn sample(
    family: Family,
    params: &[Approx],
    u: Uniform,
    step: Option<&Precision>,
) -> Result<Approx, NumError> {
    if let (Some(step), [m, s]) = (step, params)
        && let Some(steps) = quickly(family, (m, s), u, step)?
    {
        return step.rounding(steps);
    }
    exactly(family, params, u, step)
}

/// The sample by the exact quantile, the plain twin. L §5.16, §7.3.
fn exactly(
    family: Family,
    params: &[Approx],
    u: Uniform,
    step: Option<&Precision>,
) -> Result<Approx, NumError> {
    let reading = Reading::Quantile;
    let mut args = params.to_vec();
    args.push(Approx::exact(u.value()?));
    let function = Function::Law {
        law: Law { reading, family },
        args,
    };
    let real = function.real()?;
    let step = match family {
        Family::Poisson | Family::Binomial | Family::Negbin => None,
        Family::Normal
        | Family::Lognormal
        | Family::Exponential
        | Family::Gamma
        | Family::Uniform => step,
    };
    match step {
        Some(step) => function.rounded(&real, step),
        None => function.exact(&real)?.ok_or(NumError::Invariant),
    }
}

/// The number of steps nearest a normal's or a lognormal's quantile, where its interval tells;
/// none for another family, an approximate parameter and an interval over an edge. L §5.16,
/// §7.3.
fn quickly(
    family: Family,
    (m, s): (&Approx, &Approx),
    u: Uniform,
    step: &Precision,
) -> Result<Option<Big>, NumError> {
    let find = match family {
        Family::Normal => Line::steps,
        Family::Lognormal => Line::steps_of_power,
        Family::Exponential
        | Family::Gamma
        | Family::Uniform
        | Family::Poisson
        | Family::Binomial
        | Family::Negbin => return Ok(None),
    };
    let (step, spread) = (step.value(), s.q.to_big());
    if m.is_approx() || s.is_approx() || !is_positive(&spread) || !is_positive(step) {
        return Ok(None);
    }
    let Some(z) = score(u)? else {
        return Ok(None);
    };
    find(&Line::of(&m.q.to_big(), &spread)?, z, step)
}

/// m + s·z for a z in 2^−65: (`base` + `slope` × z) / `under`, in whole numbers. L §5.16.
struct Line {
    /// The numerator at 0.
    base: Big,
    /// What one of z adds to it.
    slope: Big,
    /// The denominator, positive.
    under: Big,
}

impl Line {
    /// The line of these parameters. L §5.16.
    fn of(m: &BigRat, s: &BigRat) -> Result<Line, NumError> {
        let whole = Big::from_u128(WHOLE);
        Ok(Line {
            base: m.numer().mul(s.denom())?.mul(&whole)?,
            slope: s.numer().mul(m.denom())?,
            under: m.denom().mul(s.denom())?.mul(&whole)?,
        })
    }

    /// Its numerator at `z`. L §5.16.
    fn at(&self, z: i128) -> Result<Big, NumError> {
        self.base.add(&self.slope.mul(&Big::from_i128(z))?)
    }

    /// The number of steps nearest m + s·z. L §7.3.
    fn steps(&self, z: i128, step: &BigRat) -> Result<Option<Big>, NumError> {
        let (low, high) = around(z, FAR)?;
        one_step((&self.at(low)?, &self.at(high)?), &self.under, step)
    }

    /// The number of steps nearest e^(m + s·z), by S7 and S8. L §7.3.
    fn steps_of_power(&self, z: i128, step: &BigRat) -> Result<Option<Big>, NumError> {
        let unit = Big::from_i128(ONE);
        let y = self.at(z)?.mul(&unit)?.div_floor(&self.under)?;
        // s·FAR/8, as z is held in an eighth of a unit
        let off = self.slope.mul(&Big::from_i128(FAR))?.mul(&unit)?;
        let off = off.div_to(&self.under, Side::Above)?;
        let (Some(y), Some(off)) = (y.to_i128(), off.to_i128()) else {
            return Ok(None);
        };
        if y.unsigned_abs() > WIDEST || off >= LOOSEST {
            return Ok(None);
        }
        let off = checked(off.checked_add(2))?;
        let half = near(checked(off.checked_mul(3))?, 2)?;
        let (p, by) = power(y)?;
        let (low, high) = around(p, checked(half.checked_add(3))?)?;
        let by = two_to(by)?;
        let end = |units: i128| Big::from_i128(units).mul(by.numer());
        one_step((&end(low)?, &end(high)?), by.denom(), step)
    }
}

/// The number of steps nearest every number strictly between the two ends, each over `under`;
/// none where the ends don't agree.
///
/// Each end goes to k = ⌊end/step + ½⌋. Where both give one k, k − ½ ≤ low and high < k + ½, so
/// what lies strictly between is nearer to k than to any other, and no tie. L §7.3.
fn one_step(
    (low, high): (&Big, &Big),
    under: &Big,
    step: &BigRat,
) -> Result<Option<Big>, NumError> {
    let one = under.mul(step.numer())?;
    let two = one.add(&one)?;
    let nearest = |end: &Big| {
        let end = end.mul(step.denom())?;
        end.add(&end)?.add(&one)?.div_floor(&two)
    };
    let steps = nearest(low)?;
    Ok((steps == nearest(high)?).then_some(steps))
}

/// z = Φ⁻¹(u) in 2^−65, off by less than [`FAR`]; none where Newton's rule doesn't settle.
/// L §7.3.
fn score(u: Uniform) -> Result<Option<i128>, NumError> {
    let below = u.odd()?;
    let above = WHOLE.checked_sub(below).ok_or(NumError::Invariant)?;
    let v = below.min(above);
    let holds = |tail: u128, bits: u32| tail.checked_shr(bits).is_some_and(|most| v <= most);
    let under = ROWS.partition_point(|(bits, tail, _)| holds(*tail, *bits));
    let row = under.checked_sub(1).ok_or(NumError::Invariant)?;
    let (bits, tail, steep) = ROWS.get(row).ok_or(NumError::Invariant)?;
    let scale = 1_u128.checked_shl(*bits).ok_or(NumError::Invariant)?;
    let at = v.checked_mul(scale).ok_or(NumError::Invariant)?;
    let past = tail.checked_sub(at).ok_or(NumError::Invariant)?;
    let (Ok(past_v), Ok(j)) = (i128::try_from(past), i128::try_from(row)) else {
        return Err(NumError::Invariant);
    };
    let target = times(shifted(past_v, PAST)?, i128::from(*steep))?;
    let Some(t) = solved(j, target)? else {
        return Ok(None);
    };
    let size = checked(j.checked_mul(ONE).and_then(|whole| whole.checked_add(t)))?;
    if below < above {
        return checked(size.checked_neg()).map(Some);
    }
    Ok(Some(size))
}

/// The t from 0 to 1 whose K(t) is within [`NEAR`] of `target`, by Newton's rule; none after
/// [`ROUNDS`]. L §7.3.
fn solved(j: i128, target: i128) -> Result<Option<i128>, NumError> {
    let series = coefficients(j)?;
    let mut t = within_a_row(target);
    for _ in 0..ROUNDS {
        // K(t)/t and g(t)
        let (mut mean, mut slope) = (0, 0);
        for (c, g) in series.iter().rev() {
            mean = checked(c.checked_add(times(t, mean)?))?;
            slope = checked(g.checked_add(times(t, slope)?))?;
        }
        let rest = checked(target.checked_sub(times(t, mean)?))?;
        if rest.unsigned_abs() <= NEAR {
            return Ok(Some(t));
        }
        let change = rest
            .checked_mul(ONE)
            .and_then(|r| r.checked_div_euclid(slope));
        let moved = change.and_then(|change| t.checked_add(change));
        t = within_a_row(checked(moved)?);
    }
    Ok(None)
}

/// The t from 0 to 1 nearest `t`. L §7.3.
fn within_a_row(t: i128) -> i128 {
    let most = t.min(ONE);
    most.max(0)
}

/// The coefficients of tⁿ in K(t)/t and in g(t), n from 0 to [`TERMS`]:
/// (n + 1)·G(n + 1) = −(j·G(n) + G(n − 1))/64. L §7.3.
fn coefficients(j: i128) -> Result<Vec<(i128, i128)>, NumError> {
    let mut out = Vec::with_capacity(ROWS.len());
    let (mut last, mut g) = (0, ONE);
    for n in 1..=checked(TERMS.checked_add(1))? {
        out.push((near(g, n)?, g));
        let falls = j.checked_mul(g).and_then(|jg| jg.checked_add(last));
        let falls = checked(falls.and_then(i128::checked_neg))?;
        (last, g) = (g, near(falls, checked(n.checked_mul(64))?)?);
    }
    Ok(out)
}

/// e^y as p × 2^k: p, e^r in units, and k = n − 62. L §7.3.
fn power(y: i128) -> Result<(i128, i64), NumError> {
    let scale = 1_i128.checked_shl(FINER);
    let finer = checked(scale.and_then(|scale| y.checked_mul(scale)))?;
    let n = near(finer, LN_2)?;
    let whole = shifted(checked(n.checked_mul(LN_2))?, FINER)?;
    let r = checked(y.checked_sub(whole))?;
    let mut p = ONE;
    for i in (1..=EXP_TERMS).rev() {
        p = checked(ONE.checked_add(near(times(r, p)?, i)?))?;
    }
    let by = checked(n.checked_sub(POINT.into()))?;
    Ok((p, i64::try_from(by).map_err(|_| NumError::Invariant)?))
}

/// The two numbers `by` below and above `v`. L §7.3.
fn around(v: i128, by: i128) -> Result<(i128, i128), NumError> {
    Ok((checked(v.checked_sub(by))?, checked(v.checked_add(by))?))
}

/// x × y, both in units, to the nearest one. L §7.3.
fn times(x: i128, y: i128) -> Result<i128, NumError> {
    shifted(checked(x.checked_mul(y))?, POINT)
}

/// x / 2^`bits` to the nearest whole number, `bits` above 0. L §7.3.
fn shifted(x: i128, bits: u32) -> Result<i128, NumError> {
    let less = bits.checked_sub(1).ok_or(NumError::Invariant)?;
    let half = 1_i128.checked_shl(less);
    let raised = half.and_then(|half| x.checked_add(half));
    checked(raised.and_then(|raised| raised.checked_shr(bits)))
}

/// x / d to the nearest whole number, d above 0. L §7.3.
fn near(x: i128, d: i128) -> Result<i128, NumError> {
    let (Some(x), Some(two)) = (x.checked_mul(2), d.checked_mul(2)) else {
        return Err(NumError::Invariant);
    };
    let raised = x.checked_add(d);
    checked(raised.and_then(|raised| raised.checked_div_euclid(two)))
}

/// A result that the bounds S1 to S8 keep inside 128 bits. L §7.3.
fn checked(v: Option<i128>) -> Result<i128, NumError> {
    v.ok_or(NumError::Invariant)
}

/// Whether v is above 0. L §5.16.
fn is_positive(v: &BigRat) -> bool {
    !v.numer().is_zero() && !v.numer().is_negative()
}

#[cfg(test)]
mod tests {
    use super::{
        FAR, Family, LN_2, Law, Line, NumError, ONE, POINT, ROWS, Reading, Uniform, exactly,
        quickly, sample, score,
    };
    use crate::num::big::{Big, BigRat};
    use crate::num::bound::{Approx, Precision};
    use crate::num::normal::{Normal, Score};
    use crate::num::quantile::less;
    use crate::num::rational::Num;
    use crate::num::real::{CAP_BITS, Real, two_to};
    use core::cmp::Ordering;

    /// Below ½ by one, and above it: the two u next to the middle.
    const MIDDLE: u64 = 0x8000_0000_0000_0000;

    fn rat(n: i128, d: i128) -> BigRat {
        BigRat::new(&Big::from_i128(n), &Big::from_i128(d)).expect("a fraction")
    }

    fn num(text: &str) -> Num {
        Num::from_big(match text.split_once('/') {
            Some((n, d)) => rat(n.parse().expect("n"), d.parse().expect("d")),
            None => rat(text.parse().expect("a whole number"), 1),
        })
        .expect("a number")
    }

    /// Both parameters exact.
    fn of(m: &str, s: &str) -> [Approx; 2] {
        [Approx::exact(num(m)), Approx::exact(num(s))]
    }

    fn add(a: i128, b: i128) -> i128 {
        a.checked_add(b).expect("128 bits")
    }

    fn mul(a: i128, b: i128) -> i128 {
        a.checked_mul(b).expect("128 bits")
    }

    /// The fixed order of 64-bit numbers these tests take: the hash's own.
    fn any(at: u64) -> u64 {
        let seed = Num::int(20_261_224);
        Uniform::of("any", &seed, at).expect("a uniform").k
    }

    /// 10^−places.
    fn tenth(places: u32) -> Precision {
        Precision::tenth(places).expect("a step")
    }

    /// How far z is from the true Φ⁻¹(u), in 2^−70: at most the difference and 1.
    fn off(k: u64) -> i128 {
        let u = Uniform { k };
        let z = score(u).expect("a score").expect("it settles");
        let step = Num::from_big(two_to(-70).expect("a power")).expect("a step");
        let quantile = Family::Normal.quantile(&[rat(0, 1), rat(1, 1)], &u_of(k), 1);
        let near = quantile.expect("a quantile").nearest(&step, CAP_BITS);
        let near = near.expect("it rounds").q.to_big();
        let scaled = near.mul(&two_to(70).expect("a power")).expect("whole");
        let true_z = scaled.numer().to_i128().expect("73 bits");
        let away = mul(z, 32).checked_sub(true_z).and_then(i128::checked_abs);
        add(away.expect("a distance"), 1)
    }

    fn u_of(k: u64) -> BigRat {
        Uniform { k }.value().expect("a value").to_big()
    }

    #[test]
    fn a_uniform_is_the_hash_s_first_8_bytes() {
        // k by Python's hashlib, of `pay[k1]|7|0` and `zmiana[łódź]|-3|99999` in UTF-8
        let one = Uniform::of("pay[k1]", &Num::int(7), 0).expect("a uniform");
        assert_eq!(one.k, 13_895_533_051_703_009_677, "ascii");
        let two = Uniform::of("zmiana[łódź]", &Num::int(-3), 99_999).expect("a uniform");
        assert_eq!(two.k, 10_497_800_193_082_686_419, "a longer text");
        let u = one.value().expect("a value");
        assert_eq!(
            u.to_big(),
            rat(27_791_066_103_406_019_355, 1 << 65),
            "u is (k + 1/2) / 2^64"
        );
        // as many digits as you like, never grouped as an answer prints them: `x|1000|4`, …
        let long = [
            ("1000", 4, 10_145_920_001_637_237_278),
            ("2026", 4, 4_238_805_300_027_266_300),
            ("-1234", 4, 10_912_537_333_005_972_058),
            ("-1000000", 1_000, 14_339_129_660_062_872_261),
            ("12345678901234567890", 100_000, 9_599_892_115_008_390_496),
            ("999", 1_000, 9_509_898_596_789_329_959),
        ];
        for (seed, path, k) in long {
            let v = Uniform::of("x", &num(seed), path).expect("a uniform");
            assert_eq!(v.k, k, "x|{seed}|{path}");
        }
        let half = Uniform::of("pay", &num("1/2"), 0);
        assert_eq!(half, Err(NumError::Invariant), "a seed is whole");
    }

    /// Whether `held` is off `v` by under 0.51: half a unit is a rounding's own, and the rest
    /// room for `v`'s, which is a whole number of 2^−40.
    fn is_near(held: u128, v: &BigRat) -> bool {
        let away = less(&BigRat::integer(Big::from_u128(held)), v).expect("a difference");
        let square = away.mul(&away).expect("a square");
        square.compare(&rat(2_601, 10_000)) == Ok(Ordering::Less)
    }

    /// The value × 2^`by`, down to a whole number of 2^−40, which 260 bits tell.
    fn at(v: &Normal, by: i64) -> BigRat {
        let up = two_to(by.checked_add(40).expect("a scale")).expect("a power");
        let held = v.enclosure(260).expect("an enclosure");
        let scaled = held.times(&up).expect("scaled");
        let (lo, hi) = scaled.whole_numbers().expect("two ends");
        assert!(hi.sub(&lo).expect("a gap").bits() <= 1, "{v:?} is told");
        let unit = two_to(-40).expect("a power");
        BigRat::integer(lo).mul(&unit).expect("in units")
    }

    #[test]
    fn every_row_and_ln_2_are_the_kernel_s() {
        for (j, (bits, tail, steep)) in (0_i128..).zip(ROWS) {
            let e = i64::from(bits).checked_sub(35).expect("e");
            let finer = e.checked_add(100).expect("a scale");
            let point = || Score::Rational(rat(mul(j, -1), 8));
            let q = at(&Normal::Below(point()), finer);
            assert!(is_near(tail, &q), "row {j}: its tail");
            // so ⌊tail / 2^bits⌋ is ⌊Q × 2^65⌋, as the tail isn't within 1 of a multiple; Q(0) is
            // exact, and no v is ½
            let mask = 1_u128.checked_shl(bits).and_then(|one| one.checked_sub(1));
            let mask = mask.expect("a mask");
            let rest = tail & mask;
            let is_clear = rest > 1 && rest < mask;
            assert!(j == 0 || is_clear, "row {j}: its floor");
            let density = at(&Normal::Density(point()), e);
            let half = density.compare(&rat(1, 2));
            assert_ne!(half, Ok(Ordering::Less), "row {j}: e is enough");
            let whole = density.compare(&rat(1, 1));
            assert_eq!(whole, Ok(Ordering::Less), "row {j}: e is the least");
            // 2^62 / (φ × 2^e), from φ × 2^(e + 100)
            let scaled = at(&Normal::Density(point()), finer);
            let over = scaled.recip().expect("not 0");
            let slope = over.mul(&two_to(162).expect("a power")).expect("in units");
            assert!(is_near(steep.into(), &slope), "row {j}: its slope");
        }
        let last = ROWS
            .last()
            .and_then(|(bits, tail, _)| tail.checked_shr(*bits));
        assert_eq!(last, Some(0), "no v lies under the last row");
        let step = Num::from_big(two_to(-100).expect("a power")).expect("a step");
        let ln_2 = Real::ln(&Num::int(2))
            .expect("ln 2")
            .nearest(&step, CAP_BITS);
        let ln_2 = ln_2.expect("it rounds").q.to_big();
        let held = BigRat::integer(Big::from_i128(LN_2)).mul(&step.to_big());
        assert_eq!(ln_2, held.expect("a product"), "ln 2");
    }

    #[test]
    fn a_score_is_within_its_bound() {
        // both ends, the middle, both sides of every row's edge in one tail or the other, and
        // any u, half of them deep in a tail
        let top = u64::MAX;
        let mut all = vec![0, 1, 2, 3, top - 2, top - 1, top];
        all.extend([MIDDLE - 2, MIDDLE - 1, MIDDLE, MIDDLE + 1]);
        for (j, (bits, tail, _)) in (0_u32..).zip(ROWS).skip(1).take(73) {
            // the last 2k + 1 of a row, and the first past it
            let edge = tail.checked_shr(bits.checked_add(1).expect("a shift"));
            let edge = u64::try_from(edge.expect("a floor")).expect("64 bits");
            for k in [edge.checked_sub(1), Some(edge)].into_iter().flatten() {
                let other = top.checked_sub(k).expect("its mirror");
                all.push(if j & 1 == 0 { k } else { other });
            }
        }
        for (seed, tail) in (0..120).zip((0..60).cycle()) {
            let k = any(seed);
            all.push(k);
            all.push(k.checked_shr(tail).expect("a shift"));
        }
        for k in all {
            // S6's own bound, under the one used
            let away = off(k);
            assert!(away <= 89 * 32, "k = {k}: {away} in 2^-70");
        }
    }

    /// The parameters the equivalence tests go through, and their steps' places.
    const NORMALS: [(&str, &str, u32); 5] = [
        ("0", "1", 6),
        ("4000", "350", 2),
        ("7/100", "3/20", 9),
        ("-1/3", "2/7", 12),
        ("1000000", "100000", 4),
    ];
    const LOGNORMALS: [(&str, &str, u32); 5] = [
        ("0", "1", 6),
        ("8", "1/2", 2),
        ("-1/3", "2/7", 12),
        ("3", "5/2", 9),
        ("-20", "1/10", 14),
    ];

    /// Whether the sample is the exact quantile's, bound and all, and whether the fixed point
    /// gave it.
    fn agrees(family: Family, params: &[Approx; 2], k: u64, step: &Precision) -> bool {
        let u = Uniform { k };
        let got = sample(family, params, u, Some(step));
        let exact = exactly(family, params, u, Some(step));
        assert_eq!(got, exact, "{family:?} {params:?} at k = {k} to {step:?}");
        let [m, s] = params;
        quickly(family, (m, s), u, step)
            .expect("no error")
            .is_some()
    }

    /// The k next to which a sample lies on the halfway point above `steps` steps.
    fn beside(family: Family, params: &[Approx; 2], steps: i128, step: &Precision) -> u64 {
        let halves = add(mul(steps, 2), 1);
        let edge = step.value().mul(&rat(halves, 2)).expect("an edge");
        let row: Vec<BigRat> = params.iter().map(|p| p.q.to_big()).collect();
        let grid = Num::from_big(two_to(-64).expect("a power")).expect("a step");
        let reading = Reading::Cdf;
        let u = Law { reading, family }.at(&row, &edge).expect("a cdf");
        let u = u.nearest(&grid, CAP_BITS);
        let u = u.expect("it rounds").q.to_big();
        let k = u.mul(&two_to(64).expect("a power")).expect("whole");
        k.numer().to_u64().expect("64 bits")
    }

    /// Any u, and u beside halfway points, against the exact quantile; how many of each the
    /// fixed point gave: beside one, the 30 that are 300 off it and some of the 30 that are 12.
    fn against_the_twin(family: Family, all: &[(&str, &str, u32)]) -> (usize, usize) {
        let mut seeds = 0_u64..;
        let mut next = || any(seeds.next().expect("a seed"));
        let (mut plain, mut edges) = (Vec::new(), Vec::new());
        for (m, s, places) in all {
            let (params, step) = (of(m, s), tenth(*places));
            for _ in 0..12 {
                plain.push(agrees(family, &params, next(), &step));
            }
            for _ in 0..3 {
                let u = Uniform { k: next() };
                let made = sample(family, &params, u, Some(&step)).expect("a sample");
                let by = step.value().recip().expect("not 0");
                let steps = made.q.to_big().mul(&by).expect("whole");
                let steps = steps.numer().to_i128().expect("small");
                let near = beside(family, &params, steps, &step);
                for off in [-300, -12, -1, 0, 1, 12, 300] {
                    let k = near.checked_add_signed(off).expect("inside");
                    edges.push(agrees(family, &params, k, &step));
                }
            }
        }
        let quick = |given: Vec<bool>| given.into_iter().filter(|quick| *quick).count();
        (quick(plain), quick(edges))
    }

    #[test]
    fn a_normal_s_sample_is_the_exact_quantile_s() {
        let (plain, edges) = against_the_twin(Family::Normal, &NORMALS);
        assert_eq!(plain, 60, "any u is quick");
        assert!(
            (30..90).contains(&edges),
            "{edges} of 105 beside an edge are quick"
        );
    }

    #[test]
    fn a_lognormal_s_sample_is_the_exact_quantile_s() {
        let (plain, edges) = against_the_twin(Family::Lognormal, &LOGNORMALS);
        assert_eq!(plain, 60, "any u is quick");
        assert!(
            (30..90).contains(&edges),
            "{edges} of 105 beside an edge are quick"
        );
    }

    #[test]
    fn what_the_fixed_point_leaves_goes_to_the_exact_quantile() {
        let to = tenth(6);
        // a step far under the interval; a y past 4 096, whose e^y has 1 800 digits; an s that
        // makes z's rounding all of y's
        assert!(
            !agrees(Family::Normal, &of("0", "1"), any(1), &tenth(25)),
            "a fine step"
        );
        assert!(
            !agrees(Family::Lognormal, &of("4097", "1/1000"), any(2), &to),
            "a far y"
        );
        assert!(
            !agrees(Family::Lognormal, &of("-4097", "1/1000"), any(2), &to),
            "a small y"
        );
        let loose = of("0", "1000000000000");
        assert!(
            !agrees(Family::Lognormal, &loose, MIDDLE, &tenth(1)),
            "a wide s"
        );
        // an approximate parameter keeps its own bound
        let ends = Precision::of(&num("1/100"))
            .rounding(Big::from_u128(100))
            .expect("1.00");
        let params = [Approx::exact(num("0")), ends];
        assert!(
            !agrees(Family::Normal, &params, any(3), &to),
            "an approximate s"
        );
        // a step no sample has
        let none = Precision::of(&num("0"));
        let refused = sample(Family::Normal, &of("0", "1"), Uniform { k: 5 }, Some(&none));
        assert_eq!(refused, Err(NumError::Domain), "a step of 0");
    }

    #[test]
    fn another_family_s_sample_is_its_quantile() {
        let u = Uniform { k: any(4) };
        let q = u_of(u.k);
        // uniform(2, 5) at u, exact with no step and rounded with one
        let params = of("2", "5");
        let at = rat(2, 1)
            .add(&q.mul(&rat(3, 1)).expect("3u"))
            .expect("2 + 3u");
        let made = sample(Family::Uniform, &params, u, None).expect("a sample");
        assert_eq!(
            made,
            Approx::exact(Num::from_big(at).expect("a number")),
            "uniform"
        );
        let step = tenth(3);
        let rounded = sample(Family::Uniform, &params, u, Some(&step)).expect("a sample");
        assert_eq!(
            Ok(rounded),
            exactly(Family::Uniform, &params, u, Some(&step)),
            "to a step"
        );
        // a count takes no step, whatever is given
        let trials = of("10", "1/3");
        let count = sample(Family::Binomial, &trials, u, None).expect("a count");
        let stepped = sample(Family::Binomial, &trials, u, Some(&tenth(0))).expect("a count");
        assert_eq!(count, stepped, "a count is exact");
        assert!(count.q.is_integer() && !count.is_approx(), "a whole number");
        // a gamma has no quantile without a step
        let bare = sample(Family::Gamma, &of("2", "3"), u, None);
        assert_eq!(bare, Err(NumError::Invariant), "a gamma with no step");
    }

    #[test]
    fn two_ends_give_a_step_only_where_they_agree() {
        // m + s·z over 1 with z in 2^-65: at m = 1/2 the ends are on both sides of a halfway point
        let line = Line::of(&rat(1, 2), &rat(1, 1)).expect("a line");
        let one = rat(1, 1);
        assert_eq!(line.steps(0, &one), Ok(None), "over the edge");
        assert_eq!(
            line.steps(FAR, &one),
            Ok(Some(Big::from_u128(1))),
            "from it up"
        );
        assert_eq!(
            line.steps(-FAR, &one),
            Ok(None),
            "up to it: the end itself goes up"
        );
        assert_eq!(
            line.steps(-FAR - 1, &one),
            Ok(Some(Big::zero())),
            "under it"
        );
        assert_eq!(ONE, 1 << POINT, "a unit");
    }
}
