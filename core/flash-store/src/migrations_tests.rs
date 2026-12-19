use super::{STEPS, migrations};

// FNV-1a 64: tiny, stable, and enough to notice an edited step; no crate needed for it.
fn fnv1a(text: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// (step number, FNV-1a 64 of its SQL). Appending a step means appending a line here; an
/// existing line never changes.
const GOLDEN: &[(usize, u64)] = &[
    (1, 0x7196_0c61_0de5_1d94),
    (2, 0x26ef_2292_5d63_f5ae),
    (3, 0x2a45_5861_7289_62df),
    (4, 0x9707_ceb4_001a_614f),
    (5, 0x918d_baec_167b_86f2),
    (6, 0xb449_2af5_3af7_4244),
    (7, 0xc20d_41bb_eeaf_8d56),
    (8, 0xf409_f9ef_c2b4_fc88),
    (9, 0x5c48_8887_e2e8_e223),
    (10, 0x5ad5_8141_cfca_5adb),
    (11, 0x23a7_0f35_5fe2_3f7f),
    (12, 0x70a6_7697_24bd_1e46),
    (13, 0x7b7c_b911_4b73_fe67),
    (14, 0xbe73_a9ec_af9d_00bf),
    (15, 0xd2b9_0f20_5925_cdad),
    (16, 0xcdb5_6715_4b39_f6ef),
    (17, 0x89de_f14d_711e_2711),
    (18, 0x04ef_5145_9e17_5b5c),
    (19, 0xdf3e_5b6c_52dc_5c7e),
    (20, 0x941b_7a7f_b495_1aef),
    (21, 0x055c_849d_d8a9_7aac),
    (22, 0x8097_7387_60cb_8623),
    (23, 0xf1a7_defc_c5a1_b1d9),
    (24, 0xecf0_288b_e8bf_54c9),
    (25, 0x4311_e30c_61e0_813c),
    (26, 0x8a10_441b_175c_d2f2),
    (27, 0x2bda_6b04_c8fd_262a),
    (28, 0x78ba_56de_88f4_4cb1),
    (29, 0xfd70_77e1_44ba_a423),
    (30, 0x5285_002c_91cb_a7b7),
    (31, 0x3392_f3fa_8329_1f83),
    (32, 0xaa2c_b205_9097_7dbf),
    (33, 0x4a8c_fc90_be43_fbd8),
    (34, 0x2c17_4188_b245_2695),
    (35, 0x4d17_17aa_79b3_b190),
];

#[test]
fn steps_are_append_only() {
    assert!(
        STEPS.len() >= GOLDEN.len(),
        "a step was removed: {} steps, {} committed",
        STEPS.len(),
        GOLDEN.len()
    );
    for &(number, hash) in GOLDEN {
        let step = &STEPS[number - 1];
        let got = fnv1a(step.sql);
        assert_eq!(
            got, hash,
            "step {number} (owner {:?}) changed: hash {got:#018x}; steps are append-only, add a new step instead",
            step.owner
        );
    }
    assert_eq!(
        STEPS.len(),
        GOLDEN.len(),
        "a new step needs its line in GOLDEN"
    );
}

#[test]
fn fnv_matches_the_reference_vectors() {
    assert_eq!(fnv1a(""), 0xcbf2_9ce4_8422_2325);
    assert_eq!(fnv1a("a"), 0xaf63_dc4c_8601_ec8c);
}

#[test]
fn migrations_validate() {
    migrations().validate().unwrap();
}

#[test]
fn every_step_names_its_owner() {
    assert!(STEPS.iter().all(|s| !s.owner.is_empty()));
    assert_eq!(STEPS[0].owner, "ranking");
    assert_eq!(STEPS[1].owner, "quicklinks");
    assert_eq!(STEPS[2].owner, "clipboard");
    assert_eq!(STEPS[3].owner, "snippets");
    assert_eq!(STEPS[4].owner, "quicklinks");
    assert_eq!(STEPS[5].owner, "clipboard");
    assert_eq!(STEPS[6].owner, "clipboard");
    assert_eq!(STEPS[7].owner, "timers");
    assert_eq!(STEPS[8].owner, "windows");
    assert_eq!(STEPS[9].owner, "windows");
    assert_eq!(STEPS[10].owner, "calculator");
    assert_eq!(STEPS[11].owner, "shell");
    assert_eq!(STEPS[12].owner, "snippets");
    assert_eq!(STEPS[13].owner, "quicklinks");
    assert_eq!(STEPS[14].owner, "clipboard");
    assert_eq!(STEPS[15].owner, "snippets");
    assert_eq!(STEPS[16].owner, "quicklinks");
    assert_eq!(STEPS[17].owner, "sync");
    assert_eq!(STEPS[18].owner, "quicklinks");
    assert_eq!(STEPS[19].owner, "webhistory");
    assert_eq!(STEPS[20].owner, "clipboard");
    assert_eq!(STEPS[21].owner, "screenshots");
    assert_eq!(STEPS[22].owner, "calendar");
    assert_eq!(STEPS[23].owner, "notes");
    assert_eq!(STEPS[24].owner, "plugins");
    assert_eq!(STEPS[25].owner, "clipboard");
    assert_eq!(STEPS[30].owner, "agents");
    assert_eq!(STEPS[31].owner, "agents");
    assert_eq!(STEPS[32].owner, "agents");
    assert_eq!(STEPS[33].owner, "agents");
    assert_eq!(STEPS[34].owner, "store");
}

#[test]
fn every_step_is_known() {
    assert_eq!(super::known(), 35);
    assert_eq!(super::min_compatible_version(), 30);
}
