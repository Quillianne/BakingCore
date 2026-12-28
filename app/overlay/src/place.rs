//! Decides where the window goes, from what is known of the game.

use crate::message::Where;

/// A rectangle in pixels of the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl Area {
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub fn center(self) -> (i32, i32) {
        (
            self.x + self.width as i32 / 2,
            self.y + self.height as i32 / 2,
        )
    }
}

/// What the desktop says of the game's window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
// Each system only gives some of these answers.
#[allow(dead_code)]
pub enum Game {
    Missing,
    /// Another window has the user's attention, or the game is minimized.
    Behind,
    Front {
        area: Area,
        /// It has the screen for itself.
        exclusive: bool,
    },
    /// The desktop does not let us know.
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Area(Area),
    /// A whole screen: the main one, or the one that the desktop chooses.
    Screen,
}

pub fn decide(on_screen: bool, connected: bool, game: Game) -> (Where, Option<Target>) {
    if on_screen {
        return (Where::Shown, Some(Target::Screen));
    }
    match game {
        Game::Front { area, exclusive } => {
            let place = if exclusive {
                Where::FullScreen
            } else {
                Where::Shown
            };
            (place, Some(Target::Area(area)))
        }
        Game::Behind => (Where::Behind, None),
        Game::Unknown if connected => (Where::Shown, Some(Target::Screen)),
        Game::Unknown | Game::Missing => (Where::Waiting, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_game_unless_told_to_cover_the_screen() {
        let area = Area {
            x: -1920,
            y: 0,
            width: 1920,
            height: 1080,
        };
        let front = |exclusive| Game::Front { area, exclusive };
        let over_game = Some(Target::Area(area));
        assert_eq!(area.center(), (-960, 540));
        assert_eq!(decide(false, true, front(false)), (Where::Shown, over_game));
        assert_eq!(
            decide(false, true, front(true)),
            (Where::FullScreen, over_game)
        );
        assert_eq!(decide(false, true, Game::Behind), (Where::Behind, None));
        assert_eq!(decide(false, true, Game::Missing), (Where::Waiting, None));

        let screen = (Where::Shown, Some(Target::Screen));
        assert_eq!(decide(true, false, Game::Missing), screen);
        assert_eq!(decide(true, true, front(false)), screen);
        assert_eq!(decide(false, true, Game::Unknown), screen);
        assert_eq!(decide(false, false, Game::Unknown), (Where::Waiting, None));
    }
}
