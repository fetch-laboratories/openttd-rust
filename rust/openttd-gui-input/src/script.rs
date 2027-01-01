/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The script: one instruction a line, which `gui.py` writes from a scenario's steps.
//!
//! | Line | Meaning |
//! | --- | --- |
//! | `step N` | Step `N` of the scenario begins |
//! | `round N` | End this round and the next `N - 1` without an event |
//! | `wait PATH` | End rounds without events until `PATH` exists |
//! | `enter` | The mouse enters the window |
//! | `leave` | The mouse leaves the window |
//! | `exposed` | The window must be redrawn |
//! | `resize W H` | Resize the window that the game last updated |
//! | `system` | Give the game the `SDL_WINDOWEVENT`s that SDL itself has queued |
//! | `motion X Y` | The mouse moves to a position |
//! | `button down\|up BUTTON X Y` | A mouse button, by SDL's number |
//! | `wheel X Y` | The mouse wheel, positive to the right and away from the user |
//! | `key down\|up SCANCODE KEYCODE MODIFIERS` | A key, with the modifiers held after it |
//! | `text TEXT` | Typed text of at most 31 bytes |
//! | `clipboard TEXT` | The clipboard gets this text, in which `\n` is a line break and `\\` a backslash |
//! | `quit` | The window is closed |
//! | `listen NAME PORT` | A peer of this name listens for `127.0.0.1:PORT` ([`peer`](crate::peer)) |
//! | `join NAME` | A peer of this name connects to the game's listening socket ([`peer`](crate::peer)) |
//! | `serve NAME HEX` | It sends these bytes, if any, on the game's last connection to it, on which the game must have sent something since the last such line |
//! | `serve NAME HEX idle` | The same, whether the game sent something or not |
//! | `hang up NAME` | It closes that connection |
//!
//! A round is one draw tick of the game: its calls for events up to the one that gets none. What a
//! peer sends in a round, the game finds as soon as it goes on.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU8, AtomicU32, Ordering::Relaxed};

use crate::peer::Order;

/// Rounds a game may run on after the last instruction, which should have ended it.
const ROUNDS_AFTER_END: u32 = 600;

/// The bytes of an `SDL_Event`.
pub type EventBytes = [u8; 56];

/// An input event.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Enter,
    Leave,
    Exposed,
    Motion {
        x: i32,
        y: i32,
    },
    Button {
        down: bool,
        button: u8,
        x: i32,
        y: i32,
    },
    Wheel {
        x: i16,
        y: i16,
        precise_x: f32,
        precise_y: f32,
    },
    Key {
        down: bool,
        scancode: u16,
        keycode: i32,
        modifiers: u16,
    },
    Text(String),
    Quit,
}

impl Event {
    /// The event as SDL 2 lays it out. Members the games do not read stay 0.
    pub fn bytes(&self) -> EventBytes {
        let mut bytes = [0; 56];
        let mut put = |offset: usize, value: &[u8]| {
            bytes[offset..offset + value.len()].copy_from_slice(value);
        };
        match self {
            Self::Enter => {
                put(0, &0x200_u32.to_le_bytes()); // SDL_WINDOWEVENT
                put(12, &[10]); // SDL_WINDOWEVENT_ENTER
            }
            Self::Leave => {
                put(0, &0x200_u32.to_le_bytes()); // SDL_WINDOWEVENT
                put(12, &[11]); // SDL_WINDOWEVENT_LEAVE
            }
            Self::Exposed => {
                put(0, &0x200_u32.to_le_bytes()); // SDL_WINDOWEVENT
                put(12, &[3]); // SDL_WINDOWEVENT_EXPOSED
            }
            Self::Motion { x, y } => {
                put(0, &0x400_u32.to_le_bytes()); // SDL_MOUSEMOTION
                put(20, &x.to_le_bytes());
                put(24, &y.to_le_bytes());
            }
            Self::Button { down, button, x, y } => {
                let kind: u32 = if *down { 0x401 } else { 0x402 }; // SDL_MOUSEBUTTONDOWN, SDL_MOUSEBUTTONUP
                put(0, &kind.to_le_bytes());
                put(16, &[*button, u8::from(*down), 1]);
                put(20, &x.to_le_bytes());
                put(24, &y.to_le_bytes());
            }
            Self::Wheel {
                x,
                y,
                precise_x,
                precise_y,
            } => {
                put(0, &0x403_u32.to_le_bytes()); // SDL_MOUSEWHEEL
                put(16, &i32::from(*x).to_le_bytes());
                put(20, &i32::from(*y).to_le_bytes());
                put(28, &precise_x.to_le_bytes());
                put(32, &precise_y.to_le_bytes());
            }
            Self::Key {
                down,
                scancode,
                keycode,
                modifiers,
            } => {
                let kind: u32 = if *down { 0x300 } else { 0x301 }; // SDL_KEYDOWN, SDL_KEYUP
                put(0, &kind.to_le_bytes());
                put(12, &[u8::from(*down)]);
                put(16, &u32::from(*scancode).to_le_bytes());
                put(20, &keycode.to_le_bytes());
                put(24, &modifiers.to_le_bytes());
            }
            Self::Text(text) => {
                put(0, &0x303_u32.to_le_bytes()); // SDL_TEXTINPUT
                put(12, text.as_bytes());
            }
            Self::Quit => put(0, &0x100_u32.to_le_bytes()), // SDL_QUIT
        }
        bytes
    }
}

