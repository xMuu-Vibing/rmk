//! Profile-key gestures, which a scenario cannot observe: the harness records
//! what the keyboard sent the BLE profile task.

use rmk::config::{BehaviorConfig, ForksConfig};
use rmk::k;
use rmk::test_support::test_block_on;
use rmk::types::action::{Action, KeyAction};
use rmk::types::fork::{Fork, StateBits};
use rmk::types::keycode::{HidKeyCode, KeyCode};
use rmk::types::led_indicator::LedIndicator;
use rmk::types::modifier::ModifierCombination;
use rmk::types::mouse_button::MouseButtons;

use crate::simulator::SimKeyboard;

const USER0: KeyAction = KeyAction::Single(Action::User(0));

#[test]
fn held_profile_key_requests_pairing_after_5s() {
    test_block_on(async {
        let mut keyboard = SimKeyboard::builder([[[USER0]]]).build().await;
        keyboard.press(0, 0).delay(5100).release(0, 0).run().await;
        assert_eq!(keyboard.ble_profile_actions(), ["Switch(0)", "Disconnect(0)"]);
    });
}

#[test]
fn intervening_key_cancels_the_hold() {
    test_block_on(async {
        let mut keyboard = SimKeyboard::builder([[[USER0, k!(A)]]]).build().await;
        keyboard
            .press(0, 0)
            .delay(100)
            .tap(0, 1, 10)
            .expect_keys([HidKeyCode::A])
            .expect_keys([])
            .release(0, 0)
            .delay(5200)
            .run()
            .await;
        assert_eq!(keyboard.ble_profile_actions(), ["Switch(0)"]);
    });
}

// Typing over a held profile key cancels the gesture: the key stays down past
// the 5s mark, so only the intervening press can disarm it.
#[test]
fn key_pressed_while_the_profile_key_is_down_cancels_pairing() {
    test_block_on(async {
        let mut keyboard = SimKeyboard::builder([[[USER0, k!(A)]]]).build().await;
        keyboard
            .press(0, 0)
            .delay(100)
            .tap(0, 1, 10)
            .expect_keys([HidKeyCode::A])
            .expect_keys([])
            .delay(5200)
            .release(0, 0)
            .run()
            .await;
        assert_eq!(keyboard.ble_profile_actions(), ["Switch(0)"]);
    });
}

// Regression: the tap side of a tap-hold armed the hold on its synthesized
// press, nothing disarmed it, and the bond was wiped after 5s of idle.
#[test]
fn tapped_profile_key_action_does_not_clear_its_bond() {
    test_block_on(async {
        let tap_hold = KeyAction::TapHold(Action::User(0), Action::Key(KeyCode::Hid(HidKeyCode::Z)), u8::MAX);
        let mut keyboard = SimKeyboard::builder([[[tap_hold]]]).build().await;
        keyboard.tap(0, 0, 20).delay(5200).run().await;
        assert_eq!(keyboard.ble_profile_actions(), ["Switch(0)"]);
    });
}

// ---- Two-Shift channel chord -------------------------------------------------
//
// The chain `hhkb-fw/keyboard.toml` ships: hold both shifts, then Q/W/E, switches
// to channel 1/2/3. `tests/scenarios/ble_channel_chord.toml` pins the HID half of
// it — the letter is swallowed, and `kept_modifiers` keeps a lone Shift+Q a
// capital one. The profile task is invisible to a scenario, so this pins the
// other half: the chord really reaches it.

/// One channel's two-fork chain: LShift turns the letter into `virtual_key`, then
/// RShift turns that into the profile switch. It takes two forks because
/// `match_any` matches when *any* listed modifier is down, so "both shifts" is not
/// something one fork can say.
fn chord_for(letter: HidKeyCode, virtual_key: u8, channel: u8) -> [Fork; 2] {
    let letter_action = KeyAction::Single(Action::Key(KeyCode::Hid(letter)));
    let only = |modifier: ModifierCombination| {
        StateBits::new_from(modifier, LedIndicator::default(), MouseButtons::default())
    };

    [
        Fork::new(
            letter_action,
            letter_action,
            KeyAction::Single(Action::User(virtual_key)),
            only(ModifierCombination::LSHIFT),
            StateBits::default(),
            ModifierCombination::LSHIFT,
            true,
        ),
        Fork::new(
            KeyAction::Single(Action::User(virtual_key)),
            letter_action,
            KeyAction::Single(Action::User(channel)),
            only(ModifierCombination::RSHIFT),
            StateBits::default(),
            ModifierCombination::RSHIFT,
            false,
        ),
    ]
}

fn two_shift_chord_behavior() -> BehaviorConfig {
    let mut fork = ForksConfig::default();
    for (letter, virtual_key, channel) in [
        (HidKeyCode::Kc1, 16, 0),
        (HidKeyCode::Kc2, 17, 1),
        (HidKeyCode::Kc3, 18, 2),
    ] {
        for entry in chord_for(letter, virtual_key, channel) {
            fork.forks.push(entry).unwrap();
        }
    }
    BehaviorConfig {
        fork,
        ..Default::default()
    }
}

#[test]
fn two_shift_prefix_switches_the_profile_without_typing() {
    test_block_on(async {
        let lshift = KeyAction::Single(Action::Modifier(ModifierCombination::LSHIFT));
        let rshift = KeyAction::Single(Action::Modifier(ModifierCombination::RSHIFT));
        let lshift_bits = ModifierCombination::LSHIFT.into_bits();
        let both_bits = lshift_bits | ModifierCombination::RSHIFT.into_bits();

        let mut keyboard = SimKeyboard::builder([[[lshift, rshift, k!(Kc1)]]])
            .behavior_config(two_shift_chord_behavior())
            .build()
            .await;

        keyboard
            .press(0, 0)
            .expect_keys_with_mods(lshift_bits, [])
            .press(0, 1)
            .expect_keys_with_mods(both_bits, [])
            .tap(0, 2, 30) // The chord: nothing reported for the Q, only the switch
            .release(0, 1)
            .expect_keys_with_mods(lshift_bits, [])
            .release(0, 0)
            .expect_keys_with_mods(0, [])
            .run()
            .await;

        assert_eq!(keyboard.ble_profile_actions(), ["Switch(0)"]);
    });
}
