//! Playing a Match in the client: the Match the arena shows
//! ([`ArenaMatch`]), and the offline game that drives it ([`OfflineGame`]).
//!
//! Every Match ticks in `FixedUpdate` on a 16 ms timestep (ADR 0004). The
//! arena draws at display rate from the last two Ticks
//! ([`ArenaMatch::previous`], [`ArenaMatch::current`]) and Bevy's overstep
//! fraction. Offline play keeps Bevy's default cap on catch-up (the virtual
//! clock's 250 ms maximum delta); an online Match (#57) lifts it.
//!
//! The driver decides what goes into each Tick: here [`OfflineGame`] holds
//! the sampled Buttons on the player's Local Seat, gives up a solo game on
//! Start, and pauses. CPU Seats (#55) add their own Buttons to the same
//! [`TickInput`]; a Room (#57) feeds Remote Seats' messages instead.

use crate::controls::ButtonSampler;
use crate::session::Section;
use bevy::prelude::*;
use puyovs_core::game::{
    Buttons, Event, Match, MatchSetup, RoomOptions, RuleSetKind, SeatSetup, TICK, TickInput,
    TickOutput,
};

/// Something the arena animates, from one Tick.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cue {
    /// One of the Match's presentation events.
    Event(Event),
    /// A puyo came to rest at `(x, y)`: it and those under it bounce.
    Landed { seat: usize, x: i32, y: i32 },
}

/// The Match on screen, its Tick before, and what happened since the arena
/// last looked.
#[derive(Resource, Debug, Clone)]
pub struct ArenaMatch {
    current: Match,
    previous: Match,
    /// Each cue with the Tick it happened on (the Tick count after it).
    cues: Vec<(u32, Cue)>,
}

impl ArenaMatch {
    pub fn new(m: Match) -> Self {
        Self {
            previous: m.clone(),
            current: m,
            cues: Vec::new(),
        }
    }

    pub fn current(&self) -> &Match {
        &self.current
    }

    /// The state one Tick before [`current`](Self::current).
    pub fn previous(&self) -> &Match {
        &self.previous
    }

    /// Plays one Tick, keeping the state before it and the cues it makes.
    pub fn tick(&mut self, input: TickInput) -> TickOutput {
        self.previous = self.current.clone();
        let out = self.current.tick(input);
        let tick = self.current.view().tick();
        for seat in 0..self.current.view().seat_count() {
            for (x, y) in landings(&self.previous, &self.current, seat) {
                self.cues.push((tick, Cue::Landed { seat, x, y }));
            }
        }
        for event in &out.events {
            if !matches!(event, Event::Diagnostic(_)) {
                self.cues.push((tick, Cue::Event(event.clone())));
            }
        }
        out
    }

    /// The cues since the last call.
    pub fn take_cues(&mut self) -> Vec<(u32, Cue)> {
        std::mem::take(&mut self.cues)
    }
}

/// Cells of `seat` where a puyo came to rest this Tick.
fn landings(before: &Match, after: &Match, seat: usize) -> Vec<(i32, i32)> {
    let (b, a) = (before.view().seat(seat), after.view().seat(seat));
    let mut out = Vec::new();
    for x in 0..puyovs_core::game::BOARD_WIDTH as i32 {
        for y in 0..12 {
            let Some(now) = a.cell(x, y) else { continue };
            let was_falling = match b.cell(x, y) {
                None => true,
                Some(p) => p.rise > 0 || p.kind != now.kind,
            };
            if now.rise == 0 && was_falling {
                out.push((x, y));
            }
        }
    }
    out
}

/// The offline Rule Sets this screen offers (Fever modes come with #56).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OfflineRules {
    #[default]
    Tsu,
    Endless,
}

impl OfflineRules {
    pub const ALL: [OfflineRules; 2] = [OfflineRules::Tsu, OfflineRules::Endless];

    pub fn kind(self) -> RuleSetKind {
        match self {
            OfflineRules::Tsu => RuleSetKind::Tsu,
            OfflineRules::Endless => RuleSetKind::Endless,
        }
    }

    /// The UI string naming it.
    pub fn label(self) -> &'static str {
        match self {
            OfflineRules::Tsu => "rules-tsu",
            OfflineRules::Endless => "rules-endless",
        }
    }
}

/// What the offline setup chose.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq)]
pub struct OfflineSetup {
    pub rules: OfflineRules,
    /// Colours in play, 3-5.
    pub colors: u8,
}

impl Default for OfflineSetup {
    fn default() -> Self {
        Self {
            rules: OfflineRules::Tsu,
            colors: 4,
        }
    }
}

impl OfflineSetup {
    /// The Match this setup plays, with `seed`.
    pub fn match_setup(&self, seed: u32) -> MatchSetup {
        MatchSetup {
            rule_set: self.rules.kind(),
            options: RoomOptions::default(),
            seed,
            seats: vec![SeatSetup {
                colors: self.colors,
                ..SeatSetup::local()
            }],
        }
    }
}

/// Ticks after a game ends before Start plays again.
pub const RESTART_DELAY: u32 = 60;

/// An offline game: the player on Seat 0.
#[derive(Resource, Debug, Clone)]
pub struct OfflineGame {
    pub setup: OfflineSetup,
    pub paused: bool,
    /// The Tick the player's Seat lost on.
    pub over_at: Option<u32>,
    /// The Buttons of the last Tick, to see fresh presses.
    last: Buttons,
}

