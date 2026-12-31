//! Writes text into the program in front. Short text is typed; long text goes
//! through the clipboard, which gets its old content back.

use std::{thread, time::Duration};

use arboard::{Clipboard, ImageData};
use enigo::Keyboard;

use crate::{ExecuteError, enigo, hotkey};

/// Typing more than this takes visibly long, and some programs lose letters.
const LONGEST_TYPED: usize = 80;

/// What can be saved and put back.
// shortcut: formatted text comes back as plain text, keep the other formats if
// users miss them.
enum Content {
    Text(String),
    Image(ImageData<'static>),
}

trait Board {
    fn content(&mut self) -> Option<Content>;
    fn put(&mut self, content: Content) -> Result<(), ExecuteError>;
}

impl Board for Clipboard {
    fn content(&mut self) -> Option<Content> {
        let text = self.get_text().map(Content::Text);
        text.or_else(|_| self.get_image().map(Content::Image)).ok()
    }

    fn put(&mut self, content: Content) -> Result<(), ExecuteError> {
        match content {
            Content::Text(text) => self.set_text(text)?,
            Content::Image(image) => self.set_image(image)?,
        }
        Ok(())
    }
}

/// Pastes `text` and restores the clipboard. Returns false, having changed
/// nothing, if what is there could not be restored (copied files, or nothing).
fn paste_through(
    board: &mut impl Board,
    text: &str,
    press: impl FnOnce() -> Result<(), ExecuteError>,
) -> Result<bool, ExecuteError> {
    let Some(before) = board.content() else { return Ok(false) };
    board.put(Content::Text(text.into()))?;
    let pressed = press();
    // shortcut: the program gets this long to read the clipboard; there is no
    // way to be told that it has.
    thread::sleep(Duration::from_millis(300));
    board.put(before)?;
    pressed.map(|()| true)
}

pub fn write(text: &str) -> Result<(), ExecuteError> {
    let long = text.chars().count() > LONGEST_TYPED || text.contains('\n');
    if long && let Ok(mut board) = Clipboard::new() {
        let modifier = if cfg!(target_os = "macos") { "meta" } else { "ctrl" };
        let press = || hotkey(&[modifier, "v"].map(String::from));
        if paste_through(&mut board, text, press)? {
            return Ok(());
        }
    }
    Ok(enigo()?.text(text)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stand-in, so tests never touch the real clipboard.
    struct Fake(Option<String>);

    impl Board for Fake {
        fn content(&mut self) -> Option<Content> {
            self.0.clone().map(Content::Text)
        }

        fn put(&mut self, content: Content) -> Result<(), ExecuteError> {
            if let Content::Text(text) = content {
                self.0 = Some(text);
            }
            Ok(())
        }
    }

    #[test]
    fn restores_the_clipboard_even_when_pasting_fails() {
        let mut board = Fake(Some("mine".into()));
        assert!(paste_through(&mut board, "long text", || Ok(())).unwrap());
        assert_eq!(board.0.as_deref(), Some("mine"));
        assert!(paste_through(&mut board, "long text", || Err("no".into())).is_err());
        assert_eq!(board.0.as_deref(), Some("mine"));
    }

    #[test]
    fn leaves_what_it_cannot_restore() {
        let mut board = Fake(None);
        assert!(!paste_through(&mut board, "long text", || panic!("pasted")).unwrap());
        assert_eq!(board.0, None);
    }
}
