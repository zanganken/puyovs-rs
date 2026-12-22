# The Offline section: the setup form, character select in the arena, and
# the game in the arena.

## Setup

# A section label, shown in capitals.
offline-title = OFFLINE MATCH
offline-rules = Rules
offline-players = Players
offline-colours = Colours
rules-tsu = Tsu
rules-fever = Fever
rules-endless = Endless
rules-endless-fever = Endless Fever
rules-non-stop-fever = Non-stop Fever
offline-note = Characters are chosen in the arena next, as in Legacy: you pick first, then each CPU in turn.
offline-choose = Choose characters

## Character select in the arena

# The banner while someone is choosing; the chooser's name follows in bold.
# $rules: the Rule Set's name.
select-banner = Offline · { $rules } · choosing for
select-banner-done = Offline · { $rules } · all characters chosen
# $confirm and $cancel: A and B, swapped by "Swap confirm and cancel".
select-hint = Arrows move · { $confirm } confirm · { $cancel } undo
select-undo = Undo
select-back = Back
select-play = Play
player-you = You
# $n: the CPU's number, from 1.
player-cpu = CPU { $n }
# A player's caption over their name banner. $n: the player's number, from
# 1; $cpu: the CPU's number; $chosen: "yes" once the character is picked.
select-caption-you = { $n }P · You{ $chosen ->
    [yes] {" "}✓
   *[no] {""}
}
select-caption-cpu = { $n }P · CPU { $cpu }{ $chosen ->
    [yes] {" "}✓
   *[no] {""}
}

## The game's banner and the arena

# $rules: the Rule Set's name.
offline-banner = Offline · { $rules }
offline-banner-over = Offline · { $rules } · game over
offline-banner-won = Offline · { $rules } · you win
offline-hint = Esc pause · Start give up · F11 fullscreen
offline-hint-versus = Esc pause · F11 fullscreen
# Once the game is over, before the end menu opens.
offline-hint-done = F11 fullscreen
offline-hint-over = Up/Down choose · { $confirm } confirm
offline-pause = Pause
offline-resume = Resume
offline-quit = Quit
offline-paused = Paused
offline-paused-hint = Press Esc or Select to resume, or { $cancel } to quit.

## The end-of-match menu in the field (drawn from Legacy's images when the
## Content Folder has them)

menu-rematch = Rematch
menu-select-character = Select Character
menu-quit = Quit