/// What the next poll asks the library to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Event(Event),
    Resize { width: i32, height: i32 },
    System,
}

/// One line of the script.
#[derive(Clone, Debug, PartialEq)]
enum Instruction {
    Step(u32),
    Round(u32),
    WaitFile(String),
    Clipboard(String),
    Peer(Order),
    Resize { width: i32, height: i32 },
    System,
    Event(Event),
}

/// The bytes of a text of two digits each.
fn from_hex(digits: &str) -> Option<Vec<u8>> {
    let digits: Vec<u8> = digits
        .chars()
        .map(|digit| digit.to_digit(16).and_then(|value| value.try_into().ok()))
        .collect::<Option<_>>()?;
    let (pairs, rest) = digits.as_chunks();
    rest.is_empty()
        .then(|| pairs.iter().map(|[high, low]| high << 4 | low).collect())
}

/// Read one line.
fn instruction(line: &str) -> Option<Instruction> {
    if let Some(text) = line.strip_prefix("text ") {
        return (text.len() < 32).then(|| Instruction::Event(Event::Text(text.to_owned())));
    }
    if let Some(text) = line.strip_prefix("clipboard ") {
        let parts = text.split(r"\\").map(|part| part.replace(r"\n", "\n"));
        return Some(Instruction::Clipboard(parts.collect::<Vec<_>>().join(r"\")));
    }
    let words: Vec<&str> = line.split(' ').collect();
    let down = |word: &str| match word {
        "down" => Some(true),
        "up" => Some(false),
        _ => None,
    };
    Some(match words[..] {
        ["step", number] => Instruction::Step(number.parse().ok()?),
        ["round", count] => Instruction::Round(count.parse().ok().filter(|&count| count > 0)?),
        ["wait", path] if !path.is_empty() => Instruction::WaitFile(path.to_owned()),
        ["enter"] => Instruction::Event(Event::Enter),
        ["leave"] => Instruction::Event(Event::Leave),
        ["exposed"] => Instruction::Event(Event::Exposed),
        ["resize", width, height] => Instruction::Resize {
            width: width.parse().ok().filter(|&value| value > 0)?,
            height: height.parse().ok().filter(|&value| value > 0)?,
        },
        ["system"] => Instruction::System,
        ["motion", x, y] => Instruction::Event(Event::Motion {
            x: x.parse().ok()?,
            y: y.parse().ok()?,
        }),
        ["button", state, button, x, y] => Instruction::Event(Event::Button {
            down: down(state)?,
            button: button.parse().ok()?,
            x: x.parse().ok()?,
            y: y.parse().ok()?,
        }),
        ["wheel", x, y] => {
            let (x, y) = (x.parse().ok()?, y.parse().ok()?);
            Instruction::Event(Event::Wheel {
                x,
                y,
                precise_x: f32::from(x),
                precise_y: f32::from(y),
            })
        }
        ["wheel", x, y, px, py] => Instruction::Event(Event::Wheel {
            x: x.parse().ok()?,
            y: y.parse().ok()?,
            precise_x: px.parse().ok()?,
            precise_y: py.parse().ok()?,
        }),
        ["key", state, scancode, keycode, modifiers] => Instruction::Event(Event::Key {
            down: down(state)?,
            scancode: scancode
                .parse()
                .ok()
                .filter(|&code| usize::from(code) < Player::KEYS)?,
            keycode: keycode.parse().ok()?,
            modifiers: modifiers.parse().ok()?,
        }),
        ["quit"] => Instruction::Event(Event::Quit),
        ["listen", name, port] => Instruction::Peer(Order::Listen {
            name: name.to_owned(),
            port: port.parse().ok()?,
        }),
        ["join", name] => Instruction::Peer(Order::Join {
            name: name.to_owned(),
        }),
        ["serve", name, digits, ref rest @ ..] => Instruction::Peer(Order::Serve {
            name: name.to_owned(),
            bytes: from_hex(digits)?,
            idle: match rest {
                [] => false,
                ["idle"] => true,
                _ => return None,
            },
        }),
        ["hang", "up", name] => Instruction::Peer(Order::HangUp {
            name: name.to_owned(),
        }),
        _ => return None,
    })
}

/// The keys and modifiers that the game's own questions find held.
pub struct Keyboard {
    /// One byte a key by scancode, 1 while it is held, as `SDL_GetKeyboardState` gives them.
    pub keys: [AtomicU8; Player::KEYS],
    /// `SDL_Keymod`.
    pub modifiers: AtomicU32,
}

impl Keyboard {
    /// No key is held.
    pub const fn new() -> Self {
        Self {
            keys: [const { AtomicU8::new(0) }; Player::KEYS],
            modifiers: AtomicU32::new(0),
        }
    }

    /// Take over what an event changes.
    pub fn follow(&self, event: &Event) {
        if let Event::Key {
            down,
            scancode,
            modifiers,
            ..
        } = event
        {
            self.keys[usize::from(*scancode)].store(u8::from(*down), Relaxed);
            self.modifiers.store(u32::from(*modifiers), Relaxed);
        }
    }
}

/// Plays a script to a game, round by round.
pub struct Player {
    script: VecDeque<Instruction>,
    /// The round in progress, from 0.
    pub round: u32,
    /// The step in progress, once the first has begun.
    pub step: Option<u32>,
    /// The text that the clipboard has to get before the event that the last poll gave.
    pub clipboard: Option<String>,
    /// What the peers have to do before the game goes on from the last poll.
    pub orders: Vec<Order>,
    after_end: u32,
}

impl Player {
    /// The keys of `SDL_GetKeyboardState`.
    pub const KEYS: usize = 512;

    /// Read a script; the error is the line that is not understood.
    pub fn new(script: &str) -> Result<Self, String> {
        let script = script
            .lines()
            .map(|line| instruction(line).ok_or_else(|| line.to_owned()))
            .collect::<Result<_, _>>()?;
        Ok(Self {
            script,
            round: 0,
            step: None,
            clipboard: None,
            orders: Vec::new(),
            after_end: 0,
        })
    }

    /// The next action of this round, or `None`, which ends the round. The error says that the
    /// game runs on although the script has ended.
    pub fn poll(&mut self) -> Result<Option<Action>, &'static str> {
        loop {
            match self.script.pop_front() {
                Some(Instruction::Step(step)) => self.step = Some(step),
                Some(Instruction::Clipboard(text)) => self.clipboard = Some(text),
                Some(Instruction::Peer(order)) => self.orders.push(order),
                Some(Instruction::Resize { width, height }) => {
                    return Ok(Some(Action::Resize { width, height }));
                }
                Some(Instruction::System) => return Ok(Some(Action::System)),
                Some(Instruction::Event(event)) => return Ok(Some(Action::Event(event))),
                Some(Instruction::Round(count)) => {
                    if count > 1 {
                        self.script.push_front(Instruction::Round(count - 1));
                    }
                    break;
                }
                Some(Instruction::WaitFile(path)) => {
                    if !std::path::Path::new(&path).exists() {
                        self.script.push_front(Instruction::WaitFile(path));
                        break;
                    }
                }
                None => {
                    self.after_end += 1;
                    if self.after_end > ROUNDS_AFTER_END {
                        return Err("the game runs on after the script's last step");
                    }
                    break;
                }
            }
        }
        self.round += 1;
        Ok(None)
    }

    /// The next event if it is a motion of this round.
    pub fn poll_motion(&mut self) -> Option<Event> {
        match self.script.pop_front()? {
            Instruction::Event(event @ Event::Motion { .. }) => Some(event),
            other => {
                self.script.push_front(other);
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_plays_its_events_in_their_rounds() {
        let mut player = Player::new(
            "step 0\nenter\nleave\nexposed\nround 2\nstep 1\nresize 800 600\nsystem\nmotion 3 4\nround 1\nquit",
        )
        .expect("a script");
        assert_eq!(player.poll(), Ok(Some(Action::Event(Event::Enter))));
        assert_eq!(player.poll(), Ok(Some(Action::Event(Event::Leave))));
        assert_eq!(player.poll(), Ok(Some(Action::Event(Event::Exposed))));
        assert_eq!((player.step, player.round), (Some(0), 0));
        assert_eq!(player.poll(), Ok(None));
        assert_eq!(player.poll(), Ok(None));
        assert_eq!((player.step, player.round), (Some(0), 2));
        assert_eq!(
            player.poll(),
            Ok(Some(Action::Resize {
                width: 800,
                height: 600
            }))
        );
        assert_eq!(player.poll(), Ok(Some(Action::System)));
        assert_eq!(
            player.poll(),
            Ok(Some(Action::Event(Event::Motion { x: 3, y: 4 })))
        );
        assert_eq!((player.step, player.round), (Some(1), 2));
        assert_eq!(player.poll(), Ok(None));
        assert_eq!(player.poll(), Ok(Some(Action::Event(Event::Quit))));
        for _ in 0..ROUNDS_AFTER_END {
            assert_eq!(player.poll(), Ok(None));
        }
        player.poll().unwrap_err();
    }

    #[test]
    fn the_clipboard_gets_its_text_before_the_next_event() {
        let mut player =
            Player::new("clipboard two\\nlines C:\\\\new \nenter\nclipboard \nround 1")
                .expect("a script");
        assert_eq!(player.poll(), Ok(Some(Action::Event(Event::Enter))));
        assert_eq!(
            player.clipboard.take().as_deref(),
            Some("two\nlines C:\\new ")
        );
        assert_eq!(player.poll(), Ok(None));
        assert_eq!(player.clipboard.as_deref(), Some(""));
    }

    #[test]
    fn the_peers_get_their_orders_before_the_game_goes_on() {
        let mut player = Player::new(
            "listen gc 3976\njoin guest\nround 1\nserve gc 00fF idle\nserve gc \nhang up gc",
        )
        .expect("a script");
        let gc = || "gc".to_owned();
        assert_eq!(player.poll(), Ok(None));
        let listen = Order::Listen {
            name: gc(),
            port: 3976,
        };
        let join = Order::Join {
            name: "guest".to_owned(),
        };
        assert_eq!(std::mem::take(&mut player.orders), [listen, join]);
        assert_eq!(player.poll(), Ok(None));
        let serve = |bytes, idle| Order::Serve {
            name: gc(),
            bytes,
            idle,
        };
        assert_eq!(
            player.orders,
            [
                serve(vec![0, 255], true),
                serve(vec![], false),
                Order::HangUp { name: gc() }
            ]
        );
    }

    #[test]
    fn a_drag_takes_the_motions_of_its_round_alone() {
        let mut player =
            Player::new("motion 1 1\nmotion 2 2\nround 1\nmotion 3 3").expect("a script");
        assert_eq!(
            player.poll(),
            Ok(Some(Action::Event(Event::Motion { x: 1, y: 1 })))
        );
        assert_eq!(player.poll_motion(), Some(Event::Motion { x: 2, y: 2 }));
        assert_eq!(player.poll_motion(), None);
        assert_eq!(player.poll(), Ok(None));
    }

    #[test]
    fn a_held_key_and_its_modifiers_stay_until_they_are_released() {
        let keyboard = Keyboard::new();
        let key = |down, scancode, modifiers| Event::Key {
            down,
            scancode,
            keycode: 0,
            modifiers,
        };
        let held = || {
            let keys = keyboard
                .keys
                .iter()
                .enumerate()
                .filter(|(_, key)| key.load(Relaxed) == 1);
            (
                keys.map(|(scancode, _)| scancode).collect::<Vec<_>>(),
                keyboard.modifiers.load(Relaxed),
            )
        };
        for (event, expected) in [
            (key(true, 224, 0x40), (vec![224], 0x40)),
            (key(true, 79, 0x40), (vec![79, 224], 0x40)),
            (Event::Motion { x: 1, y: 1 }, (vec![79, 224], 0x40)),
            (key(false, 224, 0), (vec![79], 0)),
            (key(false, 79, 0), (vec![], 0)),
        ] {
            keyboard.follow(&event);
            assert_eq!(held(), expected);
        }
    }

    #[test]
    fn a_line_that_is_not_understood_is_named() {
        for line in [
            "",
            "click 1 2",
            "motion 1",
            "button held 1 2 3",
            "round 0",
            "key down 512 0 0",
            "listen gc 65536",
            "join",
            "join a b",
            "serve gc",
            "serve gc 123",
            "serve gc 0x",
            "serve gc 12 later",
            "hang gc",
            "resize 0 100",
            "resize 100 -1",
            "resize 100",
            "system 1",
            "leave 1",
            "exposed 1",
            "wait",
            "wait a b",
        ] {
            assert_eq!(
                Player::new(&format!("enter\n{line}\nquit"))
                    .err()
                    .as_deref(),
                Some(line)
            );
        }
        let long = format!("text {}", "a".repeat(32));
        assert_eq!(Player::new(&long).err(), Some(long));
    }

    #[test]
    fn an_event_has_the_bytes_sdl_gives_it() {
        let word = |bytes: &EventBytes, at: usize| {
            i32::from_le_bytes(bytes[at..at + 4].try_into().expect("4 bytes"))
        };
        let key = Event::Key {
            down: true,
            scancode: 80,
            keycode: 0x4000_0050,
            modifiers: 0x40,
        }
        .bytes();
        assert_eq!(
            (word(&key, 0), word(&key, 16), word(&key, 20), key[24]),
            (0x300, 80, 0x4000_0050, 0x40)
        );
        let click = Event::Button {
            down: false,
            button: 3,
            x: 7,
            y: -1,
        }
        .bytes();
        assert_eq!(
            (
                word(&click, 0),
                click[16],
                word(&click, 20),
                word(&click, 24)
            ),
            (0x402, 3, 7, -1)
        );
        let text = Event::Text("é b".to_owned()).bytes();
        assert_eq!(&text[12..17], "é b\0".as_bytes());
        let leave = Event::Leave.bytes();
        assert_eq!((word(&leave, 0), leave[12]), (0x200, 11));
        let exposed = Event::Exposed.bytes();
        assert_eq!((word(&exposed, 0), exposed[12]), (0x200, 3));
    }

    #[test]
    fn wait_holds_rounds_until_path_exists() {
        let dir = std::env::temp_dir();
        let marker = dir.join(format!("openttd-gui-input-wait-{}", std::process::id()));
        let _ = std::fs::remove_file(&marker);
        let script = format!("wait {}\nenter\nquit", marker.display());
        let mut player = Player::new(&script).expect("wait script");
        assert_eq!(player.poll(), Ok(None));
        assert_eq!(player.round, 1);
        std::fs::write(&marker, b"").expect("create marker");
        let next = player.poll();
        let _ = std::fs::remove_file(&marker);
        assert_eq!(next, Ok(Some(Action::Event(Event::Enter))));
    }
}
