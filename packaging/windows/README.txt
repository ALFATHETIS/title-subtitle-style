Subtitle Style for Windows runners (VISE plugin) - BETA
=======================================================

Restyles only the subtitles of TITLE (game 1.0.2.1), in the game's own font.
Works on runners that load VISE: VODKA, LarpCity, CNF-Larp, DILIH, Jaxe and
the other forks VISE supports.

This build is a beta: it has been tested against a stand-in for VISE, not yet in
a real Windows game session. Please report how it works for you.

Needs
  VISE 0.5.2 or newer (plugin ABI 1.6, with "hooks" and overlay drawing).
  Install VISE for your runner first (its Install-VISE.cmd does this).

Install
  1. Open your VISE folder: the one with vise_core.dll and a "plugins" folder.
  2. Drag the "plugins" folder from this zip into it (merge, do not replace).
     You get plugins\subtitle-style.asi and plugins\subtitle-style.ini.
  3. Start the game. VISE's log (vise.log) shows "Subtitle Style ready".

Settings
  Open plugins\subtitle-style.ini in Notepad, change a value and save.
  The game picks it up within a second, no restart needed.

  weight   Thin, Normal, Bold
  outline  Off, Thin, Medium, Thick
  color    Red, Blue, Yellow, Green, Orange, Purple, Black, White
  size     Small, Normal, Large, Extra Large
  box      Off, Light, Dark
  shadow   Off, On
  height   Low, Normal, High, Higher

Subtitles hide while the game is paused and come back where they were.
A line goes shortly after its voice stops.

Remove: delete plugins\subtitle-style.asi and plugins\subtitle-style.ini.
