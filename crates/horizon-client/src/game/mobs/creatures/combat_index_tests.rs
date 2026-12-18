use horizon_client::mobs::{Mob, Who};
use horizon_core::geometry::Vec3;

#[test]
#[ignore = "daily"]
fn deferred_countdowns_follow_live_order_after_slot_changes() {
    let mut resources = None;
    let mut game = crate::game::game_tests::tests::server_game(&mut resources);
    let kind = game
        .res
        .mob_types()
        .get("minecraft:zombie")
        .unwrap()
        .clone();
    game.creatures.deferred_hits = true;
    #[cfg(feature = "mob-tick-bench")]
    {
        game.creatures.indexed_hits = true;
    }
    game.creatures.ticked.extend([17, 42]);
    game.creatures.tick_index.extend([(17, 0), (42, 1)]);
    for (ids, expected) in [
        (vec![17, 42], true),
        (vec![42, 17], false),
        (vec![17], false),
    ] {
        game.mobs.clear();
        for id in ids {
            game.mobs.push(Mob::new(id, kind.clone(), Vec3::ZERO, 0.0));
        }
        assert_eq!(game.catch_up_countdowns(Some(Who::Mob(17)), 42), expected);
    }
}
