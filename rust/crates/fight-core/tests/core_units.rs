use fight_core::{
    Button, ContentPaths, Direction, FighterLoader, Fixed, InputFrame, InputRingBuffer,
    MotionMatcher, MotionPattern, PostMatchSettle, SeededRNG, Simulation, SimulationBootstrap,
    StageBoundsLoader, StateHash,
};

#[test]
fn fixed_and_rng_basics() {
    assert_eq!(Fixed::from_pixels(3).raw, 768);
    assert_eq!(SeededRNG::new(0).state, 0x9E37_79B9_7F4A_7C15);
    let mut a = SeededRNG::new(42);
    let mut b = SeededRNG::new(42);
    assert_eq!(a.next(), b.next());
    assert_eq!(a.next_bounded(100), b.next_bounded(100));
}

#[test]
fn motion_matcher_recognizes_qcf_dp_and_super() {
    let mut buf = InputRingBuffer::new();
    for pad in [2u8, 3, 6] {
        buf.push(pad, 0);
    }
    assert_eq!(MotionMatcher::match_motion(&buf), Some(MotionPattern::Qcf236));

    let mut dp_buf = InputRingBuffer::new();
    for pad in [6u8, 2, 3] {
        dp_buf.push(pad, 0);
    }
    assert_eq!(MotionMatcher::match_motion(&dp_buf), Some(MotionPattern::Dp623));

    let mut super_buf = InputRingBuffer::new();
    for pad in [2u8, 3, 6, 2, 3, 6] {
        super_buf.push(pad, 0);
    }
    assert_eq!(
        MotionMatcher::match_motion(&super_buf),
        Some(MotionPattern::Super236236)
    );
}

#[test]
fn all_shipped_content_loads_and_validates() {
    let root = ContentPaths::repo_root();
    for id in ["greybox", "kestrel", "bruno", "ilse", "rook"] {
        let def = FighterLoader::load_fighter(&ContentPaths::fighter_directory(id, &root))
            .unwrap_or_else(|e| panic!("failed to load {id}: {e}"));
        assert_eq!(def.id, id);
        assert!(!def.moves.is_empty());
    }
    for stage in StageBoundsLoader::SHIPPED_STAGE_IDS {
        let (l, r) = StageBoundsLoader::play_bounds(stage, &root).expect("stage bounds");
        assert!(l < r);
    }
}

#[test]
fn simulation_determinism_and_post_match_settle() {
    let mut s1 = Simulation::default();
    let mut s2 = Simulation::default();
    let mut snap1 = SimulationBootstrap::greybox_match(99);
    let mut snap2 = SimulationBootstrap::greybox_match(99);
    let mut lp = InputFrame::new(Direction::Right, 0);
    lp.set(Button::LightPunch, true);
    for _ in 0..30 {
        s1.step(&[lp, InputFrame::default()], &mut snap1);
        s2.step(&[lp, InputFrame::default()], &mut snap2);
        assert_eq!(StateHash::hash(&snap1), StateHash::hash(&snap2));
    }

    snap1.fighters[0].position.y = Fixed::from_pixels(-20);
    assert!(PostMatchSettle::any_aloft(&snap1));
    for _ in 0..PostMatchSettle::MAX_TICKS {
        if !PostMatchSettle::step(&mut snap1, &[128, 128]) {
            break;
        }
    }
    assert!(!PostMatchSettle::any_aloft(&snap1));
}
