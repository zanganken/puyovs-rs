# The client shell: login card, top bar, nav rail and Settings tabs.
# English is the source language; any key missing from a translation falls
# back to this file.

brand = PuyoVS

## Login card

login-custom-server = Custom server…
login-custom-server-placeholder = Server address
login-username-placeholder = Username
login-password-placeholder = Password
login-auto = Sign in automatically
login-connect = Connect
login-offline = Play offline instead
login-plays-with = Plays with PuyoVS Build 31
login-connecting = Connecting to { $server }…
login-register-prompt = There is no account named { $name } on { $server }. Register it with this password?
login-register = Register
login-cancel = Cancel
login-registering = Registering { $name }…
login-error-missing = Enter a server, a username and a password.
login-error-password = Wrong password for { $name }.
login-error-name-taken = The name { $name } is taken. Choose another one.
login-error-too-many = Too many accounts have been registered from your address.
login-error-name-refused = The server didn't accept the name { $name }.
login-error-banned =
    { $minutes ->
        [one] You are temporarily banned. Try again in 1 minute.
       *[other] You are temporarily banned. Try again in { $minutes } minutes.
    }
login-error-unreachable = Couldn't reach { $server }.
login-error-lost = The connection to { $server } was lost.

## Top bar

top-connecting = { $server } · connecting…
top-offline = Offline
top-player-rated = { $name } · { $rating }
top-settings = Settings

## Nav rail

nav-play = Play
nav-rooms = Rooms
nav-replays = Replays
nav-offline = Offline
nav-settings = Settings

## Settings tabs

settings-general = General
settings-rules = Rules
settings-controls = Controls
settings-skins = Skins
settings-characters = Characters
settings-music = Music