impl OfflineGame {
    pub fn new(setup: OfflineSetup) -> Self {
        Self {
            setup,
            paused: false,
            over_at: None,
            last: Buttons::NONE,
        }
    }

    /// A game alone: Start gives it up, as Legacy's solo "endless mode"
    /// does for any Rule Set (`Game::playGame`).
    pub fn solo(&self) -> bool {
        true
    }

    pub fn is_over(&self) -> bool {
        self.over_at.is_some()
    }
}

/// Where the Offline section is: the setup form, or a game in the arena.
#[derive(SubStates, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[source(Section = Section::Offline)]
pub enum OfflineView {
    #[default]
    Setup,
    Game,
}

/// What the player asks of an offline game.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub enum OfflineRequest {
    /// Start a game with the current [`OfflineSetup`].
    Play,
    /// Pause, or resume.
    TogglePause,
    /// Leave the game for the setup form.
    Quit,
}

/// A seed for a new offline game: there is no peer to agree with, so any
/// value will do.
fn fresh_seed() -> u32 {
    use std::hash::{BuildHasher, RandomState};
    (RandomState::new().hash_one(std::time::SystemTime::now()) % 1_000_000) as u32
}

fn start_game(
    setup: OfflineSetup,
    commands: &mut Commands,
    sampler: &mut ButtonSampler,
    next: &mut NextState<OfflineView>,
) {
    commands.insert_resource(ArenaMatch::new(Match::new(setup.match_setup(fresh_seed()))));
    commands.insert_resource(OfflineGame::new(setup));
    // Whatever started the game (Enter on Play, Start) must not also play.
    sampler.release_all();
    next.set(OfflineView::Game);
}

fn handle_requests(
    mut requests: MessageReader<OfflineRequest>,
    setup: Res<OfflineSetup>,
    game: Option<ResMut<OfflineGame>>,
    mut sampler: ResMut<ButtonSampler>,
    mut next: ResMut<NextState<OfflineView>>,
    mut commands: Commands,
) {
    let mut game = game;
    for request in requests.read() {
        match request {
            OfflineRequest::Play => start_game(*setup, &mut commands, &mut sampler, &mut next),
            OfflineRequest::TogglePause => {
                if let Some(game) = game.as_deref_mut()
                    && !game.is_over()
                {
                    game.paused = !game.paused;
                    sampler.release_all();
                }
            }
            OfflineRequest::Quit => {
                commands.remove_resource::<OfflineGame>();
                commands.remove_resource::<ArenaMatch>();
                next.set(OfflineView::Setup);
            }
        }
    }
}

/// Esc, or a pad's Select, pauses and resumes: fixed keys, never Bindings.
fn pause_keys(
    keys: Res<ButtonInput<KeyCode>>,
    pads: Query<&Gamepad>,
    mut requests: MessageWriter<OfflineRequest>,
) {
    if keys.just_pressed(KeyCode::Escape)
        || pads.iter().any(|p| p.just_pressed(GamepadButton::Select))
    {
        requests.write(OfflineRequest::TogglePause);
    }
}

/// One Tick of the offline game.
fn tick_offline(
    mut game: ResMut<OfflineGame>,
    mut arena: ResMut<ArenaMatch>,
    mut sampler: ResMut<ButtonSampler>,
    mut requests: MessageWriter<OfflineRequest>,
) {
    if game.paused {
        return;
    }
    let buttons = sampler.sample();
    let fresh = buttons.without(game.last);
    game.last = buttons;
    let mut input = TickInput::new().hold(0, buttons);
    let seat_lost = arena.current().view().seat(0).lost();
    if game.solo() && buttons.contains(Buttons::START) && !seat_lost {
        input = input.give_up(0);
    }
    arena.tick(input);
    let tick = arena.current().view().tick();
    if game.over_at.is_none() && arena.current().view().seat(0).lost() {
        game.over_at = Some(tick);
    }
    if let Some(over) = game.over_at
        && tick >= over + RESTART_DELAY
    {
        if fresh.contains(Buttons::START) {
            requests.write(OfflineRequest::Play);
        } else if fresh.contains(Buttons::B) {
            requests.write(OfflineRequest::Quit);
        }
    }
}

/// Leaving the Offline section pauses a running game; coming back shows it.
fn pause_on_leave(game: Option<ResMut<OfflineGame>>) {
    if let Some(mut game) = game
        && !game.is_over()
    {
        game.paused = true;
    }
}

fn resume_view(game: Option<Res<OfflineGame>>, mut next: ResMut<NextState<OfflineView>>) {
    if game.is_some() {
        next.set(OfflineView::Game);
    }
}

pub(crate) struct PlayPlugin;

impl Plugin for PlayPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Time::<Fixed>::from_duration(TICK))
            .add_sub_state::<OfflineView>()
            .init_resource::<OfflineSetup>()
            .add_message::<OfflineRequest>()
            .add_systems(OnEnter(Section::Offline), resume_view)
            .add_systems(OnExit(Section::Offline), pause_on_leave)
            .add_systems(
                Update,
                (
                    pause_keys.run_if(in_state(OfflineView::Game)),
                    handle_requests,
                )
                    .chain(),
            )
            .add_systems(
                FixedUpdate,
                tick_offline
                    .run_if(in_state(OfflineView::Game))
                    .run_if(resource_exists::<OfflineGame>)
                    .run_if(resource_exists::<ArenaMatch>),
            );
    }
}
