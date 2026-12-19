//! Spot checks of the generated Legacy data tables against values read by
//! hand from the Legacy Source (`Puyolib/RuleSet/RuleSet.cpp`,
//! `Puyolib/DropPattern.cpp`).

use puyovs_core::game::PieceShape;
use puyovs_core::game::tables::*;

#[test]
fn tsu_bonus_tables() {
    assert_eq!(LINK_BONUS_TSU, [0, 0, 0, 0, 2, 3, 4, 5, 6, 7, 10]);
    assert_eq!(COLOR_BONUS_TSU, [0, 3, 6, 12, 24]);
    assert_eq!(CHAIN_BONUS_TSU[..4], [0, 8, 16, 32]);
    assert_eq!(CHAIN_BONUS_TSU[15], 416);
    assert_eq!(CHAIN_BONUS_TSU[21], 608);
}

#[test]
fn fever_bonus_tables() {
    assert_eq!(LINK_BONUS_FEVER, [0, 0, 0, 0, 1, 2, 3, 4, 5, 6, 8]);
    assert_eq!(COLOR_BONUS_FEVER, [0, 2, 4, 8, 16]);
}

#[test]
fn character_chain_bonus_tables() {
    // Accord, Arle and Yu-Rei rows of chainBonusNormal.
    assert_eq!(CHAIN_BONUS_NORMAL[0][..6], [4, 11, 24, 33, 51, 106]);
    assert_eq!(CHAIN_BONUS_NORMAL[2][14], 990);
    assert_eq!(CHAIN_BONUS_NORMAL[23][23], 999);
    // Ocean Prince and Yu-Rei rows of chainBonusFever.
    assert_eq!(CHAIN_BONUS_FEVER[11][23], 999);
    assert_eq!(CHAIN_BONUS_FEVER[12][0], 5);
    assert_eq!(CHAIN_BONUS_FEVER[23][..5], [4, 9, 17, 22, 31]);
}

#[test]
fn drop_patterns() {
    use PieceShape::*;
    // Accord.
    assert_eq!(
        DROP_PATTERNS[0],
        [
            Doublet, Triplet, Doublet, TripletR, Doublet, Triplet, Doublet, Big, Doublet, TripletR,
            Doublet, Triplet, Doublet, TripletR, Doublet, Quadruplet
        ]
    );
    // Arle: doublets only.
    assert!(DROP_PATTERNS[2].iter().all(|s| *s == Doublet));
    // Yu-Rei ends on a quadruplet.
    assert_eq!(DROP_PATTERNS[23][15], Quadruplet);
}

#[test]
fn fever_chains() {
    assert_eq!(FEVER_CHAINS[0][0][0], "2320001230001230001230");
    assert_eq!(FEVER_CHAINS[11][2][0], "21000032200013300011320");
    assert_eq!(
        FEVER_CHAINS[11][2][12],
        "12105011455432544322421433442352521133521355514435143322511432"
    );
    assert!(
        FEVER_CHAINS
            .iter()
            .flatten()
            .flatten()
            .all(|s| !s.is_empty())
    );
}
