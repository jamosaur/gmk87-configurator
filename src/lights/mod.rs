//! The keyboard's lights: where they are, and a simulation of what the firmware does with them.

pub mod layout;
mod sim;
mod tables;

pub use layout::{
    BOARD_H, BOARD_W, INDICATOR_H, INDICATOR_LEDS, INDICATOR_W, INDICATOR_X, INDICATOR_Y,
    KEY_COUNT, Key, SCREEN_W, SCREEN_X, keys,
};
pub use sim::{LED_FULL, LEDS, Sim};
/// The keyboard's colour wheel (the 46 colours its colour keys step through), and the four
/// colours the Trigger colour effect rests at.
pub use tables::{TRIG_IDLE as TRIGGER_COLOURS, WHEEL46 as WHEEL};
