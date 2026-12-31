# macOS

The application compiles and its tests pass on macOS in CI. **Nothing has been tried on a Mac
or with a deck connected to one.**

## Expected to be missing

- Sound actions (microphone, devices, app volume) and the volume bar.
- Profiles that follow the active program, and switching to a running program.
- Turning the deck dark when the computer is locked or left idle.

## To check on a real Mac

- The deck is found, draws and reports input.
- macOS asks for Accessibility permission before keys, text and the mouse work. Note what the
  user sees if it is refused.
- The tray icon, closing and reopening the window, and starting at login.
- The system actions (lock, screenshot, show desktop) do what their names say.
- Live tiles use the system's Arial Bold.
- The installer opens. It is not signed, so Gatekeeper will object.
